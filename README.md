# Wally

[![CI](https://github.com/swamimishra/wally/actions/workflows/ci.yml/badge.svg)](https://github.com/swamimishra/wally/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

> **A crisp new photo on your desktop every day, from an app you never notice.**
> Zero ads, zero telemetry, zero browser nudges—and **0 MB idle RAM** by default (with an optional system tray mode if you want it).

---

## Why Wally?

Existing daily wallpaper apps often stay resident in RAM 24/7, ship heavy browser/Electron runtimes, push ads or promotional wallpapers, or nudge your default browser and search settings.

**Wally** is built in pure Rust around a single rule: **do one job cleanly and get out of the way.**

- **0 MB idle by default:** `wally.exe --update` runs via Windows Task Scheduler (zero UAC), applies today's wallpaper across all monitors (and optionally lock screen), prunes old cache files, and exits. Closing the app window terminates the process completely.
- **Opt-in system tray mode:** Toggle **"Keep running in system tray when closing window"** in Settings to hide to the Windows notification area (`tray-icon`) with *Open*, *Update Today's Photo*, *Next Cached Photo*, and *Quit*.
- **Pure Rust UI (`iced`):** No Electron, no WebView2, no HTML/CSS—direct GPU rendering (`wgpu`) with `tiny-skia` software fallback and a bounded image handle cache.
- **Zero-UAC Windows Task Scheduler:** Registers per-user `LogonTrigger` + daily `CalendarTrigger` with `StartWhenAvailable` and `LeastPrivilege` from Settings or via `--install-task` / `--uninstall-task`.
- **Pluggable photo sources:** Starting with **Bing Daily Feed** (`v0.1`–`v0.3`), followed by **Wikimedia Commons Picture of the Day** (`v0.4`) as the open-licensed public release default.

---

## Performance & Size Budgets

| Metric | Target | Strategy |
| :--- | :--- | :--- |
| **Release binary** | `< 10 MB` | Single `.exe`, `opt-level = "s"`, LTO, stripped symbols, OS `native-tls` |
| **Idle RAM (default mode)** | `0 MB` | Scheduled `--update` exits; window close terminates process |
| **Open-window RAM** | `< 60 MB` | Pre-generated thumbnails + `BoundedHandleCache` in `iced` |
| **Window open time** | `< 300 ms` | Offline-first startup from local `metadata.json` |
| **Background `--update`** | `< 200 ms` local overhead | Named mutex + debounce/exponential backoff + atomic writes |
| **Disk cache** | ~30 days (configurable) | Rolling pruning that always protects active & pinned photos |

*(Every push & PR verifies the `< 10 MB` release binary budget in GitHub Actions.)*

---

## Workspace & Engineering Architecture

```text
crates/
├── wally-core      # OS-independent domain models, PhotoSource trait, Bing parser, debounce/backoff, pruning
├── wally-platform  # Cross-platform OS traits (WallpaperBackend, LockScreenSetter, TaskScheduler, Mutex)
└── wally-app       # Single binary entrypoint: CLI (`--update`, `--install-task`) + `iced` UI + opt-in `tray-icon`
```

- **Modern CI/CD Pipeline:** Cross-OS `fmt`, `clippy -D warnings`, and `test` matrix (`windows-latest`, `ubuntu-latest`, `macos-latest`), `cargo-deny` license/RustSec supply-chain checks (`deny.toml`), Windows release binary size gate + CLI smoke tests + artifact uploads, Dependabot, and tag-driven GitHub Releases (`.github/workflows/release.yml`).
- **Agentic Engineering Ready:** See [AGENTS.md](AGENTS.md), [docs/DESIGN.md](docs/DESIGN.md), and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

---

## Usage & Development

```powershell
# Quality checks (run before every commit)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p wally-app

# CLI modes
cargo run -p wally-app                         # Open desktop UI
cargo run -p wally-app -- --update --dry-run   # Fetch metadata without touching wallpaper
cargo run -p wally-app -- --update --force     # Force refresh and apply
cargo run -p wally-app -- --install-task       # Register zero-UAC daily task
cargo run -p wally-app -- --uninstall-task     # Remove scheduled task
```

---

## Built in Public & Credits

Wally is built openly on GitHub by [Swami Mishra](https://github.com/swamimishra) with architecture, engineering, and code collaboration from **Gemini / Antigravity**.

Licensed under the [MIT License](LICENSE).
