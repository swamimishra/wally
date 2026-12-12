//! Background `--update` pipeline: debounce/backoff, fetch, cache, resize, apply, and prune.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use image::{ImageFormat, imageops::FilterType};
use thiserror::Error;
use ureq::{
    Agent,
    tls::{TlsConfig, TlsProvider},
};
use wally_core::{
    BingMarket, BingParser, BingRequest, CacheManifest, CachedPhoto, CoreError, PhotoEntry,
    PhotoLicense, PhotoSourceId, PinState, RotationChoice, Settings, VersionCheck, apod,
    iso_date_from_unix_secs, long_date, release, wikimedia,
};
use wally_platform::{
    PlatformError, default_lock_screen_setter, default_task_scheduler, default_wallpaper_backend,
    try_acquire_instance_lock,
};

use crate::{
    folders,
    i18n::{self, Localized, tr, trf},
    storage::{AppStorage, StorageError},
};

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

/// Identifies Wally on every request; Wikimedia asks every client for a descriptive User-Agent.
const USER_AGENT: &str = concat!(
    "Wally/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/swamimishra/wally)"
);
/// How many recent days to ask Wikimedia Commons and NASA for.
const EXTRA_SOURCE_DAYS: u64 = 8;
/// Downloads stop after this long so a scheduled run ends well inside its time limit
/// (Windows stops the task at 15 minutes); the rest are fetched on the next run.
const DOWNLOAD_BUDGET: Duration = Duration::from_secs(9 * 60);
const SECS_PER_DAY: u64 = 86_400;
/// NASA's APOD API is slow; it runs alongside the other sources, so waiting longer costs nothing
/// when they answer quickly.
const APOD_TIMEOUT: Duration = Duration::from_secs(40);

struct HttpSources {
    agent: Agent,
}

impl HttpSources {
    fn new() -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .build();
        let config = Agent::config_builder()
            .timeout_global(Some(METADATA_TIMEOUT))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .user_agent(USER_AGENT)
            .tls_config(tls)
            .build();
        Self {
            agent: config.into(),
        }
    }

    fn get_text(&self, url: &str) -> Result<String, CoreError> {
        self.get_text_within(url, METADATA_TIMEOUT)
    }

    fn get_text_within(&self, url: &str, limit: Duration) -> Result<String, CoreError> {
        let mut resp = self
            .agent
            .get(url)
            .config()
            .timeout_global(Some(limit))
            .build()
            .call()
            .map_err(|err| CoreError::Transport(err.to_string()))?;
        resp.body_mut()
            .read_to_string()
            .map_err(|err| CoreError::Transport(err.to_string()))
    }

    fn fetch_bing_page(
        &self,
        market: &str,
        idx: usize,
        target_resolution: (u32, u32),
    ) -> Result<Vec<PhotoEntry>, CoreError> {
        let url = BingRequest::archive_url_with_offset(market, idx, 8);
        let body = self.get_text(&url)?;
        BingParser::parse_response(&body, market, target_resolution)
    }

    /// Fetches every Bing market across Bing's full 15-day window (`idx=0` and `idx=8`) and
    /// returns unique photos, newest first. Each photo lists every market that showed it.
    ///
    /// The default market goes first so its titles win when a photo appears in several
    /// markets. All requests run in parallel so a slow network costs one timeout, not thirty.
    fn fetch_bing_all_markets(
        &self,
        default_market: &str,
        target_resolution: (u32, u32),
    ) -> Result<Vec<PhotoEntry>, CoreError> {
        let first = BingMarket::from_code(default_market).0;
        let mut markets: Vec<&str> = vec![first];
        markets.extend(
            Settings::GLOBAL_BING_MARKETS
                .iter()
                .copied()
                .filter(|m| *m != first),
        );
        let pages = run_parallel(
            markets
                .iter()
                .flat_map(|market| [0usize, 8usize].map(|idx| (*market, idx)))
                .collect(),
            |(market, idx)| self.fetch_bing_page(market, idx, target_resolution),
        );
        merge_unique_pages(pages)
    }

    /// Fetches Wikimedia Commons' picture of the day for the last few days.
    fn fetch_wikimedia(
        &self,
        now_secs: u64,
        target_resolution: (u32, u32),
    ) -> Result<Vec<PhotoEntry>, CoreError> {
        let dates: Vec<String> = (0..EXTRA_SOURCE_DAYS)
            .map(|back| iso_date_from_unix_secs(now_secs.saturating_sub(back * SECS_PER_DAY)))
            .collect();
        let days = run_parallel(dates, |date| {
            let body = self.get_text(&wikimedia::potd_url(&date, target_resolution))?;
            wikimedia::parse_potd(&body, &date).map(|entry| vec![entry])
        });
        merge_unique_pages(days)
    }

    /// Fetches NASA's Astronomy Picture of the Day for the last few days in one request.
    ///
    /// Ends at yesterday (UTC) because NASA posts each day's picture on US Eastern time and
    /// rejects dates it hasn't reached yet.
    fn fetch_apod(&self, now_secs: u64, api_key: &str) -> Result<Vec<PhotoEntry>, CoreError> {
        let end = iso_date_from_unix_secs(now_secs.saturating_sub(SECS_PER_DAY));
        let start =
            iso_date_from_unix_secs(now_secs.saturating_sub(EXTRA_SOURCE_DAYS * SECS_PER_DAY));
        // NASA's API often takes well over 12 seconds to answer a multi-day request, and is
        // sometimes down altogether (it answers 503). NASA's new APOD site has a feed of recent
        // days that keeps working, so use that when the API fails.
        self.get_text_within(&apod::range_url(api_key, &start, &end), APOD_TIMEOUT)
            .and_then(|body| apod::parse_range(&body))
            .or_else(|api_err| {
                self.get_text_within(apod::FEED_URL, APOD_TIMEOUT)
                    .and_then(|xml| apod::parse_feed(&xml))
                    .map_err(|_| api_err)
            })
    }
}

