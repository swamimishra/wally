//! Pure text builders and parsers for the macOS and Linux backends.
//!
//! Kept free of I/O and compiled on every Unix target so both platforms' formats are
//! unit-tested on any CI runner.
#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::path::Path;

use wally_core::FitMode;

/// launchd job label for the per-user background update agent.
pub(crate) const LAUNCHD_LABEL: &str = "io.github.swamimishra.wally.update";
/// systemd user unit base name.
pub(crate) const SYSTEMD_UNIT: &str = "wally-update";

fn escape_xml(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Builds the `~/Library/LaunchAgents` plist that runs `wally --update` at login, daily at
/// 09:00, and every `rotation_hours` hours when rotation is on.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn build_launchd_plist(exe: &Path, rotation_hours: u32) -> String {
    let exe = escape_xml(&exe.to_string_lossy());
    let interval = if rotation_hours > 0 {
        format!(
            "\n    <key>StartInterval</key>\n    <integer>{}</integer>",
            u64::from(rotation_hours) * 3_600
        )
    } else {
        String::new()
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{LAUNCHD_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe}</string>
        <string>--update</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>StartCalendarInterval</key>
    <dict>
        <key>Hour</key>
        <integer>9</integer>
        <key>Minute</key>
        <integer>0</integer>
    </dict>{interval}
    <key>ProcessType</key>
    <string>Background</string>
    <key>LowPriorityIO</key>
    <true/>
</dict>
</plist>
"#
    )
}

/// Quotes a value for a systemd unit file (`ExecStart=`, `Environment=`).
fn systemd_quote(raw: &str) -> String {
    let escaped = raw
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('%', "%%")
        .replace('$', "$$");
    format!("\"{escaped}\"")
}

/// Builds the systemd user `.service` and `.timer` files for `wally --update`.
///
/// `desktop` is the session's `XDG_CURRENT_DESKTOP`, saved so the background run knows
/// which desktop's wallpaper setting to change.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn build_systemd_units(
    exe: &Path,
    rotation_hours: u32,
    desktop: Option<&str>,
) -> (String, String) {
    let exec = systemd_quote(&exe.to_string_lossy());
    let env = desktop
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            format!(
                "Environment={}\n",
                systemd_quote(&format!("XDG_CURRENT_DESKTOP={value}"))
            )
        })
        .unwrap_or_default();
    let service = format!(
        "[Unit]\nDescription=Wally wallpaper update\n\n[Service]\nType=oneshot\n{env}ExecStart={exec} --update\nTimeoutStartSec=15min\nNice=10\n"
    );
    let repeat = if rotation_hours > 0 {
        format!("OnUnitActiveSec={rotation_hours}h\n")
    } else {
        String::new()
    };
    let timer = format!(
        "[Unit]\nDescription=Run Wally wallpaper update at login and daily\n\n[Timer]\nOnStartupSec=1min\nOnCalendar=*-*-* 09:00:00\n{repeat}Persistent=true\n\n[Install]\nWantedBy=timers.target\n"
    );
    (service, timer)
}

/// Percent-encodes a path into a `file://` URI for `gsettings`.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn file_uri(path: &str) -> String {
    let mut out = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// GNOME / Cinnamon / MATE `picture-options` value for a fit mode.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) const fn gnome_picture_option(fit: FitMode) -> &'static str {
    match fit {
        FitMode::Fill => "zoom",
        FitMode::Fit => "scaled",
        FitMode::Stretch => "stretched",
        FitMode::Tile => "wallpaper",
        FitMode::Center => "centered",
        FitMode::Span => "spanned",
    }
}

/// XFCE `image-style` number for a fit mode.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) const fn xfce_image_style(fit: FitMode) -> &'static str {
    match fit {
        FitMode::Center => "1",
        FitMode::Tile => "2",
        FitMode::Stretch => "3",
        FitMode::Fit => "4",
        FitMode::Fill => "5",
        FitMode::Span => "6",
    }
}

/// sway `output * bg` mode for a fit mode.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) const fn sway_mode(fit: FitMode) -> &'static str {
    match fit {
        FitMode::Fill | FitMode::Span => "fill",
        FitMode::Fit => "fit",
        FitMode::Stretch => "stretch",
        FitMode::Tile => "tile",
        FitMode::Center => "center",
    }
}

/// `feh` flag for a fit mode.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) const fn feh_flag(fit: FitMode) -> &'static str {
    match fit {
        FitMode::Fill | FitMode::Span => "--bg-fill",
        FitMode::Fit => "--bg-max",
        FitMode::Stretch => "--bg-scale",
        FitMode::Tile => "--bg-tile",
        FitMode::Center => "--bg-center",
    }
}

