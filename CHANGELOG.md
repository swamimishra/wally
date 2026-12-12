# Changelog

All notable changes to **Wally** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.6.0] - 2026-12-12

A notice when a new version is out, a blurred background for tall photos, pause and hide, your own photo folders, and Settings in the Windows 11 style.

### Added
- **New version notice:** once a day, Wally asks GitHub whether a newer version is out and, if so, shows a small notice on the Home screen with a **Get it** button that opens the release page. **Not now** hides it until an even newer version comes out. Wally never installs anything by itself, sends nothing about you, and you can turn the check off in Settings → **Tell me about new versions**.
- **Blurred background fit:** a new **Blurred background** fit mode shows the whole photo, sharp, on a blurred and slightly darker copy of itself that fills the screen. Tall NASA and Wikimedia photos no longer get cropped or framed by black bars. Photos that already have the screen's shape are set as they are.
- **Pause wallpaper changes:** keep the wallpaper you have for as long as you like, from Settings or the tray menu. New photos still go to your library, and you can still set any photo by hand. Home shows that changes are paused, with a **Resume** button.
- **Hide a photo:** press **Hide** on Home or in the Library and that photo never comes back, from any Bing country. If it was your wallpaper, the newest photo in your library takes its place. Hidden photos are listed in the Library's new **Hidden** tab, where **Unhide** brings one back.
- **Your own photo folders:** choose **My photo folders** as the wallpaper source in Settings, add one or more folders, and Wally shows your own photos as your wallpaper, a new one each day or on your rotation schedule, in order or shuffled. It looks in subfolders too and ignores anything that isn't a JPG or PNG. Your photos are only read, never changed, moved or deleted, and they never leave your computer. The library keeps filling with Bing, Wikimedia and NASA photos as before.

### Changed
- **Settings look like Windows 11:** dropdowns are light (dark in the dark theme) with a thin border, rounded corners and a small arrow, and their lists use a quiet grey highlight instead of bright blue. Switches that are off now show clearly, text boxes and the scrollbar match, and an open dropdown closes when you scroll so it no longer floats over the Settings title. The extra gap under some settings is gone.

## [0.5.3] - 2026-12-12

The library fills with every market's photos straight after an upgrade.

### Fixed
- After upgrading from an older version, the library showed only one photo until the next day. The first update of a new version (or after sources or markets are added) now runs at once instead of waiting out the same-day check, and opening Wally starts it in the background.
- When downloads run out of time, the next update carries on at once instead of waiting six hours.

## [0.5.2] - 2026-12-12

About this photo: the story behind each wallpaper.

### Added
- **About this photo:** the Home screen shows a short description of the photo under its title, with a **Learn more** link to the photo's own page on Bing, Wikimedia Commons or NASA. The Library shows the same link for the photo you pick, and the tray menu has **About Today's Photo**. Photos saved before this pick up their description on the next update.

## [0.5.1] - 2026-12-12

Fixes and better macOS and Linux support, tested on real desktops.

### Added
- **Automatic releases:** merging a version change into `main` now builds every download and publishes the GitHub Release by itself, with the notes from this changelog.
- **Wallpaper portal on Linux:** when the desktop's own tool fails, or on a desktop Wally doesn't know, it asks the desktop's standard wallpaper portal. Inside Flatpak it uses only the portal, so the Flatpak build can now change the wallpaper.
- **Lock screen on more Linux desktops:** KDE Plasma and Cinnamon join GNOME.
- **Fit modes on macOS:** Fill, Fit, Stretch, Center and Span now look different, through macOS's own wallpaper call, with no permission prompt.
- **Desktop test workflow:** sets real wallpapers on GitHub's Mac machines and on an XFCE desktop, reads back what the system reports, and uploads screenshots.

### Fixed
- **NASA pictures when NASA's API is down:** the API has been answering 503 (NASA's gateway can't reach it) and the old APOD site now redirects to science.nasa.gov, so Wally falls back to the APOD feed there.
- The lock screen setting names the desktops it works on.
- **New XFCE desktops:** on a brand-new XFCE profile, which has no background settings yet, Wally now creates them for every monitor and workspace instead of failing.

### Changed
- 20 more tests for the library (favourites, order, backoff, saved files), merging photos from several sources, and the NASA feed reader.

## [0.5.0] - 2026-12-12

The first published release since 0.3.2, so it also includes everything listed under 0.4.0.