/// Runs `job` for every input on its own thread and returns the results in input order.
fn run_parallel<I, F>(inputs: Vec<I>, job: F) -> Vec<Result<Vec<PhotoEntry>, CoreError>>
where
    I: Send,
    F: Fn(I) -> Result<Vec<PhotoEntry>, CoreError> + Sync,
{
    std::thread::scope(|scope| {
        let job = &job;
        let handles: Vec<_> = inputs
            .into_iter()
            .map(|input| scope.spawn(move || job(input)))
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle.join().unwrap_or_else(|_| {
                    Err(CoreError::Transport(String::from("fetch worker panicked")))
                })
            })
            .collect()
    })
}

/// Merges pages (in priority order) into unique photos, newest first.
///
/// When the same photo appears in several pages, its markets are combined and the newest
/// date and the first real title are kept.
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
                        merge_into(&mut unique[pos], &entry);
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
        return Err(last_err
            .unwrap_or_else(|| CoreError::Transport(String::from("no source could be reached"))));
    }

    unique.sort_by(|a, b| b.date.cmp(&a.date).then(a.id.cmp(&b.id)));
    Ok(unique)
}

/// Folds a duplicate sighting of the same photo into the entry already kept.
fn merge_into(kept: &mut PhotoEntry, other: &PhotoEntry) {
    if kept.date < other.date {
        kept.date.clone_from(&other.date);
    }
    if has_richer_title(&kept.title, &other.title) {
        kept.title.clone_from(&other.title);
        kept.credit.clone_from(&other.credit);
        kept.license = other.license.clone();
    }
    for market in &other.markets {
        if !kept.markets.contains(market) {
            kept.markets.push(market.clone());
        }
    }
    // Photos saved before Wally kept descriptions pick up their story on the next update.
    if kept.description.is_none() && other.description.is_some() {
        kept.description.clone_from(&other.description);
    }
}

fn has_richer_title(current: &str, candidate: &str) -> bool {
    let cur = current.trim();
    let cand = candidate.trim();
    (cur.is_empty() || cur.eq_ignore_ascii_case("info"))
        && !cand.is_empty()
        && !cand.eq_ignore_ascii_case("info")
}

/// What one update pass fetched from each source.
struct FetchOutcome {
    /// Unique photos from every source that answered, newest first.
    entries: Vec<PhotoEntry>,
    /// Per-source result line for the dry run and the status message.
    lines: Vec<String>,
    /// Sources that failed, with the error text.
    failures: Vec<(PhotoSourceId, String)>,
}

/// The online source whose photos become the wallpaper (My Collection keeps Bing's photos,
/// as before).
fn primary_source(settings: &Settings) -> PhotoSourceId {
    match settings.source {
        PhotoSourceId::Local | PhotoSourceId::Folder => PhotoSourceId::Bing,
        other => other,
    }
}

/// Sources to fetch this run: the default one, plus the others when the library is filled
/// from every source.
fn sources_to_fetch(settings: &Settings) -> Vec<PhotoSourceId> {
    let primary = primary_source(settings);
    let mut list = vec![primary];
    if settings.fill_library_from_all_sources {
        list.extend(PhotoSourceId::ONLINE.into_iter().filter(|s| *s != primary));
    }
    list
}

/// Describes everything an update fetches: this app version, its sources and Bing markets.
///
/// Stored after a complete update, so the first run of a newer version (or one with more
/// sources or markets) fetches straight away instead of waiting for the same-day debounce.
pub(crate) fn fetch_scope(settings: &Settings) -> String {
    let sources: Vec<String> = sources_to_fetch(settings)
        .iter()
        .map(|source| format!("{source:?}"))
        .collect();
    let fetches_bing = sources_to_fetch(settings)
        .iter()
        .any(|source| matches!(source, PhotoSourceId::Bing | PhotoSourceId::Local));
    let markets = if fetches_bing {
        let mut list = vec![BingMarket::from_code(&settings.region).0];
        list.extend(Settings::GLOBAL_BING_MARKETS);
        list.join(",")
    } else {
        String::new()
    };
    format!(
        "{};{};{markets}",
        env!("CARGO_PKG_VERSION"),
        sources.join(",")
    )
}

/// Returns `true` when an automatic update would run now (used when the app opens).
pub(crate) fn update_due(settings: &Settings, manifest: &CacheManifest) -> bool {
    let now_secs = current_unix_secs();
    manifest
        .should_skip_update_for_scope(
            now_secs,
            &iso_date_from_unix_secs(now_secs),
            false,
            &fetch_scope(settings),
        )
        .is_none()
}