/// Largest `WIDTHxHEIGHT` among connected outputs in `xrandr --current` output.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn parse_xrandr_largest(output: &str) -> Option<(u32, u32)> {
    output
        .lines()
        .filter(|line| line.contains(" connected"))
        .filter_map(|line| {
            line.split_whitespace().find_map(|token| {
                let (size, _) = token.split_once('+')?;
                let (w, h) = size.split_once('x')?;
                Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))
            })
        })
        .max_by_key(|(w, h)| u64::from(*w) * u64::from(*h))
}

/// Largest `Resolution: W x H` in `system_profiler SPDisplaysDataType` output.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn parse_system_profiler_largest(output: &str) -> Option<(u32, u32)> {
    output
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Resolution:"))
        .filter_map(|rest| {
            let mut nums = rest
                .split(|c: char| !c.is_ascii_digit())
                .filter(|part| !part.is_empty())
                .filter_map(|part| part.parse::<u32>().ok());
            Some((nums.next()?, nums.next()?))
        })
        .max_by_key(|(w, h)| u64::from(*w) * u64::from(*h))
}

/// Escapes a string for use inside an AppleScript double-quoted literal.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn applescript_string(raw: &str) -> String {
    format!("\"{}\"", raw.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launchd_plist_runs_update_and_escapes_path() {
        let plist = build_launchd_plist(Path::new("/Apps/A & B/Wally.app/wally"), 0);
        assert!(plist.contains("<string>/Apps/A &amp; B/Wally.app/wally</string>"));
        assert!(plist.contains("<string>--update</string>"));
        assert!(plist.contains("<key>RunAtLoad</key>"));
        assert!(!plist.contains("StartInterval"));
        let rotating = build_launchd_plist(Path::new("/usr/local/bin/wally"), 3);
        assert!(rotating.contains("<integer>10800</integer>"));
    }

    #[test]
    fn systemd_units_quote_paths_and_repeat_when_rotating() {
        let (service, timer) =
            build_systemd_units(Path::new("/opt/my apps/wally%1"), 0, Some("GNOME"));
        assert!(service.contains("ExecStart=\"/opt/my apps/wally%%1\" --update"));
        assert!(service.contains("Environment=\"XDG_CURRENT_DESKTOP=GNOME\""));
        assert!(service.contains("TimeoutStartSec=15min"));
        assert!(timer.contains("OnCalendar=*-*-* 09:00:00"));
        assert!(timer.contains("Persistent=true"));
        assert!(!timer.contains("OnUnitActiveSec"));
        let (service, timer) = build_systemd_units(Path::new("/usr/bin/wally"), 6, None);
        assert!(!service.contains("Environment="));
        assert!(timer.contains("OnUnitActiveSec=6h"));
    }

    #[test]
    fn file_uris_are_percent_encoded() {
        assert_eq!(file_uri("/home/a b/ü.jpg"), "file:///home/a%20b/%C3%BC.jpg");
    }

    #[test]
    fn parses_largest_display_from_xrandr() {
        let out = "Screen 0: minimum 8 x 8, current 4480 x 1440\n\
                   eDP-1 connected primary 1920x1080+0+0 (normal) 344mm x 194mm\n\
                   HDMI-1 connected 2560x1440+1920+0 (normal) 597mm x 336mm\n\
                   DP-1 disconnected (normal left inverted)\n";
        assert_eq!(parse_xrandr_largest(out), Some((2560, 1440)));
        assert_eq!(parse_xrandr_largest("nothing"), None);
    }

    #[test]
    fn parses_largest_display_from_system_profiler() {
        let out = "Graphics/Displays:\n  Displays:\n    Color LCD:\n      Resolution: 3024 x 1964 Retina\n    LG:\n      Resolution: 3840 x 2160 (2160p/4K UHD 1 - Ultra High Definition)\n";
        assert_eq!(parse_system_profiler_largest(out), Some((3840, 2160)));
    }

    #[test]
    fn applescript_strings_are_escaped() {
        assert_eq!(applescript_string(r#"a"b\c"#), r#""a\"b\\c""#);
    }

    #[test]
    fn fit_modes_map_for_every_desktop() {
        for fit in [
            FitMode::Fill,
            FitMode::Fit,
            FitMode::Stretch,
            FitMode::Tile,
            FitMode::Center,
            FitMode::Span,
        ] {
            assert!(!gnome_picture_option(fit).is_empty());
            assert!(!xfce_image_style(fit).is_empty());
            assert!(!sway_mode(fit).is_empty());
            assert!(feh_flag(fit).starts_with("--bg-"));
        }
    }
}
