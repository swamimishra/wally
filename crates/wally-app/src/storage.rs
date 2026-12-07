//! Local %LOCALAPPDATA%\wally persistence with atomic file writes.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use directories::ProjectDirs;
use thiserror::Error;
use wally_core::{CacheManifest, Settings};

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
    /// # Errors
    /// Returns [`StorageError`] if an existing file cannot be read or parsed.
    pub fn load_settings(&self) -> Result<Settings, StorageError> {
        let path = self.resolve("settings.json");
        if !path.exists() {
            return Ok(Settings::default());
        }
        let text = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&text)?)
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
    /// # Errors
    /// Returns [`StorageError`] if an existing file cannot be read or parsed.
    pub fn load_manifest(&self) -> Result<CacheManifest, StorageError> {
        let path = self.resolve("metadata.json");
        if !path.exists() {
            return Ok(CacheManifest::default());
        }
        let text = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&text)?)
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
    pub fn remove_if_exists(&self, relative: &str) {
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
}