fn fetch_all_sources(
    http: &HttpSources,
    settings: &Settings,
    now_secs: u64,
    target_resolution: (u32, u32),
) -> FetchOutcome {
    let sources = sources_to_fetch(settings);
    let results: Vec<(PhotoSourceId, Result<Vec<PhotoEntry>, CoreError>)> =
        std::thread::scope(|scope| {
            let handles: Vec<_> = sources
                .iter()
                .map(|source| {
                    let source = *source;
                    scope.spawn(move || {
                        let result = match source {
                            PhotoSourceId::Bing | PhotoSourceId::Local | PhotoSourceId::Folder => {
                                http.fetch_bing_all_markets(&settings.region, target_resolution)
                            }
                            PhotoSourceId::WikimediaPotd => {
                                http.fetch_wikimedia(now_secs, target_resolution)
                            }
                            PhotoSourceId::NasaApod => {
                                http.fetch_apod(now_secs, &settings.nasa_api_key)
                            }
                        };
                        (source, result)
                    })
                })
                .collect();
            handles
                .into_iter()
                .zip(sources.iter())
                .map(|(handle, source)| {
                    handle.join().unwrap_or_else(|_| {
                        (
                            *source,
                            Err(CoreError::Transport(String::from("fetch worker panicked"))),
                        )
                    })
                })
                .collect()
        });

    let mut outcome = FetchOutcome {
        entries: Vec::new(),
        lines: Vec::new(),
        failures: Vec::new(),
    };
    for (source, result) in results {
        match result {
            Ok(list) => {
                let line = if source == PhotoSourceId::Bing {
                    let markets: std::collections::HashSet<&str> = list
                        .iter()
                        .flat_map(|e| e.markets.iter().map(String::as_str))
                        .collect();
                    format!(
                        "{source}: {} photos from {} markets",
                        list.len(),
                        markets.len()
                    )
                } else {
                    format!("{source}: {} photos", list.len())
                };
                outcome.lines.push(line);
                outcome.entries.extend(list);
            }
            Err(err) => {
                outcome.lines.push(format!("{source}: failed ({err})"));
                outcome.failures.push((source, err.to_string()));
            }
        }
    }
    outcome
        .entries
        .sort_by(|a, b| b.date.cmp(&a.date).then(a.id.cmp(&b.id)));
    outcome
}

/// Orders fetched photos by which should become the wallpaper: photos from the default
/// source first (for Bing, those shown in the default market first), newest first.
fn wallpaper_candidates<'a>(entries: &'a [PhotoEntry], settings: &Settings) -> Vec<&'a PhotoEntry> {
    let primary = primary_source(settings);
    let market = BingMarket::from_code(&settings.region).0;
    let rank = |entry: &PhotoEntry| -> u8 {
        match (entry.source == primary, primary == PhotoSourceId::Bing) {
            (true, true) if entry.markets.iter().any(|m| m == market) => 0,
            (true, _) => 1,
            (false, _) => 2,
        }
    };
    let mut ordered: Vec<&PhotoEntry> = entries.iter().collect();
    // Stable sort keeps newest-first order inside each rank.
    ordered.sort_by_key(|entry| rank(entry));
    ordered
}

/// Picks what an update downloads: the wallpaper first, then the newest of the rest, and
/// only as many as the library keeps.
fn photos_to_download(first: &PhotoEntry, entries: &[PhotoEntry], keep: usize) -> Vec<PhotoEntry> {
    let first_key = first.canonical_media_key();
    let mut list: Vec<PhotoEntry> = Vec::with_capacity(entries.len());
    list.push(first.clone());
    list.extend(
        entries
            .iter()
            .filter(|e| e.canonical_media_key() != first_key)
            .cloned(),
    );
    list.truncate(keep.max(1));
    list
}

/// Runs a single update pass and returns an optional human-readable status message.
///
/// Afterwards it also checks for a new Wally version when one is due (at most once a day),
/// so the notice is ready the next time the window opens, even for people who rarely open it.
///
/// # Errors
/// Returns [`UpdateError`] if fetching, caching, or applying the wallpaper fails.
pub fn run_update(dry_run: bool, force: bool) -> Result<Option<String>, UpdateError> {
    let result = run_photo_update(dry_run, force);
    if !dry_run
        && let Ok(storage) = AppStorage::open_default()
        && let Ok(settings) = storage.load_settings()
    {
        check_for_new_version(&storage, &settings, current_unix_secs());
    }
    result
}

/// Asks GitHub whether a newer Wally has been published, at most once a day, and saves the
/// answer in `version-check.json`. Returns what Wally now knows.
///
/// Nothing is downloaded or installed, and nothing about the person is sent: it is one
/// request for the newest release number. Does nothing when the setting is off.
pub fn check_for_new_version(
    storage: &AppStorage,
    settings: &Settings,
    now_secs: u64,
) -> VersionCheck {
    let mut check = storage.load_version_check();
    if !settings.check_for_new_versions || !check.is_due(now_secs) {
        return check;
    }
    let found = HttpSources::new()
        .get_text(release::LATEST_RELEASE_API_URL)
        .and_then(|json| release::parse_latest_release(&json))
        .map(|latest| latest.version)
        .ok();
    check.record(now_secs, found);
    let _ = storage.save_version_check(&check);
    check
}

