# AGENTS.md: guide for contributors and AI coding agents

This file is for anyone changing Wally's code, people and AI agents alike (Claude, Gemini / Antigravity, Copilot, Cursor and others). The plain-language overview for users is in [README.md](README.md), and what works today is in [FEATURES.md](FEATURES.md).

## What Wally is

Wally is a daily wallpaper app for Windows, macOS and Linux, written in Rust. It downloads free photos (Bing in 15 markets, Wikimedia Commons Picture of the Day, NASA Astronomy Picture of the Day), keeps a local library, sets the wallpaper on every monitor, and exits. The desktop UI uses `iced` 0.14 with the `tiny-skia` renderer; there is no web view.

## Project layout

```text
crates/
├── wally-core       # OS-independent rules: models, photo sources, parsers, cache and rotation
├── wally-platform   # OS adapters behind traits (wallpaper, lock screen, scheduler, single instance)
└── wally-app        # The single `wally` binary: CLI, iced UI, tray icon, updater
installer/           # Inno Setup 6 script for the Windows installer (wally.iss)
packaging/           # .desktop file, Info.plist, winget / Homebrew / Flatpak templates (see packaging/README.md)
assets/              # Logo (.png, .ico)
docs/                # ARCHITECTURE.md, DESIGN.md, MACOS_LINUX.md, screenshots/
.github/workflows/   # ci.yml, release.yml, screenshots.yml
```

## Where features live

| Feature | Code |
| :--- | :--- |
| Shared types and settings (`Settings`, `FitMode`, `RotationInterval`, `BingMarket`, `long_date`) | `crates/wally-core/src/model.rs` |
| `PhotoSource` trait | `crates/wally-core/src/source.rs` |
| Bing feed and parser | `crates/wally-core/src/bing.rs` |
| Wikimedia Commons Picture of the Day | `crates/wally-core/src/wikimedia.rs` |
| NASA Astronomy Picture of the Day | `crates/wally-core/src/apod.rs` |
| Library manifest, pruning, rotation order, hidden photos (`CacheManifest`) | `crates/wally-core/src/cache.rs` |
| Platform traits (`WallpaperBackend`, `LockScreenSetter`, `TaskScheduler`, `SingleInstanceGuard`, `WakeSignal`) | `crates/wally-platform/src/lib.rs` |
| Windows wallpaper, lock screen, Task Scheduler | `crates/wally-platform/src/windows.rs` |
| macOS (System Events, launchd) | `crates/wally-platform/src/macos.rs` |
| Linux desktops and systemd user timer | `crates/wally-platform/src/linux.rs`, `unix.rs`, `templates.rs` |
| Command-line flags and entry point | `crates/wally-app/src/main.rs` |
| Your own photo folders: finding photos, choosing the next one | `crates/wally-app/src/folders.rs` (setting it: `apply_next_folder_photo` in `updater.rs`) |
| Download, apply and rotate (`run_update`, `rotate_next_wallpaper`) | `crates/wally-app/src/updater.rs` |
| New version notice (`VersionCheck`, `Version`, GitHub release parser) | `crates/wally-core/src/release.rs`; the check itself is `check_for_new_version` in `crates/wally-app/src/updater.rs` |
| Blurred background fit: draws the picture, keeps only the one in use in `cache/composed/` | `crates/wally-app/src/compose.rs`, layout maths in `crates/wally-core/src/layout.rs` |
| Desktop UI screens, messages, `BoundedHandleCache` | `crates/wally-app/src/ui.rs` |
| Tray icon and menu | `crates/wally-app/src/tray.rs` |
| Translations (`tr`, `trf`, `long_date`, `Language`) and the language files | `crates/wally-app/src/i18n.rs`, `crates/wally-app/locales/*.json` |
| `settings.json` and `metadata.json` on disk (atomic writes, repair of corrupt files) | `crates/wally-app/src/storage.rs` |

User data lives in the per-user local data folder from the `directories` crate (`ProjectDirs::from("", "", "wally")`), for example `%LOCALAPPDATA%\wally\data` on Windows. It holds `settings.json`, `metadata.json`, `version-check.json` and the `cache/` folder.

## Rules that must not break

