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
//! | TFT BLK (high)  | 13   | 13        |
//!
//! GPIO 11/12 are the S3's native FSPI MOSI/CLK pins. Input comes from a
//! Bluetooth LE gamepad or keyboard, so GPIO 1-7 and 43/44 (TX/RX) are free.
//! GPIO 48 drives the on-board RGB LED.

/// Panel geometry: 170x320 ST7789 mapped into the controller's 240x320 RAM.
pub const TFT_COL_OFFSET: u16 = 35;
pub const TFT_ROW_OFFSET: u16 = 0;
/// SPI clock. 80 MHz sends a full scrolling frame in ~11 ms, inside one
/// panel refresh, which keeps tearing down. Drop to 40 if you see garbage.
pub const SPI_MHZ: u32 = 80;