### Added
- **Wally in 8 languages:** English, Spanish, French, German, Portuguese, Hindi, Japanese and Simplified Chinese. A new **Language** setting follows your computer's language by default, and dates, the tray menu and update messages are translated too. The translations other than English were machine-made, so corrections from native speakers are welcome.
- **Shuffle your favorites:** with auto-rotate on, turn on **Rotate favorites only** to use just your favorite photos and **Shuffle** to pick the next one at random. Both work in the scheduled background run too.
- **Install files for winget, Homebrew and Flatpak:** each release now fills in a winget manifest, a Homebrew cask and a draft Flatpak manifest with its version and checksums, ready to submit (see `packaging/README.md`). Nothing is submitted automatically.
- **Every Bing market in the library:** Wally now fetches all 15 Bing markets (United States, United Kingdom, India, Australia, Canada, New Zealand, Germany, France, French Canada, Spain, Italy, Brazil, Japan, China and Rest of world) and remembers which markets showed each photo. Pick a **Default Bing market** in Settings to choose which one becomes your wallpaper.
- **Wikimedia Commons Picture of the Day:** a new free source with no key. Each photo keeps its author and licence (for example CC BY-SA 4.0) and a link to its file page.
- **NASA Astronomy Picture of the Day:** a new free source. It uses NASA's shared demo key by default; you can add your own free key in Settings for more requests. Videos are skipped, and each photo keeps its copyright line or "Public domain (NASA)".
- **Wallpaper source picker and "Fill library from every source":** choose where your wallpaper comes from; by default the library collects photos from all three online sources.
- **Screenshots in the README:** a new Screenshots workflow takes real screenshots of the home, library, settings and about screens on Windows, macOS and Linux (`wally --screenshots <folder>`, a hidden flag) and commits them to `docs/screenshots/`.

### Changed
- **Easier to read README and feature map:** a plain-language list of what Wally does, simple install steps for each system, and technical details moved lower down. AGENTS.md now maps every feature to its code for contributors and AI agents.
- **Dates are written out:** the app shows "Saturday, 12 December 2026" instead of "2026-12-12".
- **"Photos to keep" replaces "History retention (days)":** the setting always counted photos, not days. A 200-photo option is added; favorites and the current wallpaper are never removed.
- Each update downloads at most as many photos as the library keeps, the likely wallpaper first, and stops downloading after 9 minutes so a scheduled run ends inside its 15-minute limit; the rest download on the next run.
- `wally --update --dry-run` lists what each source returned and which photo would be set.
- **Smaller downloads:** the release build now optimizes for size (`opt-level = "z"`) while the photo decoders (`image`, `zune-jpeg`, `png`, `fdeflate`) stay at full speed, and unused `clap` (colour, spelling suggestions) and `ureq` (JSON) features are dropped, removing 44 crates. Windows `wally.exe` is 9% smaller, the Windows installer 3%, the macOS binary 13% and the Linux binary 6%.

### Fixed
- The Linux `.deb` now depends on `libxkbcommon-x11-0`; without it the window couldn't open on X11 (found while taking screenshots).

## [0.4.0] - 2026-12-12

### Added
- **macOS and Linux support:** Real `wally-platform` backends replace the old stubs. macOS sets every desktop through System Events and schedules `wally --update` with a per-user launchd agent. Linux sets the wallpaper through the running desktop (GNOME/Ubuntu, Cinnamon, MATE, KDE Plasma, XFCE, sway, or `feh`), schedules updates with a systemd user timer, and syncs the lock screen on GNOME. Single-instance locks and the "bring window to front" signal use a lock file and a Unix socket.
- **Downloads for every OS:** Tagging a version now publishes a macOS universal `.dmg` and `.zip` (Wally.app), a Linux `.deb` and `.tar.gz`, the Windows installer, portable `.exe` and `.zip`, and one `SHA256SUMS.txt` for all of them. Pull requests that change the release setup test-build every package without publishing.
- **CI on macOS and Linux:** Every push builds, lints, tests and smoke-tests the full app on `ubuntu-latest` and `macos-latest`.

### Changed
- **Minimum Rust version is now 1.89** (needed for `File::try_lock`).
- Settings labels name the right background service and lock-screen support on each OS.

### Fixed
- **One bad photo no longer blocks updates:** a photo that fails to download or decode is skipped and retried next time, instead of stopping the whole `--update` run. Downloads are checked before they are written, and a truncated file left by an earlier run is downloaded again.
- **Slow networks:** the 18 Bing metadata requests now run in parallel, image downloads get their own 120 s limit (metadata stays at 12 s, connect at 8 s), progress is saved after every photo, and the scheduled task's time limit is raised from 2 to 15 minutes.
- **Damaged `settings.json` / `metadata.json`:** instead of failing every update (or being silently overwritten by the UI), a damaged file is renamed to `<name>.corrupt-<time>`, defaults are used, and the app tells you it recovered.
- Cache file names now sanitize the photo date as well as the id.

## [0.3.2] - 2026-12-08

### Changed
- **90-Day Default Local Retention:** Raised `Settings::default().retention_days` from `30` to `90` and added explicit `90-day` on-device storage wording across Home, Settings, About, and `README.md`.
- **Leaner Side-Panel Layout (`442px`):** Reduced window width from `484px` to `442px` with a `70px` nav rail and `106px`/`102px` tile sizing to eliminate unused right-hand margin beside the 3-column wallpaper grid.

