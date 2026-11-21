# Changelog

All notable changes to this project, newest first. Each entry is dated
(YYYY-MM-DD, Europe/Zurich) and links the pull request that made it.

## 2026-11-21

### Added
- GitHub Actions CI (`.github/workflows/rust_ci.yml`, based on mario-clock-rs): Xtensa firmware build with fmt and clippy, plus a host job that runs fmt, clippy and the soak test for the preview tool.
- `CHANGELOG.md`, `scripts/check.sh` (cargo fmt + clippy for firmware and preview) and repo rules in `CLAUDE.md`: every change lands via PR, with a changelog entry, after fmt and clippy pass.

### Changed
- Framebuffer and line-hash buffers now use `static_cell::ConstStaticCell` instead of `static mut` (fixes clippy `deref_addrof`).
- Fixed the `needless_range_loop` lint in `Game::reset_actors`, which clippy 1.100 (CI) flags.
- Fixed all clippy warnings in the game modules and preview tool (`is_multiple_of`, range `contains`, iterator-based maze reset, removed unused `Game::is_title`).
- `preview/` now uses edition 2024 so `cargo fmt` formats the shared game files the same way as the firmware.

### Added (#3)
- Glowmaze: an original maze-chase game for the ESP32-S3 super mini, 1.9" ST7789 170x320 display and 5-way joystick. It renders at 60 fps with SPI DMA and line diffing.
- `wiring.svg` and the README pin table: the display is on GPIO 8-13, the joystick on GPIO 1-7.
- `preview/`: a PC renderer for game screenshots, plus a soak test for the game logic.
