# Changelog

All notable changes to **Wally** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Planned
- **v0.4:** Wikimedia Commons Picture of the Day (`PhotoSource` with TASL attribution & aspect filter).
- **v0.5:** macOS (`NSWorkspace`) and Linux (Wayland/X11) `WallpaperBackend` and scheduler adapters.

## [0.2.0] - 2026-12-07

### Added
- **App Icon & Branding:** Custom transparent squircle logo (`assets/wally-logo.png`, `assets/wally.ico`) embedded via `winresource` into `wally.exe` PE resources, `iced` titlebar/taskbar icon, header & About UI, and `tray-icon`.
- **Windows Setup Wizard (`installer/wally.iss`):** Per-user, zero-UAC Inno Setup `.exe` installer creating Desktop & Start Menu shortcuts, optional scheduled updates & tray mode tasks, and clean Apps & Features uninstall.
- **Quick Header Tray Toggle:** One-click `Tray: Off (0 MB Idle)` / `Tray: On` pill in the main header plus `--enable-tray` CLI flag.

## [0.1.1] - 2026-12-07

### Fixed
- Explicitly pass `image::ImageFormat::Jpeg` when saving resized preview/thumbnail `.jpg.tmp` staging files so `image` does not fail guessing the format from `.tmp`.
- Added regression unit test for `write_resized_jpeg` staging writes.

## [0.1.0] - 2026-12-07

### Added
- **Workspace & Core (`wally-core`):** `PhotoSource` trait, Bing `HPImageArchive.aspx` URL builder & JSON parser (`_UHD.jpg` vs `1920x1080`), atomic `CacheManifest` pruning protecting active & pinned entries, and update debounce + exponential backoff (`should_skip_update`).
- **Windows Platform (`wally-platform`):** `IDesktopWallpaper` COM wallpaper setter across monitors, WinRT `LockScreen::SetImageFileAsync` (64-bit), named single-instance mutex (`Local\wally-update`), and zero-UAC per-user Task Scheduler XML registration (`--install-task` / `--uninstall-task`).
- **Desktop App (`wally-app`):** Single binary `wally.exe` supporting headless `--update` (`0 MB` idle mode), `--force`, `--dry-run`, `--minimized`, offline-first `iced 0.14` gallery with 30-day thumbnail strip & `BoundedHandleCache`, full Settings & About panels, and opt-in live `tray-icon` mode.
- **Modern CI/CD & Agentic Engineering:** Multi-OS GitHub Actions CI (`fmt`, `clippy -D warnings`, `test`, `< 10 MB` release size gate, CLI smoke test, build artifact), `cargo-deny` (`deny.toml`), automated tagged GitHub Releases (`release.yml`), Dependabot, `SECURITY.md`, `CODEOWNERS`, and `AGENTS.md`.
