//! Local cache manifest state, pin protections, debounce/backoff, and retention pruning.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{PhotoEntry, PinState};

const MIN_RECHECK_SECS: u64 = 15 * 60;
const SAME_DAY_FRESH_SECS: u64 = 6 * 60 * 60;
const MAX_BACKOFF_SECS: u64 = 6 * 60 * 60;

/// A cached photo record including relative paths inside `%LOCALAPPDATA%\wally`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedPhoto {
    /// Photo metadata.
    pub entry: PhotoEntry,
    /// Relative path to full-resolution cached image.
    pub full_path: String,
    /// Relative path to optional UI preview image (~1280px wide).
    pub preview_path: Option<String>,
    /// Relative path to optional strip thumbnail (~320px wide).
    pub thumb_path: Option<String>,
}

/// Persistent cache index stored in `metadata.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CacheManifest {
    /// Currently active wallpaper ID on desktop.
    pub active_id: Option<String>,
    /// Currently pinned wallpaper ID (protected when `pin_state == PinState::Pinned`).
    pub pinned_id: Option<String>,
    /// Pin mode determining whether `--update` overwrites the desktop wallpaper.
    pub pin_state: PinState,
    /// Unix timestamp (seconds) of the last network update attempt.
    pub last_attempt_epoch_secs: Option<u64>,
    /// Unix timestamp (seconds) of the last successful network update.
    pub last_success_epoch_secs: Option<u64>,
    /// ISO date (`YYYY-MM-DD`) of the last successful update check.
    pub last_success_date: Option<String>,
    /// Consecutive failed update attempts used for exponential backoff.
    pub consecutive_failures: u32,
    /// What the last complete update fetched (app version, sources and markets).
    ///
    /// When this differs from what Wally would fetch now (after an upgrade, or when sources
    /// or markets were added), the next update runs right away instead of waiting out the
    /// same-day debounce, so the library fills with everything the new version offers.
    pub last_fetch_scope: Option<String>,
    /// Unix timestamp (seconds) of the last intra-day wallpaper rotation.
    pub last_rotated_epoch_secs: Option<u64>,
    /// User-favorited wallpaper IDs protected from retention pruning.
    pub favorite_ids: Vec<String>,
    /// Cached daily photo records ordered newest-first.
    pub items: Vec<CachedPhoto>,
    /// Photos the user hid, newest hidden first. They are kept here, with their files, so they
    /// can be unhidden, and so the same photo is never downloaded or shown again. Nothing that
    /// walks [`Self::items`] (rotation, Home, Library, pruning) sees them.
    pub hidden: Vec<CachedPhoto>,
    /// Full path of the last photo set from the user's photo folders, so the next one follows it.
    pub folder_last_path: Option<String>,
    /// ISO date (`YYYY-MM-DD`) a folder photo was last set by the daily update.
    pub folder_last_date: Option<String>,
}

/// Result of planning a cache retention prune.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrunePlan {
    /// IDs of records to drop from `metadata.json`.
    pub evicted_ids: Vec<String>,
    /// Relative image paths safe to delete from disk.
    pub files_to_delete: Vec<String>,
}

/// How periodic rotation picks the next wallpaper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RotationChoice {
    /// Only rotate through favorite photos.
    pub favorites_only: bool,
    /// Random seed for shuffled rotation; `None` keeps library order.
    pub shuffle_seed: Option<u64>,
}

impl CacheManifest {
    /// Returns `true` if `id` is marked as a user favorite.
    #[must_use]
    pub fn is_favorite(&self, id: &str) -> bool {
        self.favorite_ids.iter().any(|fav| fav == id)
    }

    /// Toggles `id` in [`Self::favorite_ids`] and returns its new favorite status.
    pub fn toggle_favorite(&mut self, id: &str) -> bool {
        if let Some(pos) = self.favorite_ids.iter().position(|fav| fav == id) {
            self.favorite_ids.remove(pos);
            false
        } else {
            self.favorite_ids.push(id.to_owned());
            true
        }
    }

    fn protected_ids(&self) -> HashSet<&str> {
        let mut protected: HashSet<&str> = HashSet::new();
        if let Some(active) = self.active_id.as_deref() {
            protected.insert(active);
        }
        if let Some(pinned) = self.pinned_id.as_deref() {
            protected.insert(pinned);
        }
        for fav in &self.favorite_ids {
            protected.insert(fav.as_str());
        }
        for item in &self.items {
            if item.entry.source.is_users_own() {
                protected.insert(item.entry.id.as_str());
            }
        }
        protected
    }

