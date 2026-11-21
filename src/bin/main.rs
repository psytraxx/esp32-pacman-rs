//! Glowmaze firmware entry point (esp-hal 1.2 + esp-rtos/embassy).
//!
//! Rendering: the whole 170x320 screen is drawn into a RAM framebuffer every
//! frame. Each line is hashed and only lines that changed since the last frame
//! are streamed to the panel over SPI with DMA, so a typical frame sends only
//! the lines around moving sprites and the game holds 60 fps even at a
//! 40 MHz SPI clock.
#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use embassy_executor::Spawner;
use embassy_time::{Duration, Instant, Timer};
use esp_hal::{
    Blocking,
    clock::CpuClock,
    delay::Delay,
    dma_rx_buffer, dma_tx_buffer,
    gpio::{DriveMode, Input, InputConfig, Level, Output, OutputConfig, Pull},
    ledc::{
        LSGlobalClkSource, Ledc, LowSpeed,
        channel::{self, ChannelIFace},
        timer::{self, TimerIFace},
    },
    spi::{
        Mode,
        master::{Config as SpiConfig, Spi, SpiDma},
    },
    time::Rate,
    timer::timg::TimerGroup,
};
use esp_println::println;
use static_cell::ConstStaticCell;

use esp32_pacman_rs::{
    game::{FPS, Game, Input as Pad},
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

// ------------------------------------------------------------- ST7789 ---
struct Panel<'d> {
    spi: SpiDma<'d, Blocking>,
    dc: Output<'d>,
    cs: Output<'d>,
}

impl Panel<'_> {
    fn cmd(&mut self, c: u8, data: &[u8]) {
        self.cs.set_low();
        self.dc.set_low();
        self.spi.write(&[c]).ok();
        if !data.is_empty() {
            self.dc.set_high();
            self.spi.write(data).ok();
        }
        self.cs.set_high();
    }

    fn init(&mut self, rst: &mut Output<'_>, delay: &Delay) {
        rst.set_high();
        delay.delay_millis(5);
        rst.set_low();
        delay.delay_millis(20);
        rst.set_high();
        delay.delay_millis(120);

        self.cmd(0x01, &[]); // SWRESET
        delay.delay_millis(150);
        self.cmd(0x11, &[]); // SLPOUT
        delay.delay_millis(120);
        self.cmd(0x3A, &[0x55]); // COLMOD: 16 bit/pixel
        self.cmd(0x36, &[0x00]); // MADCTL: portrait, RGB (use 0x08 if red/blue swap)
        self.cmd(0x21, &[]); // INVON – IPS panels need inversion on
        self.cmd(0x13, &[]); // NORON
        self.cmd(0x29, &[]); // DISPON
        delay.delay_millis(20);
    }

    /// Send framebuffer lines `y0..=y1` (full width).
    fn flush_lines(&mut self, fb: &[u16], y0: u16, y1: u16) {
        let x0 = pins::TFT_COL_OFFSET;
        let x1 = x0 + gfx::W as u16 - 1;
        let ya = y0 + pins::TFT_ROW_OFFSET;
        let yb = y1 + pins::TFT_ROW_OFFSET;
        self.cmd(
            0x2A,
            &[(x0 >> 8) as u8, x0 as u8, (x1 >> 8) as u8, x1 as u8],
        );
        self.cmd(
            0x2B,
            &[(ya >> 8) as u8, ya as u8, (yb >> 8) as u8, yb as u8],
        );

        let start = y0 as usize * gfx::W as usize;
        let end = (y1 as usize + 1) * gfx::W as usize;
        let px = &fb[start..end];
        // SAFETY: u16 slice viewed as bytes; pixels are already stored big-endian.
        let bytes = unsafe { core::slice::from_raw_parts(px.as_ptr() as *const u8, px.len() * 2) };

        self.cs.set_low();
        self.dc.set_low();
        self.spi.write(&[0x2C]).ok(); // RAMWR
        self.dc.set_high();
        self.spi.write(bytes).ok(); // chunked through the DMA buffer
        self.cs.set_high();
    }
}

// ------------------------------------------------------- line diffing ---
const LINES: usize = gfx::H as usize;

fn line_hash(line: &[u16]) -> u32 {
    // FNV-1a over 32-bit words – cheap and plenty for change detection.
    let mut h: u32 = 0x811c_9dc5;
    for pair in line.chunks_exact(2) {
        h ^= (pair[0] as u32) << 16 | pair[1] as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// Push only the line runs whose hash changed. Small gaps between dirty runs
/// are merged to save on window-setup overhead.
fn flush_changed(
    panel: &mut Panel<'_>,
    fb: &[u16],
    hashes: &mut [u32; LINES],
    force: bool,
) -> usize {
    let w = gfx::W as usize;
    let mut sent = 0;
    let mut run: Option<(usize, usize)> = None;
    for y in 0..LINES {
        let h = line_hash(&fb[y * w..(y + 1) * w]);
        let dirty = force || h != hashes[y];
        hashes[y] = h;
        if dirty {
            run = match run {
                Some((a, b)) if y <= b + 4 => Some((a, y)),
                Some((a, b)) => {
                    panel.flush_lines(fb, a as u16, b as u16);
                    sent += b - a + 1;
                    Some((y, y))
                }
                None => Some((y, y)),
            };
        }
    }
    if let Some((a, b)) = run {
        panel.flush_lines(fb, a as u16, b as u16);
        sent += b - a + 1;
    }
    sent
}

// -------------------------------------------------------------- input ---
struct Joystick<'d> {
    up: Input<'d>,
    down: Input<'d>,
    left: Input<'d>,
    right: Input<'d>,
    mid: Input<'d>,
    set: Input<'d>,
    rst: Input<'d>,
}

impl Joystick<'_> {
    fn read(&self) -> Pad {
        // active low: COM is wired to GND
        let mut d = [
            self.up.is_low(),
            self.right.is_low(),
            self.down.is_low(),
            self.left.is_low(),
        ];
        d.rotate_right(pins::JOY_ROTATION as usize % 4);
        Pad {
            up: d[0],
            right: d[1],
            down: d[2],
            left: d[3],
            mid: self.mid.is_low(),
            set: self.set.is_low(),
            rst: self.rst.is_low(),
        }
    }
}

