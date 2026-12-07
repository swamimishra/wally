# AGENTS.md — Agentic Software Engineering Guide for Wally

This repository is engineered for safe, high-signal collaboration by both human contributors and AI coding agents (Antigravity / Gemini, Copilot, Cursor, etc.).

## Core Invariants (Never Break These)

1. **0 MB Idle RAM by Default:** When `settings.background_tray_mode == false`, `wally.exe --update` must exit immediately after updating and closing the UI window must terminate the process.
2. **Offline-First UI Startup:** Never block GUI launch on network requests. Always paint from local `metadata.json` and pre-generated thumbnails (`cache/thumb/`, `cache/preview/`).
3. **Hard Anti-Goals:** Never introduce ads, promotional wallpapers, telemetry without explicit opt-in, or browser/search engine modifications.
4. **Budget Gates:**
   - Release binary (`target/release/wally.exe`) must stay **< 10 MB**.
   - Open-window RAM must stay bounded (use `BoundedHandleCache` and pre-resized thumbnails; never decode full 4K textures into the thumbnail strip).
   - Cache pruning (`CacheManifest::plan_prune`) must **always protect `active_id` and `pinned_id`**.
5. **Crate Boundaries:**
   - `wally-core`: 100% OS-independent domain logic, traits, parsers, and state rules. Zero filesystem/network I/O in unit tests.
   - `wally-platform`: OS adapters isolated behind traits (`WallpaperBackend`, `LockScreenSetter`, `TaskScheduler`, `SingleInstanceGuard`).
   - `wally-app`: Binary entrypoint (`--update` CLI + `iced` UI + opt-in `tray-icon`).

## Mandatory Verification Before Every Commit / PR

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release -p wally-app
```

Verify that `target/release/wally.exe` remains under `10 MB` and that `cargo run -p wally-app -- --update --dry-run` succeeds cleanly.
