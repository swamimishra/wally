//! Windows COM (`IDesktopWallpaper`), WinRT (`LockScreen`), Task Scheduler, and Win32 mutexes.

use std::{
    ffi::c_void,
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

use wally_core::FitMode;
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ALREADY_EXISTS, ERROR_CANCELLED, ERROR_SUCCESS, GetLastError,
            HANDLE, RPC_E_CHANGED_MODE, WAIT_OBJECT_0,
        },
        System::{
            Com::{
                CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
            Threading::{
                CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent,
                WaitForSingleObject,
            },
        },
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL,
                DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH, DWPOS_TILE, DesktopWallpaper,
                FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog,
                IDesktopWallpaper, IFileOpenDialog, SIGDN_FILESYSPATH, ShellExecuteW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, w},
};

#[cfg(target_pointer_width = "64")]
use windows::{Storage::StorageFile, System::UserProfile::LockScreen};

use crate::{
    LockScreenSetter, PlatformError, SingleInstanceGuard, TaskScheduler, WakeSignal,
    WallpaperBackend,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TASK_NAME: &str = r"\Wally\WallyDailyUpdate";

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

/// Windows lock-screen adapter backed by WinRT `LockScreen::SetImageFileAsync`.
#[derive(Debug, Default)]
pub struct WindowsLockScreenSetter;

/// Zero-UAC per-user Windows Task Scheduler adapter (`schtasks.exe`).
#[derive(Debug, Default)]
pub struct WindowsTaskScheduler;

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

fn canonical_win32_path(image_path: &Path) -> Result<String, PlatformError> {
    let abs = image_path
        .canonicalize()
        .map_err(|err| PlatformError::InvalidPath(err.to_string()))?;
    let raw_str = abs
        .to_str()
        .ok_or_else(|| PlatformError::InvalidPath(String::from("path is not valid UTF-8")))?;
    // Strip extended-length `\\?\` prefix so Win32/WinRT shell APIs accept the path cleanly.
    Ok(raw_str.strip_prefix(r"\\?\").unwrap_or(raw_str).to_owned())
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
        // Blur arrives as a picture Wally already drew at the screen's shape.
        FitMode::Fill | FitMode::Blur => DWPOS_FILL,
        FitMode::Fit => DWPOS_FIT,
        FitMode::Stretch => DWPOS_STRETCH,
        FitMode::Tile => DWPOS_TILE,
        FitMode::Center => DWPOS_CENTER,
        FitMode::Span => DWPOS_SPAN,
    }
}

impl WallpaperBackend for WindowsWallpaperBackend {
    fn set_wallpaper(&self, image_path: &Path, fit_mode: FitMode) -> Result<(), PlatformError> {
        let clean_str = canonical_win32_path(image_path)?;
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
        // SAFETY: Valid COM interface pointer.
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

impl LockScreenSetter for WindowsLockScreenSetter {
    fn set_lock_screen(&self, image_path: &Path) -> Result<(), PlatformError> {
        #[cfg(target_pointer_width = "64")]
        {
            let _com = ComApartmentGuard::initialize()?;
            let clean_str = canonical_win32_path(image_path)?;
            let h_path = HSTRING::from(clean_str);
            let file_op = StorageFile::GetFileFromPathAsync(&h_path).map_err(|err| {
                PlatformError::Api(format!("StorageFile::GetFileFromPathAsync failed: {err}"))
            })?;
            let storage_file = file_op.join().map_err(|err| {
                PlatformError::Api(format!("StorageFile async join failed: {err}"))
            })?;
            let lock_op = LockScreen::SetImageFileAsync(&storage_file).map_err(|err| {
                PlatformError::Api(format!("LockScreen::SetImageFileAsync failed: {err}"))
            })?;
            lock_op
                .join()
                .map_err(|err| PlatformError::Api(format!("LockScreen update failed: {err}")))?;
            Ok(())
        }
        #[cfg(not(target_pointer_width = "64"))]
        {
            let _ = image_path;
            Err(PlatformError::Unsupported(
                "Windows LockScreen WinRT API requires a 64-bit process",
            ))
        }
    }
}

/// Builds a least-privilege Task Scheduler XML definition for `wally.exe --update`.
///
/// Registers both a user-scoped `LogonTrigger` and daily `CalendarTrigger` with
/// `StartWhenAvailable` so missed runs after sleep catch up automatically without UAC.
/// When `rotation_hours > 0`, repeats every `PT{rotation_hours}H` even offline.
#[must_use]
pub fn build_windows_task_xml(exe_path: &Path, user_id: &str, rotation_hours: u32) -> String {
    let raw = exe_path.to_string_lossy();
    let clean = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let escaped_exe = escape_xml(clean);
    let escaped_user = escape_xml(user_id);
    let start_time = if rotation_hours > 0 {
        "2026-01-01T00:00:00"
    } else {
        "2026-01-01T09:00:00"
    };
    let repetition_block = if rotation_hours > 0 {
        format!(
            "\n      <Repetition>\n        <Interval>PT{rotation_hours}H</Interval>\n        <Duration>P1D</Duration>\n        <StopAtDurationEnd>false</StopAtDurationEnd>\n      </Repetition>"
        )
    } else {
        String::new()
    };
    let require_network = if rotation_hours > 0 { "false" } else { "true" };
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Wally automatic wallpaper update and rotation (0 MB idle mode)</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{escaped_user}</UserId>
    </LogonTrigger>
    <CalendarTrigger>{repetition_block}
      <StartBoundary>{start_time}</StartBoundary>
      <Enabled>true</Enabled>
      <ScheduleByDay>
        <DaysInterval>1</DaysInterval>
      </ScheduleByDay>
    </CalendarTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{escaped_user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>{require_network}</RunOnlyIfNetworkAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>true</Hidden>
    <ExecutionTimeLimit>PT15M</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{escaped_exe}"</Command>
      <Arguments>--update</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

fn current_windows_user_id() -> Result<String, PlatformError> {
    let username = std::env::var("USERNAME").map_err(|_| {
        PlatformError::Api(String::from("USERNAME environment variable is not set"))
    })?;
    let user_id = match std::env::var("USERDOMAIN") {
        Ok(domain) if !domain.trim().is_empty() => format!("{domain}\\{username}"),
        _ => username,
    };
    Ok(user_id)
}

fn escape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

fn encode_utf16_le_with_bom(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(2 + text.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

impl TaskScheduler for WindowsTaskScheduler {
    fn sync_schedule(
        &self,
        enabled: bool,
        exe_path: &Path,
        rotation_hours: u32,
    ) -> Result<(), PlatformError> {
        if !enabled {
            let output = Command::new("schtasks.exe")
                .args(["/Delete", "/TN", TASK_NAME, "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .map_err(|err| PlatformError::Api(format!("failed to invoke schtasks: {err}")))?;
            if output.status.success() {
                return Ok(());
            }
            // Deleting an already-absent task is not an error.
            let installed = self.is_installed().unwrap_or(false);
            if !installed {
                return Ok(());
            }
            return Err(PlatformError::Api(
                String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            ));
        }

        let canonical = exe_path
            .canonicalize()
            .map_err(|err| PlatformError::InvalidPath(err.to_string()))?;
        let user_id = current_windows_user_id()?;
        let xml = build_windows_task_xml(&canonical, &user_id, rotation_hours);
        let tmp_xml = std::env::temp_dir().join(format!("wally-task-{}.xml", std::process::id()));
        fs::write(&tmp_xml, encode_utf16_le_with_bom(&xml))
            .map_err(|err| PlatformError::Api(format!("failed to write task XML: {err}")))?;

        let output = Command::new("schtasks.exe")
            .args([
                "/Create",
                "/TN",
                TASK_NAME,
                "/XML",
                &tmp_xml.to_string_lossy(),
                "/F",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let _ = fs::remove_file(&tmp_xml);

        let output = output
            .map_err(|err| PlatformError::Api(format!("failed to invoke schtasks: {err}")))?;
        if !output.status.success() {
            return Err(PlatformError::Api(format!(
                "schtasks /Create failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(())
    }

    fn is_installed(&self) -> Result<bool, PlatformError> {
        let output = Command::new("schtasks.exe")
            .args(["/Query", "/TN", TASK_NAME])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|err| PlatformError::Api(format!("failed to query schtasks: {err}")))?;
        Ok(output.status.success())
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

struct WindowsWakeEvent(HANDLE);

// SAFETY: Win32 Event handles are kernel synchronization objects safe to wait on from a dedicated thread.
unsafe impl Send for WindowsWakeEvent {}

impl WakeSignal for WindowsWakeEvent {
    fn wait_for_wake(&self) -> bool {
        // SAFETY: `self.0` is an open Win32 Event handle kept valid until `Drop`.
        unsafe { WaitForSingleObject(self.0, INFINITE) == WAIT_OBJECT_0 }
    }
}

impl Drop for WindowsWakeEvent {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was created by `CreateEventW` and is owned by this guard.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

pub(crate) fn create_event_listener(name: &str) -> Result<Box<dyn WakeSignal>, PlatformError> {
    let h_name = HSTRING::from(name);
    // SAFETY: Auto-reset event initially unsignaled; `None` uses default security descriptor.
    let handle = unsafe { CreateEventW(None, false, false, &h_name) }
        .map_err(|err| PlatformError::Api(format!("CreateEventW failed: {err}")))?;
    Ok(Box::new(WindowsWakeEvent(handle)))
}

pub(crate) fn signal_named_event(name: &str) -> Result<bool, PlatformError> {
    let h_name = HSTRING::from(name);
    // SAFETY: Opens an existing named event with modify permission only.
    let Ok(handle) = (unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &h_name) }) else {
        return Ok(false);
    };
    // SAFETY: `handle` is valid and opened with `EVENT_MODIFY_STATE`.
    let res = unsafe { SetEvent(handle) };
    // SAFETY: Always release our duplicate handle after signaling.
    let _ = unsafe { CloseHandle(handle) };
    res.map_err(|err| PlatformError::Api(format!("SetEvent failed: {err}")))?;
    Ok(true)
}

pub(crate) fn apps_use_dark_theme() -> bool {
    let mut apps_use_light: u32 = 1;
    let mut byte_len: u32 = 4;
    // SAFETY: Queries standard per-user Windows personalization DWORD into a stack `u32`.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut apps_use_light).cast::<c_void>()),
            Some(&raw mut byte_len),
        )
    };
    status == ERROR_SUCCESS && apps_use_light == 0
}

pub(crate) fn open_url(url: &str) -> Result<(), PlatformError> {
    let target = HSTRING::from(url);
    // SAFETY: Launches user-approved URL via default shell handler.
    let res = unsafe { ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL) };
    if (res.0 as isize) <= 32 {
        return Err(PlatformError::Api(format!(
            "ShellExecuteW failed with code {}",
            res.0 as isize
        )));
    }
    Ok(())
}

pub(crate) fn pick_folder_dialog() -> Result<Option<PathBuf>, PlatformError> {
    let _com = ComApartmentGuard::initialize()?;
    // SAFETY: Standard Windows Vista+ File Open COM dialog in folder mode.
    let dialog: IFileOpenDialog = unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL) }
        .map_err(|err| PlatformError::Api(format!("CoCreateInstance(FileOpenDialog): {err}")))?;
    // SAFETY: The title literal lives for the entire dialog call.
    unsafe {
        let opts = dialog
            .GetOptions()
            .map_err(|err| PlatformError::Api(format!("GetOptions: {err}")))?;
        dialog
            .SetOptions(opts | FOS_PICKFOLDERS)
            .map_err(|err| PlatformError::Api(format!("SetOptions: {err}")))?;
        dialog
            .SetTitle(w!("Choose a folder of your photos"))
            .map_err(|err| PlatformError::Api(format!("SetTitle: {err}")))?;
        if let Err(err) = dialog.Show(None) {
            if err.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(None);
            }
            return Err(PlatformError::Api(format!("FileOpenDialog::Show: {err}")));
        }
        let item = dialog
            .GetResult()
            .map_err(|err| PlatformError::Api(format!("GetResult: {err}")))?;
        let pwstr = item
            .GetDisplayName(SIGDN_FILESYSPATH)
            .map_err(|err| PlatformError::Api(format!("GetDisplayName: {err}")))?;
        let path_res = pwstr.to_string();
        CoTaskMemFree(Some(pwstr.as_ptr().cast::<c_void>()));
        Ok(path_res.ok().map(PathBuf::from))
    }
}

pub(crate) fn pick_image_files_dialog() -> Result<Vec<PathBuf>, PlatformError> {
    let _com = ComApartmentGuard::initialize()?;
    // SAFETY: Standard Windows Vista+ File Open COM dialog.
    let dialog: IFileOpenDialog = unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL) }
        .map_err(|err| PlatformError::Api(format!("CoCreateInstance(FileOpenDialog): {err}")))?;

    let filters = [COMDLG_FILTERSPEC {
        pszName: w!("Images (*.jpg; *.jpeg; *.png)"),
        pszSpec: w!("*.jpg;*.jpeg;*.png"),
    }];
    // SAFETY: Filter literals live for the entire dialog call; flags constrain to existing files.
    unsafe {
        dialog
            .SetFileTypes(&filters)
            .map_err(|err| PlatformError::Api(format!("SetFileTypes: {err}")))?;
        let opts = dialog
            .GetOptions()
            .map_err(|err| PlatformError::Api(format!("GetOptions: {err}")))?;
        dialog
            .SetOptions(opts | FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST)
            .map_err(|err| PlatformError::Api(format!("SetOptions: {err}")))?;
        dialog
            .SetTitle(w!("Add wallpapers to My Collections"))
            .map_err(|err| PlatformError::Api(format!("SetTitle: {err}")))?;
        if let Err(err) = dialog.Show(None) {
            if err.code() == ERROR_CANCELLED.to_hresult() {
                return Ok(Vec::new());
            }
            return Err(PlatformError::Api(format!("FileOpenDialog::Show: {err}")));
        }

        let items = dialog
            .GetResults()
            .map_err(|err| PlatformError::Api(format!("GetResults: {err}")))?;
        let count = items
            .GetCount()
            .map_err(|err| PlatformError::Api(format!("GetCount: {err}")))?;

        let mut paths = Vec::with_capacity(count as usize);
        for idx in 0..count {
            let item = items
                .GetItemAt(idx)
                .map_err(|err| PlatformError::Api(format!("GetItemAt: {err}")))?;
            let pwstr = item
                .GetDisplayName(SIGDN_FILESYSPATH)
                .map_err(|err| PlatformError::Api(format!("GetDisplayName: {err}")))?;
            let path_res = pwstr.to_string();
            CoTaskMemFree(Some(pwstr.as_ptr().cast::<c_void>()));
            if let Ok(text) = path_res {
                paths.push(PathBuf::from(text));
            }
        }
        Ok(paths)
    }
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

    #[test]
    fn wake_listener_receives_cross_handle_signal() {
        let event_name = format!("Local\\wally-test-wake-{}", std::process::id());
        let listener = create_event_listener(&event_name).expect("create event");
        assert!(signal_named_event(&event_name).expect("signal event"));
        assert!(listener.wait_for_wake());
    }

    #[test]
    fn task_xml_escapes_paths_and_uses_least_privilege() {
        let path = Path::new(r"\\?\C:\Users\A & B\wally.exe");
        let xml = build_windows_task_xml(path, r"DOM\A & B", 0);
        assert!(xml.contains(r#""C:\Users\A &amp; B\wally.exe""#));
        assert!(xml.contains("<UserId>DOM\\A &amp; B</UserId>"));
        assert!(xml.contains("<Arguments>--update</Arguments>"));
        assert!(xml.contains("<RunLevel>LeastPrivilege</RunLevel>"));
        assert!(xml.contains("<StartWhenAvailable>true</StartWhenAvailable>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<RunOnlyIfNetworkAvailable>true</RunOnlyIfNetworkAvailable>"));
        // Long enough for a first-run download of ~15 UHD photos on a slow connection.
        assert!(xml.contains("<ExecutionTimeLimit>PT15M</ExecutionTimeLimit>"));

        let rotating_xml = build_windows_task_xml(path, r"DOM\A & B", 3);
        assert!(rotating_xml.contains("<Interval>PT3H</Interval>"));
        assert!(
            rotating_xml.contains("<RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>")
        );
    }
}
