//! Local %LOCALAPPDATA%\wally persistence with atomic file writes.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use directories::ProjectDirs;
use thiserror::Error;
use wally_core::{CacheManifest, Settings, VersionCheck};

/// Errors produced while reading or writing local Wally storage.
#[derive(Debug, Error)]
pub enum StorageError {
    /// Could not resolve the user's local app-data folder.
    #[error("unable to locate local app data directory")]
    NoDataDir,

    /// Filesystem I/O failure.
    #[error("filesystem error: {0}")]
    Io(#[from] io::Error),

    /// JSON parse or serialization failure.
    #[error("json serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Manages `%LOCALAPPDATA%\wally\` paths (`settings.json`, `metadata.json`, `cache/`).
#[derive(Debug, Clone)]
pub struct AppStorage {
    root: PathBuf,
}

impl AppStorage {
    /// Resolves the default user-scoped app-data directory.
    ///
    /// # Errors
    /// Returns [`StorageError::NoDataDir`] if the OS provides no local data path.
    pub fn open_default() -> Result<Self, StorageError> {
        let dirs = ProjectDirs::from("", "", "wally").ok_or(StorageError::NoDataDir)?;
        Ok(Self {
            root: dirs.data_local_dir().to_path_buf(),
        })
    }

    /// Creates a storage instance rooted at a custom directory (useful in tests).
    #[cfg(test)]
    #[must_use]
    pub fn from_root(root: PathBuf) -> Self {
        Self { root }
    }

    /// Resolves a relative path inside the Wally data directory.
    #[must_use]
    pub fn resolve(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    /// Loads `settings.json`, returning defaults when the file does not exist yet.
    ///
    /// A damaged file is moved aside (see [`Self::load_settings_checked`]) and defaults are used.
    ///
    /// # Errors
    /// Returns [`StorageError`] if an existing file cannot be read.
    pub fn load_settings(&self) -> Result<Settings, StorageError> {
        self.load_settings_checked().map(|(settings, _)| settings)
    }

    /// Loads `settings.json` and also returns the backup path when a damaged file was recovered.
    ///
    /// # Errors
    /// Returns [`StorageError`] if an existing file cannot be read or moved aside.
    pub fn load_settings_checked(&self) -> Result<(Settings, Option<PathBuf>), StorageError> {
        self.load_json_or_recover("settings.json")
    }

    /// Atomically writes `settings.json`.
    ///
    /// # Errors
    /// Returns [`StorageError`] on serialization or write failure.
    pub fn save_settings(&self, settings: &Settings) -> Result<(), StorageError> {
        let bytes = serde_json::to_vec_pretty(settings)?;
        atomic_write(&self.resolve("settings.json"), &bytes)?;
        Ok(())
    }

    /// Loads `metadata.json`, returning an empty manifest when absent.
    ///
    /// A damaged file is moved aside and an empty manifest is used; the next update rebuilds
    /// the library from photos still on disk.
    ///
    /// # Errors
    /// Returns [`StorageError`] if an existing file cannot be read.
    pub fn load_manifest(&self) -> Result<CacheManifest, StorageError> {
        self.load_manifest_checked().map(|(manifest, _)| manifest)
    }

    /// Loads `metadata.json` and also returns the backup path when a damaged file was recovered.
    ///
    /// # Errors
    /// Returns [`StorageError`] if an existing file cannot be read or moved aside.
    pub fn load_manifest_checked(&self) -> Result<(CacheManifest, Option<PathBuf>), StorageError> {
        self.load_json_or_recover("metadata.json")
    }

    /// Reads a JSON file under app data. When it exists but cannot be parsed (for example
    /// after a crash or disk error), it is renamed to `<name>.corrupt-<unix-secs>` so nothing
    /// is lost, and `T::default()` is returned together with the backup path.
    fn load_json_or_recover<T>(&self, name: &str) -> Result<(T, Option<PathBuf>), StorageError>
    where
        T: serde::de::DeserializeOwned + Default,
    {
        let path = self.resolve(name);
        if !path.exists() {
            return Ok((T::default(), None));
        }
        let bytes = fs::read(&path)?;
        let parsed = std::str::from_utf8(&bytes)
            .ok()
            .and_then(|text| serde_json::from_str::<T>(text).ok());
        if let Some(value) = parsed {
            return Ok((value, None));
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let backup = path.with_file_name(format!("{name}.corrupt-{stamp}"));
        fs::rename(&path, &backup)?;
        eprintln!(
            "wally: {name} was damaged and has been reset; the old file was kept at {}",
            backup.display()
        );
        Ok((T::default(), Some(backup)))
    }

    /// Atomically writes `metadata.json`.
    ///
    /// # Errors
    /// Returns [`StorageError`] on serialization or write failure.
    pub fn save_manifest(&self, manifest: &CacheManifest) -> Result<(), StorageError> {
        let bytes = serde_json::to_vec_pretty(manifest)?;
        atomic_write(&self.resolve("metadata.json"), &bytes)?;
        Ok(())
    }

    /// Loads `version-check.json` (what Wally knows about newer versions). A missing or
    /// damaged file just means "never checked".
    #[must_use]
    pub fn load_version_check(&self) -> VersionCheck {
        fs::read(self.resolve("version-check.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Atomically writes `version-check.json`.
    ///
    /// # Errors
    /// Returns [`StorageError`] on serialization or write failure.
    pub fn save_version_check(&self, check: &VersionCheck) -> Result<(), StorageError> {
        let bytes = serde_json::to_vec_pretty(check)?;
        atomic_write(&self.resolve("version-check.json"), &bytes)?;
        Ok(())
    }

    /// Atomically writes arbitrary asset bytes to a relative path under app data.
    ///
    /// # Errors
    /// Returns [`StorageError`] if directory creation or atomic write fails.
    pub fn write_asset(&self, relative: &str, bytes: &[u8]) -> Result<PathBuf, StorageError> {
        let dest = self.resolve(relative);
        atomic_write(&dest, bytes)?;
        Ok(dest)
    }

    /// Deletes a relative path if present without failing on missing files.
    ///
    /// Only paths inside the data folder are removed: an absolute path or one with `..` (for
    /// example a photo in the user's own folder) is never touched.
    pub fn remove_if_exists(&self, relative: &str) {
        let rel = Path::new(relative);
        if rel.is_absolute()
            || rel.has_root()
            || rel
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return;
        }
        let path = self.resolve(relative);
        if path.exists() {
            let _ = fs::remove_file(path);
        }
    }
}

fn atomic_write(target: &Path, bytes: &[u8]) -> Result<(), io::Error> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_name = format!(
        "{}.tmp.{}",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("wally"),
        std::process::id()
    );
    let tmp_path = target.with_file_name(tmp_name);
    fs::write(&tmp_path, bytes)?;
    fs::rename(&tmp_path, target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_settings_and_manifest_atomically() {
        let temp_root = std::env::temp_dir().join(format!("wally-storage-{}", std::process::id()));
        let storage = AppStorage::from_root(temp_root.clone());

        let settings = Settings {
            background_tray_mode: true,
            retention_days: 14,
            ..Settings::default()
        };
        storage
            .save_settings(&settings)
            .expect("settings should save");
        let loaded = storage.load_settings().expect("settings should reload");
        assert_eq!(loaded, settings);

        let manifest = CacheManifest::default();
        storage
            .save_manifest(&manifest)
            .expect("manifest should save");
        let reloaded = storage.load_manifest().expect("manifest should reload");
        assert_eq!(reloaded, manifest);

        let _ = fs::remove_dir_all(temp_root);
    }

    fn temp_storage(tag: &str) -> (AppStorage, PathBuf) {
        let root = std::env::temp_dir().join(format!("wally-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("create temp root");
        (AppStorage::from_root(root.clone()), root)
    }

    #[test]
    fn damaged_settings_are_backed_up_and_reset_to_defaults() {
        let (storage, root) = temp_storage("bad-settings");
        fs::write(root.join("settings.json"), b"{ not json").expect("write damaged file");

        let (settings, backup) = storage.load_settings_checked().expect("recovers");
        assert_eq!(settings, Settings::default());
        let backup = backup.expect("backup path reported");
        assert_eq!(fs::read(&backup).expect("backup kept"), b"{ not json");
        assert!(!root.join("settings.json").exists());

        // A second load is clean: nothing left to recover.
        let (_, second) = storage.load_settings_checked().expect("loads defaults");
        assert!(second.is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn damaged_manifest_is_backed_up_and_reset_to_empty() {
        let (storage, root) = temp_storage("bad-manifest");
        fs::write(root.join("metadata.json"), [0xff, 0xfe, 0x00]).expect("write damaged file");

        let manifest = storage.load_manifest().expect("plain load also recovers");
        assert!(manifest.items.is_empty());
        let backups = fs::read_dir(&root)
            .expect("list root")
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("metadata.json.corrupt-")
            })
            .count();
        assert_eq!(backups, 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn version_check_round_trips_and_survives_damage() {
        let (storage, root) = temp_storage("version-check");
        assert_eq!(storage.load_version_check(), VersionCheck::default());
        let mut check = VersionCheck::default();
        check.record(42, wally_core::Version::parse("0.9.0"));
        storage.save_version_check(&check).unwrap();
        assert_eq!(storage.load_version_check(), check);
        fs::write(root.join("version-check.json"), b"{broken").unwrap();
        assert_eq!(storage.load_version_check(), VersionCheck::default());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn valid_files_load_without_creating_backups() {
        let (storage, root) = temp_storage("good-files");
        storage.save_settings(&Settings::default()).expect("save");
        let (_, backup) = storage.load_settings_checked().expect("load");
        assert!(backup.is_none());
        let (_, backup) = storage
            .load_manifest_checked()
            .expect("load missing manifest");
        assert!(backup.is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn removing_never_reaches_outside_the_data_folder() {
        let base = std::env::temp_dir().join(format!("wally-store-outside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("data");
        fs::create_dir_all(&root).expect("create root");
        let outside = base.join("my-photo.jpg");
        fs::write(&outside, b"mine").expect("write photo");
        let storage = AppStorage::from_root(root.clone());

        storage.remove_if_exists(&outside.to_string_lossy());
        storage.remove_if_exists("../my-photo.jpg");
        assert!(
            outside.exists(),
            "a photo outside the data folder is never removed"
        );

        fs::create_dir_all(root.join("cache")).expect("cache dir");
        fs::write(root.join("cache/a.jpg"), b"x").expect("write cache file");
        storage.remove_if_exists("cache/a.jpg");
        assert!(!root.join("cache/a.jpg").exists());
        let _ = fs::remove_dir_all(base);
    }
}
