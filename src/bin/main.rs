//! Glowmaze firmware entry point (esp-hal 1.3 + esp-rtos/embassy) for the
//! LilyGo T-Display S3.
//!
//! Display: the board's ST7789, driven by `lcd-async` over the 8-bit parallel
//! bus (LCD_CAM i8080 with DMA), with LilyGo's panel settings on top.
//!
//! Rendering: one 170x320 RGB565 framebuffer in internal RAM, which is also
//! the DMA buffer. Each frame the game is drawn into it, then the whole frame
//! goes to the panel in one DMA transfer.
#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use embassy_executor::Spawner;
use embassy_time::{Delay, Duration, Instant, Timer};
use esp_hal::{
    clock::CpuClock,
    dma_tx_buffer,
    gpio::{Level, Output, OutputConfig},
    lcd_cam::{
        LcdCam,
        lcd::i8080::{Config as I8080Config, I8080},
    },
    time::Rate,
    timer::timg::TimerGroup,
};
use esp_println::println;
use lcd_async::{Builder, interface::Interface, models::ST7789, options::ColorInversion};

use esp32_pacman_rs::{
    game::{FPS, Game},
    gfx::{self, Fb},
    pins,
};

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    println!("PANIC: {}", info);
    loop {}
}

extern crate alloc;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

mod ble;
mod i8080;

// --------------------------------------------------------- framebuffer ---
/// The DMA frame buffer viewed as pixels (RGB565, stored big-endian).
fn fb_pixels(bytes: &mut [u8]) -> &mut [u16] {
    // SAFETY: any byte pattern is a valid u16; `align_to_mut` only hands out
    // the aligned middle, and the assert checks that it is the whole buffer.
    let (head, px, tail) = unsafe { bytes.align_to_mut::<u16>() };
    assert!(head.is_empty() && tail.is_empty());
    px
}

/// CASET/RASET parameters: `len` pixels starting at `start`, end inclusive.
fn window(start: u16, len: u16) -> [u8; 4] {
    let [s0, s1] = start.to_be_bytes();
    let [e0, e1] = (start + len - 1).to_be_bytes();
    [s0, s1, e0, e1]
}

// ---------------------------------------------------------- panel setup ---
/// LilyGo's ST7789 settings for the T-Display S3 panel (porch, gate and
/// VCOM voltages, power control and gamma), from the `lcd_st7789v` table in
/// their T-Display-S3 examples. The generic ST7789 init leaves these at the
/// controller defaults, which give this panel a colour cast.
const LILYGO_PANEL_INIT: &[(u8, &[u8])] = &[
    (0xB2, &[0x0B, 0x0B, 0x00, 0x33, 0x33]),
    (0xB7, &[0x75]),
    (0xBB, &[0x28]),
    (0xC0, &[0x2C]),
    (0xC2, &[0x01]),
    (0xC3, &[0x1F]),
    (0xC6, &[0x13]),
    (0xD0, &[0xA7]),
    (0xD0, &[0xA4, 0xA1]),
    (0xD6, &[0xA1]),
    (
        0xE0,
        &[
            0xF0, 0x05, 0x0A, 0x06, 0x06, 0x03, 0x2B, 0x32, 0x43, 0x36, 0x11, 0x10, 0x2B, 0x32,
        ],
    ),
    (
        0xE1,
        &[
            0xF0, 0x08, 0x0C, 0x0B, 0x09, 0x24, 0x2B, 0x22, 0x43, 0x38, 0x15, 0x16, 0x2F, 0x37,
        ],
    ),
];

