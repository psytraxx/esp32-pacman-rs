//! Bluetooth LE gamepad / keyboard input, the game's only input (HID over GATT).
//!
//! The task scans for any device that advertises the HID service or a HID
//! appearance (put an 8BitDo pad, for example, into its BLE pairing mode),
//! connects, pairs ("just works", no PIN), reads the HID report map and
//! subscribes to all input reports. Every report is decoded by
//! [`esp32_pacman_rs::hid`] and stored in [`PAD`], which the game loop reads
//! every frame. When the device disconnects, scanning restarts.
//!
//! Bonds are kept in RAM only, so after a reboot the pad pairs again.
//!
//! `large_stack_frames` is allowed here (the crate threshold is 1 KB, from
//! `clippy.toml`): the BLE host's scan/connect futures and the GATT client
//! with its notification queue are several KB by design. The task future
//! itself lives in static task storage; what clippy reports is poll-time
//! stack, the same trade-off already accepted for `main`.
#![allow(
    clippy::large_stack_frames,
    reason = "BLE host and GATT client futures are several KB by design"
)]

use core::sync::atomic::{AtomicU8, Ordering};

use bt_hci::controller::ExternalController;
use bt_hci::param::LeAdvReportsIter;
use embassy_futures::join::join;
use embassy_futures::select::{Either3, select3};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Timer, with_timeout};
use esp_hal::efuse::{self, InterfaceMacAddress};
use esp_println::println;
use esp_radio::ble::controller::BleConnector;
use static_cell::StaticCell;
use trouble_host::prelude::*;
use trouble_host::types::uuid::Uuid;

use esp32_pacman_rs::{
    game::Input,
    hid::{self, Layout},
};

type Ctrl = ExternalController<BleConnector<'static>, 20>;
type Pool = DefaultPacketPool;
/// 1 connection, 2 L2CAP channels (ATT + SMP), 1 advertising set, 4 bonds.
type Resources = HostResources<Ctrl, Pool, 1, 2, 1, 4>;

static RESOURCES: StaticCell<Resources> = StaticCell::new();

/// Latest pad state as bits (see [`pack`]); 0 while nothing is connected.
static PAD: AtomicU8 = AtomicU8::new(0);

/// The current BLE pad state.
pub fn read() -> Input {
    unpack(PAD.load(Ordering::Relaxed))
}

fn store(inp: Input) {
    PAD.store(pack(inp), Ordering::Relaxed);
}

fn pack(i: Input) -> u8 {
    (i.up as u8)
        | (i.down as u8) << 1
        | (i.left as u8) << 2
        | (i.right as u8) << 3
        | (i.mid as u8) << 4
        | (i.set as u8) << 5
        | (i.rst as u8) << 6
}

fn unpack(b: u8) -> Input {
    Input {
        up: b & 1 != 0,
        down: b & 2 != 0,
        left: b & 4 != 0,
        right: b & 8 != 0,
        mid: b & 16 != 0,
        set: b & 32 != 0,
        rst: b & 64 != 0,
    }
}

const HID_SERVICE: u16 = 0x1812;
const REPORT_MAP: u16 = 0x2A4B;
const REPORT: u16 = 0x2A4D;
const BOOT_KEYBOARD_INPUT: u16 = 0x2A22;
const REPORT_REFERENCE: u16 = 0x2908;

/// Collects the first advertiser that looks like a HID device.
struct Finder {
    found: Signal<CriticalSectionRawMutex, Address>,
}

impl EventHandler for Finder {
    fn on_adv_reports(&self, reports: LeAdvReportsIter) {
        for r in reports.flatten() {
            if hid::adv_is_hid(r.data) {
                self.found.signal(Address {
                    kind: r.addr_kind,
                    addr: r.addr,
                });
            }
        }
    }
}

#[embassy_executor::task]
pub async fn task(bt: esp_hal::peripherals::BT<'static>) {
    let connector = match BleConnector::new(bt, Default::default()) {
        Ok(c) => c,
        Err(e) => {
            println!("BLE: init failed: {:?}", e);
            return;
        }
    };
    let controller: Ctrl = ExternalController::new(connector);
    let stack = trouble_host::new(controller, RESOURCES.init(Resources::new()))
        .set_random_address(own_address())
        .set_io_capabilities(IoCapabilities::NoInputNoOutput)
        .build();
    let mut runner = stack.runner();
    let finder = Finder {
        found: Signal::new(),
    };
    println!("BLE: scanning for a gamepad or keyboard");
    let (res, _) = join(runner.run_with_handler(&finder), central(&stack, &finder)).await;
    if let Err(e) = res {
        println!("BLE: host stopped: {:?}", e);
    }
}

/// This board's own Bluetooth MAC (from eFuse) as a static random address,
/// so every board has a unique, stable address that a pad can bond with.
/// `BdAddr` is little-endian, and a static random address must have the two
/// top bits of its most significant byte set.
fn own_address() -> Address {
    let mac = efuse::interface_mac_address(InterfaceMacAddress::Bluetooth);
    let m = mac.as_bytes();
    let addr = Address::random([m[5], m[4], m[3], m[2], m[1], m[0] | 0xC0]);
    println!("BLE: own address {:?}", addr.addr);
    addr
}

