//! Non-Windows placeholder backends (macOS & Linux implementation roadmap).

use std::path::{Path, PathBuf};

use wally_core::FitMode;

use crate::{
    LockScreenSetter, PlatformError, SingleInstanceGuard, TaskScheduler, WakeSignal,
    WallpaperBackend,
};

#[derive(Debug, Default)]
pub struct StubWallpaperBackend;

impl WallpaperBackend for StubWallpaperBackend {
    fn set_wallpaper(&self, _image_path: &Path, _fit_mode: FitMode) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "wallpaper setting is currently implemented for Windows only (macOS/Linux planned for v0.5)",
        ))
    }

    fn largest_monitor_dimensions(&self) -> Result<(u32, u32), PlatformError> {
        Ok((1920, 1080))
    }
}

#[derive(Debug, Default)]
pub struct StubLockScreenSetter;

impl LockScreenSetter for StubLockScreenSetter {
    fn set_lock_screen(&self, _image_path: &Path) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "lock screen updates are currently implemented for Windows only",
        ))
    }
}

#[derive(Debug, Default)]
pub struct StubTaskScheduler;

impl TaskScheduler for StubTaskScheduler {
    fn sync_schedule(
        &self,
        _enabled: bool,
        _exe_path: &Path,
        _rotation_hours: u32,
    ) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "background schedule registration is currently implemented for Windows only",
        ))
    }

    fn is_installed(&self) -> Result<bool, PlatformError> {
        Ok(false)
    }
}

struct StubGuard;

impl SingleInstanceGuard for StubGuard {}

pub(crate) fn acquire_stub_lock(
    _name: &str,
) -> Result<Option<Box<dyn SingleInstanceGuard>>, PlatformError> {
    Ok(Some(Box::new(StubGuard)))
}

struct StubWakeSignal;

impl WakeSignal for StubWakeSignal {
    fn wait_for_wake(&self) -> bool {
        std::thread::park();
        false
    }
}

pub(crate) fn create_stub_wake_listener(_name: &str) -> Result<Box<dyn WakeSignal>, PlatformError> {
    Ok(Box::new(StubWakeSignal))
}

pub(crate) fn signal_stub_wake(_name: &str) -> Result<bool, PlatformError> {
    Ok(false)
}

pub(crate) const fn stub_uses_dark_theme() -> bool {
    false
}

pub(crate) fn open_stub_url(_url: &str) -> Result<(), PlatformError> {
    Err(PlatformError::Unsupported(
        "external browser launch is not implemented for this platform",
    ))
}

pub(crate) fn pick_stub_image_files() -> Result<Vec<PathBuf>, PlatformError> {
    Ok(Vec::new())
}
