//! Local cache manifest state, pin protections, and retention pruning logic.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::{PhotoEntry, PinState};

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
    /// Cached daily photo records ordered newest-first.
    pub items: Vec<CachedPhoto>,
}

/// Result of planning a cache retention prune.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrunePlan {
    /// IDs of records to drop from `metadata.json`.
    pub evicted_ids: Vec<String>,
    /// Relative image paths safe to delete from disk.
    pub files_to_delete: Vec<String>,
}

impl CacheManifest {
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

    /// Returns the currently active photo record, if present in the cache.
    #[must_use]
    pub fn active_photo(&self) -> Option<&CachedPhoto> {
        let id = self.active_id.as_deref()?;
        self.items.iter().find(|item| item.entry.id == id)
    }

    /// Computes which cache entries exceed `retention_days` while protecting active & pinned IDs.
    #[must_use]
    pub fn plan_prune(&self, retention_days: usize) -> PrunePlan {
        let keep_limit = retention_days.max(1);
        let mut protected: HashSet<&str> = HashSet::new();
        if let Some(active) = self.active_id.as_deref() {
            protected.insert(active);
        }
        if let Some(pinned) = self.pinned_id.as_deref() {
            protected.insert(pinned);
        }

        let mut evicted_ids = Vec::new();
        let mut files_to_delete = Vec::new();

        for (idx, item) in self.items.iter().enumerate() {
            let id = item.entry.id.as_str();
            if idx < keep_limit || protected.contains(id) {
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
}
