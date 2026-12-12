//! Background `--update` pipeline: debounce/backoff, fetch, cache, resize, apply, and prune.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use image::{ImageFormat, imageops::FilterType};
use thiserror::Error;
use ureq::{
    Agent,
    tls::{TlsConfig, TlsProvider},
};
use wally_core::{
    BingParser, BingRequest, CacheManifest, CachedPhoto, CoreError, PhotoEntry, PhotoLicense,
    PhotoQuery, PhotoSource, PhotoSourceId, PinState, Settings, iso_date_from_unix_secs,
};
use wally_platform::{
    PlatformError, default_lock_screen_setter, default_task_scheduler, default_wallpaper_backend,
    try_acquire_instance_lock,
};

use crate::storage::{AppStorage, StorageError};

const UPDATE_MUTEX_NAME: &str = "Local\\wally-update";
/// Whole-request limit for small Bing JSON metadata calls.
const METADATA_TIMEOUT: Duration = Duration::from_secs(12);
/// Whole-request limit for one full-resolution image download (UHD can be several MB).
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
/// Connection limit so an unreachable host fails fast instead of eating the task's time budget.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
const MAX_IMAGE_BYTES: u64 = 25 * 1024 * 1024;
const PREVIEW_MAX_WIDTH: u32 = 1280;
const THUMB_MAX_WIDTH: u32 = 320;

