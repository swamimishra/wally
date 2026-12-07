//! OS integration traits and platform backends for Wally.

use std::path::Path;

use thiserror::Error;
use wally_core::FitMode;

#[cfg(not(target_os = "windows"))]
mod stub;
#[cfg(target_os = "windows")]
mod windows;

/// Errors surfaced by OS wallpaper, display, or concurrency adapters.
#[derive(Debug, Error)]
pub enum PlatformError {
    /// Target OS is not yet implemented for this operation.
    #[error("unsupported platform: {0}")]
    Unsupported(&'static str),

    /// OS API or COM call failed.
    #[error("platform call failed: {0}")]
    Api(String),

    /// Invalid filesystem path passed to an OS API.
    #[error("invalid path: {0}")]
    InvalidPath(String),
}

/// Abstracts desktop wallpaper placement and display sizing across OSes.
pub trait WallpaperBackend {
    /// Applies `image_path` across all displays using `fit_mode`.
    ///
    /// # Errors
    /// Returns [`PlatformError`] if the image path is invalid or the OS call fails.
    fn set_wallpaper(&self, image_path: &Path, fit_mode: FitMode) -> Result<(), PlatformError>;

    /// Returns `(width, height)` in pixels of the largest active monitor.
    ///
    /// # Errors
    /// Returns [`PlatformError`] if display geometry cannot be queried.
    fn largest_monitor_dimensions(&self) -> Result<(u32, u32), PlatformError>;
}

/// RAII guard preventing overlapping background runs.
pub trait SingleInstanceGuard {}

/// Creates the active OS [`WallpaperBackend`].
///
/// # Errors
/// Returns [`PlatformError`] if the backend cannot be initialized.
pub fn default_wallpaper_backend() -> Result<Box<dyn WallpaperBackend>, PlatformError> {
    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(windows::WindowsWallpaperBackend::new()))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(Box::new(stub::StubWallpaperBackend))
    }
}

/// Attempts to acquire a named per-user single-instance lock.
///
/// Returns `Ok(None)` when another instance already owns `name`.
///
/// # Errors
/// Returns [`PlatformError`] if creating the underlying OS primitive fails.
pub fn try_acquire_instance_lock(
    name: &str,
) -> Result<Option<Box<dyn SingleInstanceGuard>>, PlatformError> {
    #[cfg(target_os = "windows")]
    {
        windows::acquire_named_mutex(name)
    }
    #[cfg(not(target_os = "windows"))]
    {
        stub::acquire_stub_lock(name)
    }
}
