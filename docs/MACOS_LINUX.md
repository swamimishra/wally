# Wally on macOS and Linux

Wally's macOS and Linux support is new. It builds and passes its tests in CI on both systems, but it has not yet been tried on many real desktops. Please open an issue if something doesn't work on yours.

## macOS

| Feature | How it works | Notes |
| :--- | :--- | :--- |
| Wallpaper on every display and Space | `osascript` tells **System Events** to set every desktop's picture | The first time, macOS asks to let Wally control System Events. Choose **Allow** (System Settings → Privacy & Security → Automation). |
| Fit modes | Not available | macOS always uses its own "Fill Screen" scaling for pictures set this way. |
| Lock screen | Not available | macOS shows the desktop picture on the lock screen and doesn't let apps set a separate one. |
| Background updates | Per-user **launchd** agent at `~/Library/LaunchAgents/io.github.swamimishra.wally.update.plist` | Runs at login, daily at 09:00, and on your auto-rotate interval. Removed with `--uninstall-task` or by turning the setting off. |
| Tray icon | Menu bar icon (`tray-icon`) | |
| Dark mode | Follows **Appearance** in System Settings | |
| Add your own photos | Native file picker via `osascript` | |
| Largest display size | `system_profiler SPDisplaysDataType` | |

Downloads from the internet are unsigned for now, so macOS Gatekeeper may block the first launch. Right-click Wally and choose **Open** to allow it.

## Linux

| Feature | How it works | Notes |
| :--- | :--- | :--- |
| Wallpaper | The running desktop's own tool, picked from `XDG_CURRENT_DESKTOP` | GNOME, Ubuntu, Budgie, Pop!_OS and similar (`gsettings`), Cinnamon, MATE, KDE Plasma (`plasma-apply-wallpaperimage`), XFCE (`xfconf-query`), sway (`swaymsg`), and any other window manager if `feh` is installed. |
| Fit modes | ✅ on GNOME family, Cinnamon, MATE, XFCE, sway and `feh` | KDE Plasma uses its own setting. |
| Lock screen | GNOME family only | Other desktops show "not available". |
| Background updates | **systemd user timer** `wally-update.timer` in `~/.config/systemd/user/` | Runs a minute after login, daily at 09:00 (catching up if the computer was off), and on your auto-rotate interval. Without systemd, add `wally --update` to your desktop's startup apps. |
| Tray icon | StatusNotifierItem over D-Bus (`ksni`) | Works on KDE, XFCE, Cinnamon and most panels. Stock GNOME needs the "AppIndicator and KStatusNotifierItem Support" extension. |
| Dark mode | `gsettings` `color-scheme`, or a dark `GTK_THEME` | |
| Add your own photos | `zenity` or `kdialog` | Install one of them to use this button. |
| Largest display size | `xrandr` | Falls back to 1920×1080 when `xrandr` isn't available (for example on pure Wayland). |

## Shared details

- The "only one Wally at a time" lock is a lock file in `$XDG_RUNTIME_DIR` (or a private temporary folder when that is not set, as on macOS).
- Opening Wally a second time brings the open window to the front through a Unix socket in the same folder.
- Photos and settings are stored in the standard app data folder for each OS (`~/Library/Application Support/...` on macOS, `~/.local/share/...` on Linux).