## [0.3.1] - 2026-12-08

### Added
- **Auto-rotate Wallpapers (`1h`, `3h`, `6h`, `12h`):** Added **Auto-rotate wallpapers** selector under `Settings → General` (`Daily (Off)`, `Every 1 hour`, `Every 3 hours`, `Every 6 hours`, `Every 12 hours`) backed by offline-capable Windows Task Scheduler intra-day repetition (`0 MB` idle RAM) and live tray/window checks, cycling smoothly across unique cached photos.
- **Made with ❤️ in India Footer & About Credit:** Added a crisp footer attribution across every view alongside open-source community credits in **About** and `README.md`.

### Fixed
- **Library & Settings Scrollbar Gutter:** Switched scrollable views to a slim 5px scrollbar with dedicated `spacing(8)` gutter and adjusted grid tile width (`102x58`) so the scrollbar sits cleanly beside column 3 without overlapping wallpaper thumbnails or selection borders.

## [0.3.0] - 2026-12-08

### Added
- **Vector Navigation Symbols:** Crisp `iced::widget::canvas` vector icons paired with labels across `Home`, `Library`, `Settings`, `Feedback`, and `About`.
- **Global 15-Day Zero-Duplicate Bing Sync:** Automatically probes Bing's 9 global regional hubs across `idx=0` & `idx=8` (full 15-day archive) with zero duplicates (`OHR.<PhotoSlug>`), eliminating manual per-market fetching.
- **Library Tabs (`Themes`, `Favorites`, `My collections`):** Save favorite wallpapers (`♥`, protected from retention pruning) and import personal images from Windows Explorer (`+ Add`), with instant 1-click wallpaper apply on click (removed `Pin` & manual `Fetch` clutter).
- **Zero-Telemetry Feedback Tab:** Choose feedback category, write a note, copy sanitized diagnostics to clipboard, or open a pre-filled GitHub Issue directly in your browser.

## [0.2.4] - 2026-12-08

### Added
- **Windows Light & Dark Mode Sync (`Settings::theme_mode`):** Automatically adapts to Windows Settings (`AppsUseLightTheme`) on launch and live on theme change, switching both the Fluent surface palette and Windows title bar, with manual Light / Dark override in Settings.
- **Welcoming Fluent Navigation (`Home`, `Library`, `Settings`, `About`):** Clean Bing-inspired side panel with rounded 16:9 showcase card, pure rounded tile grid (`All` & `Pinned` views + quick market selector), and Settings card switches.

## [0.2.3] - 2026-12-08

### Added
- **Cross-Market Duplicate Protection (`Settings::deduplicate_photos`):** Deduplicates identical Bing images shared across different regional markets (`OHR.<PhotoSlug>`), prevents duplicate downloads during updates, cleans existing duplicate entries while protecting `active_id` and `pinned_id`, and exposes a Settings toggle.
- **Bing-Style Navigation Rail & Card Settings UI:** Compact side panel (`468x680`) featuring a left rail (`Home`, `Settings`, `About`) and rounded Settings cards with `toggler` switches for daily refresh, duplicate skipping, lock screen sync, and tray mode.

### Fixed
- **Tray Double-Click / Left-Click Open:** Disabled `menu_on_left_click` on `TrayIconBuilder` so left-clicking and double-clicking the system tray icon immediately restore, un-minimize, and focus Wally, while right-clicking still opens the context menu.

## [0.2.2] - 2026-12-07

### Changed
- **Bing-Style Side Panel UI (`440x700`):** Opens as a compact vertical side panel docked at the bottom-right above the taskbar, displaying the featured 16:9 photo and a 3-column thumbnail grid without startup `"Loaded N cached day(s)"` banner clutter.
- **Software Renderer (`tiny-skia`):** Removed `wgpu`/GPU driver overhead, reducing open-window memory to ~13–15 MB private / ~40 MB working set with 0% idle CPU.
- **Additional Bing Market Preset:** Added `zh-CN` alongside `en-US`, `en-IN`, `en-GB`, `de-DE`, `fr-FR`, `ja-JP`, and `ROW`.

### Fixed
- Enforce single GUI instance via `Local\wally-gui` mutex; launching a second `wally.exe` signals `Local\wally-show` to restore and focus the running window (even when minimized to the system tray) and exits immediately.
- Added `AppMutex` & `CloseApplications=yes` in `installer/wally.iss` for clean upgrades and uninstalls.

## [0.2.1] - 2026-12-07

### Changed
- Switched `iced` to its pure `tiny-skia` software renderer (dropping `wgpu`/DX12 driver overhead), cutting open-window RAM from ~179 MB down to ~45 MB Working Set (~18 MB private), avoiding GPU startup delay, and further shrinking binary & installer sizes.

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
