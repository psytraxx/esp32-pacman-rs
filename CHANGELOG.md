# Changelog

All notable changes to this project, newest first. Each entry is dated
(YYYY-MM-DD, Europe/Zurich) and links the pull request that made it.

## 2026-12-13

### Changed (esp crates and toolchain update, #14)
- The firmware builds again in CI: a new Espressif Rust toolchain release no longer linked it. The project now uses Xtensa Rust 1.100, pinned by name, together with the current esp crates (esp-hal 1.3, esp-rtos 0.5, esp-radio 1.0.0-rc.0). Install the toolchain with the `espup` command in the README.
- The heap is 8 KB smaller (64 KB), because the new esp-hal reserves more of the memory it is carved from.
- Removed two networking libraries left over from the project template that the game never used.

### Changed (T-Display S3, #14)
- The game now runs on the LilyGo T-Display S3 and uses its built-in screen, so nothing needs wiring. The screen is driven over the board's 8-bit parallel bus, with each frame sent in one piece at 60 fps. The bus runs at 10 MHz, because at 20 MHz the panel missed writes and the picture flashed with green bands. The wiring diagram for the old external module is removed.
- The screen uses LilyGo's own panel settings for this board, for correct colours.

## 2026-11-22

### Changed (optional zoom, #13)
- The 2x zoom is now optional and can be switched at runtime: on the title screen, SET (pad Select, or P/Esc) toggles between 2x with a scrolling camera and the whole maze at 1x. The title shows the current setting. `ZOOM_DEFAULT` in `src/game.rs` replaces the `SCALE` constant and sets the power-on choice.
- The title prompt now says PRESS START, matching the gamepad.
- The preview tool also renders the 1x view (`play_1x`), and the soak test toggles the zoom.

### Changed (BLE address, #12)
- The BLE address is now derived from the board's own Bluetooth MAC in eFuse, instead of a hard-coded value, so each board has its own stable address.

### Changed (Bluetooth gamepad replaces the joystick, #11)
- Input now comes only from a Bluetooth LE gamepad or keyboard (HID over GATT), using `trouble-host` on the `esp-radio` BLE controller. The ESP32-S3 has no Classic Bluetooth, so the pad needs a BLE mode. Both LE Secure Connections and LE Legacy pairing are supported, because many pads only do legacy pairing.
- Added `src/hid.rs`: a small HID report-map parser and decoder for sticks, hat, d-pad, buttons and keyboard keys. Its unit tests run in `preview/` (`cargo test`, also in CI and `scripts/check.sh`).

### Removed
- The wired 5-way joystick: its code, `JOY_ROTATION`, and its pins in the README, `pins.rs` and `wiring.svg`. GPIO 1 to 7 are now free.

## 2026-11-21

### Changed (backlight)
- The backlight pin (GPIO13) is now simply held high. Removed the LEDC PWM code and the `BACKLIGHT_PCT` setting.

### Changed (single framebuffer, #9)
- Rendering now matches the `lcd-async` ST7789 example: one framebuffer, drawn each frame and sent whole with a single `show_raw_data` call. Removed double buffering and per-line change detection, and dropped the `embassy-futures` dependency.
- At `BACKLIGHT_PCT = 100` the backlight pin is now driven fully high instead of through LEDC PWM, for maximum brightness.

### Changed (double buffering)
- The display driver is now [`lcd-async`](https://github.com/okhsunrog/lcd-async) (ST7789 model) over async SPI DMA, replacing the hand-written blocking driver.
- Double-buffered rendering: two framebuffers in internal RAM. The next frame is drawn while the previous one's changed lines are sent over DMA, which raises the frame rate while scrolling.
- Fixed scroll flicker: the camera and sprites now use sub-pixel positions, so scrolling moves in even 1 px screen steps instead of 2 px jumps. The SPI clock defaults to 80 MHz, so a full scrolling frame (about 11 ms) fits within one panel refresh.

### Changed (2x scale, slower, brighter)
- The maze and sprites are drawn at 2x (16 px tiles), with a camera that scrolls to keep Glim centred. `SCALE` in `src/game.rs` switches back to the whole-maze 1x view.
- The game is slower. The new `SPEED_PERCENT` constant (default 60) sets the speed of Glim and the shades in one place.
- The main loop uses a fixed 60 Hz logic clock with catch-up steps, so game speed doesn't drop when scrolling frames take longer.
- Brighter palette (walls, text, sprites, frightened shades), and the backlight now defaults to 100 %.
- Banners such as GET READY, PAUSED and GAME OVER are now fixed on screen instead of tied to a maze row. Added the missing `+` glyph.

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
