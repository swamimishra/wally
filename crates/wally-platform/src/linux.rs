//! Linux (and other freedesktop Unix) backends: wallpaper through the running desktop's own
//! tool (GNOME family, Cinnamon, MATE, KDE Plasma, XFCE, sway, or `feh`), systemd user
//! timers for the background update, and `zenity` / `kdialog` for the file picker.

use std::path::{Path, PathBuf};

use wally_core::FitMode;

use crate::{
    LockScreenSetter, PlatformError, TaskScheduler, WallpaperBackend,
    templates::{
        SYSTEMD_UNIT, build_systemd_units, feh_flag, file_uri, gnome_picture_option,
        parse_xrandr_largest, sway_mode, xfce_image_style,
    },
    unix::{command_exists, run, spawn_detached, utf8_path, write_file},
};

/// Desktop environments Wally knows how to talk to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Desktop {
    Gnome,
    Cinnamon,
    Mate,
    Kde,
    Xfce,
    Sway,
    Other,
}

fn detect_desktop() -> Desktop {
    let raw = std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("XDG_SESSION_DESKTOP"))
        .or_else(|_| std::env::var("DESKTOP_SESSION"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    let has = |name: &str| raw.split([':', ';']).any(|part| part.trim() == name);
    if has("cinnamon") || has("x-cinnamon") {
        Desktop::Cinnamon
    } else if has("mate") {
        Desktop::Mate
    } else if has("kde") || has("plasma") {
        Desktop::Kde
    } else if has("xfce") {
        Desktop::Xfce
    } else if has("sway") || std::env::var_os("SWAYSOCK").is_some() {
        Desktop::Sway
    } else if [
        "gnome", "unity", "budgie", "pantheon", "ubuntu", "pop", "cosmic",
    ]
    .iter()
    .any(|name| has(name))
    {
        Desktop::Gnome
    } else {
        Desktop::Other
    }
}

#[derive(Debug, Default)]
pub struct LinuxWallpaperBackend;

impl WallpaperBackend for LinuxWallpaperBackend {
    fn set_wallpaper(&self, image_path: &Path, fit_mode: FitMode) -> Result<(), PlatformError> {
        let path = utf8_path(image_path)?;
        match detect_desktop() {
            Desktop::Gnome => set_gsettings_background(
                "org.gnome.desktop.background",
                "picture-uri",
                &file_uri(&path),
                fit_mode,
                true,
            ),
            Desktop::Cinnamon => set_gsettings_background(
                "org.cinnamon.desktop.background",
                "picture-uri",
                &file_uri(&path),
                fit_mode,
                false,
            ),
            Desktop::Mate => set_gsettings_background(
                "org.mate.background",
                "picture-filename",
                &path,
                fit_mode,
                false,
            ),
            Desktop::Kde => run("plasma-apply-wallpaperimage", &[path.as_str()]).map(|_| ()),
            Desktop::Xfce => set_xfce_background(&path, fit_mode),
            Desktop::Sway => run(
                "swaymsg",
                &["output", "*", "bg", path.as_str(), sway_mode(fit_mode)],
            )
            .map(|_| ()),
            Desktop::Other => {
                if command_exists("feh") {
                    run("feh", &[feh_flag(fit_mode), path.as_str()]).map(|_| ())
                } else if command_exists("gsettings") {
                    set_gsettings_background(
                        "org.gnome.desktop.background",
                        "picture-uri",
                        &file_uri(&path),
                        fit_mode,
                        true,
                    )
                } else {
                    Err(PlatformError::Unsupported(
                        "could not detect your desktop; supported: GNOME, Ubuntu, Cinnamon, MATE, KDE Plasma, XFCE, sway, or any window manager with feh installed",
                    ))
                }
            }
        }
    }

    fn largest_monitor_dimensions(&self) -> Result<(u32, u32), PlatformError> {
        let output = run("xrandr", &["--current"])?;
        parse_xrandr_largest(&output)
            .ok_or_else(|| PlatformError::Api(String::from("no connected display in xrandr")))
    }
}

fn set_gsettings_background(
    schema: &str,
    key: &str,
    value: &str,
    fit_mode: FitMode,
    also_dark: bool,
) -> Result<(), PlatformError> {
    run("gsettings", &["set", schema, key, value])?;
    if also_dark {
        // GNOME 42+ keeps a separate wallpaper for dark style; older versions lack the key.
        let _ = run("gsettings", &["set", schema, "picture-uri-dark", value]);
    }
    let _ = run(
        "gsettings",
        &[
            "set",
            schema,
            "picture-options",
            gnome_picture_option(fit_mode),
        ],
    );
    Ok(())
}

fn set_xfce_background(path: &str, fit_mode: FitMode) -> Result<(), PlatformError> {
    let props = run("xfconf-query", &["-c", "xfce4-desktop", "-l"])?;
    let image_props: Vec<&str> = props
        .lines()
        .map(str::trim)
        .filter(|prop| prop.ends_with("/last-image"))
        .collect();
    if image_props.is_empty() {
        return Err(PlatformError::Api(String::from(
            "XFCE reported no desktop backgrounds to update",
        )));
    }
    for prop in image_props {
        run(
            "xfconf-query",
            &["-c", "xfce4-desktop", "-p", prop, "-s", path],
        )?;
        let style_prop = prop.replace("/last-image", "/image-style");
        let _ = run(
            "xfconf-query",
            &[
                "-c",
                "xfce4-desktop",
                "-p",
                style_prop.as_str(),
                "-s",
                xfce_image_style(fit_mode),
            ],
        );
    }
    Ok(())
}

#[derive(Debug, Default)]
pub struct LinuxLockScreenSetter;

impl LockScreenSetter for LinuxLockScreenSetter {
    fn set_lock_screen(&self, image_path: &Path) -> Result<(), PlatformError> {
        let path = utf8_path(image_path)?;
        match detect_desktop() {
            Desktop::Gnome => run(
                "gsettings",
                &[
                    "set",
                    "org.gnome.desktop.screensaver",
                    "picture-uri",
                    file_uri(&path).as_str(),
                ],
            )
            .map(|_| ()),
            _ => Err(PlatformError::Unsupported(
                "lock screen pictures can only be changed on GNOME-based desktops",
            )),
        }
    }
}

#[derive(Debug, Default)]
pub struct SystemdTaskScheduler;

fn systemd_user_dir() -> Result<PathBuf, PlatformError> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or_else(|| PlatformError::Api(String::from("HOME is not set")))?;
    Ok(config.join("systemd").join("user"))
}

