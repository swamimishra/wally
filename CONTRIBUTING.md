# Contributing to Wally

Thanks for helping build **Wally**! Everything here follows strict simplicity, speed, and zero-bloat budgets.

## Workspace Layout

- `crates/wally-core`: Pure Rust domain logic (`PhotoSource`, `Settings`, `CacheManifest`, pruning, parsers). Keep it **100% OS-independent** and covered by deterministic unit tests (never make live network calls in unit tests).
- `crates/wally-platform`: OS abstractions (`WallpaperBackend`, `SingleInstanceGuard`) with platform modules isolated behind `#[cfg(target_os = ...)]`.
- `crates/wally-app`: Single binary entrypoint (`--update` CLI + `iced` UI).

## Local Checks (Required Before Opening a PR)

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Engineering Guidelines

1. **Protect the budgets:** Changes must preserve 0 MB idle RAM in default mode, offline-first UI startup, and the `< 10 MB` stripped release binary budget.
2. **No ads, telemetry, or browser changes:** Anti-goals are hard failures.
3. **Conventional Commits:** Use clear prefixes (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`).
4. **Small, focused PRs:** Link an open issue or roadmap milestone when possible.
