# Wally Feature Map

What Wally can do today, and what's still coming. Up to date with **v0.6.0** and everything merged into `main` since.

**Legend:** ✅ Working · 🟡 Partly working · 🗓️ Planned · ❌ Not planned

## In plain words

| What you get | Status |
| :--- | :---: |
| A new wallpaper every day, on every screen | ✅ |
| Photos from Bing in 15 countries, Wikimedia Commons and NASA | ✅ |
| Choose where your wallpaper comes from, and which Bing country | ✅ |
| A library of saved photos you can browse and pick from | ✅ |
| Favourites that are never deleted | ✅ |
| Add your own pictures | ✅ |
| Use a folder of your own photos as your wallpaper, like a photo wall | ✅ |
| Switch to another saved photo every 1, 3, 6 or 12 hours, even offline | ✅ |
| Rotate through only your favourites, in order or shuffled | ✅ |
| Pause wallpaper changes, and hide photos you don't want to see again | ✅ |
| The same photo on your lock screen | ✅ Windows · ✅ GNOME, KDE Plasma, Cinnamon on Linux · macOS uses your desktop picture |
| No memory used while you work, or a small icon near the clock if you prefer | ✅ |
| Light and dark look that follows your system | ✅ |
| The app in English, Spanish, French, German, Portuguese, Hindi, Japanese or Simplified Chinese | ✅ (machine-made translations; corrections welcome) |
| Full dates, like "Saturday, 12 December 2026" | ✅ |
| Each photo's photographer and licence shown | ✅ |
| The story behind each photo, with a Learn more link to its own page | ✅ |
| A notice when a new version of Wally is out (you decide whether to install it) | ✅ |
| Windows installer, no administrator password needed | ✅ |
| macOS and Linux apps | 🟡 New; works in testing, not yet tried on many computers |
| Install with one command (winget, Homebrew, Flatpak) | 🗓️ Files ready, not yet published |
| Send feedback or report a problem on GitHub, with no tracking | ✅ |

## Technical details

The map and tables below are for contributors. They say where each feature lives in the code.

```mermaid
flowchart LR
    W((Wally))

    W --> SRC[Photo sources]
    SRC --> S1[Bing: all 15 markets, 15 days ✅]
    SRC --> S2[Cross-market duplicate removal ✅]
    SRC --> S3[Default market and source ✅]
    SRC --> S4[Wikimedia Commons POTD ✅]
    SRC --> S5[NASA APOD ✅]
    SRC --> S6[Your own photo folders ✅]

    W --> APPLY[Wallpaper]
    APPLY --> A1[All monitors, 7 fit modes ✅]
    APPLY --> A2[Lock screen sync ✅]
    APPLY --> A3[Auto-rotate 1h to 12h ✅]
    APPLY --> A5[Shuffle favorites ✅]
    APPLY --> A6[Pause changes ✅]
    APPLY --> A4[macOS and Linux 🟡]

    W --> BG[Background and system]
    BG --> B1[Headless --update, 0 MB idle ✅]
    BG --> B2[Zero-UAC Task Scheduler ✅]
    BG --> B3[Opt-in tray mode ✅]
    BG --> B4[Single instance and debounce ✅]

    W --> LIB[Library and cache]
    LIB --> L1[Offline-first thumbnails ✅]
    LIB --> L2[Favorites ✅]
    LIB --> L3[My collections import ✅]
    LIB --> L4[Keep 15 to 200 photos ✅]
    LIB --> L5[Written-out dates ✅]
    LIB --> L6[Hide and unhide photos ✅]

    W --> UI[Desktop app]
    UI --> U1[Home, Library, Settings, About ✅]
    UI --> U2[Light and dark theme sync ✅]
    UI --> U3[Feedback to GitHub Issues ✅]
    UI --> U4[8 languages ✅]
    UI --> U5[About this photo ✅]
    UI --> U6[New version notice ✅]

    W --> SHIP[Distribution]
    SHIP --> D1[Inno Setup installer ✅]
    SHIP --> D2[Portable exe and SHA256 sums ✅]
    SHIP --> D3[CI size budget under 10 MB ✅]
    SHIP --> D4[macOS and Linux downloads ✅]
    SHIP --> D5[winget, Homebrew, Flatpak 🟡]

    classDef partial stroke-dasharray: 5 5;
    class A4,D5 partial;
```

## Photo sources