async fn central(stack: &Stack<'_, Ctrl, Pool>, finder: &Finder) {
    loop {
        // 1. Scan until a HID device shows up.
        finder.found.reset();
        let addr = {
            let mut scanner = Scanner::new(stack.central());
            let cfg = ScanConfig {
                active: true,
                interval: Duration::from_millis(100),
                window: Duration::from_millis(50),
                ..Default::default()
            };
            let _session = match scanner.scan(&cfg).await {
                Ok(s) => s,
                Err(e) => {
                    println!("BLE: scan failed: {:?}", e);
                    Timer::after(Duration::from_secs(2)).await;
                    continue;
                }
            };
            finder.found.wait().await
        };
        println!("BLE: found HID device {:?}, connecting", addr.addr);

        // 2. Connect, with a short interval so input feels immediate.
        let cfg = ConnectConfig {
            scan_config: ScanConfig {
                filter_accept_list: &[addr],
                ..Default::default()
            },
            connect_params: RequestedConnParams {
                min_connection_interval: Duration::from_micros(7_500),
                max_connection_interval: Duration::from_millis(15),
                max_latency: 0,
                supervision_timeout: Duration::from_secs(4),
                ..Default::default()
            },
        };
        let mut central = stack.central();
        let conn = match with_timeout(Duration::from_secs(10), central.connect(&cfg)).await {
            Ok(Ok(c)) => c,
            Ok(Err(e)) => {
                println!("BLE: connect failed: {:?}", e);
                continue;
            }
            Err(_) => {
                println!("BLE: connect timed out");
                continue;
            }
        };
        println!("BLE: connected");
        session(stack, &conn).await;
        store(Input::default());
        println!("BLE: disconnected, scanning again");
    }
}

/// Pair, set up HID and forward reports until the link drops.
async fn session(stack: &Stack<'_, Ctrl, Pool>, conn: &Connection<'_, Pool>) {
    // HID devices only send reports over an encrypted link.
    if conn.request_security().is_ok() {
        let paired = with_timeout(Duration::from_secs(30), async {
            loop {
                match conn.next().await {
                    ConnectionEvent::PairingComplete { .. } | ConnectionEvent::Encrypted { .. } => {
                        return true;
                    }
                    ConnectionEvent::PairingFailed(e) => {
                        println!("BLE: pairing failed: {:?}", e);
                        return false;
                    }
                    ConnectionEvent::Disconnected { .. } => return false,
                    ConnectionEvent::RequestConnectionParams(req) => {
                        req.accept(None, stack).await.ok();
                    }
                    _ => {}
                }
            }
        })
        .await;
        if !matches!(paired, Ok(true)) {
            return;
        }
        println!("BLE: paired");
    }

    let client = match GattClient::<Ctrl, Pool, 4>::new(stack, conn).await {
        Ok(c) => c,
        Err(e) => {
            println!("BLE: GATT client failed: {:?}", e);
            return;
        }
    };

    let events = async {
        loop {
            match conn.next().await {
                ConnectionEvent::Disconnected { .. } => break,
                ConnectionEvent::RequestConnectionParams(req) => {
                    req.accept(None, stack).await.ok();
                }
                _ => {}
            }
        }
    };
    match select3(client.task(), hid_reports(&client), events).await {
        Either3::First(Err(e)) => println!("BLE: GATT stopped: {:?}", e),
        Either3::Second(Err(why)) => println!("BLE: {}", why),
        _ => {}
    }
}

/// Discover the HID service, subscribe to its input reports and decode them.
async fn hid_reports(client: &GattClient<'_, Ctrl, Pool, 4>) -> Result<(), &'static str> {
    let services = client
        .services_by_uuid(&Uuid::new_short(HID_SERVICE))
        .await
        .map_err(|_| "service discovery failed")?;
    let service = services.first().ok_or("no HID service")?;
    let chars = client
        .characteristics::<24>(service)
        .await
        .map_err(|_| "characteristic discovery failed")?;

    // Report map -> where the buttons and axes are.
    let mut map = [0u8; 512];
    let mut layout = Layout::boot_keyboard();
    let mut have_map = false;
    if let Some(c) = chars.iter().find(|c| c.uuid == Uuid::new_short(REPORT_MAP))
        && let Ok(n) = client.read_handle_blob(c.handle, 0, &mut map).await
    {
        layout = Layout::parse(&map[..n]);
        have_map = true;
        println!("BLE: report map {} bytes", n);
    }

    // Input reports: (value handle, report ID).
    let mut inputs = [(0u16, 0u8); 8];
    let mut n_inputs = 0;
    for c in chars.iter() {
        let id = if c.uuid == Uuid::new_short(REPORT) {
            // Report Reference descriptor: [report ID, type]; type 1 = input.
            match client
                .descriptor_by_uuid::<[u8], [u8]>(c, &Uuid::new_short(REPORT_REFERENCE))
                .await
            {
                Ok(d) => {
                    let mut rr = [0u8; 2];
                    match client.read_descriptor(&d, &mut rr).await {
                        Ok(2) if rr[1] == 1 => Some(rr[0]),
                        _ => None,
                    }
                }
                Err(_) => None,
            }
        } else if c.uuid == Uuid::new_short(BOOT_KEYBOARD_INPUT) && !have_map {
            // Only used when the report map couldn't be read.
            Some(0)
        } else {
            None
        };
        let (Some(id), Some(cccd)) = (id, c.cccd_handle) else {
            continue;
        };
        if !layout.has_report(id) || n_inputs == inputs.len() {
            continue;
        }
        if client.write_handle(cccd, &[0x01, 0x00]).await.is_ok() {
            inputs[n_inputs] = (c.handle, id);
            n_inputs += 1;
        }
    }
    if n_inputs == 0 {
        return Err("no usable input reports");
    }
    println!("BLE: listening to {} input report(s)", n_inputs);

    let mut listener = client
        .listen_all()
        .map_err(|_| "notification listener failed")?;
    loop {
        let note = listener.next().await;
        if let Some(&(_, id)) = inputs[..n_inputs].iter().find(|(h, _)| *h == note.handle()) {
            store(layout.decode(id, note.as_ref()));
        }
    }
}
