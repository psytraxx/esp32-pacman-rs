//! Glowmaze firmware entry point (esp-hal 1.2 + esp-rtos/embassy).
//!
//! Display: ST7789 driven by `lcd-async` over async SPI DMA.
//!
//! Rendering follows the `lcd-async` ST7789 example: one 170x320 RGB565
//! framebuffer in internal RAM. Each frame the game is drawn into it, then the
//! whole frame is sent to the panel with a single `show_raw_data` call.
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
use embedded_hal_bus::spi::ExclusiveDevice;
use esp_hal::{
    clock::CpuClock,
    dma_rx_buffer, dma_tx_buffer,
    gpio::{Level, Output, OutputConfig},
    spi::{
        Mode,
        master::{Config as SpiConfig, Spi},
    },
    time::Rate,
    timer::timg::TimerGroup,
};
use esp_println::println;
use lcd_async::{Builder, interface::SpiInterface, models::ST7789, options::ColorInversion};
use static_cell::ConstStaticCell;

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

// --------------------------------------------------------- framebuffer ---
/// The framebuffer as raw bytes (pixels are already stored big-endian).
fn fb_bytes(fb: &[u16]) -> &[u8] {
    // SAFETY: plain u16 slice viewed as bytes, same lifetime and length*2.
    unsafe { core::slice::from_raw_parts(fb.as_ptr() as *const u8, fb.len() * 2) }
}

// --------------------------------------------------------------- main ---
// One framebuffer (109 KB), like the lcd-async example. Const-initialised in
// .bss and handed out once, so it is never copied through the stack.
static FRAMEBUFFER: ConstStaticCell<[u16; gfx::FB_LEN]> = ConstStaticCell::new([0; gfx::FB_LEN]);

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

    // Strapping pins (GPIO0/3/45/46) and the flash/PSRAM pins (GPIO26-32)
    // are not used.

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 73744);

    let timg0 = TimerGroup::new(p.TIMG0);
    esp_rtos::start(timg0.timer0, p.FROM_CPU_INTR0);
    // Wi-Fi from the template is not started: the game doesn't need it.
    // Input comes from a Bluetooth LE gamepad or keyboard.
    spawner.spawn(ble::task(p.BT).unwrap());

    println!("Glowmaze booting");

    // Display control lines.
    let out = OutputConfig::default();
    let cs = Output::new(p.GPIO8, Level::High, out);
    let dc = Output::new(p.GPIO9, Level::High, out);
    let res = Output::new(p.GPIO10, Level::High, out);

    // SPI2 + DMA, write-only, async. The TX buffer is the copy buffer that
    // framebuffer lines are streamed through.
    let dma_rx = dma_rx_buffer!(32).unwrap();
    let dma_tx = dma_tx_buffer!(32_000).unwrap();
    let spi = Spi::new(
        p.SPI2,
        SpiConfig::default()
            .with_frequency(Rate::from_mhz(pins::SPI_MHZ))
            .with_mode(Mode::_0),
    )
    .unwrap()
    .with_sck(p.GPIO12)
    .with_mosi(p.GPIO11)
    .with_dma(p.DMA_CH0)
    .with_buffers(dma_rx, dma_tx)
    .into_async();
    let spi_dev = ExclusiveDevice::new(spi, cs, Delay).unwrap();
    let di = SpiInterface::new(spi_dev, dc);
    let mut display = Builder::new(ST7789, di)
        .display_size(gfx::W as u16, gfx::H as u16)
        .display_offset(pins::TFT_COL_OFFSET, pins::TFT_ROW_OFFSET)
        .invert_colors(ColorInversion::Inverted) // IPS panels need inversion on
        .reset_pin(res)
        .init(&mut Delay)
        .await
        .unwrap();

    // Backlight on GPIO13: simply switched on (held high).
    let _backlight = Output::new(p.GPIO13, Level::High, out);

    let fb: &'static mut [u16; gfx::FB_LEN] = FRAMEBUFFER.take();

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
        // Draw the frame, then send all of it in one transfer.
        game.render(&mut Fb::new(&mut fb[..]));
        display
            .show_raw_data(0, 0, gfx::W as u16, gfx::H as u16, fb_bytes(&fb[..]))
            .await
            .ok();

        stats_frames += 1;
        if stats_t.elapsed().as_millis() >= 5000 {
            println!("fps {}", stats_frames / 5);
            stats_frames = 0;
            stats_t = Instant::now();
        }
    }
}
