//! Glowmaze – a maze-chase game for the LilyGo T-Display S3 (ESP32-S3 with
//! a 1.9" 170x320 ST7789 panel) and a Bluetooth LE gamepad.
//!
//! `maze`, `gfx` and `game` are plain `no_std` Rust with no hardware
//! dependencies, so `preview/` can compile them on a PC and render the
//! exact same screen to PNG.
#![no_std]

pub mod game;
pub mod gfx;
pub mod hid;
pub mod maze;
pub mod pins;
