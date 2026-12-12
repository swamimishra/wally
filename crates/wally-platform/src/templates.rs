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
        FitMode::Fill | FitMode::Blur => "zoom",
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
        FitMode::Fill | FitMode::Blur => "5",
        FitMode::Span => "6",
    }
}

/// sway `output * bg` mode for a fit mode.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) const fn sway_mode(fit: FitMode) -> &'static str {
    match fit {
        FitMode::Fill | FitMode::Span | FitMode::Blur => "fill",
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
        FitMode::Fill | FitMode::Span | FitMode::Blur => "--bg-fill",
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

/// Names of connected outputs in `xrandr --current` output, e.g. `["eDP-1", "HDMI-1"]`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn parse_xrandr_connected(output: &str) -> Vec<String> {
    output
        .lines()
        .filter(|line| line.contains(" connected"))
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect()
}

/// XFCE background properties to create on a fresh profile, where xfdesktop hasn't written
/// any yet: one `last-image` per monitor and workspace. With no monitor names, uses XFCE's
/// older `monitor0` name.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn xfce_new_image_props(monitors: &[String], workspaces: u32) -> Vec<String> {
    let fallback = [String::from("0")];
    let names = if monitors.is_empty() {
        &fallback[..]
    } else {
        monitors
    };
    names
        .iter()
        .filter(|name| {
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
        .flat_map(|name| {
            (0..workspaces.clamp(1, 32))
                .map(move |ws| format!("/backdrop/screen0/monitor{name}/workspace{ws}/last-image"))
        })
        .collect()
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

/// D-Bus name, object and method of the XDG desktop portal's wallpaper call.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) const PORTAL_DEST: &str = "org.freedesktop.portal.Desktop";
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) const PORTAL_METHOD: &str = "org.freedesktop.portal.Wallpaper.SetWallpaperURI";

/// Where the portal should put the picture: the desktop, the lock screen, or both.
#[cfg_attr(target_os = "macos", allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PortalTarget {
    Background,
    LockScreen,
}

/// `gdbus call` arguments for the portal's `SetWallpaperURI(parent, uri, options)`.
///
/// Arguments are written as GVariant text. `uri` must come from [`file_uri`], which only
/// leaves letters, digits, `/-._~:` and `%` escapes, so it is safe inside single quotes.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn portal_gdbus_args(uri: &str, target: PortalTarget, token: &str) -> Vec<String> {
    let set_on = match target {
        PortalTarget::Background => "background",
        PortalTarget::LockScreen => "lockscreen",
    };
    let quoted_uri = format!("'{}'", uri.replace(['\\', '\''], ""));
    [
        "call",
        "--session",
        "--timeout",
        "20",
        "--dest",
        PORTAL_DEST,
        "--object-path",
        PORTAL_PATH,
        "--method",
        PORTAL_METHOD,
        "''",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .chain([
        quoted_uri,
        format!("{{'handle_token': <'{token}'>, 'show-preview': <false>, 'set-on': <'{set_on}'>}}"),
    ])
    .collect()
}

/// A request token made only of letters and digits, as the portal requires.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn portal_token(pid: u32, nanos: u128) -> String {
    format!("wally{pid}x{nanos}")
}

/// The portal's answer to our request, read from one line of `gdbus monitor` output, e.g.
/// `/org/freedesktop/portal/desktop/request/1_42/wally7x9: org.freedesktop.portal.Request.Response (uint32 0, @a{sv} {})`.
/// `0` means done, `1` that the person said no, `2` that the desktop could not do it.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn portal_response_code(line: &str, token: &str) -> Option<u32> {
    let (path, rest) = line.split_once(": ")?;
    if !path.ends_with(&format!("/{token}")) {
        return None;
    }
    let args = rest.strip_prefix("org.freedesktop.portal.Request.Response (")?;
    args.strip_prefix("uint32 ")?
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// KDE Plasma `kwriteconfig` arguments that set the lock screen picture.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn kde_lock_screen_args(uri: &str) -> Vec<String> {
    [
        "--file",
        "kscreenlockerrc",
        "--group",
        "Greeter",
        "--group",
        "Wallpaper",
        "--group",
        "org.kde.image",
        "--group",
        "General",
        "--key",
        "Image",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .chain([uri.to_owned()])
    .collect()
}

/// macOS `NSImageScaling` value and "allow clipping" flag for a fit mode.
///
/// macOS has no setting apps can use for tiling or for one picture across several screens,
/// so Tile shows the picture centred at its own size and Span fills each screen.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const fn mac_scaling(fit: FitMode) -> (u8, bool) {
    // NSImageScaleAxesIndependently = 1, NSImageScaleNone = 2,
    // NSImageScaleProportionallyUpOrDown = 3.
    match fit {
        FitMode::Fill | FitMode::Span | FitMode::Blur => (3, true),
        FitMode::Fit => (3, false),
        FitMode::Stretch => (1, true),
        FitMode::Tile | FitMode::Center => (2, false),
    }
}