fn run_photo_update(dry_run: bool, force: bool) -> Result<Option<String>, UpdateError> {
    let Some(_guard) = try_acquire_instance_lock(UPDATE_MUTEX_NAME)? else {
        return Ok(Some(tr("update.in_progress").to_owned()));
    };

    let storage = AppStorage::open_default()?;
    let settings = storage.load_settings()?;
    let mut manifest = storage.load_manifest()?;
    let now_secs = current_unix_secs();
    let today_iso = iso_date_from_unix_secs(now_secs);

    // Photos from the user's own folders need no network, so the day's photo changes first,
    // once a day (or when asked), even when the online update is skipped or can't reach the
    // online sources.
    let mut folder_msg = None;
    if settings.source == PhotoSourceId::Folder
        && !dry_run
        && !settings.pause_changes
        && manifest.should_auto_apply()
        && (force || manifest.folder_last_date.as_deref() != Some(today_iso.as_str()))
    {
        folder_msg = apply_next_folder_photo(&storage, &mut manifest, &settings)?;
        manifest.folder_last_date = Some(today_iso.clone());
        storage.save_manifest(&manifest)?;
    }

    let scope = fetch_scope(&settings);
    if !dry_run
        && let Some(reason) =
            manifest.should_skip_update_for_scope(now_secs, &today_iso, force, &scope)
    {
        let rot_hours = settings.rotation_interval.hours();
        if !settings.pause_changes && rot_hours > 0 && manifest.should_rotate(now_secs, rot_hours) {
            return rotate_next_wallpaper(&storage, &mut manifest, &settings);
        }
        return Ok(folder_msg.or_else(|| Some(trf("update.skipped", &[&reason]))));
    }

    let backend = default_wallpaper_backend()?;
    let target_resolution = backend.largest_monitor_dimensions().unwrap_or((1920, 1080));

    let http = HttpSources::new();
    let outcome = fetch_all_sources(&http, &settings, now_secs, target_resolution);

    if outcome.entries.is_empty() {
        let reason = outcome
            .failures
            .last()
            .map_or_else(|| String::from("no photos found"), |(_, err)| err.clone());
        if !dry_run {
            manifest.record_attempt_failure(now_secs);
            let rot_hours = settings.rotation_interval.hours();
            if !settings.pause_changes
                && rot_hours > 0
                && manifest.should_rotate(now_secs, rot_hours)
            {
                let _ = storage.save_manifest(&manifest);
                return rotate_next_wallpaper(&storage, &mut manifest, &settings);
            }
            let _ = storage.save_manifest(&manifest);
        }
        return Err(UpdateError::Core(CoreError::Transport(reason)));
    }

    // Photos the user hid are never downloaded or set again.
    let candidates: Vec<&PhotoEntry> = wallpaper_candidates(&outcome.entries, &settings)
        .into_iter()
        .filter(|entry| !manifest.is_hidden(entry))
        .collect();
    if candidates.is_empty() {
        if !dry_run {
            manifest.record_attempt_success(now_secs, &today_iso);
            storage.save_manifest(&manifest)?;
        }
        return Ok(Some(tr("update.only_hidden").to_owned()));
    }

    if dry_run {
        let pick = candidates[0];
        let place = pick
            .markets
            .first()
            .map(|m| format!(", {}", BingMarket::from_code(m).place()))
            .unwrap_or_default();
        return Ok(Some(format!(
            "Dry run ({} unique photos). {}. Would set: {} — {} ({}{place}) [{}]",
            outcome.entries.len(),
            outcome.lines.join("; "),
            long_date(&pick.date),
            pick.title,
            pick.source,
            pick.image_url
        )));
    }

    if settings.deduplicate_photos {
        deduplicate_manifest(&storage, &mut manifest);
    }

    // Download the likely wallpaper first, then the newest of the rest, and only as many as
    // the library keeps, so nothing is downloaded just to be pruned straight away.
    let shown: Vec<PhotoEntry> = outcome
        .entries
        .iter()
        .filter(|e| !manifest.is_hidden(e))
        .cloned()
        .collect();
    let to_cache = photos_to_download(candidates[0], &shown, settings.retention_days);

    let agent = http.agent.clone();
    let deadline = Instant::now() + DOWNLOAD_BUDGET;
    let report = cache_new_entries(&storage, &mut manifest, &to_cache, Some(deadline), &|url| {
        download_image(&agent, url)
    });

    // Fail the run only when nothing usable exists for any fetched photo; a single bad
    // photo is skipped and retried on the next run instead of blocking every future update.
    let Some(preferred_id) = candidates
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
    // Photos left for later because the time budget ran out mean the next run should carry
    // on straight away rather than wait out the same-day debounce.
    manifest.record_fetch_scope((report.deferred == 0).then_some(scope.as_str()));

    let mut applied_msg = folder_msg.unwrap_or_else(|| {
        if settings.pause_changes {
            tr("update.updated_paused").to_owned()
        } else {
            tr("update.updated").to_owned()
        }
    });
    if manifest.should_auto_apply()
        && !settings.pause_changes
        && settings.source != PhotoSourceId::Folder
        && let Some(chosen) = manifest
            .items
            .iter()
            .find(|item| item.entry.id == preferred_id)
    {
        let full_abs = storage.resolve(&chosen.full_path);
        crate::compose::set_wallpaper(
            &storage,
            backend.as_ref(),
            &full_abs,
            &chosen.entry.id,
            settings.fit_mode,
        )?;
        let lock_note = apply_lock_screen_if_enabled(&settings, &full_abs);
        applied_msg = trf(
            "update.applied_full",
            &[
                &chosen.entry.title,
                &i18n::long_date(&chosen.entry.date),
                &chosen.entry.source.localized(),
            ],
        ) + &lock_note;
        manifest.active_id = Some(preferred_id);
        manifest.last_rotated_epoch_secs = Some(now_secs);
    }

    let prune_plan = manifest.plan_prune(settings.retention_days);
    for rel in &prune_plan.files_to_delete {
        storage.remove_if_exists(rel);
    }
    manifest.apply_prune(&prune_plan);
    storage.save_manifest(&manifest)?;

    if report.added > 0 {
        applied_msg.push_str(&trf("update.added", &[&report.added]));
    }
    if !report.failures.is_empty() {
        applied_msg.push_str(&trf("update.failed_downloads", &[&report.failures.len()]));
    }
    if report.deferred > 0 {
        applied_msg.push_str(&trf("update.deferred", &[&report.deferred]));
    }
    for (source, err) in &outcome.failures {
        applied_msg.push_str(&trf("update.unreachable", &[&source.localized(), err]));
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
    if settings.source == PhotoSourceId::Folder {
        return apply_next_folder_photo(storage, manifest, settings);
    }
    let choice = RotationChoice {
        favorites_only: settings.rotate_favorites_only,
        shuffle_seed: settings.shuffle_rotation.then(shuffle_seed),
    };
    let Some(next_id) = manifest.next_rotation_photo_id_with(choice) else {
        return Ok(None);
    };
    let msg = apply_cached_photo(storage, manifest, settings, &next_id)?;
    Ok(Some(msg))
}

/// Hides a photo so it never comes back, and saves the library. Its files stay, so it can be
/// unhidden. When it was the wallpaper, the newest photo left in the library is set instead.
///
/// # Errors
/// Returns [`UpdateError`] if setting the next wallpaper or saving `metadata.json` fails.
pub fn hide_photo(
    storage: &AppStorage,
    manifest: &mut CacheManifest,
    settings: &Settings,
    id: &str,
) -> Result<String, UpdateError> {
    let title = manifest
        .items
        .iter()
        .find(|item| item.entry.id == id)
        .map(|item| item.entry.title.clone())
        .unwrap_or_default();
    let was_active = manifest.active_id.as_deref() == Some(id);
    if !manifest.hide(id) {
        return Ok(String::new());
    }
    storage.save_manifest(manifest)?;
    let mut msg = trf("status.hidden", &[&title]);
    if was_active && let Some(next) = manifest.items.first().map(|i| i.entry.id.clone()) {
        msg = msg + " " + &apply_cached_photo(storage, manifest, settings, &next)?;
    }
    Ok(msg)
}

/// Brings a hidden photo back into the library and saves it.
///
/// # Errors
/// Returns [`UpdateError`] if saving `metadata.json` fails.
pub fn unhide_photo(
    storage: &AppStorage,
    manifest: &mut CacheManifest,
    id: &str,
) -> Result<String, UpdateError> {
    let title = manifest
        .hidden
        .iter()
        .find(|item| item.entry.id == id)
        .map(|item| item.entry.title.clone())
        .unwrap_or_default();
    if manifest.unhide(id) {
        storage.save_manifest(manifest)?;
    }
    Ok(trf("status.unhidden", &[&title]))
}

/// Sets the next photo from the user's photo folders as the wallpaper (the next one by name,
/// or a random one with shuffle on). Only the photo on screen is kept in the library, with a
/// preview in Wally's data folder; the photo itself is read where it is and never changed.
///
/// Returns a note for the status line, or `None` when no folder has been chosen yet.
///
/// # Errors
/// Returns [`UpdateError`] if no photo in the folders can be read, or setting the wallpaper or
/// saving `metadata.json` fails.
pub fn apply_next_folder_photo(
    storage: &AppStorage,
    manifest: &mut CacheManifest,
    settings: &Settings,
) -> Result<Option<String>, UpdateError> {
    if settings.photo_folders.is_empty() {
        return Ok(None);
    }
    let photos = folders::scan(&settings.photo_folders);
    if photos.is_empty() {
        return Ok(Some(tr("update.folder_empty").to_owned()));
    }
    let today = iso_date_from_unix_secs(current_unix_secs());
    let mut last = manifest.folder_last_path.clone();
    let mut last_err = None;
    // A file that isn't really a picture (or can't be read) is skipped for the next one.
    for _ in 0..photos.len().min(5) {
        let seed = settings.shuffle_rotation.then(shuffle_seed);
        let Some(path) = folders::next_photo(&photos, last.as_deref(), seed) else {
            break;
        };
        match folder_photo_record(storage, path, &today) {
            Ok(record) => {
                let backend = default_wallpaper_backend()?;
                backend.set_wallpaper(path, settings.fit_mode)?;
                let lock_note = apply_lock_screen_if_enabled(settings, path);
                let title = record.entry.title.clone();
                replace_folder_photo(storage, manifest, record);
                manifest.folder_last_path = Some(path.to_string_lossy().into_owned());
                manifest.last_rotated_epoch_secs = Some(current_unix_secs());
                storage.save_manifest(manifest)?;
                return Ok(Some(trf("update.applied", &[&title]) + &lock_note));
            }
            Err(err) => {
                last = Some(path.to_string_lossy().into_owned());
                last_err = Some(err);
            }
        }
    }
    Err(last_err.unwrap_or_else(|| {
        UpdateError::Core(CoreError::Transport(String::from(
            "no photo in your folders could be read",
        )))
    }))
}

/// Builds the library record for a folder photo and draws its previews.
fn folder_photo_record(
    storage: &AppStorage,
    path: &Path,
    today: &str,
) -> Result<CachedPhoto, UpdateError> {
    let id = folders::photo_id(path);
    let preview_rel = format!("cache/folder/{id}_preview.jpg");
    let thumb_rel = format!("cache/folder/{id}_thumb.jpg");
    generate_thumbnails(
        path,
        &storage.resolve(&preview_rel),
        &storage.resolve(&thumb_rel),
    )?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("photo");
    let folder_name = path
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    Ok(CachedPhoto {
        entry: PhotoEntry {
            id,
            date: today.to_owned(),
            source: PhotoSourceId::Folder,
            title: stem.replace(['_', '-'], " "),
            location: None,
            credit: folder_name.to_owned(),
            image_url: String::new(),
            license: PhotoLicense {
                label: String::from("Your photo"),
                source_url: None,
            },
            markets: Vec::new(),
            description: None,
        },
        full_path: path.to_string_lossy().into_owned(),
        preview_path: Some(preview_rel),
        thumb_path: Some(thumb_rel),
    })
}

/// Keeps only the folder photo on screen in the library: earlier ones go, with their previews
/// in Wally's data folder (never the photos themselves).
fn replace_folder_photo(storage: &AppStorage, manifest: &mut CacheManifest, record: CachedPhoto) {
    let new_id = record.entry.id.clone();
    let (old, kept): (Vec<CachedPhoto>, Vec<CachedPhoto>) = std::mem::take(&mut manifest.items)
        .into_iter()
        .partition(|item| item.entry.source == PhotoSourceId::Folder && item.entry.id != new_id);
    manifest.items = kept;
    for item in old {
        for preview in [&item.preview_path, &item.thumb_path].into_iter().flatten() {
            storage.remove_if_exists(preview);
        }
        manifest.favorite_ids.retain(|fav| *fav != item.entry.id);
        if manifest.pinned_id.as_deref() == Some(item.entry.id.as_str()) {
            manifest.pinned_id = None;
            manifest.pin_state = PinState::Auto;
        }
    }
    manifest.upsert(record);
    manifest.active_id = Some(new_id);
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
            markets: Vec::new(),
            description: None,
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
    crate::compose::set_wallpaper(
        storage,
        backend.as_ref(),
        &abs,
        &target.entry.id,
        settings.fit_mode,
    )?;
    let lock_note = apply_lock_screen_if_enabled(settings, &abs);
    manifest.active_id = Some(target.entry.id.clone());
    manifest.last_rotated_epoch_secs = Some(current_unix_secs());
    // Applying a different photo manually clears an older pin on another day.
    if manifest.pin_state == PinState::Pinned && manifest.pinned_id.as_deref() != Some(id) {
        manifest.pin_state = PinState::Auto;
        manifest.pinned_id = None;
    }
    storage.save_manifest(manifest)?;
    Ok(trf("update.applied", &[&target.entry.title]) + &lock_note)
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
            Ok(trf("schedule.rotating", &[&rotation_hours]))
        } else {
            Ok(tr("schedule.daily").to_owned())
        }
    } else {
        Ok(tr("schedule.removed").to_owned())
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
        Ok(()) => tr("update.lock_updated").to_owned(),
        Err(err) => trf("update.lock_skipped", &[&err]),
    }
}

