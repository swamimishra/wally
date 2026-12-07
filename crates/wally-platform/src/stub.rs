//! Non-Windows placeholder backends (macOS & Linux implementation roadmap).

use std::path::Path;

use wally_core::FitMode;

use crate::{PlatformError, SingleInstanceGuard, WallpaperBackend};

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

struct StubGuard;

impl SingleInstanceGuard for StubGuard {}

pub(crate) fn acquire_stub_lock(
    _name: &str,
) -> Result<Option<Box<dyn SingleInstanceGuard>>, PlatformError> {
    Ok(Some(Box::new(StubGuard)))
}