/// Errors surfaced by the background update pipeline.
#[derive(Debug, Error)]
pub enum UpdateError {
    /// Local storage error.
    #[error(transparent)]
    Storage(#[from] StorageError),

    /// Core domain or transport error.
    #[error(transparent)]
    Core(#[from] CoreError),

    /// OS wallpaper/mutex/scheduler adapter error.
    #[error(transparent)]
    Platform(#[from] PlatformError),

    /// Image decode or thumbnail encoding failure.
    #[error("image processing failed: {0}")]
    Image(#[from] image::ImageError),

    /// HTTP request failure.
    #[error("http request failed: {0}")]
    Http(#[from] ureq::Error),

    /// Local filesystem I/O failure.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

struct BingHttpSource {
    agent: Agent,
}

impl BingHttpSource {
    fn new() -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .build();
        let config = Agent::config_builder()
            .timeout_global(Some(METADATA_TIMEOUT))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .tls_config(tls)
            .build();
        Self {
            agent: config.into(),
        }
    }

    fn fetch_page(
        &self,
        market: &str,
        idx: usize,
        target_resolution: (u32, u32),
    ) -> Result<Vec<PhotoEntry>, CoreError> {
        let url = BingRequest::archive_url_with_offset(market, idx, 8);
        let mut resp = self
            .agent
            .get(&url)
            .call()
            .map_err(|err| CoreError::Transport(err.to_string()))?;
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|err| CoreError::Transport(err.to_string()))?;
        BingParser::parse_response(&body, market, target_resolution)
    }

    /// Probes all global regional Bing hubs across Bing's full 15-day window (`idx=0` & `idx=8`),
    /// returning strictly unique photos sorted newest-first.
    ///
    /// All 18 requests run in parallel so a slow network costs one timeout, not eighteen.
    fn fetch_global_15_days(
        &self,
        target_resolution: (u32, u32),
    ) -> Result<Vec<PhotoEntry>, CoreError> {
        let pages: Vec<Result<Vec<PhotoEntry>, CoreError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = Settings::GLOBAL_BING_MARKETS
                .iter()
                .flat_map(|market| [0usize, 8usize].map(|idx| (*market, idx)))
                .map(|(market, idx)| {
                    scope.spawn(move || self.fetch_page(market, idx, target_resolution))
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| {
                    handle.join().unwrap_or_else(|_| {
                        Err(CoreError::Transport(String::from(
                            "Bing fetch worker panicked",
                        )))
                    })
                })
                .collect()
        });
        merge_unique_pages(pages)
    }
}

/// Merges per-market Bing pages (in market priority order) into unique photos, newest first.
///
/// # Errors
/// Returns the last transport/parse error when every page failed.
fn merge_unique_pages(
    pages: Vec<Result<Vec<PhotoEntry>, CoreError>>,
) -> Result<Vec<PhotoEntry>, CoreError> {
    let mut unique: Vec<PhotoEntry> = Vec::new();
    let mut seen_keys: HashMap<String, usize> = HashMap::new();
    let mut any_succeeded = false;
    let mut last_err: Option<CoreError> = None;

    for page in pages {
        match page {
            Ok(page) => {
                any_succeeded = true;
                for entry in page {
                    let key = entry.canonical_media_key();
                    if let Some(&pos) = seen_keys.get(&key) {
                        if unique[pos].date < entry.date {
                            unique[pos].date.clone_from(&entry.date);
                        }
                        if has_richer_title(&unique[pos].title, &entry.title) {
                            unique[pos].title = entry.title;
                            unique[pos].credit = entry.credit;
                            unique[pos].license = entry.license;
                        }
                    } else {
                        seen_keys.insert(key, unique.len());
                        unique.push(entry);
                    }
                }
            }
            Err(err) => last_err = Some(err),
        }
    }

    if !any_succeeded {
        return Err(last_err.unwrap_or_else(|| {
            CoreError::Transport(String::from("failed to reach any Bing market endpoint"))
        }));
    }

    unique.sort_by(|a, b| b.date.cmp(&a.date).then(a.id.cmp(&b.id)));
    Ok(unique)
}

fn has_richer_title(current: &str, candidate: &str) -> bool {
    let cur = current.trim();
    let cand = candidate.trim();
    (cur.is_empty() || cur.eq_ignore_ascii_case("info"))
        && !cand.is_empty()
        && !cand.eq_ignore_ascii_case("info")
}

impl PhotoSource for BingHttpSource {
    fn id(&self) -> PhotoSourceId {
        PhotoSourceId::Bing
    }

    fn fetch_recent(&self, query: &PhotoQuery) -> Result<Vec<PhotoEntry>, CoreError> {
        self.fetch_page(&query.region, 0, query.target_resolution)
    }
}

/// Runs a single update pass and returns an optional human-readable status message.
///
/// # Errors
/// Returns [`UpdateError`] if fetching, caching, or applying the wallpaper fails.
pub fn run_update(dry_run: bool, force: bool) -> Result<Option<String>, UpdateError> {
    let Some(_guard) = try_acquire_instance_lock(UPDATE_MUTEX_NAME)? else {
        return Ok(Some(String::from("Update already in progress; skipping.")));
    };

    let storage = AppStorage::open_default()?;
    let settings = storage.load_settings()?;
    let mut manifest = storage.load_manifest()?;
    let now_secs = current_unix_secs();
    let today_iso = iso_date_from_unix_secs(now_secs);

    if !dry_run && let Some(reason) = manifest.should_skip_update(now_secs, &today_iso, force) {
        let rot_hours = settings.rotation_interval.hours();
        if rot_hours > 0 && manifest.should_rotate(now_secs, rot_hours) {
            return rotate_next_wallpaper(&storage, &mut manifest, &settings);
        }
        return Ok(Some(format!("Skipped update ({reason}).")));
    }

    let backend = default_wallpaper_backend()?;
    let target_resolution = backend.largest_monitor_dimensions().unwrap_or((1920, 1080));

    let source = BingHttpSource::new();
    let entries = match settings.source {
        PhotoSourceId::Bing | PhotoSourceId::Local => {
            match source.fetch_global_15_days(target_resolution) {
                Ok(list) => list,
                Err(err) => {
                    if !dry_run {
                        manifest.record_attempt_failure(now_secs);
                        let rot_hours = settings.rotation_interval.hours();
                        if rot_hours > 0 && manifest.should_rotate(now_secs, rot_hours) {
                            let _ = storage.save_manifest(&manifest);
                            return rotate_next_wallpaper(&storage, &mut manifest, &settings);
                        }
                        let _ = storage.save_manifest(&manifest);
                    }
                    return Err(UpdateError::Core(err));
                }
            }
        }
        PhotoSourceId::WikimediaPotd => {
            return Err(UpdateError::Core(CoreError::Transport(String::from(
                "Wikimedia Commons POTD source is scheduled for v0.4",
            ))));
        }
    };

    if dry_run {
        let newest = &entries[0];
        return Ok(Some(format!(
            "Dry run ({} unique global entries across 15 days): {} — {} [{}]",
            entries.len(),
            newest.date,
            newest.title,
            newest.image_url
        )));
    }

    if settings.deduplicate_photos {
        deduplicate_manifest(&storage, &mut manifest);
    }

    let agent = source.agent.clone();
    let report = cache_new_entries(&storage, &mut manifest, &entries, &|url| {
        download_image(&agent, url)
    });

    // Fail the run only when nothing usable exists for any of today's entries; a single bad
    // photo is skipped and retried on the next run instead of blocking every future update.
    let Some(preferred_id) = entries
        .iter()
        .find_map(|entry| manifest.find_by_canonical_key(entry))
        .map(|item| item.entry.id.clone())
    else {
        manifest.record_attempt_failure(now_secs);
        let _ = storage.save_manifest(&manifest);
        let reason = report.failures.first().map_or_else(
            || String::from("no photos could be cached"),
            |(_, err)| err.clone(),
        );
        return Err(UpdateError::Core(CoreError::Transport(reason)));
    };

    manifest.record_attempt_success(now_secs, &today_iso);

    let mut applied_msg = String::from("Updated library.");
    if manifest.should_auto_apply()
        && let Some(newest) = manifest
            .items
            .iter()
            .find(|item| item.entry.id == preferred_id)
    {
        let full_abs = storage.resolve(&newest.full_path);
        backend.set_wallpaper(&full_abs, settings.fit_mode)?;
        let lock_note = apply_lock_screen_if_enabled(&settings, &full_abs);
        manifest.active_id = Some(preferred_id);
        manifest.last_rotated_epoch_secs = Some(now_secs);
        applied_msg = format!(
            "Applied '{}' ({}).{}",
            newest.entry.title, newest.entry.date, lock_note
        );
    }

    let prune_plan = manifest.plan_prune(settings.retention_days);
    for rel in &prune_plan.files_to_delete {
        storage.remove_if_exists(rel);
    }
    manifest.apply_prune(&prune_plan);
    storage.save_manifest(&manifest)?;

    if !report.failures.is_empty() {
        applied_msg.push_str(&format!(
            " {} photo(s) could not be downloaded and will be retried next time.",
            report.failures.len()
        ));
    }
    Ok(Some(applied_msg))
}

/// Rotates offline to the next cached wallpaper and stamps `last_rotated_epoch_secs`.
///
/// # Errors
/// Returns [`UpdateError`] if applying the wallpaper or persisting `metadata.json` fails.
pub fn rotate_next_wallpaper(
    storage: &AppStorage,
    manifest: &mut CacheManifest,
    settings: &Settings,
) -> Result<Option<String>, UpdateError> {
    let Some(next_id) = manifest.next_rotation_photo_id() else {
        return Ok(None);
    };
    let msg = apply_cached_photo(storage, manifest, settings, &next_id)?;
    Ok(Some(msg))
}

/// Queries whether enough time has elapsed to rotate offline, and rotates if due.
#[must_use]
pub fn current_unix_epoch_secs() -> u64 {
    current_unix_secs()
}

/// Imports user-chosen local image files into "My collections" cleanly offline.
///
/// # Errors
/// Returns [`UpdateError`] if reading an image, generating thumbnails, or saving fails.
pub fn import_local_photos(
    storage: &AppStorage,
    manifest: &mut CacheManifest,
    paths: &[PathBuf],
) -> Result<usize, UpdateError> {
    let now_secs = current_unix_secs();
    let date_iso = iso_date_from_unix_secs(now_secs);
    let mut imported = 0usize;

    for (idx, src) in paths.iter().enumerate() {
        let bytes = fs::read(src)?;
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "jpg" | "jpeg" | "png"))
            .unwrap_or_else(|| String::from("jpg"));
        let raw_stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("wallpaper");
        let id = format!("local_{now_secs}_{idx}_{}", sanitize_filename(raw_stem));
        let title = raw_stem.replace(['_', '-'], " ");

        let full_rel = format!("cache/collections/{id}.{ext}");
        let preview_rel = format!("cache/preview/{id}.jpg");
        let thumb_rel = format!("cache/thumb/{id}.jpg");

        storage.write_asset(&full_rel, &bytes)?;
        let full_abs = storage.resolve(&full_rel);
        let preview_abs = storage.resolve(&preview_rel);
        let thumb_abs = storage.resolve(&thumb_rel);
        generate_thumbnails(&full_abs, &preview_abs, &thumb_abs)?;

        let entry = PhotoEntry {
            id,
            date: date_iso.clone(),
            source: PhotoSourceId::Local,
            title,
            location: None,
            credit: String::from("My collections"),
            image_url: format!("local://{raw_stem}"),
            license: PhotoLicense {
                label: String::from("Personal photo"),
                source_url: None,
            },
        };
        manifest.upsert(CachedPhoto {
            entry,
            full_path: full_rel,
            preview_path: Some(preview_rel),
            thumb_path: Some(thumb_rel),
        });
        imported += 1;
    }

    if imported > 0 {
        storage.save_manifest(manifest)?;
    }
    Ok(imported)
}

/// Removes a custom photo from "My collections" and deletes its cached assets.
///
/// # Errors
/// Returns [`UpdateError`] if persisting `metadata.json` fails.
pub fn remove_local_photo(
    storage: &AppStorage,
    manifest: &mut CacheManifest,
    id: &str,
) -> Result<(), UpdateError> {
    if let Some(pos) = manifest.items.iter().position(|i| i.entry.id == id) {
        let item = manifest.items.remove(pos);
        storage.remove_if_exists(&item.full_path);
        if let Some(p) = &item.preview_path {
            storage.remove_if_exists(p);
        }
        if let Some(t) = &item.thumb_path {
            storage.remove_if_exists(t);
        }
        manifest.favorite_ids.retain(|fav| fav != id);
        if manifest.active_id.as_deref() == Some(id) {
            manifest.active_id = None;
        }
        if manifest.pinned_id.as_deref() == Some(id) {
            manifest.pinned_id = None;
            manifest.pin_state = PinState::Auto;
        }
        storage.save_manifest(manifest)?;
    }
    Ok(())
}

/// Removes duplicate cross-market cached photos and deletes orphaned files on disk.
///
/// Returns the number of duplicate records removed.
pub fn deduplicate_manifest(storage: &AppStorage, manifest: &mut CacheManifest) -> usize {
    let plan = manifest.plan_deduplicate();
    let removed = plan.evicted_ids.len();
    if removed == 0 {
        return 0;
    }
    for rel in &plan.files_to_delete {
        storage.remove_if_exists(rel);
    }
    manifest.apply_prune(&plan);
    removed
}

/// Applies an already-cached photo directly via `WallpaperBackend` and optionally lock screen.
///
/// # Errors
/// Returns [`UpdateError`] if the entry is missing or setting the desktop wallpaper fails.
pub fn apply_cached_photo(
    storage: &AppStorage,
    manifest: &mut CacheManifest,
    settings: &Settings,
    id: &str,
) -> Result<String, UpdateError> {
    let target = manifest
        .items
        .iter()
        .find(|item| item.entry.id == id)
        .cloned()
        .ok_or_else(|| {
            UpdateError::Core(CoreError::Transport(format!(
                "cached photo '{id}' not found"
            )))
        })?;
    let abs = storage.resolve(&target.full_path);
    let backend = default_wallpaper_backend()?;
    backend.set_wallpaper(&abs, settings.fit_mode)?;
    let lock_note = apply_lock_screen_if_enabled(settings, &abs);
    manifest.active_id = Some(target.entry.id.clone());
    manifest.last_rotated_epoch_secs = Some(current_unix_secs());
    // Applying a different photo manually clears an older pin on another day.
    if manifest.pin_state == PinState::Pinned && manifest.pinned_id.as_deref() != Some(id) {
        manifest.pin_state = PinState::Auto;
        manifest.pinned_id = None;
    }
    storage.save_manifest(manifest)?;
    Ok(format!("Applied '{}'.{}", target.entry.title, lock_note))
}

/// Registers or removes the per-user automatic background update task.
///
/// When `rotation_hours > 0`, also configures intra-day Windows Task Scheduler repetition.
///
/// # Errors
/// Returns [`UpdateError`] if locating the current executable or calling Task Scheduler fails.
pub fn sync_task_schedule(enabled: bool, rotation_hours: u32) -> Result<String, UpdateError> {
    let exe_path = std::env::current_exe()?;
    default_task_scheduler().sync_schedule(enabled, &exe_path, rotation_hours)?;
    if enabled {
        if rotation_hours > 0 {
            Ok(format!(
                "Scheduled task active: rotates every {rotation_hours} hour(s) (0 MB idle)."
            ))
        } else {
            Ok(String::from(
                "Scheduled task '\\Wally\\WallyDailyUpdate' registered (logon + daily, zero UAC).",
            ))
        }
    } else {
        Ok(String::from(
            "Scheduled task '\\Wally\\WallyDailyUpdate' removed.",
        ))
    }
}

/// Queries whether the background scheduled task is currently installed.
#[must_use]
pub fn is_task_installed() -> bool {
    default_task_scheduler().is_installed().unwrap_or(false)
}

fn apply_lock_screen_if_enabled(settings: &Settings, full_abs: &Path) -> String {
    if !settings.set_lock_screen {
        return String::new();
    }
    match default_lock_screen_setter().set_lock_screen(full_abs) {
        Ok(()) => String::from(" Lock screen updated."),
        Err(err) => format!(" (Lock screen skipped: {err})"),
    }
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Outcome of caching newly discovered entries during one update pass.
#[derive(Debug, Default)]
struct CacheReport {
    /// Number of entries newly added to the manifest.
    added: usize,
    /// Entries that failed to download or decode, with the error text.
    failures: Vec<(String, String)>,
}

/// Image downloader used by the update pass (swapped for a fake in tests).
type FetchFn<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>, UpdateError>;

/// Downloads and caches every entry not already in `manifest`, skipping failures.
///
/// The manifest is saved after each new photo so progress survives the process being
/// stopped part-way (for example by a scheduler's time limit).
fn cache_new_entries(
    storage: &AppStorage,
    manifest: &mut CacheManifest,
    entries: &[PhotoEntry],
    fetch: FetchFn<'_>,
) -> CacheReport {
    let mut report = CacheReport::default();
    for entry in entries {
        if let Some(existing) = manifest
            .items
            .iter_mut()
            .find(|item| item.entry.canonical_media_key() == entry.canonical_media_key())
        {
            if has_richer_title(&existing.entry.title, &entry.title) {
                existing.entry.title = entry.title.clone();
                existing.entry.credit = entry.credit.clone();
                existing.entry.license = entry.license.clone();
            }
            continue;
        }
        match ensure_cached_entry(storage, entry, fetch) {
            Ok(cached) => {
                manifest.upsert(cached);
                report.added += 1;
                let _ = storage.save_manifest(manifest);
            }
            Err(err) => report.failures.push((entry.id.clone(), err.to_string())),
        }
    }
    report
}

fn download_image(agent: &Agent, url: &str) -> Result<Vec<u8>, UpdateError> {
    let mut response = agent
        .get(url)
        .config()
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .build()
        .call()?;
    Ok(response
        .body_mut()
        .with_config()
        .limit(MAX_IMAGE_BYTES)
        .read_to_vec()?)
}

fn decode_file(path: &Path) -> Result<image::DynamicImage, UpdateError> {
    Ok(image::ImageReader::open(path)?
        .with_guessed_format()?
        .decode()?)
}

fn ensure_cached_entry(
    storage: &AppStorage,
    entry: &PhotoEntry,
    fetch: FetchFn<'_>,
) -> Result<CachedPhoto, UpdateError> {
    let safe_date = sanitize_filename(&entry.date);
    let safe_id = sanitize_filename(&entry.id);
    let full_rel = format!("cache/full/{safe_date}_{safe_id}.jpg");
    let preview_rel = format!("cache/preview/{safe_date}_{safe_id}.jpg");
    let thumb_rel = format!("cache/thumb/{safe_date}_{safe_id}.jpg");

    let full_abs = storage.resolve(&full_rel);
    let preview_abs = storage.resolve(&preview_rel);
    let thumb_abs = storage.resolve(&thumb_rel);

    // Reuse a file left by an earlier run only if it still decodes; a truncated or corrupt
    // file is deleted and downloaded again instead of failing every future update.
    let mut reused = false;
    if full_abs.exists() {
        match decode_file(&full_abs) {
            Ok(img) => {
                reused = true;
                if !preview_abs.exists() || !thumb_abs.exists() {
                    write_resized_jpeg(&img, PREVIEW_MAX_WIDTH, &preview_abs)?;
                    write_resized_jpeg(&img, THUMB_MAX_WIDTH, &thumb_abs)?;
                }
            }
            Err(_) => {
                storage.remove_if_exists(&full_rel);
                storage.remove_if_exists(&preview_rel);
                storage.remove_if_exists(&thumb_rel);
            }
        }
    }

    if !reused {
        let bytes = fetch(&entry.image_url)?;
        // Validate before writing so a bad download never lands in the cache.
        let img = image::load_from_memory(&bytes)?;
        storage.write_asset(&full_rel, &bytes)?;
        write_resized_jpeg(&img, PREVIEW_MAX_WIDTH, &preview_abs)?;
        write_resized_jpeg(&img, THUMB_MAX_WIDTH, &thumb_abs)?;
    }

    Ok(CachedPhoto {
        entry: entry.clone(),
        full_path: full_rel,
        preview_path: Some(preview_rel),
        thumb_path: Some(thumb_rel),
    })
}

fn generate_thumbnails(
    full_path: &Path,
    preview_path: &Path,
    thumb_path: &Path,
) -> Result<(), UpdateError> {
    let decoded = image::ImageReader::open(full_path)?.decode()?;
    write_resized_jpeg(&decoded, PREVIEW_MAX_WIDTH, preview_path)?;
    write_resized_jpeg(&decoded, THUMB_MAX_WIDTH, thumb_path)?;
    Ok(())
}

fn write_resized_jpeg(
    img: &image::DynamicImage,
    max_width: u32,
    dest: &Path,
) -> Result<(), UpdateError> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let resized = if img.width() > max_width {
        let ratio = f64::from(max_width) / f64::from(img.width());
        let target_h = ((f64::from(img.height()) * ratio).round() as u32).max(1);
        img.resize(max_width, target_h, FilterType::Triangle)
    } else {
        img.clone()
    };

    let tmp = dest.with_extension("jpg.tmp");
    resized
        .to_rgb8()
        .save_with_format(&tmp, ImageFormat::Jpeg)?;
    fs::rename(tmp, dest)?;
    Ok(())
}

fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_non_alphanumeric_filename_chars() {
        assert_eq!(
            sanitize_filename("20261207/en:US?a=1"),
            "20261207_en_US_a_1"
        );
    }

