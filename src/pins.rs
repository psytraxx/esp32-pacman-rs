//! Pin map of the LilyGo T-Display S3 (documentation only: the actual pins
//! are taken from `peripherals` in `bin/main.rs`; keep both in sync with the
//! README).
//!
//! The 1.9" 170x320 ST7789 is on the board, wired to an 8-bit parallel
//! (i8080) bus that the S3's LCD_CAM peripheral drives with DMA.
//!
//! | Function        | GPIO                   |
//! |-----------------|------------------------|
//! | LCD D0-D7       | 39, 40, 41, 42, 45, 46, 47, 48 |
//! | LCD WR          | 8                      |
//! | LCD RD (high)   | 9                      |
//! | LCD DC          | 7                      |
//! | LCD CS (low)    | 6                      |
//! | LCD RES         | 5                      |
//! | LCD power (high)| 15                     |
//! | Backlight (high)| 38                     |
//!
//! Input comes from a Bluetooth LE gamepad or keyboard, so no other pins are
//! used.

/// Panel geometry: 170x320 ST7789 mapped into the controller's 240x320 RAM.
pub const TFT_COL_OFFSET: u16 = 35;
pub const TFT_ROW_OFFSET: u16 = 0;
/// Parallel bus write clock. One frame (109 KB) takes ~11 ms at 10 MHz,
/// inside the 60 fps budget. At 20 MHz the panel misses writes (flashing
/// green-tinted bands). LilyGo's examples use 6.528 MHz.
pub const LCD_MHZ: u32 = 10;
