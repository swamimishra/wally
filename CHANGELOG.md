# Changelog

All notable changes to **Wally** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Initial Cargo workspace (`wally-core`, `wally-platform`, `wally-app`) under MIT license.
- Core domain models, `PhotoSource` trait, Bing Daily Feed parser, atomic cache manifest & active/pinned-safe pruning logic.
- Windows `IDesktopWallpaper` COM backend and named single-instance mutex behind cross-platform `wally-platform` traits.
- CLI `--update` stub and initial `iced` 0.14 UI shell with opt-in tray preference toggle.
- GitHub Actions CI (`fmt`, `clippy`, `test`, Windows release size check) and project documentation.
