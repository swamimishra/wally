# Architecture

Wally uses a three-crate Cargo workspace so core domain rules remain 100% OS-independent and easy to test across Windows, Linux, and macOS.

## Crate Boundaries

```text
wally-app (binary: wally)
 ├── CLI (`--update`, `--dry-run`, `--source`)
 ├── `iced` UI (Model-View-Update, offline-first)
 └── calls ─▶ wally-core (pure Rust domain)
          └─▶ wally-platform (OS traits)
                ├── #[cfg(windows)]              IDesktopWallpaper + Win32 Mutex + Task Scheduler
                ├── #[cfg(unix)]                 unix.rs (lock file, wake socket, process helpers)
                │                                templates.rs (launchd/systemd files, pure + tested)
                ├── #[cfg(target_os = "macos")]  macos.rs (System Events, launchd)
                ├── #[cfg(all(unix, not(macos)))] linux.rs (desktop tools, systemd user timer)
                └── #[cfg(not(any(windows, unix)))] stub.rs ("unsupported")
```

### 1. `wally-core`
- **Responsibilities:** Domain models (`PhotoEntry`, `Settings`, `FitMode`, `PinState`), `PhotoSource` trait, Bing `HPImageArchive.aspx` JSON parser & URL builder, `CacheManifest` serialization, and retention pruning logic.
- **Constraint:** Zero OS/GUI dependencies and zero live network/filesystem side effects inside unit-tested core algorithms.

### 2. `wally-platform`
- **Responsibilities:** `WallpaperBackend` (`set_wallpaper`, `largest_monitor_dimensions`) and `SingleInstanceGuard` traits.
- **Windows:** Uses COM `IDesktopWallpaper` (`DesktopWallpaper` coclass) on an apartment-threaded COM guard and Win32 `CreateMutexW` for named single-instance locking.
- **Linux / macOS:** Stubbed behind `#[cfg(not(target_os = "windows"))]` ready for `osascript` / `NSWorkspace` (macOS) and `gsettings` / `swww` / `hyprpaper` / `plasma` portals (Linux).

### 3. `wally-app`
- **Responsibilities:** Single executable entrypoint (`wally.exe`), local storage layout in `%LOCALAPPDATA%\wally\`, `ureq` HTTP downloads (`native-tls`), thumbnail generation (`image` with `jpeg`/`png` only), and `iced` UI.
- **Storage layout:**
  - `settings.json`
  - `metadata.json`
  - `cache/full/<date>_<id>.jpg`
  - `cache/preview/<date>_<id>.jpg`
  - `cache/thumb/<date>_<id>.jpg`
