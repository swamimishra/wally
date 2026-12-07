# Wally

[![CI](https://github.com/swamimishra/wally/actions/workflows/ci.yml/badge.svg)](https://github.com/swamimishra/wally/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

> **A crisp new photo on your desktop every day, from an app you never notice.**
> Zero ads, zero telemetry, zero browser nudges—and **0 MB idle RAM** by default (with an optional system tray mode if you want it).

---

## Why Wally?

Existing daily wallpaper apps often stay resident in RAM 24/7, ship heavy browser/Electron runtimes, push ads or promotional wallpapers, or nudge your default browser and search settings.

**Wally** is built in pure Rust around a single rule: **do one job cleanly and get out of the way.**

- **0 MB idle by default:** `wally.exe --update` runs from Task Scheduler, applies today's wallpaper across all monitors, prunes old cache files, and exits. Closing the app window terminates the process completely.
- **Optional background tray mode:** Prefer a quick tray menu? Toggle **"Keep running in system tray"** in Settings (`opt-in`).
- **Pure Rust UI (`iced`):** No Electron, no WebView2, no HTML/CSS—direct GPU rendering (`wgpu`) with `tiny-skia` software fallback.
- **Cross-platform architecture:** Windows first (`IDesktopWallpaper`), with OS traits designed cleanly for macOS and Linux next.
- **Pluggable photo sources:** Starting with **Bing Daily Feed** for personal/dev dogfooding (`v0.1`), followed by **Wikimedia Commons Picture of the Day** (`v0.4`) as the open-licensed public release default.

---

## Performance & Size Budgets

| Metric | Target | Strategy |
| :--- | :--- | :--- |
| **Release binary** | `< 10 MB` | Single `.exe`, `opt-level = "s"`, LTO, stripped symbols, native TLS |
| **Idle RAM (default mode)** | `0 MB` | Scheduled `--update` exits; window close terminates process |
| **Open-window RAM** | `< 60 MB` | Pre-generated thumbnails + bounded texture cache in `iced` |
| **Window open time** | `< 300 ms` | Strictly offline-first startup from local `metadata.json` |
| **Background `--update`** | `< 200 ms` local overhead | Named mutex + atomic file swaps + conditional downloads |
| **Disk cache** | ~30 days (configurable) | Rolling pruning that always protects active & pinned photos |

*(Release CI checks binary size on every build.)*

---

## Workspace Architecture

```text
crates/
├── wally-core      # OS-independent domain models, PhotoSource trait, Bing parser, cache/pin rules
├── wally-platform  # Cross-platform OS traits (WallpaperSetter, SingleInstanceGuard) + Windows COM impl
└── wally-app       # Single binary entrypoint: `--update` headless CLI + `iced` UI
```

See [docs/DESIGN.md](docs/DESIGN.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for full details.

---

## Roadmap

- **v0.1 — Core & Headless Updater (In Progress):** `wally-core`, `PhotoSource` trait, Bing Daily Feed parser/client, Windows `IDesktopWallpaper` COM setter, `--update` CLI, atomic cache & pruning.
- **v0.2 — `iced` Gallery UI:** Offline-first preview window, 30-day horizontal thumbnail strip, Pin ("Keep this one"), Fit mode & retention settings.
- **v0.3 — Optional Tray & Task Scheduler:** User-selectable system tray toggle (`tray-icon`) and zero-UAC per-user Windows Task Scheduler registration.
- **v0.4 — Wikimedia Commons POTD & Public Release:** Key-free open-licensed default source with full TASL attribution, NASA APOD option, signed release builds.
- **v0.5 — Linux & macOS:** Native Wayland/X11 and macOS wallpaper & scheduler backends.

---

## Development

```powershell
# Format, lint, and run all unit tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Run the GUI shell or headless update
cargo run -p wally-app
cargo run -p wally-app -- --update --dry-run
```

---

## Built in Public & Credits

Wally is being built openly on GitHub by [Swami Mishra](https://github.com/swamimishra) with architecture, engineering, and code collaboration from **Gemini / Antigravity**.

Licensed under the [MIT License](LICENSE).
