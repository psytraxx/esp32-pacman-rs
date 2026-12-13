//! `lcd-async` interface for the T-Display S3's 8-bit parallel (i8080) bus,
//! driven by the ESP32-S3's LCD_CAM peripheral with DMA.
//!
//! Each DMA transfer on this bus can leave the panel one byte off at the
//! next transfer, which swaps the two bytes of every following pixel (a
//! green cast). Pixel data therefore never spans several transfers: a frame
//! goes out as one transfer straight from the framebuffer, which is the DMA
//! buffer itself ([`I8080Interface::send_frame`]). Commands and their
//! parameters use a small separate buffer.

use embassy_time::{Duration, with_timeout};
use esp_hal::{
    Async,
    dma::{DmaTxBuf, DmaTxBuffer},
    lcd_cam::lcd::i8080::{Command, Config, I8080, I8080Transfer},
};
use lcd_async::interface::{Interface, InterfaceKind};

/// A transfer that doesn't finish in this time means the bus is stuck.
const TIMEOUT: Duration = Duration::from_millis(200);

/// ST7789 Memory Write: the pixel data that follows goes to the window.
const RAMWR: u8 = 0x2C;

#[derive(Debug)]
pub enum Error {
    /// The DMA rejected the transfer or reported a descriptor error.
    Dma,
    /// The LCD "transfer done" interrupt never came.
    Timeout,
    /// The data doesn't fit in the command buffer.
    TooLong,
}

pub struct I8080Interface {
    // Both are taken out while a transfer owns them. They are only `None` if
    // a transfer failed to start, and then every later call reports `Dma`.
    bus: Option<I8080<'static, Async>>,
    buf: Option<DmaTxBuf>,
    config: Config,
}

impl I8080Interface {
    pub fn new(bus: I8080<'static, Async>, buf: DmaTxBuf, config: Config) -> Self {
        Self {
            bus: Some(bus),
            buf: Some(buf),
            config,
        }
    }

    /// Sends a whole frame: RAMWR, then every byte of `frame`, in one DMA
    /// transfer. Set the window first. Returns the buffer for the next frame.
    pub async fn send_frame(&mut self, frame: DmaTxBuf) -> (Result<(), Error>, DmaTxBuf) {
        let Some(bus) = self.bus.take() else {
            return (Err(Error::Dma), frame);
        };
        let (res, bus, frame) = run(bus, Command::One(RAMWR), frame).await;
        self.bus = Some(bus);
        (res, frame)
    }

    /// Sends `cmd` (or no command phase) followed by `data`, which must be
    /// non-empty and fit in the command buffer.
    async fn write(&mut self, cmd: Command<u8>, data: &[u8]) -> Result<(), Error> {
        let mut buf = self.buf.take().ok_or(Error::Dma)?;
        if data.len() > buf.capacity() {
            self.buf = Some(buf);
            return Err(Error::TooLong);
        }
        let Some(bus) = self.bus.take() else {
            self.buf = Some(buf);
            return Err(Error::Dma);
        };
        buf.fill(data);
        let (res, bus, buf) = run(bus, cmd, buf).await;
        self.bus = Some(bus);
        self.buf = Some(buf);
        res
    }

    /// Sends a command that has no parameters.
    ///
    /// The DMA can't run a transfer without data, so the command byte goes out
    /// as the data phase, with DC held low for that one transfer.
    async fn write_bare_command(&mut self, command: u8) -> Result<(), Error> {
        self.set_dc_for_data(false)?;
        let res = self.write(Command::None, &[command]).await;
        self.set_dc_for_data(true)?;
        res
    }

    fn set_dc_for_data(&mut self, high: bool) -> Result<(), Error> {
        let bus = self.bus.as_mut().ok_or(Error::Dma)?;
        bus.apply_config(&self.config.with_cd_data_edge(high))
            .map_err(|_| Error::Dma)
    }
}

/// Runs one transfer to the end (or cancels it after [`TIMEOUT`]) and hands
/// the bus and buffer back.
async fn run<B: DmaTxBuffer<Final = B>>(
    bus: I8080<'static, Async>,
    cmd: Command<u8>,
    buf: B,
) -> (Result<(), Error>, I8080<'static, Async>, B) {
    let mut t = match bus.send(cmd, 0, buf) {
        Ok(t) => t,
        Err((_, bus, buf)) => return (Err(Error::Dma), bus, buf),
    };
    let done = with_timeout(TIMEOUT, t.wait_for_done()).await.is_ok();
    finish(t, done)
}

fn finish<B: DmaTxBuffer<Final = B>>(
    t: I8080Transfer<'static, B, Async>,
    done: bool,
) -> (Result<(), Error>, I8080<'static, Async>, B) {
    if !done {
        let (bus, buf) = t.cancel();
        return (Err(Error::Timeout), bus, buf);
    }
    let (res, bus, buf) = t.wait();
    (res.map_err(|_| Error::Dma), bus, buf)
}

impl Interface for I8080Interface {
    type Word = u8;
    type Error = Error;
    const KIND: InterfaceKind = InterfaceKind::Parallel8Bit;

    async fn send_command(&mut self, command: u8, args: &[u8]) -> Result<(), Error> {
        if args.is_empty() {
            self.write_bare_command(command).await
        } else {
            self.write(Command::One(command), args).await
        }
    }

    /// Only for small writes that fit the command buffer in one transfer;
    /// frames go through [`I8080Interface::send_frame`].
    async fn send_data_slice(&mut self, data: &[u8]) -> Result<(), Error> {
        if data.is_empty() {
            return Ok(());
        }
        self.write(Command::None, data).await
    }
}
