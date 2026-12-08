//! Background `--update` pipeline: debounce/backoff, fetch, cache, resize, apply, and prune.

use std::{
    fs,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use image::{ImageFormat, imageops::FilterType};
use thiserror::Error;
use ureq::{
    Agent,
    tls::{TlsConfig, TlsProvider},
};
use wally_core::{
    BingParser, BingRequest, CacheManifest, CachedPhoto, CoreError, PhotoEntry, PhotoQuery,
    PhotoSource, PhotoSourceId, PinState, Settings, iso_date_from_unix_secs,
};
use wally_platform::{
    PlatformError, default_lock_screen_setter, default_task_scheduler, default_wallpaper_backend,
    try_acquire_instance_lock,
};

use crate::storage::{AppStorage, StorageError};

const UPDATE_MUTEX_NAME: &str = "Local\\wally-update";
const HTTP_TIMEOUT: Duration = Duration::from_secs(12);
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
            .timeout_global(Some(HTTP_TIMEOUT))
            .tls_config(tls)
            .build();
        Self {
            agent: config.into(),
        }
    }
}

impl PhotoSource for BingHttpSource {
    fn id(&self) -> PhotoSourceId {
        PhotoSourceId::Bing
    }

    fn fetch_recent(&self, query: &PhotoQuery) -> Result<Vec<PhotoEntry>, CoreError> {
        let url = BingRequest::archive_url(query);
        let mut resp = self
            .agent
            .get(&url)
            .call()
            .map_err(|err| CoreError::Transport(err.to_string()))?;
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|err| CoreError::Transport(err.to_string()))?;
        BingParser::parse_response(&body, &query.region, query.target_resolution)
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
        return Ok(Some(format!("Skipped update ({reason}).")));
    }

    let backend = default_wallpaper_backend()?;
    let target_resolution = backend.largest_monitor_dimensions().unwrap_or((1920, 1080));

    let query = PhotoQuery {
        region: settings.region.clone(),
        max_days: 8,
        target_resolution,
    };

    let source = BingHttpSource::new();
    let entries = match settings.source {
        PhotoSourceId::Bing => match source.fetch_recent(&query) {
            Ok(list) => list,
            Err(err) => {
                if !dry_run {
                    manifest.record_attempt_failure(now_secs);
                    let _ = storage.save_manifest(&manifest);
                }
                return Err(UpdateError::Core(err));
            }
        },
        PhotoSourceId::WikimediaPotd => {
            return Err(UpdateError::Core(CoreError::Transport(String::from(
                "Wikimedia Commons POTD source is scheduled for v0.4; switch source to Bing for v0.1",
            ))));
        }
    };

    if dry_run {
        let newest = &entries[0];
        return Ok(Some(format!(
            "Dry run ({} entries fetched): {} — {} [{}]",
            entries.len(),
            newest.date,
            newest.title,
            newest.image_url
        )));
    }

    if settings.deduplicate_photos {
        deduplicate_manifest(&storage, &mut manifest);
    }

    for entry in &entries {
        if settings.deduplicate_photos
            && let Some(existing) = manifest.find_by_canonical_key(entry)
            && existing.entry.id != entry.id
        {
            continue;
        }
        let cached = match ensure_cached_entry(&storage, &source.agent, entry) {
            Ok(item) => item,
            Err(err) => {
                manifest.record_attempt_failure(now_secs);
                let _ = storage.save_manifest(&manifest);
                return Err(err);
            }
        };
        manifest.upsert(cached);
    }

    manifest.record_attempt_success(now_secs, &today_iso);

    let preferred_id = if settings.deduplicate_photos {
        manifest
            .find_by_canonical_key(&entries[0])
            .map_or_else(|| entries[0].id.clone(), |item| item.entry.id.clone())
    } else {
        entries[0].id.clone()
    };
    let mut applied_msg = String::from("Fetched wallpapers; kept pinned wallpaper.");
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

    Ok(Some(applied_msg))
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
/// # Errors
/// Returns [`UpdateError`] if locating the current executable or calling Task Scheduler fails.
pub fn sync_task_schedule(enabled: bool) -> Result<String, UpdateError> {
    let exe_path = std::env::current_exe()?;
    default_task_scheduler().sync_schedule(enabled, &exe_path)?;
    if enabled {
        Ok(String::from(
            "Scheduled task '\\Wally\\WallyDailyUpdate' registered (logon + daily, zero UAC).",
        ))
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

fn ensure_cached_entry(
    storage: &AppStorage,
    agent: &Agent,
    entry: &PhotoEntry,
) -> Result<CachedPhoto, UpdateError> {
    let safe_id = sanitize_filename(&entry.id);
    let full_rel = format!("cache/full/{}_{safe_id}.jpg", entry.date);
    let preview_rel = format!("cache/preview/{}_{safe_id}.jpg", entry.date);
    let thumb_rel = format!("cache/thumb/{}_{safe_id}.jpg", entry.date);

    let full_abs = storage.resolve(&full_rel);
    if !full_abs.exists() {
        let mut response = agent.get(&entry.image_url).call()?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_IMAGE_BYTES)
            .read_to_vec()?;
        storage.write_asset(&full_rel, &bytes)?;
    }

    let preview_abs = storage.resolve(&preview_rel);
    let thumb_abs = storage.resolve(&thumb_rel);
    if !preview_abs.exists() || !thumb_abs.exists() {
        generate_thumbnails(&full_abs, &preview_abs, &thumb_abs)?;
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
}
