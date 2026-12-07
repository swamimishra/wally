//! Windows COM (`IDesktopWallpaper`) and Win32 mutex implementations.

use std::path::Path;

use wally_core::FitMode;
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, RPC_E_CHANGED_MODE},
        System::{
            Com::{
                CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            Threading::CreateMutexW,
        },
        UI::Shell::{
            DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN,
            DWPOS_STRETCH, DWPOS_TILE, DesktopWallpaper, IDesktopWallpaper,
        },
    },
    core::HSTRING,
};

use crate::{PlatformError, SingleInstanceGuard, WallpaperBackend};

/// Windows wallpaper adapter backed by `IDesktopWallpaper`.
#[derive(Debug, Default)]
pub struct WindowsWallpaperBackend;

impl WindowsWallpaperBackend {
    /// Creates a new Windows COM wallpaper adapter.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

struct ComApartmentGuard {
    should_uninitialize: bool,
}

impl ComApartmentGuard {
    fn initialize() -> Result<Self, PlatformError> {
        // SAFETY: `CoInitializeEx` initializes COM for the calling thread; `None` is reserved.
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if hr.is_ok() {
            Ok(Self {
                should_uninitialize: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            // Caller thread already initialized COM in another mode (e.g. winit/UI thread).
            Ok(Self {
                should_uninitialize: false,
            })
        } else {
            Err(PlatformError::Api(format!("CoInitializeEx failed: {hr:?}")))
        }
    }
}

impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninitialize {
            // SAFETY: Matches a successful `CoInitializeEx` call on this same thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn create_desktop_wallpaper() -> Result<(ComApartmentGuard, IDesktopWallpaper), PlatformError> {
    let com = ComApartmentGuard::initialize()?;
    // SAFETY: `DesktopWallpaper` is the registered shell coclass implementing `IDesktopWallpaper`.
    let wallpaper: IDesktopWallpaper =
        unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
            .map_err(|err| PlatformError::Api(format!("CoCreateInstance failed: {err}")))?;
    Ok((com, wallpaper))
}

const fn to_dw_position(fit_mode: FitMode) -> DESKTOP_WALLPAPER_POSITION {
    match fit_mode {
        FitMode::Fill => DWPOS_FILL,
        FitMode::Fit => DWPOS_FIT,
        FitMode::Stretch => DWPOS_STRETCH,
        FitMode::Tile => DWPOS_TILE,
        FitMode::Center => DWPOS_CENTER,
        FitMode::Span => DWPOS_SPAN,
    }
}

impl WallpaperBackend for WindowsWallpaperBackend {
    fn set_wallpaper(&self, image_path: &Path, fit_mode: FitMode) -> Result<(), PlatformError> {
        let abs = image_path
            .canonicalize()
            .map_err(|err| PlatformError::InvalidPath(err.to_string()))?;
        let raw_str = abs
            .to_str()
            .ok_or_else(|| PlatformError::InvalidPath(String::from("path is not valid UTF-8")))?;
        // Strip extended-length `\\?\` prefix because `IDesktopWallpaper` prefers standard Win32 paths.
        let clean_str = raw_str.strip_prefix(r"\\?\").unwrap_or(raw_str);
        let h_path = HSTRING::from(clean_str);

        let (_com, wallpaper) = create_desktop_wallpaper()?;
        // SAFETY: `wallpaper` is a valid COM interface pointer and `h_path` stays alive for the call.
        unsafe {
            wallpaper
                .SetPosition(to_dw_position(fit_mode))
                .map_err(|err| PlatformError::Api(format!("SetPosition failed: {err}")))?;
            wallpaper
                .SetWallpaper(None, &h_path)
                .map_err(|err| PlatformError::Api(format!("SetWallpaper failed: {err}")))?;
        }
        Ok(())
    }

    fn largest_monitor_dimensions(&self) -> Result<(u32, u32), PlatformError> {
        let (_com, wallpaper) = create_desktop_wallpaper()?;
        // SAFETY: Valid COM interface pointer; returned `PWSTR` is freed by `windows` or local scope.
        let count = unsafe { wallpaper.GetMonitorDevicePathCount() }.map_err(|err| {
            PlatformError::Api(format!("GetMonitorDevicePathCount failed: {err}"))
        })?;

        let mut best: (u32, u32) = (1920, 1080);
        let mut best_area: u64 = 0;

        for idx in 0..count {
            // SAFETY: `idx` is bounded by `GetMonitorDevicePathCount()`.
            let Ok(monitor_id) = (unsafe { wallpaper.GetMonitorDevicePathAt(idx) }) else {
                continue;
            };
            // SAFETY: `monitor_id` is a valid monitor device path from `GetMonitorDevicePathAt`.
            let Ok(rect) = (unsafe { wallpaper.GetMonitorRECT(monitor_id) }) else {
                continue;
            };
            let w = rect.right.saturating_sub(rect.left).max(0) as u32;
            let h = rect.bottom.saturating_sub(rect.top).max(0) as u32;
            let area = u64::from(w) * u64::from(h);
            if area > best_area && w > 0 && h > 0 {
                best = (w, h);
                best_area = area;
            }
        }

        Ok(best)
    }
}

struct WindowsMutexGuard(HANDLE);

impl SingleInstanceGuard for WindowsMutexGuard {}

impl Drop for WindowsMutexGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was created by `CreateMutexW` and is owned exclusively by this guard.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

pub(crate) fn acquire_named_mutex(
    name: &str,
) -> Result<Option<Box<dyn SingleInstanceGuard>>, PlatformError> {
    let h_name = HSTRING::from(name);
    // SAFETY: Creates or opens a named per-session mutex; `None` uses default security descriptor.
    let handle = unsafe { CreateMutexW(None, false, &h_name) }
        .map_err(|err| PlatformError::Api(format!("CreateMutexW failed: {err}")))?;

    // SAFETY: `GetLastError` reads the thread-local Win32 error set immediately by `CreateMutexW`.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // SAFETY: We do not take ownership when the mutex already exists; close our duplicate handle.
        let _ = unsafe { CloseHandle(handle) };
        return Ok(None);
    }

    Ok(Some(Box::new(WindowsMutexGuard(handle))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_mutex_blocks_duplicate_acquisition_until_dropped() {
        let lock_name = format!("Local\\wally-test-mutex-{}", std::process::id());
        let first = acquire_named_mutex(&lock_name).expect("first lock should succeed");
        assert!(first.is_some());

        let second = acquire_named_mutex(&lock_name).expect("second lock check should succeed");
        assert!(second.is_none());

        drop(first);
        let third = acquire_named_mutex(&lock_name).expect("re-acquire after drop should succeed");
        assert!(third.is_some());
    }
}