impl TaskScheduler for SystemdTaskScheduler {
    fn sync_schedule(
        &self,
        enabled: bool,
        exe_path: &Path,
        rotation_hours: u32,
    ) -> Result<(), PlatformError> {
        if !command_exists("systemctl") {
            return Err(PlatformError::Unsupported(
                "automatic updates need systemd user services; add `wally --update` to your desktop's startup apps instead",
            ));
        }
        let dir = systemd_user_dir()?;
        let service_path = dir.join(format!("{SYSTEMD_UNIT}.service"));
        let timer_path = dir.join(format!("{SYSTEMD_UNIT}.timer"));
        let timer_name = format!("{SYSTEMD_UNIT}.timer");

        if !enabled {
            let _ = run(
                "systemctl",
                &["--user", "disable", "--now", timer_name.as_str()],
            );
            let _ = std::fs::remove_file(&timer_path);
            let _ = std::fs::remove_file(&service_path);
            let _ = run("systemctl", &["--user", "daemon-reload"]);
            return Ok(());
        }

        let exe = exe_path
            .canonicalize()
            .map_err(|err| PlatformError::InvalidPath(err.to_string()))?;
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();
        let (service, timer) = build_systemd_units(&exe, rotation_hours, desktop.as_deref());
        write_file(&service_path, &service)?;
        write_file(&timer_path, &timer)?;
        run("systemctl", &["--user", "daemon-reload"])?;
        run(
            "systemctl",
            &["--user", "enable", "--now", timer_name.as_str()],
        )?;
        // Restart so a changed rotation interval takes effect immediately.
        let _ = run("systemctl", &["--user", "restart", timer_name.as_str()]);
        Ok(())
    }

    fn is_installed(&self) -> Result<bool, PlatformError> {
        Ok(systemd_user_dir()?
            .join(format!("{SYSTEMD_UNIT}.timer"))
            .exists())
    }
}

pub(crate) fn uses_dark_theme() -> bool {
    if let Ok(scheme) = run(
        "gsettings",
        &["get", "org.gnome.desktop.interface", "color-scheme"],
    ) && scheme.contains("prefer-dark")
    {
        return true;
    }
    std::env::var("GTK_THEME").is_ok_and(|theme| theme.to_ascii_lowercase().contains("dark"))
}

pub(crate) fn open_url(url: &str) -> Result<(), PlatformError> {
    spawn_detached("xdg-open", &[url])
}

pub(crate) fn pick_image_files() -> Result<Vec<PathBuf>, PlatformError> {
    let output = if command_exists("zenity") {
        std::process::Command::new("zenity")
            .args([
                "--file-selection",
                "--multiple",
                "--separator=\n",
                "--title=Add photos to Wally",
                "--file-filter=Images | *.jpg *.jpeg *.png *.JPG *.JPEG *.PNG",
            ])
            .output()
    } else if command_exists("kdialog") {
        std::process::Command::new("kdialog")
            .args([
                "--title",
                "Add photos to Wally",
                "--getopenfilename",
                ".",
                "*.jpg *.jpeg *.png *.JPG *.JPEG *.PNG|Images",
                "--multiple",
                "--separate-output",
            ])
            .output()
    } else {
        return Err(PlatformError::Unsupported(
            "install zenity or kdialog to add your own photos",
        ));
    }
    .map_err(|err| PlatformError::Api(format!("file picker failed: {err}")))?;

    // Both tools exit with status 1 when the user cancels.
    if !output.status.success() {
        return Ok(Vec::new());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect())
}
