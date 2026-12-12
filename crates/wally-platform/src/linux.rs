//! Linux (and other freedesktop Unix) backends: wallpaper through the running desktop's own
//! tool (GNOME family, Cinnamon, MATE, KDE Plasma, XFCE, sway, or `feh`) or the XDG desktop
//! portal (always inside Flatpak, and as the fallback elsewhere), systemd user timers for the
//! background update, and `zenity` / `kdialog` for the file picker.

use std::path::{Path, PathBuf};

use wally_core::FitMode;

use crate::{
    LockScreenSetter, PlatformError, TaskScheduler, WallpaperBackend,
    templates::{
        PORTAL_DEST, PortalTarget, SYSTEMD_UNIT, build_systemd_units, feh_flag, file_uri,
        gnome_picture_option, kde_lock_screen_args, parse_xrandr_connected, parse_xrandr_largest,
        portal_gdbus_args, portal_response_code, portal_token, sway_mode, xfce_image_style,
        xfce_new_image_props,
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

/// Whether Wally runs inside a Flatpak sandbox, where only the portal can change the picture.
fn in_flatpak() -> bool {
    std::env::var_os("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").exists()
}

/// How long to wait for the portal's answer; it may first ask the person for permission.
const PORTAL_ANSWER_WAIT: std::time::Duration = std::time::Duration::from_secs(90);

/// Asks the XDG desktop portal to set the picture, with no preview dialog, and waits for its
/// answer so a refusal is reported instead of silently ignored.
///
/// Works on desktops whose portal backend handles wallpapers (GNOME, KDE Plasma and others).
/// The portal does not take a fit mode, so the desktop's own scaling is used.
fn set_via_portal(path: &str, target: PortalTarget) -> Result<(), PlatformError> {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    if !command_exists("gdbus") {
        return Err(PlatformError::Unsupported(
            "the desktop portal needs the gdbus tool (part of GLib)",
        ));
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let token = portal_token(std::process::id(), nanos);

    // Listen for the portal's answer before asking, so it cannot be missed.
    let mut monitor = Command::new("gdbus")
        .args(["monitor", "--session", "--dest", PORTAL_DEST])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| PlatformError::Api(format!("failed to run gdbus monitor: {err}")))?;
    let stdout = monitor.stdout.take();
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        if let Some(stdout) = stdout {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        }
    });
    // gdbus prints a first line once it is listening.
    let _ = rx.recv_timeout(std::time::Duration::from_secs(3));

    let outcome =
        run("gdbus", &portal_gdbus_args(&file_uri(path), target, &token)).and_then(|_| {
            let deadline = std::time::Instant::now() + PORTAL_ANSWER_WAIT;
            loop {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                match rx.recv_timeout(left) {
                    Ok(line) => match portal_response_code(&line, &token) {
                        Some(0) => break Ok(()),
                        Some(1) => {
                            break Err(PlatformError::Api(String::from(
                                "the wallpaper change was declined",
                            )));
                        }
                        Some(_) => {
                            break Err(PlatformError::Api(String::from(
                                "the desktop portal could not change the picture",
                            )));
                        }
                        None => {}
                    },
                    Err(_) => {
                        break Err(PlatformError::Api(String::from(
                            "the desktop portal did not answer",
                        )));
                    }
                }
            }
        });
    let _ = monitor.kill();
    let _ = monitor.wait();
    outcome
}

/// Runs `primary`, and if it fails tries the portal; reports the first error when both fail.
fn with_portal_fallback(
    path: &str,
    target: PortalTarget,
    primary: impl FnOnce() -> Result<(), PlatformError>,
) -> Result<(), PlatformError> {
    primary().or_else(|err| set_via_portal(path, target).map_err(|_| err))
}

#[derive(Debug, Default)]
pub struct LinuxWallpaperBackend;

