//! Glowmaze firmware entry point (esp-hal 1.2 + esp-rtos/embassy).
//!
//! Display: ST7789 driven by `lcd-async` over async SPI DMA.
//!
//! Rendering is **double buffered**: two 170x320 RGB565 framebuffers live in
//! internal RAM. While the changed lines of the finished frame stream out via
//! DMA, the CPU renders the next frame into the other buffer; then they swap.
//! Each line is hashed so only lines that changed since the last sent frame
//! go over the bus.
#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]
#![deny(clippy::large_stack_frames)]

use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_time::{Delay, Duration, Instant, Timer};
use embedded_hal_bus::spi::ExclusiveDevice;
use esp_hal::{
    clock::CpuClock,
    dma_rx_buffer, dma_tx_buffer,
    gpio::{DriveMode, Input, InputConfig, Level, Output, OutputConfig, Pull},
    ledc::{
        LSGlobalClkSource, Ledc, LowSpeed,
        channel::{self, ChannelIFace},
        timer::{self, TimerIFace},
    },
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

/// Line runs (first, last) that changed since the last sent frame.
struct Runs {
    n: usize,
    r: [(u16, u16); 32],
}

/// Hash every line of `fb`, update `hashes`, and collect the dirty runs.
/// Small gaps between dirty runs are merged to save window-setup overhead.
fn dirty_runs(fb: &[u16], hashes: &mut [u32; LINES], force: bool) -> Runs {
    let w = gfx::W as usize;
    let mut out = Runs {
        n: 0,
        r: [(0, 0); 32],
    };
    let mut push = |a: usize, b: usize| {
        if out.n == out.r.len() {
            // out of slots: extend the last run instead
            out.r[out.n - 1].1 = b as u16;
        } else {
            out.r[out.n] = (a as u16, b as u16);
            out.n += 1;
        }
    };
    let mut run: Option<(usize, usize)> = None;
    for (y, hash) in hashes.iter_mut().enumerate() {
        let h = line_hash(&fb[y * w..(y + 1) * w]);
        let dirty = force || h != *hash;
        *hash = h;
        if dirty {
            run = match run {
                Some((a, b)) if y <= b + 4 => Some((a, y)),
                Some((a, b)) => {
                    push(a, b);
                    Some((y, y))
                }
                None => Some((y, y)),
            };
        }
    }
    if let Some((a, b)) = run {
        push(a, b);
    }
    out
}

/// Framebuffer lines `y0..=y1` as raw bytes (pixels are stored big-endian).
fn line_bytes(fb: &[u16], y0: u16, y1: u16) -> &[u8] {
    let w = gfx::W as usize;
    let px = &fb[y0 as usize * w..(y1 as usize + 1) * w];
    // SAFETY: plain u16 slice viewed as bytes, same lifetime and length*2.
    unsafe { core::slice::from_raw_parts(px.as_ptr() as *const u8, px.len() * 2) }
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
// Two framebuffers for double buffering (2 x 109 KB). Const-initialised in
// .bss and handed out once, so they are never copied through the stack.
static FB_A: ConstStaticCell<[u16; gfx::FB_LEN]> = ConstStaticCell::new([0; gfx::FB_LEN]);
static FB_B: ConstStaticCell<[u16; gfx::FB_LEN]> = ConstStaticCell::new([0; gfx::FB_LEN]);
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

    // Backlight on GPIO13. At 100 % it is a plain high output (no PWM at
    // all, so it can't contribute any flicker); below that, LEDC PWM.
    let bl_pin = p.GPIO13;
    let mut ledc = Ledc::new(p.LEDC);
    ledc.set_global_slow_clock(LSGlobalClkSource::APBClk);
    let mut bl_timer = ledc.timer::<LowSpeed>(timer::Number::Timer0);
    let _bl_full;
    let mut _bl_pwm;
    if pins::BACKLIGHT_PCT >= 100 {
        _bl_full = Some(Output::new(bl_pin, Level::High, out));
    } else {
        _bl_full = None;
        bl_timer
            .configure(timer::config::Config {
                duty: timer::config::Duty::Duty8Bit,
                clock_source: timer::LSClockSource::APBClk,
                frequency: Rate::from_khz(20),
            })
            .unwrap();
        _bl_pwm = ledc.channel(channel::Number::Channel0, bl_pin);
        _bl_pwm
            .configure(channel::config::Config {
                timer: &bl_timer,
                duty_pct: pins::BACKLIGHT_PCT,
                drive_mode: DriveMode::PushPull,
            })
            .unwrap();
    }

    let mut front: &'static mut [u16; gfx::FB_LEN] = FB_A.take();
    let mut back: &'static mut [u16; gfx::FB_LEN] = FB_B.take();
    let hashes: &'static mut [u32; LINES] = LINE_HASHES.take();

    let mut game = Game::new();
    game.init();
    game.seed(Instant::now().as_micros() as u32);
    game.render(&mut Fb::new(&mut front[..]));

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
        // `front` holds the last rendered frame. Stream its changed lines out
        // over DMA while the CPU renders the new game state into `back`.
        let runs = dirty_runs(&front[..], hashes, first || pins::FULL_FRAME_UPDATES);
        first = false;
        let shown = &front[..];
        let send = async {
            for &(a, b) in &runs.r[..runs.n] {
                display
                    .show_raw_data(0, a, gfx::W as u16, b - a + 1, line_bytes(shown, a, b))
                    .await
                    .ok();
            }
        };
        let draw = async {
            game.render(&mut Fb::new(&mut back[..]));
        };
        join(send, draw).await;
        core::mem::swap(&mut front, &mut back);
        stats_lines += runs.r[..runs.n]
            .iter()
            .map(|&(a, b)| (b - a + 1) as usize)
            .sum::<usize>();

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