1. **0 MB idle by default.** When `settings.background_tray_mode` is `false`, `wally --update` exits as soon as it finishes, and closing the window ends the process.
2. **Offline-first startup.** The UI never waits on the network. It paints from `metadata.json` and the pre-sized thumbnails in `cache/thumb/` and `cache/preview/`.
3. **No ads, no telemetry, no browser or search changes.** Feedback only opens a pre-filled GitHub issue or copies diagnostics. Apart from photo downloads, the only network request is the new-version check: at most once a day, one anonymous request to GitHub's `releases/latest` API, off when `settings.check_for_new_versions` is `false`. Wally never downloads or installs a new version by itself.
4. **Size and memory budgets.** The Windows release `wally.exe` and the installer each stay under 10 MB (checked in CI). Image handles stay bounded with `BoundedHandleCache`; never decode full-size photos for the thumbnail strip.
5. **Pruning protects photos.** `CacheManifest::plan_prune` always keeps the active photo, the pinned photo, favourites and My collections. Photos in the user's own photo folders are read-only: Wally never writes, moves or deletes them, and `AppStorage::remove_if_exists` refuses any path outside the data folder.
6. **Crate boundaries.** `wally-core` does no file or network I/O in unit tests. OS-specific code goes in `wally-platform` behind a trait. `wally-app` wires them together.
7. **Credit every photo.** Keep each photo's author, licence and source page.

## Build and test

Rust 1.89 or newer (`rust-version` in `Cargo.toml`). Run these before every commit or pull request:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p wally-app
cargo run -p wally-app -- --update --dry-run   # fetches photo info only, changes nothing
```

On Linux, install `libssl-dev` and `pkg-config` first (`sudo apt-get install -y libssl-dev pkg-config`). The Windows installer needs Inno Setup 6: `iscc /DAppVersion=<version> installer/wally.iss`.

## Command-line flags

| Flag | What it does |
| :--- | :--- |
| *(none)* | Opens the desktop app |
| `--update` | Downloads new photos, sets the wallpaper, exits |
| `--force` | With `--update`, refreshes even if already checked today |
| `--dry-run` | Prints photo info without downloading or changing the wallpaper |
| `--install-task` / `--uninstall-task` | Turns daily background updates on or off (Task Scheduler, launchd or systemd) |
| `--enable-tray <true\|false>` | Saves the tray preference |
| `--minimized` | Starts hidden in the tray when tray mode is on |
| `--set-wallpaper <FILE>` | Hidden, for testing: sets that picture as the wallpaper right away |
| `--fit <MODE>` | With `--set-wallpaper`: Fill, Fit, Blur, Stretch, Tile, Center or Span |
| `--lock-screen` | With `--set-wallpaper`: also sets the lock screen |

## Conventions

- Commit messages and pull request titles say what changes for the user, in plain English.
- Add `///` doc comments on public items and a short "why" comment on anything non-obvious.
- Add or update unit tests when you change parsers, cache rules or rotation.
- When you change macOS or Linux wallpaper code, check the **Desktop test** workflow (`.github/workflows/desktop-test.yml`): it sets real wallpapers on macOS and an XFCE desktop and uploads screenshots.
- Check both the light and dark themes when you change `ui.rs`.
- Never put user-facing text straight in the UI code. Add a key to `crates/wally-app/locales/en.json` and the same key to every other language file, then use `tr("key")` or `trf("key", &[&value])`. A test fails if any language is missing a key or a `{0}` placeholder. Command-line output stays in English.
- Update [FEATURES.md](FEATURES.md), [README.md](README.md) and [CHANGELOG.md](CHANGELOG.md) in the same pull request as any change people can see.
- `main` is protected: changes go in through pull requests, and the CI checks must pass before merging.

## CI and releases

- `ci.yml` runs format, Clippy and tests on Windows, macOS and Linux, a `cargo-deny` licence and advisory audit, CLI smoke tests, and the Windows installer build with the 10 MB budget check.
- `screenshots.yml` takes real screenshots on all three systems and commits them to `docs/screenshots/`.
- `auto-release.yml` publishes releases by itself: when a change to `Cargo.toml` lands on `main` and there is no `v<version>` tag yet, it builds every download through `release.yml`, then creates the tag and publishes the GitHub Release with that version's section of `CHANGELOG.md` as the notes. If the tag exists, it does nothing. Afterwards `check-release.yml` downloads the published files on real macOS and Linux machines, checks them against `SHA256SUMS.txt`, installs them and runs a real update; run it by hand from the Actions tab to check any release. **To release, open a pull request that raises `version` in `Cargo.toml` and moves the `[Unreleased]` notes under a new `## [x.y.z] - date` heading, then merge it.**
- `release.yml` builds every download (Windows installer, `wally.exe` and zip; macOS `.dmg` and zip; Linux `.deb` and `.tar.gz`; `SHA256SUMS.txt`). Pushing a `v` tag by hand also publishes a release. It also fills in the winget, Homebrew and Flatpak files and uploads them as the `install-manifests` artifact; nothing is submitted to those stores automatically.
- To release: bump the version in `Cargo.toml` (workspace), `Cargo.lock` and `installer/wally.iss`, add the version to `CHANGELOG.md`, merge to `main`, then create a release on GitHub with a new tag such as `v0.5.0` on `main`.
