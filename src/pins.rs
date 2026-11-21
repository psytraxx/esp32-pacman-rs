//! Pin map (documentation only – the actual pins are taken from
//! `peripherals` in `bin/main.rs`; keep both in sync with README/wiring.svg).
//!
//! ESP32-S3 super mini, USB-C on the right, component side up:
//!
//! ```text
//!  top row:    7   6   5   4   3   2   1   RX  TX
//!  bottom row: 8   9   10  11  12  13  3V3 GND 5V
//! ```
//!
//! | Function        | GPIO | Board pad |
//! |-----------------|------|-----------|
//! | TFT SCL (SCK)   | 12   | 12        |
//! | TFT SDA (MOSI)  | 11   | 11        |
//! | TFT RES         | 10   | 10        |
//! | TFT DC          | 9    | 9         |
//! | TFT CS          | 8    | 8         |
//! | TFT BLK (PWM)   | 13   | 13        |
//! | Joy UP          | 1    | 1         |
//! | Joy DWN         | 2    | 2         |
//! | Joy LFT         | 3    | 3         |
//! | Joy RHT         | 4    | 4         |
//! | Joy MID         | 5    | 5         |
//! | Joy SET         | 6    | 6         |
//! | Joy RST         | 7    | 7         |
//!
//! GPIO 11/12 are the S3's native FSPI MOSI/CLK pins. All joystick inputs
//! use internal pull-ups and read active-low (joystick COM -> GND).
//! GPIO 43/44 (TX/RX) and 48 (on-board RGB LED) are left free.

/// Panel geometry: 170x320 ST7789 mapped into the controller's 240x320 RAM.
pub const TFT_COL_OFFSET: u16 = 35;
pub const TFT_ROW_OFFSET: u16 = 0;
/// SPI clock. 80 MHz sends a full scrolling frame in ~11 ms, inside one
/// panel refresh, which keeps tearing down. Drop to 40 if you see garbage.
pub const SPI_MHZ: u32 = 80;
/// Backlight brightness 0..=100 %.
pub const BACKLIGHT_PCT: u8 = 100;
/// Set if your joystick is mounted rotated: swaps the four directions
/// (0 = as labelled, 1 = 90° cw, 2 = 180°, 3 = 90° ccw).
pub const JOY_ROTATION: u8 = 0;

/// Debug/compare switch: `true` sends the whole 170x320 frame every frame in
/// one `show_raw_data` call (exactly like the lcd-async example) instead of
/// only the changed lines. Costs ~11 ms of SPI per frame at 80 MHz.
pub const FULL_FRAME_UPDATES: bool = false;