/// A fresh random number for shuffled rotation (clock nanoseconds through splitmix64, which is
/// plenty for picking a wallpaper and needs no extra crate).
fn shuffle_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    #[allow(clippy::cast_possible_truncation)]
    let mut z = (nanos as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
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
    /// Entries left for the next run because the download time budget ran out.
    deferred: usize,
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
    deadline: Option<Instant>,
    fetch: FetchFn<'_>,
) -> CacheReport {
    let mut report = CacheReport::default();
    let mut changed_existing = false;
    for entry in entries {
        if manifest.is_hidden(entry) {
            continue;
        }
        if let Some(existing) = manifest
            .items
            .iter_mut()
            .find(|item| item.entry.canonical_media_key() == entry.canonical_media_key())
        {
            let before = existing.entry.clone();
            merge_into(&mut existing.entry, entry);
            changed_existing |= existing.entry != before;
            continue;
        }
        if deadline.is_some_and(|limit| Instant::now() >= limit) {
            report.deferred += 1;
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
    if changed_existing {
        let _ = storage.save_manifest(manifest);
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
            markets: vec![market.to_owned()],
            description: None,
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
    fn merge_lists_every_market_that_showed_a_photo() {
        let pages = vec![
            Ok(vec![bing_entry("2026-12-12", "Alps", "en-IN", "Alps")]),
            Ok(vec![bing_entry("2026-12-12", "Alps", "de-DE", "Alpen")]),
            Ok(vec![bing_entry("2026-12-12", "Alps", "en-IN", "Alps")]),
        ];
        let merged = merge_unique_pages(pages).expect("merged");
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].markets, vec!["en-IN", "de-DE"]);
        assert_eq!(
            merged[0].title, "Alps",
            "the first (default) market's title wins"
        );
    }

    #[test]
    fn wallpaper_comes_from_the_default_source_and_market() {
        let mut settings = Settings {
            region: String::from("ja-JP"),
            ..Settings::default()
        };
        let mut wiki = bing_entry("2026-12-12", "Wiki", "", "Lake");
        wiki.source = PhotoSourceId::WikimediaPotd;
        wiki.markets.clear();
        let entries = vec![
            wiki.clone(),
            bing_entry("2026-12-12", "Usa", "en-US", "Canyon"),
            bing_entry("2026-12-11", "Fuji", "ja-JP", "Fuji"),
        ];
        let picks = wallpaper_candidates(&entries, &settings);
        assert_eq!(
            picks[0].title, "Fuji",
            "newest photo shown in the default market"
        );
        assert_eq!(picks[1].title, "Canyon");
        assert_eq!(picks[2].title, "Lake");

        settings.source = PhotoSourceId::WikimediaPotd;
        assert_eq!(wallpaper_candidates(&entries, &settings)[0].title, "Lake");
    }

    #[test]
    fn fills_the_library_from_every_source_only_when_asked() {
        let mut settings = Settings::default();
        assert_eq!(
            sources_to_fetch(&settings),
            vec![
                PhotoSourceId::Bing,
                PhotoSourceId::WikimediaPotd,
                PhotoSourceId::NasaApod
            ]
        );
        settings.source = PhotoSourceId::NasaApod;
        assert_eq!(sources_to_fetch(&settings)[0], PhotoSourceId::NasaApod);
        settings.fill_library_from_all_sources = false;
        assert_eq!(sources_to_fetch(&settings), vec![PhotoSourceId::NasaApod]);
        settings.source = PhotoSourceId::Local;
        assert_eq!(sources_to_fetch(&settings), vec![PhotoSourceId::Bing]);
    }

    #[test]
    fn library_fills_with_every_market_for_the_last_fifteen_days() {
        let (storage, root) = temp_storage("all-markets");
        // What an older version left behind: one photo from the default market.
        let mut manifest = CacheManifest::default();
        let good = jpeg_bytes();
        let fetch = |_: &str| Ok(good.clone());
        let old = vec![bing_entry(
            "2026-12-12",
            "Shared2026-12-12",
            "en-US",
            "Horses",
        )];
        cache_new_entries(&storage, &mut manifest, &old, None, &fetch);
        assert_eq!(manifest.items.len(), 1);

        // Every market answers both of its pages (days 1 to 8 and 9 to 15). Half the photos
        // are shared with en-US, the rest are only shown in that market.
        let days: Vec<String> = (1..=15).rev().map(|d| format!("2026-12-{d:02}")).collect();
        let pages: Vec<Result<Vec<PhotoEntry>, CoreError>> = Settings::GLOBAL_BING_MARKETS
            .iter()
            .flat_map(|market| {
                let photos: Vec<PhotoEntry> = days
                    .iter()
                    .enumerate()
                    .map(|(i, day)| {
                        let slug = if i % 2 == 0 || *market == "en-US" {
                            format!("Shared{day}")
                        } else {
                            format!("{}{day}", market.replace('-', ""))
                        };
                        bing_entry(day, &slug, market, &slug)
                    })
                    .collect();
                [Ok(photos[..8].to_vec()), Ok(photos[8..].to_vec())]
            })
            .collect();
        let entries = merge_unique_pages(pages).expect("pages merge");
        // 8 shared days plus 7 market-only days in each of the 14 other markets.
        assert_eq!(entries.len(), 8 + 7 + 14 * 7);

        let settings = Settings::default();
        let candidates = wallpaper_candidates(&entries, &settings);
        let keep = 200;
        let to_cache = photos_to_download(candidates[0], &entries, keep);
        let report = cache_new_entries(&storage, &mut manifest, &to_cache, None, &fetch);
        assert_eq!(
            report.added,
            entries.len() - 1,
            "only the horses photo was there"
        );
        assert_eq!(manifest.items.len(), entries.len());

        let markets: std::collections::HashSet<&str> = manifest
            .items
            .iter()
            .flat_map(|item| item.entry.markets.iter().map(String::as_str))
            .collect();
        assert_eq!(markets.len(), Settings::GLOBAL_BING_MARKETS.len());
        let dates: std::collections::HashSet<&str> = manifest
            .items
            .iter()
            .map(|item| item.entry.date.as_str())
            .collect();
        assert_eq!(dates.len(), 15);

        // With the default library size the newest photos are kept and nothing is wasted.
        let default_keep = Settings::default().retention_days;
        assert_eq!(
            photos_to_download(candidates[0], &entries, default_keep).len(),
            default_keep.min(entries.len())
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn fetch_scope_changes_with_version_sources_and_markets() {
        let mut settings = Settings::default();
        let all = fetch_scope(&settings);
        assert!(all.starts_with(env!("CARGO_PKG_VERSION")));
        for market in Settings::GLOBAL_BING_MARKETS {
            assert!(all.contains(market), "{market} is part of the scope");
        }
        settings.fill_library_from_all_sources = false;
        assert_ne!(
            fetch_scope(&settings),
            all,
            "fewer sources is a different scope"
        );
        settings.source = PhotoSourceId::NasaApod;
        assert!(!fetch_scope(&settings).contains("en-GB"));
    }

    #[test]
    fn downloads_stop_at_the_time_budget_and_wait_for_the_next_run() {
        let (storage, root) = temp_storage("budget");
        let mut manifest = CacheManifest::default();
        let entries = vec![
            bing_entry("2026-12-08", "One", "en-US", "One"),
            bing_entry("2026-12-07", "Two", "en-US", "Two"),
        ];
        let good = jpeg_bytes();
        let fetch = |_: &str| Ok(good.clone());
        let past = Instant::now();
        let report = cache_new_entries(&storage, &mut manifest, &entries, Some(past), &fetch);
        assert_eq!(report.added, 0);
        assert_eq!(report.deferred, 2);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_photo_already_in_the_library_gains_new_markets() {
        let (storage, root) = temp_storage("markets");
        let mut manifest = CacheManifest::default();
        let good = jpeg_bytes();
        let fetch = |_: &str| Ok(good.clone());
        let first = vec![bing_entry("2026-12-08", "Alps", "en-US", "Alps")];
        cache_new_entries(&storage, &mut manifest, &first, None, &fetch);
        let again = vec![bing_entry("2026-12-08", "Alps", "fr-FR", "Alpes")];
        let report = cache_new_entries(&storage, &mut manifest, &again, None, &fetch);
        assert_eq!(report.added, 0);
        assert_eq!(manifest.items[0].entry.markets, vec!["en-US", "fr-FR"]);
        assert_eq!(
            storage.load_manifest().expect("saved").items[0]
                .entry
                .markets,
            vec!["en-US", "fr-FR"]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_saved_photo_picks_up_its_story_on_the_next_update() {
        let (storage, root) = temp_storage("story");
        let mut manifest = CacheManifest::default();
        let good = jpeg_bytes();
        let fetch = |_: &str| Ok(good.clone());
        let first = vec![bing_entry("2026-12-08", "Alps", "en-US", "Alps")];
        cache_new_entries(&storage, &mut manifest, &first, None, &fetch);
        assert_eq!(manifest.items[0].entry.description, None);

        let mut again = bing_entry("2026-12-08", "Alps", "en-US", "Alps");
        again.description = Some(String::from("Snowy ridge in the Alps, Switzerland"));
        cache_new_entries(&storage, &mut manifest, &[again], None, &fetch);
        assert_eq!(
            storage.load_manifest().expect("saved").items[0]
                .entry
                .description
                .as_deref(),
            Some("Snowy ridge in the Alps, Switzerland")
        );
        let _ = fs::remove_dir_all(root);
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

        let report = cache_new_entries(&storage, &mut manifest, &entries, None, &fetch);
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

    #[test]
    fn merging_keeps_the_newest_date_and_replaces_only_empty_titles() {
        let mut kept = bing_entry("2026-12-01", "Fox", "en-US", "Info");
        let newer = bing_entry("2026-12-03", "Fox", "de-DE", "Ein Fuchs");
        merge_into(&mut kept, &newer);
        assert_eq!(kept.date, "2026-12-03");
        assert_eq!(kept.title, "Ein Fuchs", "a placeholder title is replaced");
        let later = bing_entry("2026-12-02", "Fox", "fr-FR", "Un renard");
        merge_into(&mut kept, &later);
        assert_eq!(kept.title, "Ein Fuchs", "a real title is kept");
        assert_eq!(
            kept.date, "2026-12-03",
            "an older sighting never moves the date back"
        );
        assert!(has_richer_title("", "A"));
        assert!(!has_richer_title("A", "B"));
        assert!(!has_richer_title("", " info "));
    }

    #[test]
    fn merged_library_is_newest_first_and_keeps_partial_results() {
        let pages = vec![
            Err(CoreError::Transport(String::from("down"))),
            Ok(vec![
                bing_entry("2026-12-01", "A", "en-US", "A"),
                bing_entry("2026-12-05", "B", "en-US", "B"),
            ]),
            Ok(vec![bing_entry("2026-12-03", "C", "en-GB", "C")]),
        ];
        let merged = merge_unique_pages(pages).expect("one source answered");
        let dates: Vec<&str> = merged.iter().map(|e| e.date.as_str()).collect();
        assert_eq!(dates, ["2026-12-05", "2026-12-03", "2026-12-01"]);
        assert!(
            merge_unique_pages(Vec::new()).is_err(),
            "no sources means no photos"
        );
    }

    #[test]
    fn hidden_photos_are_never_downloaded_again_and_can_be_unhidden() {
        let (storage, root) = temp_storage("hide");
        let mut manifest = CacheManifest::default();
        let good = jpeg_bytes();
        let fetch = |_: &str| Ok(good.clone());
        let first = vec![
            bing_entry("2026-12-08", "Penguins", "en-US", "Penguins"),
            bing_entry("2026-12-07", "Valley", "en-US", "Valley"),
        ];
        cache_new_entries(&storage, &mut manifest, &first, None, &fetch);
        manifest.active_id = Some(manifest.items[0].entry.id.clone());
        let settings = Settings::default();
        let valley = manifest.items[1].entry.id.clone();

        let msg = hide_photo(&storage, &mut manifest, &settings, &valley).expect("hide");
        assert!(msg.contains("Valley"), "{msg}");
        assert_eq!(manifest.items.len(), 1);
        assert_eq!(storage.load_manifest().expect("saved").hidden.len(), 1);
        // The files stay, so the photo can come back.
        assert!(storage.resolve(&manifest.hidden[0].full_path).exists());

        // The same photo shown again in another market is skipped, not downloaded.
        let again = vec![bing_entry("2026-12-07", "Valley", "en-GB", "Valley")];
        let report = cache_new_entries(&storage, &mut manifest, &again, None, &|_: &str| {
            Err(transport("must not download"))
        });
        assert_eq!((report.added, report.failures.len()), (0, 0));
        assert_eq!(manifest.items.len(), 1);

        unhide_photo(&storage, &mut manifest, &valley).expect("unhide");
        assert_eq!(manifest.items.len(), 2);
        assert!(storage.load_manifest().expect("saved").hidden.is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn only_the_folder_photo_on_screen_stays_in_the_library_and_photos_are_untouched() {
        let (storage, root) = temp_storage("folder");
        let photos_dir = root.join("My Pictures");
        fs::create_dir_all(&photos_dir).expect("photos dir");
        let first = photos_dir.join("Beach_day.jpg");
        let second = photos_dir.join("garden-party.jpg");
        fs::write(&first, jpeg_bytes()).expect("write photo");
        fs::write(&second, jpeg_bytes()).expect("write photo");
        fs::write(photos_dir.join("not-a-picture.jpg"), b"text").expect("write fake");
        let mut manifest = CacheManifest::default();
        manifest.upsert(CachedPhoto {
            entry: bing_entry("2026-12-07", "Valley", "en-US", "Valley"),
            full_path: String::from("cache/full/valley.jpg"),
            preview_path: None,
            thumb_path: None,
        });

        let record = folder_photo_record(&storage, &first, "2026-12-12").expect("record");
        assert_eq!(record.entry.title, "Beach day");
        assert_eq!(record.entry.credit, "My Pictures");
        assert_eq!(record.full_path, first.to_string_lossy());
        let first_preview = storage.resolve(record.preview_path.as_deref().expect("preview"));
        assert!(first_preview.exists());
        replace_folder_photo(&storage, &mut manifest, record);

        let record = folder_photo_record(&storage, &second, "2026-12-12").expect("record");
        let second_id = record.entry.id.clone();
        replace_folder_photo(&storage, &mut manifest, record);

        // The first folder photo left the library with its preview; online photos stay.
        let folder_items: Vec<&CachedPhoto> = manifest
            .items
            .iter()
            .filter(|i| i.entry.source == PhotoSourceId::Folder)
            .collect();
        assert_eq!(folder_items.len(), 1);
        assert_eq!(manifest.active_id.as_deref(), Some(second_id.as_str()));
        assert_eq!(manifest.items.len(), 2);
        assert!(!first_preview.exists());
        // The photos themselves are never changed or removed.
        assert_eq!(fs::read(&first).expect("still there"), jpeg_bytes());
        assert!(second.exists());
        // A file that isn't really a picture gives an error, not a broken wallpaper.
        assert!(
            folder_photo_record(
                &storage,
                &photos_dir.join("not-a-picture.jpg"),
                "2026-12-12"
            )
            .is_err()
        );
        let _ = fs::remove_dir_all(root);
    }
}