impl WallpaperBackend for LinuxWallpaperBackend {
    fn set_wallpaper(&self, image_path: &Path, fit_mode: FitMode) -> Result<(), PlatformError> {
        let path = utf8_path(image_path)?;
        if in_flatpak() {
            return set_via_portal(&path, PortalTarget::Background);
        }
        let target = PortalTarget::Background;
        match detect_desktop() {
            Desktop::Gnome => with_portal_fallback(&path, target, || {
                set_gsettings_background(
                    "org.gnome.desktop.background",
                    "picture-uri",
                    &file_uri(&path),
                    fit_mode,
                    true,
                )
            }),
            Desktop::Cinnamon => with_portal_fallback(&path, target, || {
                set_gsettings_background(
                    "org.cinnamon.desktop.background",
                    "picture-uri",
                    &file_uri(&path),
                    fit_mode,
                    false,
                )
            }),
            Desktop::Mate => with_portal_fallback(&path, target, || {
                set_gsettings_background(
                    "org.mate.background",
                    "picture-filename",
                    &path,
                    fit_mode,
                    false,
                )
            }),
            Desktop::Kde => with_portal_fallback(&path, target, || {
                run("plasma-apply-wallpaperimage", &[path.as_str()]).map(|_| ())
            }),
            Desktop::Xfce => {
                with_portal_fallback(&path, target, || set_xfce_background(&path, fit_mode))
            }
            Desktop::Sway => run(
                "swaymsg",
                &["output", "*", "bg", path.as_str(), sway_mode(fit_mode)],
            )
            .map(|_| ()),
            Desktop::Other => {
                if set_via_portal(&path, target).is_ok() {
                    Ok(())
                } else if command_exists("feh") {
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
                        "could not detect your desktop; supported: GNOME, Ubuntu, Cinnamon, MATE, KDE Plasma, XFCE, sway, any desktop with the XDG wallpaper portal, or any window manager with feh installed",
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
    let mut image_props: Vec<String> = props
        .lines()
        .map(str::trim)
        .filter(|prop| prop.ends_with("/last-image"))
        .map(str::to_owned)
        .collect();
    // A fresh XFCE profile has no background settings until someone opens Desktop Settings,
    // so create them (`-n`) for every monitor and workspace.
    let create = image_props.is_empty();
    if create {
        let monitors = run("xrandr", &["--current"])
            .map(|out| parse_xrandr_connected(&out))
            .unwrap_or_default();
        let workspaces = run(
            "xfconf-query",
            &["-c", "xfwm4", "-p", "/general/workspace_count"],
        )
        .ok()
        .and_then(|out| out.trim().parse().ok())
        .unwrap_or(4);
        image_props = xfce_new_image_props(&monitors, workspaces);
    }
    if image_props.is_empty() {
        return Err(PlatformError::Api(String::from(
            "XFCE reported no desktop backgrounds to update",
        )));
    }
    for prop in &image_props {
        let mut args = vec!["-c", "xfce4-desktop", "-p", prop.as_str()];
        if create {
            args.extend(["-n", "-t", "string"]);
        }
        args.extend(["-s", path]);
        run("xfconf-query", &args)?;
        let style_prop = prop.replace("/last-image", "/image-style");
        let mut style_args = vec!["-c", "xfce4-desktop", "-p", style_prop.as_str()];
        if create {
            style_args.extend(["-n", "-t", "int"]);
        }
        style_args.extend(["-s", xfce_image_style(fit_mode)]);
        let _ = run("xfconf-query", &style_args);
    }
    Ok(())
}

#[derive(Debug, Default)]
pub struct LinuxLockScreenSetter;

impl LockScreenSetter for LinuxLockScreenSetter {
    fn set_lock_screen(&self, image_path: &Path) -> Result<(), PlatformError> {
        let path = utf8_path(image_path)?;
        let target = PortalTarget::LockScreen;
        if in_flatpak() {
            return set_via_portal(&path, target);
        }
        match detect_desktop() {
            Desktop::Gnome => with_portal_fallback(&path, target, || {
                run(
                    "gsettings",
                    &[
                        "set",
                        "org.gnome.desktop.screensaver",
                        "picture-uri",
                        file_uri(&path).as_str(),
                    ],
                )
                .map(|_| ())
            }),
            Desktop::Kde => with_portal_fallback(&path, target, || {
                let args = kde_lock_screen_args(&file_uri(&path));
                run("kwriteconfig6", &args)
                    .or_else(|_| run("kwriteconfig5", &args))
                    .map(|_| ())
            }),
            // Cinnamon's lock screen shows the desktop picture, which Wally has just set.
            Desktop::Cinnamon => Ok(()),
            _ => set_via_portal(&path, target).map_err(|_| {
                PlatformError::Unsupported(
                    "this desktop does not let apps change the lock screen picture; it works on GNOME, Ubuntu, Cinnamon and KDE Plasma",
                )
            }),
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

pub(crate) fn pick_folder() -> Result<Option<PathBuf>, PlatformError> {
    let output = if command_exists("zenity") {
        std::process::Command::new("zenity")
            .args([
                "--file-selection",
                "--directory",
                "--title=Choose a folder of your photos",
            ])
            .output()
    } else if command_exists("kdialog") {
        std::process::Command::new("kdialog")
            .args([
                "--title",
                "Choose a folder of your photos",
                "--getexistingdirectory",
                ".",
            ])
            .output()
    } else {
        return Err(PlatformError::Unsupported(
            "install zenity or kdialog to choose a photo folder",
        ));
    }
    .map_err(|err| PlatformError::Api(format!("folder picker failed: {err}")))?;

    // Both tools exit with status 1 when the user cancels.
    if !output.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let path = text.trim();
    Ok((!path.is_empty()).then(|| PathBuf::from(path)))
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