/// JavaScript for Automation that sets the picture on every screen through `NSWorkspace`,
/// with the scaling options apps are allowed to choose. Run as
/// `osascript -l JavaScript -e <script> <path> <scaling> <clip>`; prints `ok` or the number of
/// screens that refused.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) const MAC_SET_DESKTOP_JXA: &str = r#"ObjC.import('AppKit');
function run(argv) {
  var url = $.NSURL.fileURLWithPath(argv[0]);
  var opts = $.NSMutableDictionary.dictionary;
  opts.setObjectForKey($.NSNumber.numberWithInt(parseInt(argv[1], 10)), $.NSWorkspaceDesktopImageScalingKey);
  opts.setObjectForKey($.NSNumber.numberWithBool(argv[2] === 'true'), $.NSWorkspaceDesktopImageAllowClippingKey);
  var ws = $.NSWorkspace.sharedWorkspace;
  var screens = $.NSScreen.screens;
  var failed = 0;
  for (var i = 0; i < screens.count; i++) {
    if (!ws.setDesktopImageURLForScreenOptionsError(url, screens.objectAtIndex(i), opts, null)) {
      failed++;
    }
  }
  return failed === 0 ? 'ok' : 'failed on ' + failed + ' screen(s)';
}"#;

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
    fn portal_call_quotes_the_uri_and_asks_for_no_preview() {
        let args = portal_gdbus_args(
            "file:///home/a%20b/x.jpg",
            PortalTarget::Background,
            "wally1x2",
        );
        assert_eq!(args[0], "call");
        assert!(args.contains(&String::from(PORTAL_METHOD)));
        assert_eq!(args[args.len() - 3], "''");
        assert_eq!(args[args.len() - 2], "'file:///home/a%20b/x.jpg'");
        assert_eq!(
            args[args.len() - 1],
            "{'handle_token': <'wally1x2'>, 'show-preview': <false>, 'set-on': <'background'>}"
        );
        let lock = portal_gdbus_args("file:///x.jpg", PortalTarget::LockScreen, "t");
        assert!(lock.last().is_some_and(|o| o.contains("'lockscreen'")));
        // Quotes can never break out of the GVariant string.
        let odd = portal_gdbus_args("file:///it's.jpg", PortalTarget::Background, "t");
        assert_eq!(odd[odd.len() - 2], "'file:///its.jpg'");
    }

    #[test]
    fn reads_the_portal_answer_for_our_request_only() {
        let token = portal_token(7, 9);
        assert_eq!(token, "wally7x9");
        let done = "/org/freedesktop/portal/desktop/request/1_42/wally7x9: org.freedesktop.portal.Request.Response (uint32 0, @a{sv} {})";
        assert_eq!(portal_response_code(done, &token), Some(0));
        let declined = done.replace("uint32 0", "uint32 1");
        assert_eq!(portal_response_code(&declined, &token), Some(1));
        let other_request = done.replace("wally7x9", "wally7x99");
        assert_eq!(portal_response_code(&other_request, &token), None);
        assert_eq!(
            portal_response_code("Monitoring signals from all objects", &token),
            None
        );
    }

    #[test]
    fn kde_lock_screen_writes_the_greeter_image_key() {
        let args = kde_lock_screen_args("file:///p.jpg");
        assert_eq!(args[1], "kscreenlockerrc");
        assert_eq!(args.last().map(String::as_str), Some("file:///p.jpg"));
        assert!(args.windows(2).any(|w| w == ["--key", "Image"]));
    }

    #[test]
    fn mac_scaling_covers_every_fit_mode() {
        assert_eq!(mac_scaling(FitMode::Fill), (3, true));
        assert_eq!(mac_scaling(FitMode::Fit), (3, false));
        assert_eq!(mac_scaling(FitMode::Stretch).0, 1);
        assert_eq!(mac_scaling(FitMode::Center).0, 2);
        assert_eq!(mac_scaling(FitMode::Tile), mac_scaling(FitMode::Center));
        assert_eq!(mac_scaling(FitMode::Span), mac_scaling(FitMode::Fill));
        // Wally draws Blur itself at the screen's shape, so every desktop just fills with it.
        assert_eq!(mac_scaling(FitMode::Blur), mac_scaling(FitMode::Fill));
        assert_eq!(gnome_picture_option(FitMode::Blur), "zoom");
        assert!(MAC_SET_DESKTOP_JXA.contains("setDesktopImageURLForScreenOptionsError"));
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
        for fit in FitMode::ALL {
            assert!(!gnome_picture_option(fit).is_empty());
            assert!(!xfce_image_style(fit).is_empty());
            assert!(!sway_mode(fit).is_empty());
            assert!(feh_flag(fit).starts_with("--bg-"));
        }
    }

    #[test]
    fn xfce_fresh_profile_gets_a_background_per_monitor_and_workspace() {
        let xrandr = "Screen 0: minimum 8 x 8\neDP-1 connected primary 1920x1080+0+0\nHDMI-1 disconnected\nDP-2 connected 2560x1440+1920+0\n";
        let monitors = parse_xrandr_connected(xrandr);
        assert_eq!(monitors, ["eDP-1", "DP-2"]);
        let props = xfce_new_image_props(&monitors, 2);
        assert_eq!(
            props,
            [
                "/backdrop/screen0/monitoreDP-1/workspace0/last-image",
                "/backdrop/screen0/monitoreDP-1/workspace1/last-image",
                "/backdrop/screen0/monitorDP-2/workspace0/last-image",
                "/backdrop/screen0/monitorDP-2/workspace1/last-image",
            ]
        );
        assert_eq!(
            xfce_new_image_props(&[], 0),
            ["/backdrop/screen0/monitor0/workspace0/last-image"]
        );
        assert!(xfce_new_image_props(&[String::from("bad/name")], 1).is_empty());
    }
}
