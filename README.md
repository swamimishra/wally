<p align="center">
  <img src="assets/wally-logo.png" alt="Wally Logo" width="112" />
</p>

<h1 align="center">Wally</h1>

<p align="center">
  <a href="https://github.com/swamimishra/wally/actions/workflows/ci.yml">
    <img src="https://github.com/swamimishra/wally/actions/workflows/ci.yml/badge.svg" alt="CI" />
  </a>
  <a href="https://github.com/swamimishra/wally/releases">
    <img src="https://img.shields.io/github/v/release/swamimishra/wally?label=release" alt="Release" />
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-MIT-blue.svg" alt="License: MIT" />
  </a>
  <img src="https://img.shields.io/badge/Made%20with%20%E2%9D%A4%EF%B8%8F-in%20India-FF9933.svg" alt="Made with Love in India" />
</p>

> **A crisp new photo on your desktop every day, from an app you never notice.**
> Zero ads, zero telemetry, zero browser nudges—and **0 MB idle RAM** by default (with an optional system tray toggle if you want it).

---

## Screenshots

Real screenshots, taken automatically by the [Screenshots workflow](.github/workflows/screenshots.yml) on GitHub's Windows, macOS and Linux machines with that day's photos.

| Windows | macOS | Linux |
| :---: | :---: | :---: |
| <img src="docs/screenshots/windows/home.png" alt="Wally home screen on Windows" width="260" /> | <img src="docs/screenshots/macos/home.png" alt="Wally home screen on macOS" width="260" /> | <img src="docs/screenshots/linux/home.png" alt="Wally home screen on Linux" width="260" /> |

| Library | Settings: source and market | Dark theme |
| :---: | :---: | :---: |
| <img src="docs/screenshots/windows/library.png" alt="Wally library" width="260" /> | <img src="docs/screenshots/windows/settings.png" alt="Wally settings with wallpaper source and Bing market pickers" width="260" /> | <img src="docs/screenshots/windows/home-dark.png" alt="Wally home screen in dark theme" width="260" /> |

---

## Install on Windows