// --------------------------------------------------------------- main ---
#[allow(
    clippy::large_stack_frames,
    reason = "it's not unusual to allocate larger buffers etc. in main"
)]
#[esp_rtos::main]
async fn main(spawner: Spawner) -> ! {
    // generator version: 2.0.0
    // generator parameters: -o esp32s3 -o esp32s3-mini-1 -o unstable-hal -o alloc -o embassy -o wifi -o claude -o vscode

    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let p = esp_hal::init(config);

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 65552);

    let timg0 = TimerGroup::new(p.TIMG0);
    esp_rtos::start(timg0.timer0);
    // Wi-Fi from the template is not started: the game doesn't need it.
    // Input comes from a Bluetooth LE gamepad or keyboard.
    spawner.spawn(ble::task(p.BT).unwrap());

    println!("Glowmaze booting");

    // GPIO15 powers the LCD (needed on USB and battery), GPIO38 is the
    // backlight. Both stay high for as long as the outputs live.
    let out = OutputConfig::default();
    let _lcd_power = Output::new(p.GPIO15, Level::High, out);
    // Only one device on the bus: CS stays asserted and RD idle-high.
    let _cs = Output::new(p.GPIO6, Level::Low, out);
    let _rd = Output::new(p.GPIO9, Level::High, out);
    let res = Output::new(p.GPIO5, Level::High, out);

    // LCD_CAM in i8080 mode: 8 data lines, WR as the pixel clock, DC.
    let lcd_cam = LcdCam::new(p.LCD_CAM).into_async();
    let bus_config = I8080Config::default().with_frequency(Rate::from_mhz(pins::LCD_MHZ));
    let bus = I8080::new(lcd_cam.lcd, p.DMA_CH0, bus_config)
        .unwrap()
        .with_dc(p.GPIO7)
        .with_wrx(p.GPIO8)
        .with_data0(p.GPIO39)
        .with_data1(p.GPIO40)
        .with_data2(p.GPIO41)
        .with_data3(p.GPIO42)
        .with_data4(p.GPIO45)
        .with_data5(p.GPIO46)
        .with_data6(p.GPIO47)
        .with_data7(p.GPIO48);
    let di = i8080::I8080Interface::new(bus, dma_tx_buffer!(64).unwrap(), bus_config);
    let mut display = Builder::new(ST7789, di)
        .display_size(gfx::W as u16, gfx::H as u16)
        .display_offset(pins::TFT_COL_OFFSET, pins::TFT_ROW_OFFSET)
        .invert_colors(ColorInversion::Inverted) // IPS panels need inversion on
        .reset_pin(res)
        .init(&mut Delay)
        .await
        .unwrap();
    for &(cmd, args) in LILYGO_PANEL_INIT {
        // SAFETY: these registers only tune the panel's analog side; none of
        // them changes state that lcd-async tracks (address window,
        // orientation, pixel format).
        unsafe { display.dcs() }
            .send_command(cmd, args)
            .await
            .unwrap();
    }

    let _backlight = Output::new(p.GPIO38, Level::High, out);

    // The framebuffer (109 KB) is the DMA buffer itself, so a frame goes to
    // the panel in one transfer, without a copy.
    let mut frame = dma_tx_buffer!(gfx::FB_LEN * 2).unwrap();

    let mut game = Game::new();
    game.init();
    game.seed(Instant::now().as_micros() as u32);

    // Fixed 60 Hz game clock. When a frame takes longer than 16.7 ms, the
    // game catches up with extra logic steps, so play speed never depends on the
    // frame rate.
    let step = Duration::from_micros(1_000_000 / FPS as u64);
    let mut next = Instant::now();
    let mut stats_frames = 0u32;
    let mut stats_t = Instant::now();

    loop {
        Timer::at(next).await;
        let pad = ble::read();
        let mut steps = 0;
        while Instant::now() >= next && steps < 4 {
            game.update(pad);
            next += step;
            steps += 1;
        }
        if Instant::now() >= next {
            next = Instant::now(); // far behind (e.g. debugger): resync
        }
        // Draw the frame, set the window to the whole panel, then send the
        // frame (RAMWR + pixels) in one DMA transfer.
        game.render(&mut Fb::new(fb_pixels(frame.as_mut_slice())));
        // SAFETY: CASET/RASET only set the write window; lcd-async re-sends
        // it on its own writes.
        let di = unsafe { display.dcs() };
        di.send_command(0x2A, &window(pins::TFT_COL_OFFSET, gfx::W as u16))
            .await
            .ok();
        di.send_command(0x2B, &window(pins::TFT_ROW_OFFSET, gfx::H as u16))
            .await
            .ok();
        let (_, f) = di.send_frame(frame).await;
        frame = f;

        stats_frames += 1;
        if stats_t.elapsed().as_millis() >= 5000 {
            println!("fps {}", stats_frames / 5);
            stats_frames = 0;
            stats_t = Instant::now();
        }
    }
}
