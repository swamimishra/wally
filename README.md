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

> **A beautiful new photo on your desktop every day, from an app you never notice.**
> Free and open source. No ads, no tracking, no sign-up.

---

## What Wally does

- **A new wallpaper every day.** Wally picks a fresh photo each morning and sets it on every screen you have.
- **Photos from around the world.** It collects Bing's photo of the day from 15 countries, Wikimedia Commons' picture of the day and NASA's astronomy picture of the day. You choose which one becomes your wallpaper.
- **Your own photos too.** Pick a folder of family or travel photos and Wally turns your desktop into a photo wall, a new memory each day. It only reads the folder and never changes your photos.
- **Your own library.** Every photo is saved on your computer, so you can browse them, set any one as your wallpaper, and keep your favourites forever. You can add your own pictures too.
- **Changes through the day if you like.** Wally can switch to another saved photo every 1, 3, 6 or 12 hours, even when you're offline. Use your whole library or only your favourites, in order or shuffled.
- **You stay in charge.** Pause wallpaper changes when you love the one you have, and hide any photo you don't want to see again. You can unhide it later.
- **Your lock screen too.** Optionally use the same photo on the lock screen (Windows, and GNOME, KDE Plasma or Cinnamon on Linux). macOS always shows your desktop picture there.
- **Stays out of your way.** Wally does its job and closes, so it uses no memory while you work. You can keep a small icon near the clock instead if you prefer.
- **Light and dark look.** The app follows your system's light or dark setting.
- **In your language.** English, Spanish, French, German, Portuguese, Hindi, Japanese or Simplified Chinese. Wally picks your computer's language by default.
- **Credits every photographer.** Each photo keeps its author and licence.
- **The story behind each photo.** A short description sits under today's photo, with a Learn more link to the photo's own page. The tray menu has it too.
- **Tells you about new versions.** When a newer Wally is out, a small notice on the Home screen links to the download page. Wally never installs anything by itself, and you can turn the check off.
- **Tall photos look good too.** The Blurred background fit shows the whole photo on a soft, blurred copy of itself, so nothing is cut off and there are no black bars.
- **Works on Windows, macOS and Linux.** Small, quick downloads.

The full list, with what works today and what's coming, is in the **[feature map](FEATURES.md)**.

---

## Screenshots

Real screenshots, taken automatically on Windows, macOS and Linux with that day's photos.

| Windows | macOS | Linux |
| :---: | :---: | :---: |
| <img src="docs/screenshots/windows/home.png" alt="Wally home screen on Windows" width="260" /> | <img src="docs/screenshots/macos/home.png" alt="Wally home screen on macOS" width="260" /> | <img src="docs/screenshots/linux/home.png" alt="Wally home screen on Linux" width="260" /> |

| Library | Settings | Dark look |
| :---: | :---: | :---: |
| <img src="docs/screenshots/windows/library.png" alt="Wally library" width="260" /> | <img src="docs/screenshots/windows/settings.png" alt="Wally settings with wallpaper source and Bing market pickers" width="260" /> | <img src="docs/screenshots/windows/home-dark.png" alt="Wally home screen in dark theme" width="260" /> |

---

## Download and install

Go to **[Releases](https://github.com/swamimishra/wally/releases)** and download the file for your computer.

**Windows**
1. Download `Wally-Setup-<version>-x86_64.exe`.
2. Open it and follow the steps. No administrator password is needed.
3. Open Wally and click **Refresh** to get today's photos. You can uninstall it any time from Windows Settings → Apps.

Prefer no installer? Download `wally.exe` and run it from anywhere.

**macOS** (Apple Silicon and Intel)
1. Download `Wally-<version>-macos-universal.dmg` and open it.
2. Drag Wally into Applications.
3. The first time, right-click Wally and choose **Open** (the app isn't notarized by Apple yet).

**Linux** (64-bit)
- Debian or Ubuntu: download `wally_<version>_amd64.deb`, then run `sudo apt install ./wally_<version>_amd64.deb`.
- Any other distribution: download `wally-linux-x86_64.tar.gz` and unpack it. It has the `wally` program, a menu entry and an icon.

Each release also has a `SHA256SUMS.txt` file if you want to check your download. What works on each Mac and Linux desktop is in [docs/MACOS_LINUX.md](docs/MACOS_LINUX.md).

---

## For developers

### Why Wally?

Existing daily wallpaper apps often stay resident in RAM 24/7, ship heavy browser/Electron runtimes, push ads or promotional wallpapers, or nudge your default browser and search settings.

**Wally** is built in pure Rust around a single rule: **do one job cleanly and get out of the way.**

- **0 MB idle by default:** `wally.exe --update` runs via Windows Task Scheduler (zero UAC), applies today's wallpaper across all monitors (and optionally lock screen), prunes old cache files, and exits. Closing the app window terminates the process completely.
- **Opt-in system tray mode:** Toggle **"Keep icon in system tray when closing"** in Settings (or during installation) to hide to the Windows notification area (`tray-icon`) with *Open*, *Update Today's Photo*, *Next Cached Photo*, and *Quit*.
- **Pure Rust UI (`iced`):** No Electron, no WebView2, no HTML/CSS—rendered directly with `iced` `tiny-skia` (~45 MB Working Set / ~18 MB private RAM when open) and a bounded image handle cache.
- **Zero-UAC Windows Task Scheduler:** Registers per-user `LogonTrigger` + daily `CalendarTrigger` with `StartWhenAvailable` and `LeastPrivilege` from Settings or via `--install-task` / `--uninstall-task`.
- **Free photo sources, no sign-up:** **Bing** (all 15 markets, pick your default market), **Wikimedia Commons Picture of the Day** and **NASA Astronomy Picture of the Day**. Pick where your wallpaper comes from; the library can collect from all three. Every photo keeps its author and licence.

---

### Performance & Size Budgets

| Metric | Target | Strategy |
| :--- | :--- | :--- |
| **Installer download** | `< 10 MB` | Inno Setup LZMA2 (`~3 MB` setup exe; `< 10 MB` standalone `wally.exe`) |
| **Idle RAM (default mode)** | `0 MB` | Scheduled `--update` exits; window close terminates process |
| **Open-window RAM** | `< 60 MB` | Pre-generated thumbnails + `BoundedHandleCache` in `iced` |
| **Window open time** | `< 300 ms` | Offline-first startup from local `metadata.json` |
| **Background `--update`** | `< 200 ms` local overhead | Named mutex + debounce/exponential backoff + atomic writes |
| **Disk cache** | Up to 200 photos (stored locally) | Keeps 15, 30, 60, 90 or 200 online photos (default 90); always protects active, pinned & favorite photos |

*(Every push & PR verifies both `wally.exe` and `Wally-Setup.exe` stay `< 10 MB` in GitHub Actions.)*

---

### Workspace & Engineering Architecture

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

### Build from source and run checks

```powershell
# Build from source (Rust 1.89 or newer)
git clone https://github.com/swamimishra/wally && cd wally
cargo build --release -p wally-app

# Quality checks (run before every commit)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p wally-app

# Build Windows Setup installer (requires Inno Setup 6)
iscc /DAppVersion=0.6.0 installer/wally.iss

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
