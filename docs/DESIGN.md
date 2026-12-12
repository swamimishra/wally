# Wally — Design & MVP Specification

**Status:** Active Development (`v0.1` Core & Bing Prototype) · **License:** MIT

---

## 1. Problem & Pitch

Daily wallpaper utilities often carry heavy RAM/disk overhead, bundle web runtimes, or erode user trust with promotional wallpapers and browser/search nudges.

**Pitch:** A crisp new photo on every monitor each day from an app you never notice. Zero idle RAM by default (with an optional tray toggle), a tiny native Rust binary, zero ads, zero telemetry, and zero changes to your browser or search engine.

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
- **Automatic daily updates:** Fresh photo applied across all monitors with no user action.
- **Zero idle footprint by default:** No resident background process (`0 MB` RAM when closed), plus an **opt-in System Tray toggle** in Settings for users who want quick tray access.
- **Instant pure-Rust UI:** `iced` (`tiny-skia`) opens offline-first (`< 300 ms`) from local cache with ~45 MB Working Set RAM and smooth scrolling.
- **Cross-platform roadmap:** Windows first, keeping OS APIs behind traits so Linux (Wayland/X11) and macOS drop in cleanly.

### Anti-Goals (Hard Failures)
- Ads, sponsored images, or promotional wallpapers.
- Modifying default browsers, search engines, or browser extensions.
- Always-running resident processes forced on the user, or unbounded disk cache growth.

---

## 3. Execution Modes

One Rust executable (`wally.exe`) built with `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` so scheduled runs never flash a console window.

### A. Background Mode (`wally.exe --update`)
- Triggered by Windows Task Scheduler (per-user, *Run only when user is logged on*, lowest privileges).
- Guards against concurrent runs with a named mutex (`Local\wally-update`).
- Queries the default source and, when "Fill library from every source" is on, the others too (Bing, all 15 markets; Wikimedia Commons POTD; NASA APOD) and selects resolution using largest monitor dimensions.
- Downloads full-resolution image if uncached, generates lightweight preview/thumbnail assets, and updates `metadata.json` atomically (`temp + rename`).
- Unless **Pinned**, calls `IDesktopWallpaper::SetWallpaper(None, abs_path)` and `SetPosition(...)` for the selected fit mode.
- Prunes cached days older than `retention_days` while **always protecting the currently active and pinned entries**, then exits (`0 MB` idle).

### B. Window Mode (`wally.exe`, default)
- Opens **offline-first** from local `metadata.json` and cached thumbnails.
- Displays today's (or selected) photo, title, location, credit/attribution, 30-day cached strip, Previous/Next navigation, **Pin ("Keep this one")**, and **Settings** (including **Keep running in system tray** toggle).
- In default mode (`background_tray_mode = false`), closing the window terminates the process immediately. When `background_tray_mode = true`, closing hides to `tray-icon` with *Open*, *Update Now*, *Next*, and *Quit* actions.

---

## 4. Photo Source Strategy

| Source | Phase | Notes |
| :--- | :--- | :--- |
| **Bing Daily Feed** (`HPImageArchive.aspx`) | **v0.1 (Dev / Personal First)** | Capped at `n = 8` (`idx=0..7`), rich metadata, `_UHD.jpg` support. Dev/personal use only due to Microsoft asset terms. |
| **Wikimedia Commons POTD** | **Added (no key)** | No API key required, open licenses with full TASL attribution + aspect-ratio/resolution filter. |
| **NASA APOD** | **Added (shared DEMO_KEY, optional personal key)** | Mostly US public domain (`media_type == "image"` + `copyright` field checks). |

---

## 5. Budgets

- **Release binary:** `< 10 MB` (`opt-level = "s"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`, `ureq` with OS `native-tls`).
- **Idle RAM (default mode):** `0 MB`.
- **Open-window RAM:** `< 60 MB` (`iced` `wgpu` + pre-generated thumbnails + bounded texture cache).
- **Window open time:** `< 300 ms` (offline-first).
- **Background `--update`:** `< 200 ms` local overhead; 10–15 s network timeout cap.
- **Disk cache:** ~30 days rolling (configurable; active + pinned protected).
