# Contributing to Wally

Thank you for helping improve **Wally** — an open-source, lightweight desktop wallpaper companion **Made with ❤️ in India** and welcoming contributors everywhere!

## Core Principles

Before writing code, please keep these repository invariants in mind (see [AGENTS.md](AGENTS.md)):

1. **0 MB Idle RAM by Default:** Unless the user opts into tray mode (`settings.background_tray_mode == true`), closing the window must exit cleanly and scheduled `--update` runs must finish and terminate immediately.
2. **Offline-First Startup:** The GUI paints immediately from local `metadata.json` and pre-resized thumbnails (`cache/thumb/`, `cache/preview/`) without blocking on network requests.
3. **Zero Bloat:** No ads, no promotional wallpapers, no unprompted browser/search changes, and no default telemetry.
4. **Budget Gates:** Release `wally.exe` stays under `10 MB`, open-window handles stay bounded (`BoundedHandleCache`), and cache pruning always protects `active_id`, `pinned_id`, favorites, and `My collections`.
5. **Crate Boundaries:**
   - `wally-core`: Pure OS-independent domain logic, traits, Bing parser, and cache/rotation state.
   - `wally-platform`: OS adapters hidden behind traits (`WallpaperBackend`, `LockScreenSetter`, `TaskScheduler`, `SingleInstanceGuard`).
   - `wally-app`: CLI (`--update`), `iced` 0.14 desktop UI, and opt-in tray integration.

## Local Setup & Mandatory Checks

```powershell
# Format, lint, test, and verify dry-run + release budget (< 10 MB)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p wally-app -- --update --dry-run
cargo build --release -p wally-app
```

## Pull Request Tips

- Keep commits small, focused, and clearly documented with doc comments (`///`) on new public APIs and brief "why" comments on non-obvious behavior.
- Add or update unit tests in `wally-core`, `wally-platform`, or `wally-app` when changing state machines or parsers.
- Check both Windows **Light** and **Dark** themes when modifying `crates/wally-app/src/ui.rs`.
