//! macOS backends: wallpaper through `NSWorkspace` (JavaScript for Automation, with System
//! Events as the fallback), a launchd agent for the background update, and the native file
//! picker via `osascript`.

use std::path::{Path, PathBuf};

use wally_core::FitMode;

use crate::{
    LockScreenSetter, PlatformError, TaskScheduler, WallpaperBackend,
    templates::{
        LAUNCHD_LABEL, MAC_SET_DESKTOP_JXA, applescript_string, build_launchd_plist, mac_scaling,
        parse_system_profiler_largest,
    },
    unix::{current_uid, run, spawn_detached, utf8_path, write_file},
};

#[derive(Debug, Default)]
pub struct MacWallpaperBackend;

impl WallpaperBackend for MacWallpaperBackend {
    /// Sets the picture on every screen with the closest scaling macOS allows (see
    /// [`mac_scaling`]). `NSWorkspace` needs no Automation permission; if it fails, Wally falls
    /// back to asking System Events, which always uses "Fill Screen".
    fn set_wallpaper(&self, image_path: &Path, fit_mode: FitMode) -> Result<(), PlatformError> {
        let path = utf8_path(image_path)?;
        let (scaling, clip) = mac_scaling(fit_mode);
        let scaling = scaling.to_string();
        let clip = if clip { "true" } else { "false" };
        let workspace = run(
            "osascript",
            &[
                "-l",
                "JavaScript",
                "-e",
                MAC_SET_DESKTOP_JXA,
                path.as_str(),
                scaling.as_str(),
                clip,
            ],
        );
        match workspace {
            Ok(out) if out.trim() == "ok" => Ok(()),
            first => {
                let script = format!(
                    "tell application \"System Events\" to tell every desktop to set picture to POSIX file {}",
                    applescript_string(&path)
                );
                run("osascript", &["-e", script.as_str()])
                    .map(|_| ())
                    .map_err(|err| match first {
                        Ok(out) => PlatformError::Api(format!("macOS {}", out.trim())),
                        Err(_) => err,
                    })
            }
        }
    }

    fn largest_monitor_dimensions(&self) -> Result<(u32, u32), PlatformError> {
        let output = run("system_profiler", &["SPDisplaysDataType"])?;
        parse_system_profiler_largest(&output).ok_or_else(|| {
            PlatformError::Api(String::from("no display resolution in system_profiler"))
        })
    }
}

#[derive(Debug, Default)]
pub struct MacLockScreenSetter;

impl LockScreenSetter for MacLockScreenSetter {
    fn set_lock_screen(&self, _image_path: &Path) -> Result<(), PlatformError> {
        Err(PlatformError::Unsupported(
            "macOS shows your desktop picture on the lock screen and does not let apps set a separate one",
        ))
    }
}

#[derive(Debug, Default)]
pub struct LaunchdTaskScheduler;

fn plist_path() -> Result<PathBuf, PlatformError> {
    let home = std::env::var_os("HOME")
        .ok_or_else(|| PlatformError::Api(String::from("HOME is not set")))?;
    Ok(PathBuf::from(home)
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{LAUNCHD_LABEL}.plist")))
}

fn gui_domain() -> Result<String, PlatformError> {
    current_uid()
        .map(|uid| format!("gui/{uid}"))
        .ok_or_else(|| PlatformError::Api(String::from("cannot determine the current user id")))
}

impl TaskScheduler for LaunchdTaskScheduler {
    fn sync_schedule(
        &self,
        enabled: bool,
        exe_path: &Path,
        rotation_hours: u32,
    ) -> Result<(), PlatformError> {
        let plist = plist_path()?;
        let domain = gui_domain()?;
        let service = format!("{domain}/{LAUNCHD_LABEL}");
        // Unload any previous version first; "not loaded" is not an error.
        let _ = run("launchctl", &["bootout", service.as_str()]);

        if !enabled {
            let _ = std::fs::remove_file(&plist);
            return Ok(());
        }

        let exe = exe_path
            .canonicalize()
            .map_err(|err| PlatformError::InvalidPath(err.to_string()))?;
        write_file(&plist, &build_launchd_plist(&exe, rotation_hours))?;
        let plist_str = utf8_path(&plist)?;
        run(
            "launchctl",
            &["bootstrap", domain.as_str(), plist_str.as_str()],
        )
        .map(|_| ())
    }

    fn is_installed(&self) -> Result<bool, PlatformError> {
        Ok(plist_path()?.exists())
    }
}

pub(crate) fn uses_dark_theme() -> bool {
    run("defaults", &["read", "-g", "AppleInterfaceStyle"])
        .is_ok_and(|value| value.trim().eq_ignore_ascii_case("dark"))
}

pub(crate) fn open_url(url: &str) -> Result<(), PlatformError> {
    spawn_detached("open", &[url])
}

pub(crate) fn pick_folder() -> Result<Option<PathBuf>, PlatformError> {
    const SCRIPT: &str =
        r#"return POSIX path of (choose folder with prompt "Choose a folder of your photos")"#;
    match run("osascript", &["-e", SCRIPT]) {
        Ok(output) => {
            let path = output.trim();
            Ok((!path.is_empty()).then(|| PathBuf::from(path)))
        }
        // "User canceled. (-128)" is a normal cancel, not an error.
        Err(PlatformError::Api(msg)) if msg.contains("-128") => Ok(None),
        Err(err) => Err(err),
    }
}

pub(crate) fn pick_image_files() -> Result<Vec<PathBuf>, PlatformError> {
    const SCRIPT: &str = r#"set picked to choose file with prompt "Add photos to Wally" of type {"public.jpeg", "public.png"} with multiple selections allowed
set out to ""
repeat with f in picked
    set out to out & POSIX path of f & linefeed
end repeat
return out"#;
    match run("osascript", &["-e", SCRIPT]) {
        Ok(output) => Ok(output
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect()),
        // "User canceled. (-128)" is a normal cancel, not an error.
        Err(PlatformError::Api(msg)) if msg.contains("-128") => Ok(Vec::new()),
        Err(err) => Err(err),
    }
}