Download **`Wally-Setup-<version>-x86_64.exe`** from [GitHub Releases](https://github.com/swamimishra/wally/releases) for a clean, zero-UAC Windows installation wizard (Desktop & Start Menu shortcuts, optional daily background updates, optional system tray mode, and clean Apps & Features uninstall)—or download portable `wally.exe`.

## Install on macOS or Linux (new)

Every release on [GitHub Releases](https://github.com/swamimishra/wally/releases) includes:

- **macOS (Apple Silicon and Intel):** `Wally-<version>-macos-universal.dmg` (drag Wally to Applications) or `Wally-macos-universal.zip`. The app isn't notarized yet, so the first time, right-click Wally and choose **Open**.
- **Linux (x86_64):** `wally_<version>_amd64.deb` for Debian and Ubuntu (`sudo apt install ./wally_<version>_amd64.deb`), or `wally-linux-x86_64.tar.gz` with the `wally` binary, a `.desktop` file and an icon.
- **`SHA256SUMS.txt`** to check any download.

Or build it from source with Rust 1.89 or newer:

```bash
git clone https://github.com/swamimishra/wally && cd wally
cargo build --release -p wally-app
./target/release/wally                  # open the app
./target/release/wally --install-task   # turn on daily background updates
```

What works on each desktop, and what doesn't yet, is in [docs/MACOS_LINUX.md](docs/MACOS_LINUX.md).

---

## Why Wally?

Existing daily wallpaper apps often stay resident in RAM 24/7, ship heavy browser/Electron runtimes, push ads or promotional wallpapers, or nudge your default browser and search settings.

**Wally** is built in pure Rust around a single rule: **do one job cleanly and get out of the way.**

- **0 MB idle by default:** `wally.exe --update` runs via Windows Task Scheduler (zero UAC), applies today's wallpaper across all monitors (and optionally lock screen), prunes old cache files, and exits. Closing the app window terminates the process completely.
- **Opt-in system tray mode:** Toggle **"Keep icon in system tray when closing"** in Settings (or during installation) to hide to the Windows notification area (`tray-icon`) with *Open*, *Update Today's Photo*, *Next Cached Photo*, and *Quit*.
- **Pure Rust UI (`iced`):** No Electron, no WebView2, no HTML/CSS—rendered directly with `iced` `tiny-skia` (~45 MB Working Set / ~18 MB private RAM when open) and a bounded image handle cache.
- **Zero-UAC Windows Task Scheduler:** Registers per-user `LogonTrigger` + daily `CalendarTrigger` with `StartWhenAvailable` and `LeastPrivilege` from Settings or via `--install-task` / `--uninstall-task`.
- **Free photo sources, no sign-up:** **Bing** (all 15 markets, pick your default market), **Wikimedia Commons Picture of the Day** and **NASA Astronomy Picture of the Day**. Pick where your wallpaper comes from; the library can collect from all three. Every photo keeps its author and licence.
- **Shuffle your favorites:** auto-rotate every 1 to 12 hours through your whole library or only your favorites, in order or at random.

---

## Performance & Size Budgets

| Metric | Target | Strategy |
| :--- | :--- | :--- |
| **Installer download** | `< 10 MB` | Inno Setup LZMA2 (`~3 MB` setup exe; `< 10 MB` standalone `wally.exe`) |
| **Idle RAM (default mode)** | `0 MB` | Scheduled `--update` exits; window close terminates process |
| **Open-window RAM** | `< 60 MB` | Pre-generated thumbnails + `BoundedHandleCache` in `iced` |
| **Window open time** | `< 300 ms` | Offline-first startup from local `metadata.json` |
| **Background `--update`** | `< 200 ms` local overhead | Named mutex + debounce/exponential backoff + atomic writes |
| **Disk cache** | Up to 90 days (stored locally) | Rolling retention (15–90 days, default 90) always protecting active, pinned & favorite photos |

*(Every push & PR verifies both `wally.exe` and `Wally-Setup.exe` stay `< 10 MB` in GitHub Actions.)*

---

## Workspace & Engineering Architecture

```text
assets/             # Transparent squircle app logo (.png & multi-size .ico)
installer/          # Inno Setup 6 zero-UAC Windows installer (Wally-Setup.exe)
crates/
├── wally-core      # OS-independent domain models, PhotoSource trait, Bing parser, debounce/backoff, pruning
├── wally-platform  # OS traits + Windows (COM/WinRT), macOS (System Events, launchd) and Linux (desktop tools, systemd) backends
└── wally-app       # Single binary entrypoint: CLI (`--update`, `--install-task`) + `iced` UI + opt-in `tray-icon`
```

- **Modern CI/CD Pipeline:** Cross-OS `fmt`, `clippy -D warnings`, and `test` matrix (`windows-latest`, `ubuntu-latest`, `macos-latest`, with full app builds and CLI smoke tests on all three), `cargo-deny` license/RustSec audit (`deny.toml`), Windows release binary & Inno Setup installer build + `< 10 MB` budget gates + CLI smoke tests, Dependabot, and automated GitHub Releases (`.github/workflows/release.yml`).
- **Feature Map:** See [FEATURES.md](FEATURES.md) for what works today, what is partial, and what is planned.
- **Agentic Engineering Ready:** See [AGENTS.md](AGENTS.md), [docs/DESIGN.md](docs/DESIGN.md), and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

---

## Usage & Development

```powershell
# Quality checks (run before every commit)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p wally-app

# Build Windows Setup installer (requires Inno Setup 6)
iscc /DAppVersion=0.4.0 installer/wally.iss

# CLI modes
cargo run -p wally-app                         # Open desktop UI
cargo run -p wally-app -- --update --dry-run   # Fetch metadata without touching wallpaper
cargo run -p wally-app -- --update --force     # Force refresh and apply
cargo run -p wally-app -- --install-task       # Register zero-UAC daily task
cargo run -p wally-app -- --uninstall-task     # Remove scheduled task
```

---

## Built in Public & Credits

**Made with ❤️ in India** — Wally is an open-source project built transparently in public by [Swami Mishra](https://github.com/swamimishra) with architecture, engineering, and code collaboration from **Claude (Anthropic)** and **Gemini / Antigravity**.

Issues, feature ideas, and pull requests are welcome! Read [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md) for workspace boundaries, then run the full `cargo fmt`, `clippy`, and `test` checks before opening a PR.

Licensed under the [MIT License](LICENSE).
