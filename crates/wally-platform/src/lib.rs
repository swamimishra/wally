//! OS integration traits and platform backends for Wally.

use std::path::{Path, PathBuf};

use thiserror::Error;
use wally_core::FitMode;

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(windows, unix)))]
mod stub;
#[cfg(unix)]
mod templates;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

/// Errors surfaced by OS wallpaper, lock screen, scheduler, or concurrency adapters.
#[derive(Debug, Error)]
pub enum PlatformError {
    /// Target OS or architecture does not support this operation.
    #[error("unsupported platform: {0}")]
    Unsupported(&'static str),

    /// OS API, WinRT, or COM call failed.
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

/// Abstracts OS lock-screen image updates.
pub trait LockScreenSetter {
    /// Applies `image_path` as the user's lock screen image.
    ///
    /// # Errors
    /// Returns [`PlatformError`] if the OS blocks or rejects the update.
    fn set_lock_screen(&self, image_path: &Path) -> Result<(), PlatformError>;
}

/// Abstracts per-user background schedule registration (`wally --update`).
pub trait TaskScheduler {
    /// Installs/updates or removes the per-user automatic background schedule.
    ///
    /// When `rotation_hours > 0`, registers an intra-day repetition interval (`PT{h}H`).
    ///
    /// # Errors
    /// Returns [`PlatformError`] if task registration or removal fails.
    fn sync_schedule(
        &self,
        enabled: bool,
        exe_path: &Path,
        rotation_hours: u32,
    ) -> Result<(), PlatformError>;

    /// Returns whether the background schedule is currently registered.
    ///
    /// # Errors
    /// Returns [`PlatformError`] if querying the scheduler fails.
    fn is_installed(&self) -> Result<bool, PlatformError>;
}

/// RAII guard preventing overlapping background runs.
pub trait SingleInstanceGuard {}

/// Cross-process wake listener signaled when a second GUI launch asks to restore focus.
pub trait WakeSignal: Send {
    /// Blocks until signaled (`true`) or closed/unrecoverable (`false`).
    fn wait_for_wake(&self) -> bool;
}

/// Creates a named cross-process wake listener.
///
/// # Errors
/// Returns [`PlatformError`] if creating the OS event primitive fails.
pub fn create_wake_listener(name: &str) -> Result<Box<dyn WakeSignal>, PlatformError> {
    #[cfg(windows)]
    {
        windows::create_event_listener(name)
    }
    #[cfg(unix)]
    {
        unix::create_socket_listener(name)
    }
    #[cfg(not(any(windows, unix)))]
    {
        stub::create_stub_wake_listener(name)
    }
}

/// Signals an existing GUI instance listening on `name` to restore and focus its window.
///
/// # Errors
/// Returns [`PlatformError`] if signaling fails.
pub fn signal_wake(name: &str) -> Result<bool, PlatformError> {
    #[cfg(windows)]
    {
        windows::signal_named_event(name)
    }
    #[cfg(unix)]
    {
        unix::signal_socket(name)
    }
    #[cfg(not(any(windows, unix)))]
    {
        stub::signal_stub_wake(name)
    }
}

/// Creates the active OS [`WallpaperBackend`].
///
/// # Errors
/// Returns [`PlatformError`] if the backend cannot be initialized.
pub fn default_wallpaper_backend() -> Result<Box<dyn WallpaperBackend>, PlatformError> {
    #[cfg(windows)]
    {
        Ok(Box::new(windows::WindowsWallpaperBackend::new()))
    }
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(macos::MacWallpaperBackend))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Ok(Box::new(linux::LinuxWallpaperBackend))
    }
    #[cfg(not(any(windows, unix)))]
    {
        Ok(Box::new(stub::StubWallpaperBackend))
    }
}

/// Creates the active OS [`LockScreenSetter`].
#[must_use]
pub fn default_lock_screen_setter() -> Box<dyn LockScreenSetter> {
    #[cfg(windows)]
    {
        Box::new(windows::WindowsLockScreenSetter)
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::MacLockScreenSetter)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Box::new(linux::LinuxLockScreenSetter)
    }
    #[cfg(not(any(windows, unix)))]
    {
        Box::new(stub::StubLockScreenSetter)
    }
}

/// Creates the active OS [`TaskScheduler`].
#[must_use]
pub fn default_task_scheduler() -> Box<dyn TaskScheduler> {
    #[cfg(windows)]
    {
        Box::new(windows::WindowsTaskScheduler)
    }
    #[cfg(target_os = "macos")]
    {
        Box::new(macos::LaunchdTaskScheduler)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Box::new(linux::SystemdTaskScheduler)
    }
    #[cfg(not(any(windows, unix)))]
    {
        Box::new(stub::StubTaskScheduler)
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
    #[cfg(windows)]
    {
        windows::acquire_named_mutex(name)
    }
    #[cfg(unix)]
    {
        unix::acquire_file_lock(name)
    }
    #[cfg(not(any(windows, unix)))]
    {
        stub::acquire_stub_lock(name)
    }
}

/// Returns `true` when the OS is configured to use dark mode for applications.
#[must_use]
pub fn system_uses_dark_theme() -> bool {
    #[cfg(windows)]
    {
        windows::apps_use_dark_theme()
    }
    #[cfg(target_os = "macos")]
    {
        macos::uses_dark_theme()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::uses_dark_theme()
    }
    #[cfg(not(any(windows, unix)))]
    {
        stub::stub_uses_dark_theme()
    }
}

/// Opens an `http://` or `https://` URL in the user's default browser.
///
/// # Errors
/// Returns [`PlatformError`] if the URL scheme is rejected or the OS refuses to open it.
pub fn open_external_url(url: &str) -> Result<(), PlatformError> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(PlatformError::InvalidPath(String::from(
            "only http/https URLs can be opened externally",
        )));
    }
    #[cfg(windows)]
    {
        windows::open_url(url)
    }
    #[cfg(target_os = "macos")]
    {
        macos::open_url(url)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::open_url(url)
    }
    #[cfg(not(any(windows, unix)))]
    {
        stub::open_stub_url(url)
    }
}

/// Shows the OS folder picker, for choosing a folder of the user's own photos.
///
/// Returns `None` if the user cancels the dialog.
///
/// # Errors
/// Returns [`PlatformError`] if the dialog fails to open.
pub fn pick_folder() -> Result<Option<PathBuf>, PlatformError> {
    #[cfg(windows)]
    {
        windows::pick_folder_dialog()
    }
    #[cfg(target_os = "macos")]
    {
        macos::pick_folder()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::pick_folder()
    }
    #[cfg(not(any(windows, unix)))]
    {
        Ok(None)
    }
}

/// Shows the OS multi-file picker filtered to image files (`*.jpg`, `*.jpeg`, `*.png`).
///
/// Returns an empty list if the user cancels the dialog.
///
/// # Errors
/// Returns [`PlatformError`] if the file dialog fails to initialize.
pub fn pick_image_files() -> Result<Vec<PathBuf>, PlatformError> {
    #[cfg(windows)]
    {
        windows::pick_image_files_dialog()
    }
    #[cfg(target_os = "macos")]
    {
        macos::pick_image_files()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        linux::pick_image_files()
    }
    #[cfg(not(any(windows, unix)))]
    {
        stub::pick_stub_image_files()
    }
}