| Feature | Status | Notes |
| :--- | :---: | :--- |
| Bing daily photo feed | ✅ | Fetches all 15 Bing markets across Bing's 15-day archive and records which markets showed each photo (`wally-core/src/bing.rs`, `wally-app/src/updater.rs`). |
| Duplicate removal across markets | ✅ | The same `OHR.<slug>` image is stored once (`Settings::deduplicate_photos`). |
| UHD or 1080p selection | ✅ | Picks `_UHD.jpg` when the largest monitor is above 1920x1080. |
| Default Bing market | ✅ | Settings → **Default Bing market** picks which market's photo becomes the wallpaper; every market's photos still go in the library. |
| Wikimedia Commons Picture of the Day | ✅ | No key. Keeps author, licence and file page (`wally-core/src/wikimedia.rs`). Closes [#7](https://github.com/swamimishra/wally/issues/7). |
| NASA Astronomy Picture of the Day | ✅ | Shared `DEMO_KEY` by default, optional personal key in Settings. When NASA's API is down, Wally reads the APOD feed on NASA's new site (science.nasa.gov) instead. Videos skipped; copyright or public-domain credit kept (`wally-core/src/apod.rs`). |
| Wallpaper source and "fill library from every source" | ✅ | Pick the source for your wallpaper; by default the library collects from all three. |
| Unsplash, Pexels | ❌ | Left out: they need a registered developer key and have attribution and hotlinking rules that don't fit a keyless app. |

## Wallpaper

| Feature | Status | Notes |
| :--- | :---: | :--- |
| Set wallpaper on every monitor | ✅ | Windows `IDesktopWallpaper` (`wally-platform/src/windows.rs`). |
| Fit modes | ✅ | Fill, Fit, Blurred background, Stretch, Tile, Center, Span (`FitMode`) on Windows, macOS and most Linux desktops. Blurred background draws the whole photo on a blurred copy of itself at the size of the largest screen (`crates/wally-app/src/compose.rs`) and sets that picture with Fill, so it looks the same everywhere. On macOS, Tile shows the picture centered, because macOS has no tiling. |
| Lock screen sync | ✅ | Optional. Windows WinRT `LockScreen` API (64-bit builds); GNOME, KDE Plasma and Cinnamon on Linux, or the wallpaper portal where the desktop offers it. macOS doesn't let apps set a separate lock screen picture. |
| Auto-rotate through cached photos | ✅ | Daily, or every 1, 3, 6 or 12 hours via Task Scheduler repetition; works offline. |
| Shuffle favorites | ✅ | With auto-rotate on, **Rotate favorites only** limits it to your favorites and **Shuffle** picks the next photo at random (never the current one). Needs at least two favorites. |
| macOS and Linux backends | ✅ | macOS: every display through the system's own wallpaper call (System Events as a fallback), all fit modes, launchd for background updates. Linux: GNOME, Ubuntu, Cinnamon, MATE, KDE Plasma, XFCE, sway, `feh`, and the desktop's wallpaper portal for anything else and inside Flatpak; systemd user timer. Tested on real XFCE and GNOME Shell desktops and on GitHub's Mac machines by the **Desktop test** workflow. See [docs/MACOS_LINUX.md](docs/MACOS_LINUX.md). |

## Background and system

| Feature | Status | Notes |
| :--- | :---: | :--- |
| Headless `--update` that exits | ✅ | 0 MB idle by default; `--dry-run` and `--force` flags. |
| Zero-UAC scheduled task | ✅ | Per-user logon + daily trigger, `--install-task` / `--uninstall-task`. |
| Opt-in system tray | ✅ | Open, Update Today's Photo, Next Cached Photo, About Today's Photo, Pause Wallpaper Changes (a check mark while paused), Quit (`wally-app/src/tray.rs`). |
| Pause wallpaper changes | ✅ | `Settings::pause_changes`: the daily update still fills the library but doesn't set the wallpaper, and rotation doesn't run. Setting a photo by hand still works. |
| Single instance, debounce and retry backoff | ✅ | Named mutexes; a second launch focuses the running window. The first update after an upgrade, or after sources or markets are added, runs at once (also when the app opens) so the library fills straight away. |

## Library and cache

| Feature | Status | Notes |
| :--- | :---: | :--- |
| Offline-first startup | ✅ | Paints from `metadata.json` and pre-sized thumbnails; never waits on the network. |
| Favorites | ✅ | Favorited photos are protected from pruning and can be the only photos auto-rotate uses. |
| Hide photos | ✅ | `CacheManifest::hide` moves a photo, and its copies from other Bing markets, from `items` to `hidden` in `metadata.json`, dropping it from favorites, the pin and the wallpaper. Its files stay so **Unhide** can bring it back. Updates never download or set a hidden photo again (`wally-core/src/cache.rs`, `wally-app/src/updater.rs`). |
| Photo folders | ✅ | Wallpaper source `PhotoSourceId::Folder` with `Settings::photo_folders`. `folders::scan` lists JPG and PNG files up to 4 levels deep (at most 10,000; hidden files and folder links skipped); `folders::next_photo` picks the next by path or at random with shuffle. Only the photo on screen is kept in `metadata.json`, pointing at the original, with its previews in `cache/folder/`. Originals are never written or deleted: pruning skips them and `AppStorage::remove_if_exists` refuses any path outside the data folder (`wally-app/src/folders.rs`, `wally-app/src/updater.rs`). The daily change happens before the online fetch, so it works offline. |
| My collections | ✅ | Import your own JPG/PNG files with the file picker, and remove them. |
| Photos to keep | ✅ | 15, 30, 60, 90 or 200 online photos (default 90); oldest go first, and active, pinned and favorite photos are kept. |
| Written-out dates | ✅ | "Saturday, 12 December 2026" everywhere in the app, in the chosen language (`i18n::long_date`). |

## Desktop app

| Feature | Status | Notes |
| :--- | :---: | :--- |
| Side-panel UI | ✅ | Pure Rust `iced` with the `tiny-skia` renderer: Home, Library (Themes, Favorites, My collections, and Hidden once something is hidden), Settings, Feedback, About. |
| Light / dark theme | ✅ | Follows the system setting, with a manual override. |
| Windows 11 style controls | ✅ | Settings dropdowns, switches, text boxes and the scrollbar follow Windows 11's look in both themes: light controls with a thin border, accent colour only for what is on or selected. An open dropdown closes when the panel scrolls (`wally-app/src/ui.rs`, `fluent_picker`). |
| Languages | ✅ | English, Spanish, French, German, Portuguese, Hindi, Japanese and Simplified Chinese, from JSON files in `crates/wally-app/locales/` (`wally-app/src/i18n.rs`). Settings → **Language** defaults to the computer's language (via `sys-locale`), falling back to English. Translations other than English are machine-made. The tray menu switches language on the next start; the command line stays in English. |
| About this photo | ✅ | Home shows the photo's description (Bing caption, Wikimedia `ImageDescription`, NASA explanation) cut to about three lines, with a **Learn more** link to the photo's own page; the Library shows the link for the selected photo. Only `http`/`https` links open. Stored as `PhotoEntry::description`; older saved photos get it on the next update (`wally-core/src/model.rs`, `wally-app/src/ui.rs`). |
| New version notice | ✅ | At most once a day (when the window opens or `--update` runs), one request to GitHub's `releases/latest` API for the newest version number. A newer finished release shows a notice on Home; **Get it** opens `github.com/swamimishra/wally/releases/tag/v<version>`, built from the number rather than taken from the answer. **Not now** hides that version. Nothing is downloaded or installed; Settings → **Tell me about new versions** turns it off. State in `version-check.json` (`wally-core/src/release.rs`, `wally-app/src/updater.rs`). |
| Feedback | ✅ | Copies sanitized diagnostics or opens a pre-filled GitHub Issue. No telemetry. |

## Distribution and engineering

| Feature | Status | Notes |
| :--- | :---: | :--- |
| Windows installer | ✅ | Per-user Inno Setup wizard with shortcuts and clean uninstall (`installer/wally.iss`). |
| Portable build and checksums | ✅ | Releases ship `wally.exe`, a zip and `SHA256SUMS.txt`. |
| macOS and Linux downloads | ✅ | Every `v*` tag builds a universal `.dmg` and zip, a `.deb` and a `.tar.gz` (`.github/workflows/release.yml`). |
| One-line installs (winget, Homebrew, Flatpak) | 🟡 | winget manifests and a Homebrew cask are ready and filled in by each release (`packaging/`), but not submitted yet. The Flatpak manifest is a draft: Flathub needs the wallpaper portal first. See [packaging/README.md](packaging/README.md). |
| Real screenshots | ✅ | Taken on all three systems by `.github/workflows/screenshots.yml`. |
| CI quality gates | ✅ | fmt, clippy, tests, `cargo-deny`, Dependabot, and a 10 MB size budget for the exe and installer. |