    #[test]
    fn writes_resized_jpeg_even_with_tmp_staging_extension() {
        let dir = std::env::temp_dir().join(format!("wally-thumb-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let dest = dir.join("thumb.jpg");

        let img = image::DynamicImage::new_rgb8(640, 360);
        write_resized_jpeg(&img, 320, &dest).expect("write_resized_jpeg should succeed");
        assert!(dest.exists());

        let reloaded = image::ImageReader::open(&dest)
            .expect("open output jpeg")
            .decode()
            .expect("decode output jpeg");
        assert_eq!(reloaded.width(), 320);
        assert_eq!(reloaded.height(), 180);

        let _ = fs::remove_dir_all(dir);
    }

    fn bing_entry(date: &str, slug: &str, market: &str, title: &str) -> PhotoEntry {
        PhotoEntry {
            id: format!("{}_{market}", date.replace('-', "")),
            date: date.to_owned(),
            source: PhotoSourceId::Bing,
            title: title.to_owned(),
            location: None,
            credit: String::from("Microsoft Bing"),
            image_url: format!("https://www.bing.com/th?id=OHR.{slug}_EN-US1_UHD.jpg"),
            license: PhotoLicense {
                label: String::from("test"),
                source_url: None,
            },
        }
    }

    fn jpeg_bytes() -> Vec<u8> {
        let img = image::DynamicImage::new_rgb8(64, 36);
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Jpeg)
            .expect("encode jpeg");
        out.into_inner()
    }

    fn temp_storage(tag: &str) -> (AppStorage, PathBuf) {
        let root = std::env::temp_dir().join(format!("wally-upd-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("create temp root");
        (AppStorage::from_root(root.clone()), root)
    }

    fn transport(msg: &str) -> UpdateError {
        UpdateError::Core(CoreError::Transport(msg.to_owned()))
    }

    #[test]
    fn merge_dedupes_across_markets_and_keeps_richest_title() {
        let pages = vec![
            Ok(vec![bing_entry("2026-12-07", "Alps", "en-US", "")]),
            Err(CoreError::Transport(String::from("one market down"))),
            Ok(vec![
                bing_entry("2026-12-08", "Alps", "de-DE", "Winter Ridge"),
                bing_entry("2026-12-06", "Dunes", "de-DE", "Dunes"),
            ]),
        ];
        let merged = merge_unique_pages(pages).expect("one market is enough");
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].title, "Winter Ridge");
        assert_eq!(merged[0].date, "2026-12-08");
        assert_eq!(merged[1].title, "Dunes");
    }

    #[test]
    fn merge_fails_only_when_every_market_fails() {
        let pages = vec![
            Err(CoreError::Transport(String::from("a"))),
            Err(CoreError::Transport(String::from("b"))),
        ];
        let err = merge_unique_pages(pages).expect_err("all failed");
        assert!(err.to_string().contains('b'));
    }

    #[test]
    fn one_failed_download_does_not_stop_the_others() {
        let (storage, root) = temp_storage("skip");
        let mut manifest = CacheManifest::default();
        let entries = vec![
            bing_entry("2026-12-08", "Broken", "en-US", "Broken"),
            bing_entry("2026-12-07", "Good", "en-US", "Good"),
        ];
        let good = jpeg_bytes();
        let fetch = |url: &str| {
            if url.contains("Broken") {
                Err(transport("404"))
            } else {
                Ok(good.clone())
            }
        };

        let report = cache_new_entries(&storage, &mut manifest, &entries, &fetch);
        assert_eq!(report.added, 1);
        assert_eq!(report.failures.len(), 1);
        assert_eq!(manifest.items.len(), 1);
        assert_eq!(manifest.items[0].entry.title, "Good");
        // Progress is saved even before the pass finishes.
        assert_eq!(storage.load_manifest().expect("saved").items.len(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn invalid_image_bytes_are_never_written_to_the_cache() {
        let (storage, root) = temp_storage("invalid");
        let entry = bing_entry("2026-12-08", "Html", "en-US", "Html");
        let fetch = |_: &str| Ok(b"<html>error page</html>".to_vec());

        assert!(ensure_cached_entry(&storage, &entry, &fetch).is_err());
        assert!(
            !root
                .join("cache/full")
                .join("2026-12-08_20261208_en-US.jpg")
                .exists()
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn corrupt_file_from_earlier_run_is_downloaded_again() {
        let (storage, root) = temp_storage("corrupt");
        let entry = bing_entry("2026-12-08", "Truncated", "en-US", "Truncated");
        let full_rel = "cache/full/2026-12-08_20261208_en-US.jpg";
        storage
            .write_asset(full_rel, b"\xff\xd8 truncated")
            .expect("seed corrupt file");

        let good = jpeg_bytes();
        let calls = std::cell::Cell::new(0);
        let fetch = |_: &str| {
            calls.set(calls.get() + 1);
            Ok(good.clone())
        };
        let cached = ensure_cached_entry(&storage, &entry, &fetch).expect("recovers");
        assert_eq!(calls.get(), 1);
        assert_eq!(
            fs::read(storage.resolve(full_rel)).expect("rewritten"),
            good
        );
        assert!(
            storage
                .resolve(cached.thumb_path.as_deref().unwrap())
                .exists()
        );

        // A valid file is reused without downloading again.
        let _ = ensure_cached_entry(&storage, &entry, &fetch).expect("reuses");
        assert_eq!(calls.get(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn unsafe_dates_cannot_escape_the_cache_folder() {
        let (storage, root) = temp_storage("traversal");
        let mut entry = bing_entry("2026-12-08", "Evil", "en-US", "Evil");
        entry.date = String::from("../../outside");
        let good = jpeg_bytes();
        let cached =
            ensure_cached_entry(&storage, &entry, &|_: &str| Ok(good.clone())).expect("cached");
        assert!(cached.full_path.starts_with("cache/full/"));
        assert!(!cached.full_path.contains(".."));
        let _ = fs::remove_dir_all(root);
    }
}