// --------------------------------------------------------------- main ---
// Const-initialised in .bss, handed out once (no 109 KB copy on the stack).
static FRAMEBUFFER: ConstStaticCell<[u16; gfx::FB_LEN]> = ConstStaticCell::new([0; gfx::FB_LEN]);
static LINE_HASHES: ConstStaticCell<[u32; LINES]> = ConstStaticCell::new([0; LINES]);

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
    // are not used, except GPIO3 as a pulled-up joystick input, which is safe
    // unless the JTAG-select eFuse has been burned.

    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: 73744);

    let timg0 = TimerGroup::new(p.TIMG0);
    esp_rtos::start(timg0.timer0, p.FROM_CPU_INTR0);
    // Wi-Fi from the template is not started: the game doesn't need it.
    let _ = spawner;

    let delay = Delay::new();
    println!("Glowmaze booting");

    // Joystick: 7 inputs with internal pull-ups.
    let pull = InputConfig::default().with_pull(Pull::Up);
    let joy = Joystick {
        up: Input::new(p.GPIO1, pull),
        down: Input::new(p.GPIO2, pull),
        left: Input::new(p.GPIO3, pull),
        right: Input::new(p.GPIO4, pull),
        mid: Input::new(p.GPIO5, pull),
        set: Input::new(p.GPIO6, pull),
        rst: Input::new(p.GPIO7, pull),
    };

    // Display control lines.
    let out = OutputConfig::default();
    let cs = Output::new(p.GPIO8, Level::High, out);
    let dc = Output::new(p.GPIO9, Level::High, out);
    let mut res = Output::new(p.GPIO10, Level::High, out);

    // SPI2 + DMA, write-only. The TX buffer is the copy buffer that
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
    .with_buffers(dma_rx, dma_tx);

    let mut panel = Panel { spi, dc, cs };
    panel.init(&mut res, &delay);

    // Backlight on GPIO13 via LEDC PWM.
    let mut ledc = Ledc::new(p.LEDC);
    ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);
    let mut bl_timer = ledc.timer::<LowSpeed>(timer::Number::Timer0);
    bl_timer
        .configure(timer::config::Config {
            duty: timer::config::Duty::Duty8Bit,
            clock_source: timer::LSClockSource::APBClk,
            frequency: Rate::from_khz(20),
        })
        .unwrap();
    let mut bl = ledc.channel(channel::Number::Channel0, p.GPIO13);
    bl.configure(channel::config::Config {
        timer: &bl_timer,
        duty_pct: pins::BACKLIGHT_PCT,
        drive_mode: DriveMode::PushPull,
    })
    .unwrap();

    let fb_mem: &'static mut [u16; gfx::FB_LEN] = FRAMEBUFFER.take();
    let hashes: &'static mut [u32; LINES] = LINE_HASHES.take();

    let mut game = Game::new();
    game.init();
    game.seed(Instant::now().as_micros() as u32);

    // Fixed 60 Hz game clock. When a frame takes longer than 16.7 ms (e.g.
    // while the camera scrolls and the whole screen is resent), the game
    // catches up with extra logic steps, so play speed never depends on the
    // frame rate.
    let step = Duration::from_micros(1_000_000 / FPS as u64);
    let mut next = Instant::now();
    let mut first = true;
    let mut stats_frames = 0u32;
    let mut stats_lines = 0usize;
    let mut stats_t = Instant::now();

    loop {
        Timer::at(next).await;
        let pad = joy.read();
        let mut steps = 0;
        while Instant::now() >= next && steps < 4 {
            game.update(pad);
            next += step;
            steps += 1;
        }
        if Instant::now() >= next {
            next = Instant::now(); // far behind (e.g. debugger): resync
        }
        {
            let mut fb = Fb::new(&mut fb_mem[..]);
            game.render(&mut fb);
        }
        stats_lines += flush_changed(&mut panel, &fb_mem[..], hashes, first);
        first = false;

        stats_frames += 1;
        if stats_t.elapsed().as_millis() >= 5000 {
            println!(
                "fps {}  avg lines/frame {}",
                stats_frames / 5,
                stats_lines / stats_frames.max(1) as usize
            );
            stats_frames = 0;
            stats_lines = 0;
            stats_t = Instant::now();
        }
    }
}