    /// Inserts or updates a cached photo record and keeps items sorted newest-first by date.
    pub fn upsert(&mut self, record: CachedPhoto) {
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|item| item.entry.id == record.entry.id)
        {
            *existing = record;
        } else {
            self.items.push(record);
        }
        self.items.sort_by(|a, b| {
            b.entry
                .date
                .cmp(&a.entry.date)
                .then(b.entry.id.cmp(&a.entry.id))
        });
    }

    /// Returns whether automatic background updates should apply the new wallpaper.
    #[must_use]
    pub fn should_auto_apply(&self) -> bool {
        self.pin_state == PinState::Auto
    }

    /// Returns a human-readable skip reason when an automatic `--update` should debounce.
    #[must_use]
    pub fn should_skip_update(
        &self,
        now_epoch_secs: u64,
        today_iso: &str,
        force: bool,
    ) -> Option<&'static str> {
        if force || self.items.is_empty() {
            return None;
        }

        if self.last_success_date.as_deref() == Some(today_iso)
            && let Some(last_ok) = self.last_success_epoch_secs
            && now_epoch_secs.saturating_sub(last_ok) < SAME_DAY_FRESH_SECS
        {
            return Some("already checked recently today");
        }

        if let Some(reason) = self.backoff_reason(now_epoch_secs) {
            return Some(reason);
        }

        if let Some(last_attempt) = self.last_attempt_epoch_secs
            && self.consecutive_failures == 0
            && now_epoch_secs.saturating_sub(last_attempt) < MIN_RECHECK_SECS
        {
            return Some("checked within the last 15 minutes");
        }

        None
    }

    /// Like [`Self::should_skip_update`], but runs right away when `scope` (what Wally would
    /// fetch now) differs from what the last complete update fetched. Only the backoff after
    /// a network failure still applies then, so a broken connection is not hammered.
    #[must_use]
    pub fn should_skip_update_for_scope(
        &self,
        now_epoch_secs: u64,
        today_iso: &str,
        force: bool,
        scope: &str,
    ) -> Option<&'static str> {
        if force || self.items.is_empty() {
            return None;
        }
        if self.fetch_scope_changed(scope) {
            return self.backoff_reason(now_epoch_secs);
        }
        self.should_skip_update(now_epoch_secs, today_iso, force)
    }

    /// Returns `true` when the last complete update did not fetch `scope`.
    #[must_use]
    pub fn fetch_scope_changed(&self, scope: &str) -> bool {
        self.last_fetch_scope.as_deref() != Some(scope)
    }

    /// Records what a complete update fetched; `None` means the next update should run again
    /// right away (for example when downloads ran out of time).
    pub fn record_fetch_scope(&mut self, scope: Option<&str>) {
        self.last_fetch_scope = scope.map(str::to_owned);
    }

    fn backoff_reason(&self, now_epoch_secs: u64) -> Option<&'static str> {
        let last_attempt = self.last_attempt_epoch_secs?;
        if self.consecutive_failures == 0 {
            return None;
        }
        let shift = (self.consecutive_failures - 1).min(5);
        let backoff = (MIN_RECHECK_SECS << shift).min(MAX_BACKOFF_SECS);
        (now_epoch_secs.saturating_sub(last_attempt) < backoff)
            .then_some("backing off after recent network failure")
    }

    /// Records a failed background update attempt and increments exponential backoff.
    pub fn record_attempt_failure(&mut self, now_epoch_secs: u64) {
        self.last_attempt_epoch_secs = Some(now_epoch_secs);
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
    }

    /// Records a successful background update and resets failure backoff.
    pub fn record_attempt_success(&mut self, now_epoch_secs: u64, today_iso: &str) {
        self.last_attempt_epoch_secs = Some(now_epoch_secs);
        self.last_success_epoch_secs = Some(now_epoch_secs);
        self.last_success_date = Some(today_iso.to_owned());
        self.consecutive_failures = 0;
    }

    /// Returns `true` when `interval_hours > 0` and at least `interval_hours` hours have passed
    /// since [`Self::last_rotated_epoch_secs`].
    #[must_use]
    pub fn should_rotate(&self, now_epoch_secs: u64, interval_hours: u32) -> bool {
        if interval_hours == 0 || self.items.len() < 2 {
            return false;
        }
        let interval_secs = u64::from(interval_hours) * 3_600;
        let last = self.last_rotated_epoch_secs.unwrap_or(0);
        now_epoch_secs.saturating_sub(last) >= interval_secs
    }

    /// Returns the next cached wallpaper ID to apply during periodic rotation, cycling through
    /// the whole library in order.
    #[must_use]
    pub fn next_rotation_photo_id(&self) -> Option<String> {
        self.next_rotation_photo_id_with(RotationChoice::default())
    }

    /// Returns the next cached wallpaper ID for periodic rotation.
    ///
    /// With `favorites_only`, only favorite photos are used. With `shuffle_seed`, the next photo
    /// is picked at random (never the current wallpaper) instead of the next one in order.
    /// Returns `None` when there is nothing to rotate to, for example no favorites yet or only
    /// the current wallpaper.
    #[must_use]
    pub fn next_rotation_photo_id_with(&self, choice: RotationChoice) -> Option<String> {
        let pool: Vec<&str> = self
            .items
            .iter()
            .map(|item| item.entry.id.as_str())
            .filter(|id| !choice.favorites_only || self.is_favorite(id))
            .collect();
        let active = self.active_id.as_deref();
        if let Some(seed) = choice.shuffle_seed {
            let others: Vec<&str> = pool
                .iter()
                .copied()
                .filter(|id| Some(*id) != active)
                .collect();
            if others.is_empty() {
                return None;
            }
            let pick = usize::try_from(seed % others.len() as u64).unwrap_or(0);
            return Some(others[pick].to_owned());
        }
        let next = active
            .and_then(|active| pool.iter().position(|id| *id == active))
            .map_or(0, |idx| (idx + 1) % pool.len().max(1));
        pool.get(next)
            .filter(|id| Some(**id) != active)
            .map(|id| (*id).to_owned())
    }

    /// Returns `true` when the user hid this photo (in any Bing market).
    #[must_use]
    pub fn is_hidden(&self, entry: &PhotoEntry) -> bool {
        let key = entry.canonical_media_key();
        self.hidden
            .iter()
            .any(|item| item.entry.canonical_media_key() == key)
    }

    /// Hides the photo `id` so it never comes back: it leaves the library, favorites and any
    /// pin, and future updates skip it. Copies of the same photo from other Bing markets are
    /// hidden with it. Returns `false` when `id` isn't in the library.
    ///
    /// When the hidden photo was the wallpaper, [`Self::active_id`] is cleared; the caller
    /// picks the next wallpaper.
    pub fn hide(&mut self, id: &str) -> bool {
        let Some(key) = self
            .items
            .iter()
            .find(|item| item.entry.id == id)
            .map(|item| item.entry.canonical_media_key())
        else {
            return false;
        };
        let (gone, kept): (Vec<CachedPhoto>, Vec<CachedPhoto>) = std::mem::take(&mut self.items)
            .into_iter()
            .partition(|item| item.entry.canonical_media_key() == key);
        self.items = kept;
        for item in gone.into_iter().rev() {
            let item_id = item.entry.id.as_str();
            self.favorite_ids.retain(|fav| fav != item_id);
            if self.pinned_id.as_deref() == Some(item_id) {
                self.pinned_id = None;
                self.pin_state = PinState::Auto;
            }
            if self.active_id.as_deref() == Some(item_id) {
                self.active_id = None;
            }
            self.hidden.insert(0, item);
        }
        true
    }

    /// Brings a hidden photo (and its copies from other markets) back into the library.
    /// Returns `false` when `id` isn't hidden.
    pub fn unhide(&mut self, id: &str) -> bool {
        let Some(key) = self
            .hidden
            .iter()
            .find(|item| item.entry.id == id)
            .map(|item| item.entry.canonical_media_key())
        else {
            return false;
        };
        let (back, still): (Vec<CachedPhoto>, Vec<CachedPhoto>) = std::mem::take(&mut self.hidden)
            .into_iter()
            .partition(|item| item.entry.canonical_media_key() == key);
        self.hidden = still;
        for item in back {
            self.upsert(item);
        }
        true
    }

    /// Returns the currently active photo record, if present in the cache.
    #[must_use]
    pub fn active_photo(&self) -> Option<&CachedPhoto> {
        let id = self.active_id.as_deref()?;
        self.items.iter().find(|item| item.entry.id == id)
    }

    /// Finds an existing cached photo representing the same underlying media across markets.
    #[must_use]
    pub fn find_by_canonical_key(&self, entry: &PhotoEntry) -> Option<&CachedPhoto> {
        let target_key = entry.canonical_media_key();
        self.items
            .iter()
            .find(|item| item.entry.canonical_media_key() == target_key)
    }

    /// Plans removal of duplicate cached entries sharing a canonical media key across markets.
    ///
    /// Keeps active/pinned/favorite/local entries first, otherwise retains the newest rich entry.
    #[must_use]
    pub fn plan_deduplicate(&self) -> PrunePlan {
        let protected = self.protected_ids();

        let mut seen_keys: HashSet<String> = self
            .items
            .iter()
            .filter(|item| protected.contains(item.entry.id.as_str()))
            .map(|item| item.entry.canonical_media_key())
            .collect();

        let mut evicted_set: HashSet<&str> = HashSet::new();
        for item in &self.items {
            if protected.contains(item.entry.id.as_str()) {
                continue;
            }
            if !seen_keys.insert(item.entry.canonical_media_key()) {
                evicted_set.insert(item.entry.id.as_str());
            }
        }

        let mut kept_paths: HashSet<&str> = HashSet::new();
        for item in &self.items {
            if !evicted_set.contains(item.entry.id.as_str()) {
                kept_paths.insert(item.full_path.as_str());
                if let Some(p) = item.preview_path.as_deref() {
                    kept_paths.insert(p);
                }
                if let Some(t) = item.thumb_path.as_deref() {
                    kept_paths.insert(t);
                }
            }
        }

        let mut evicted_ids = Vec::new();
        let mut files_to_delete = Vec::new();
        for item in &self.items {
            if evicted_set.contains(item.entry.id.as_str()) {
                evicted_ids.push(item.entry.id.clone());
                for path in [
                    Some(item.full_path.as_str()),
                    item.preview_path.as_deref(),
                    item.thumb_path.as_deref(),
                ]
                .into_iter()
                .flatten()
                {
                    if !kept_paths.contains(path) {
                        files_to_delete.push(path.to_owned());
                    }
                }
            }
        }

        PrunePlan {
            evicted_ids,
            files_to_delete,
        }
    }

    /// Computes which cache entries exceed `retention_days` while protecting active, pinned, favorite & local IDs.
    #[must_use]
    pub fn plan_prune(&self, retention_days: usize) -> PrunePlan {
        let keep_limit = retention_days.max(1);
        let protected = self.protected_ids();

        let mut evicted_ids = Vec::new();
        let mut files_to_delete = Vec::new();
        let mut remote_seen = 0usize;

        for item in &self.items {
            if !item.entry.source.is_users_own() {
                remote_seen += 1;
            }
            let id = item.entry.id.as_str();
            if item.entry.source.is_users_own()
                || remote_seen <= keep_limit
                || protected.contains(id)
            {
                continue;
            }
            evicted_ids.push(item.entry.id.clone());
            files_to_delete.push(item.full_path.clone());
            if let Some(preview) = &item.preview_path {
                files_to_delete.push(preview.clone());
            }
            if let Some(thumb) = &item.thumb_path {
                files_to_delete.push(thumb.clone());
            }
        }

        PrunePlan {
            evicted_ids,
            files_to_delete,
        }
    }

    /// Removes evicted records computed by [`Self::plan_prune`].
    pub fn apply_prune(&mut self, plan: &PrunePlan) {
        if plan.evicted_ids.is_empty() {
            return;
        }
        let drop_set: HashSet<&str> = plan.evicted_ids.iter().map(String::as_str).collect();
        self.items
            .retain(|item| !drop_set.contains(item.entry.id.as_str()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PhotoLicense, PhotoSourceId};

    fn sample_cached(id: &str, date: &str) -> CachedPhoto {
        CachedPhoto {
            entry: PhotoEntry {
                id: id.to_owned(),
                date: date.to_owned(),
                source: PhotoSourceId::Bing,
                title: format!("Title {id}"),
                location: None,
                credit: String::from("Tester"),
                image_url: format!("https://example.com/{id}.jpg"),
                license: PhotoLicense {
                    label: String::from("Test"),
                    source_url: None,
                },
                markets: Vec::new(),
                description: None,
            },
            full_path: format!("cache/full/{id}.jpg"),
            preview_path: Some(format!("cache/preview/{id}.jpg")),
            thumb_path: Some(format!("cache/thumb/{id}.jpg")),
        }
    }

    #[test]
    fn prune_protects_active_and_pinned_photos_beyond_retention_limit() {
        let mut manifest = CacheManifest {
            active_id: Some(String::from("day-1")),
            pinned_id: Some(String::from("day-2")),
            pin_state: PinState::Pinned,
            items: Vec::new(),
            ..CacheManifest::default()
        };
        manifest.upsert(sample_cached("day-1", "2026-12-01"));
        manifest.upsert(sample_cached("day-2", "2026-12-02"));
        manifest.upsert(sample_cached("day-3", "2026-12-03"));
        manifest.upsert(sample_cached("day-4", "2026-12-04"));
        manifest.upsert(sample_cached("day-5", "2026-12-05"));

        // Keep newest 2 (day-5, day-4), plus protected active (day-1) and pinned (day-2).
        let plan = manifest.plan_prune(2);
        assert_eq!(plan.evicted_ids, vec!["day-3"]);
        assert_eq!(
            plan.files_to_delete,
            vec![
                "cache/full/day-3.jpg",
                "cache/preview/day-3.jpg",
                "cache/thumb/day-3.jpg"
            ]
        );

        manifest.apply_prune(&plan);
        let remaining: Vec<&str> = manifest.items.iter().map(|i| i.entry.id.as_str()).collect();
        assert_eq!(remaining, vec!["day-5", "day-4", "day-2", "day-1"]);
        assert!(!manifest.should_auto_apply());
    }

    #[test]
    fn debounce_and_exponential_backoff_work_as_expected() {
        let mut manifest = CacheManifest::default();
        // Empty cache never skips.
        assert_eq!(
            manifest.should_skip_update(1_000, "2026-12-07", false),
            None
        );

        manifest.upsert(sample_cached("day-1", "2026-12-07"));
        manifest.record_attempt_success(10_000, "2026-12-07");

        // Same day within 6 hours skips unless forced.
        assert!(
            manifest
                .should_skip_update(10_000 + 3_600, "2026-12-07", false)
                .is_some()
        );
        assert_eq!(
            manifest.should_skip_update(10_000 + 3_600, "2026-12-07", true),
            None
        );

        // Next day triggers again; failure sets 15m -> 30m backoff.
        assert_eq!(
            manifest.should_skip_update(10_000 + 90_000, "2026-12-08", false),
            None
        );
        manifest.record_attempt_failure(100_000);
        manifest.record_attempt_failure(101_000); // 2 failures -> 30 min backoff
        assert!(
            manifest
                .should_skip_update(101_000 + 1_200, "2026-12-08", false)
                .is_some()
        );
        assert_eq!(
            manifest.should_skip_update(101_000 + 1_900, "2026-12-08", false),
            None
        );
    }

    #[test]
    fn deduplicate_removes_cross_market_duplicates_while_protecting_active_and_pinned() {
        let mk_bing = |id: &str, date: &str, url: &str| {
            let mut item = sample_cached(id, date);
            item.entry.image_url = url.to_owned();
            item
        };

        let mut manifest = CacheManifest {
            active_id: Some(String::from("20261130_en-IN")),
            items: Vec::new(),
            ..CacheManifest::default()
        };
        // Penguin appears on both 2026-12-01 (en-US) and 2026-11-30 (en-IN, active).
        manifest.upsert(mk_bing(
            "20261201_en-US",
            "2026-12-01",
            "https://www.bing.com/th?id=OHR.EmperorAntarctica_EN-US6872270978_1920x1080.jpg",
        ));
        manifest.upsert(mk_bing(
            "20261130_en-IN",
            "2026-11-30",
            "https://www.bing.com/th?id=OHR.EmperorAntarctica_EN-IN7975920153_1920x1080.jpg",
        ));
        // Valletta appears twice without either being active; keep newest (2026-12-02).
        manifest.upsert(mk_bing(
            "20261202_en-US",
            "2026-12-02",
            "https://www.bing.com/th?id=OHR.ValettaSunrise_EN-US6993641480_1920x1080.jpg",
        ));
        manifest.upsert(mk_bing(
            "20261201_en-IN",
            "2026-12-01",
            "https://www.bing.com/th?id=OHR.ValettaSunrise_EN-IN8479375270_1920x1080.jpg",
        ));

        let plan = manifest.plan_deduplicate();
        assert_eq!(plan.evicted_ids, vec!["20261201_en-US", "20261201_en-IN"]);
        manifest.apply_prune(&plan);
        let remaining: Vec<&str> = manifest.items.iter().map(|i| i.entry.id.as_str()).collect();
        assert_eq!(remaining, vec!["20261202_en-US", "20261130_en-IN"]);
    }

    #[test]
    fn favorites_and_local_collections_are_protected_from_pruning() {
        let mut manifest = CacheManifest::default();
        let mut local_photo = sample_cached("local-1", "2026-11-01");
        local_photo.entry.source = PhotoSourceId::Local;
        manifest.upsert(local_photo);
        manifest.upsert(sample_cached("fav-1", "2026-12-01"));
        manifest.upsert(sample_cached("old-1", "2026-12-02"));
        manifest.upsert(sample_cached("new-1", "2026-12-03"));
        assert!(manifest.toggle_favorite("fav-1"));

        let plan = manifest.plan_prune(1);
        assert_eq!(plan.evicted_ids, vec!["old-1"]);
        manifest.apply_prune(&plan);

        let ids: Vec<&str> = manifest.items.iter().map(|i| i.entry.id.as_str()).collect();
        assert_eq!(ids, vec!["new-1", "fav-1", "local-1"]);
    }

    #[test]
    fn rotation_can_use_only_favorites_and_shuffle() {
        let mut manifest = CacheManifest::default();
        for (id, date) in [
            ("p-1", "2026-12-01"),
            ("p-2", "2026-12-02"),
            ("p-3", "2026-12-03"),
        ] {
            manifest.upsert(sample_cached(id, date));
        }
        let favorites = RotationChoice {
            favorites_only: true,
            shuffle_seed: None,
        };
        // No favorites yet: nothing to rotate to.
        assert_eq!(manifest.next_rotation_photo_id_with(favorites), None);

        manifest.toggle_favorite("p-1");
        manifest.active_id = Some(String::from("p-1"));
        // The only favorite is already the wallpaper.
        assert_eq!(manifest.next_rotation_photo_id_with(favorites), None);

        manifest.toggle_favorite("p-3");
        assert_eq!(
            manifest.next_rotation_photo_id_with(favorites).as_deref(),
            Some("p-3")
        );
        manifest.active_id = Some(String::from("p-3"));
        assert_eq!(
            manifest.next_rotation_photo_id_with(favorites).as_deref(),
            Some("p-1")
        );

        // Shuffle never repeats the current wallpaper and stays among favorites.
        for seed in 0..20 {
            let next = manifest.next_rotation_photo_id_with(RotationChoice {
                favorites_only: true,
                shuffle_seed: Some(seed),
            });
            assert_eq!(next.as_deref(), Some("p-1"));
            let any = manifest.next_rotation_photo_id_with(RotationChoice {
                favorites_only: false,
                shuffle_seed: Some(seed),
            });
            assert!(matches!(any.as_deref(), Some("p-1" | "p-2")));
        }
    }

    #[test]
    fn rotation_cycles_all_cached_photos_and_respects_interval() {
        let mut manifest = CacheManifest::default();
        assert!(!manifest.should_rotate(10_000, 3));
        manifest.upsert(sample_cached("p-1", "2026-12-01"));
        // Single item does not rotate.
        assert!(!manifest.should_rotate(10_000, 3));

        manifest.upsert(sample_cached("p-2", "2026-12-02"));
        manifest.upsert(sample_cached("p-3", "2026-12-03"));
        assert!(!manifest.should_rotate(10_000, 0));
        assert!(manifest.should_rotate(20_000, 3));

        // Sorted newest-first: p-3, p-2, p-1.
        assert_eq!(manifest.next_rotation_photo_id().as_deref(), Some("p-3"));
        manifest.active_id = Some(String::from("p-3"));
        assert_eq!(manifest.next_rotation_photo_id().as_deref(), Some("p-2"));
        manifest.active_id = Some(String::from("p-1"));
        assert_eq!(manifest.next_rotation_photo_id().as_deref(), Some("p-3"));

        manifest.last_rotated_epoch_secs = Some(20_000);
        assert!(!manifest.should_rotate(20_000 + 3_500, 3));
        assert!(manifest.should_rotate(20_000 + 3 * 3_600, 3));
    }

    #[test]
    fn favorites_toggle_on_and_off() {
        let mut manifest = CacheManifest::default();
        assert!(manifest.toggle_favorite("a"));
        assert!(manifest.is_favorite("a"));
        assert!(!manifest.toggle_favorite("a"));
        assert!(!manifest.is_favorite("a"));
        assert!(manifest.favorite_ids.is_empty());
    }

    #[test]
    fn upsert_replaces_the_same_photo_and_keeps_newest_first() {
        let mut manifest = CacheManifest::default();
        manifest.upsert(sample_cached("old", "2026-12-01"));
        manifest.upsert(sample_cached("new", "2026-12-10"));
        manifest.upsert(sample_cached("mid", "2026-12-05"));
        let mut changed = sample_cached("mid", "2026-12-05");
        changed.entry.title = String::from("Renamed");
        manifest.upsert(changed);
        let ids: Vec<&str> = manifest.items.iter().map(|i| i.entry.id.as_str()).collect();
        assert_eq!(ids, ["new", "mid", "old"]);
        assert_eq!(manifest.items[1].entry.title, "Renamed");
    }

    #[test]
    fn active_photo_and_same_photo_lookup() {
        let mut manifest = CacheManifest::default();
        manifest.upsert(sample_cached("a", "2026-12-01"));
        assert!(manifest.active_photo().is_none());
        manifest.active_id = Some(String::from("a"));
        assert_eq!(
            manifest.active_photo().map(|p| p.entry.id.as_str()),
            Some("a")
        );
        manifest.active_id = Some(String::from("gone"));
        assert!(
            manifest.active_photo().is_none(),
            "a missing photo is not active"
        );

        let same = sample_cached("a", "2026-12-01").entry;
        assert!(manifest.find_by_canonical_key(&same).is_some());
        let other = sample_cached("b", "2026-12-02").entry;
        assert!(manifest.find_by_canonical_key(&other).is_none());
    }

    #[test]
    fn success_clears_backoff_and_backoff_never_exceeds_six_hours() {
        let mut manifest = CacheManifest::default();
        manifest.upsert(sample_cached("a", "2026-12-01"));
        for _ in 0..20 {
            manifest.record_attempt_failure(1_000);
        }
        assert_eq!(manifest.consecutive_failures, 20);
        assert!(
            manifest
                .should_skip_update(1_000 + MAX_BACKOFF_SECS - 1, "2026-12-02", false)
                .is_some()
        );
        assert!(
            manifest
                .should_skip_update(1_000 + MAX_BACKOFF_SECS, "2026-12-02", false)
                .is_none()
        );
        assert!(
            manifest
                .should_skip_update(1_001, "2026-12-02", true)
                .is_none(),
            "force always runs"
        );

        manifest.record_attempt_success(50_000, "2026-12-02");
        assert_eq!(manifest.consecutive_failures, 0);
        assert_eq!(manifest.last_success_date.as_deref(), Some("2026-12-02"));
        assert!(
            manifest
                .should_skip_update(50_100, "2026-12-02", false)
                .is_some()
        );
        assert!(
            manifest
                .should_skip_update(50_100, "2026-12-03", false)
                .is_some(),
            "15 minutes still apply"
        );
        assert!(
            manifest
                .should_skip_update(50_000 + MIN_RECHECK_SECS, "2026-12-03", false)
                .is_none()
        );
    }

    #[test]
    fn first_run_after_an_upgrade_or_new_markets_fetches_right_away() {
        let scope = "0.5.3;bing,wikimedia,nasa;en-US,en-GB";
        // An older Wally checked today and kept one photo, and wrote no fetch scope.
        let mut manifest = CacheManifest::default();
        manifest.upsert(sample_cached("horses", "2026-12-12"));
        manifest.record_attempt_success(10_000, "2026-12-12");
        assert!(
            manifest
                .should_skip_update(10_060, "2026-12-12", false)
                .is_some(),
            "the old rule waits six hours"
        );
        assert!(
            manifest
                .should_skip_update_for_scope(10_060, "2026-12-12", false, scope)
                .is_none(),
            "the new version fetches every market straight away"
        );

        // Once a complete update fetched this scope, the usual debounce is back.
        manifest.record_attempt_success(10_100, "2026-12-12");
        manifest.record_fetch_scope(Some(scope));
        assert!(
            manifest
                .should_skip_update_for_scope(10_200, "2026-12-12", false, scope)
                .is_some()
        );

        // More markets or sources mean a new scope, so it fetches again.
        let wider = "0.5.3;bing,wikimedia,nasa;en-US,en-GB,de-DE";
        assert!(
            manifest
                .should_skip_update_for_scope(10_200, "2026-12-12", false, wider)
                .is_none()
        );

        // Downloads that ran out of time leave no scope, so the next run carries on.
        manifest.record_fetch_scope(None);
        assert!(
            manifest
                .should_skip_update_for_scope(10_300, "2026-12-12", false, scope)
                .is_none()
        );

        // A failing network still backs off, even with a new scope.
        manifest.record_attempt_failure(10_400);
        assert_eq!(
            manifest.should_skip_update_for_scope(10_500, "2026-12-12", false, wider),
            Some("backing off after recent network failure")
        );
    }

    #[test]
    fn empty_library_never_skips_or_rotates() {
        let mut manifest = CacheManifest::default();
        manifest.record_attempt_failure(1_000);
        assert!(
            manifest
                .should_skip_update(1_001, "2026-12-02", false)
                .is_none()
        );
        assert!(!manifest.should_rotate(u64::MAX, 1));
        assert!(manifest.next_rotation_photo_id().is_none());
        manifest.upsert(sample_cached("only", "2026-12-01"));
        manifest.active_id = Some(String::from("only"));
        assert!(
            !manifest.should_rotate(u64::MAX, 1),
            "one photo has nothing to rotate to"
        );
        assert!(manifest.next_rotation_photo_id().is_none());
    }

    #[test]
    fn manifest_survives_a_save_and_load_and_reads_old_files() {
        let mut manifest = CacheManifest::default();
        manifest.upsert(sample_cached("a", "2026-12-01"));
        manifest.toggle_favorite("a");
        manifest.active_id = Some(String::from("a"));
        let json = serde_json::to_string(&manifest).expect("save");
        let back: CacheManifest = serde_json::from_str(&json).expect("load");
        assert_eq!(back, manifest);
        let old: CacheManifest = serde_json::from_str(r#"{"active_id":"x"}"#).expect("old file");
        assert_eq!(old.active_id.as_deref(), Some("x"));
        assert!(old.items.is_empty() && old.favorite_ids.is_empty());
    }

    #[test]
    fn hidden_photos_leave_the_library_and_come_back_when_unhidden() {
        let penguin = |id: &str, date: &str, market: &str| {
            let mut item = sample_cached(id, date);
            item.entry.image_url = format!(
                "https://www.bing.com/th?id=OHR.EmperorAntarctica_{market}6872270978_1920x1080.jpg"
            );
            item
        };
        let mut manifest = CacheManifest::default();
        manifest.upsert(sample_cached("c", "2026-12-03"));
        manifest.upsert(penguin("b-us", "2026-12-02", "EN-US"));
        manifest.upsert(penguin("b-in", "2026-12-01", "EN-IN"));
        manifest.upsert(sample_cached("a", "2026-11-30"));
        manifest.active_id = Some(String::from("b-us"));
        manifest.pinned_id = Some(String::from("b-us"));
        manifest.pin_state = PinState::Pinned;
        manifest.favorite_ids = vec![String::from("b-in"), String::from("a")];

        assert!(manifest.hide("b-us"));
        // Both markets' copies of the penguin go, with their favorite, pin and wallpaper role.
        let ids: Vec<&str> = manifest.items.iter().map(|i| i.entry.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "a"]);
        assert_eq!(manifest.hidden.len(), 2);
        assert_eq!(manifest.favorite_ids, vec![String::from("a")]);
        assert_eq!(manifest.pin_state, PinState::Auto);
        assert_eq!(manifest.pinned_id, None);
        assert_eq!(manifest.active_id, None);
        // Any copy of it, from any market, counts as hidden.
        assert!(manifest.is_hidden(&penguin("b-jp", "2026-12-02", "JA-JP").entry));
        assert!(!manifest.is_hidden(&sample_cached("c", "2026-12-03").entry));
        // Rotation, lookups and pruning never see it.
        assert_eq!(
            manifest.find_by_canonical_key(&penguin("x", "2026-12-02", "EN-GB").entry),
            None
        );
        assert!(
            manifest
                .plan_prune(1)
                .files_to_delete
                .iter()
                .all(|f| !f.contains("b-"))
        );
        assert!(!manifest.hide("b-us"), "already hidden");
        assert!(!manifest.hide("missing"));

        assert!(manifest.unhide("b-in"));
        let ids: Vec<&str> = manifest.items.iter().map(|i| i.entry.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "b-us", "b-in", "a"]);
        assert!(manifest.hidden.is_empty());
        assert!(!manifest.unhide("b-in"));
    }

    #[test]
    fn rotation_skips_hidden_photos() {
        let mut manifest = CacheManifest::default();
        for (id, date) in [
            ("c", "2026-12-03"),
            ("b", "2026-12-02"),
            ("a", "2026-12-01"),
        ] {
            manifest.upsert(sample_cached(id, date));
        }
        manifest.active_id = Some(String::from("c"));
        manifest.hide("b");
        assert_eq!(manifest.next_rotation_photo_id().as_deref(), Some("a"));
    }

    #[test]
    fn photos_from_the_users_folders_are_never_pruned_or_deleted() {
        let mut manifest = CacheManifest::default();
        let mut folder_photo = sample_cached("folder_1", "2026-11-01");
        folder_photo.entry.source = PhotoSourceId::Folder;
        folder_photo.full_path = String::from("/home/me/Pictures/beach.jpg");
        manifest.upsert(folder_photo);
        for (id, date) in [
            ("c", "2026-12-03"),
            ("b", "2026-12-02"),
            ("a", "2026-12-01"),
        ] {
            manifest.upsert(sample_cached(id, date));
        }
        let plan = manifest.plan_prune(1);
        assert_eq!(plan.evicted_ids, vec!["b", "a"]);
        assert!(plan.files_to_delete.iter().all(|f| !f.contains("Pictures")));
        assert!(manifest.plan_deduplicate().evicted_ids.is_empty());
    }
}
