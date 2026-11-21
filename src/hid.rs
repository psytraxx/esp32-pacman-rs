//! Minimal HID report decoder for Bluetooth LE gamepads and keyboards.
//!
//! A BLE HID device (HID over GATT) sends a *report map*, the standard USB
//! HID report descriptor, that says where each control sits in its input
//! reports. [`Layout::parse`] picks out only what the game needs: the X/Y
//! stick, the hat switch (d-pad), d-pad usages, buttons and keyboard keys.
//! [`Layout::decode`] then turns one input report into a game [`Input`].
//!
//! This module is plain `no_std` Rust with no hardware dependencies, so the
//! preview tool can unit-test it on a PC.

use crate::game::Input;

/// What a field in an input report means to us.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    X,
    Y,
    Hat,
    DpadUp,
    DpadDown,
    DpadRight,
    DpadLeft,
    /// Gamepad button, numbered from 1 as in the HID button usage page.
    Button(u8),
    /// Keyboard key array: each `size`-bit slot holds a pressed key usage.
    Keys,
}

#[derive(Clone, Copy, Debug)]
pub struct Field {
    /// Report ID (0 when the device uses no report IDs).
    pub id: u8,
    /// Bit offset inside the report, not counting the report ID byte.
    pub bit: u16,
    /// Bits per value.
    pub size: u8,
    /// Number of values (only > 1 for [`Kind::Keys`]).
    pub count: u8,
    pub min: i32,
    pub max: i32,
    pub kind: Kind,
}

const MAX_FIELDS: usize = 48;

/// The fields of all input reports that the game understands.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    fields: [Option<Field>; MAX_FIELDS],
    n: usize,
}

const PAGE_DESKTOP: u16 = 0x01;
const PAGE_KEYBOARD: u16 = 0x07;
const PAGE_BUTTON: u16 = 0x09;

impl Default for Layout {
    fn default() -> Self {
        Self::new()
    }
}

impl Layout {
    pub const fn new() -> Self {
        Layout {
            fields: [None; MAX_FIELDS],
            n: 0,
        }
    }

    /// The layout of a boot-protocol keyboard (modifier, reserved, 6 keys).
    /// Used when a device's report map can't be read.
    pub fn boot_keyboard() -> Self {
        let mut l = Layout::new();
        l.push(Field {
            id: 0,
            bit: 16,
            size: 8,
            count: 6,
            min: 0,
            max: 255,
            kind: Kind::Keys,
        });
        l
    }

    fn push(&mut self, f: Field) {
        if self.n < MAX_FIELDS {
            self.fields[self.n] = Some(f);
            self.n += 1;
        }
    }

    fn fields(&self) -> impl Iterator<Item = &Field> {
        self.fields[..self.n].iter().flatten()
    }

    /// True if any field belongs to report `id`.
    pub fn has_report(&self, id: u8) -> bool {
        self.fields().any(|f| f.id == id)
    }

    /// Parse a HID report descriptor. Unknown items are skipped.
    pub fn parse(desc: &[u8]) -> Self {
        let mut l = Layout::new();
        // global state
        let mut page: u16 = 0;
        let mut lmin: i32 = 0;
        let mut lmax: i32 = 0;
        let mut rsize: u32 = 0;
        let mut rcount: u32 = 0;
        let mut id: u8 = 0;
        // local state: up to 16 explicit usages, or a min..=max range
        let mut usages = [(0u16, 0u16); 16];
        let mut nu = 0usize;
        let mut umin: Option<(u16, u16)> = None;
        let mut umax: Option<u16> = None;
        // bit offset of the next input field, per report ID
        let mut offsets = [0u32; 256];

        let mut i = 0;
        while i < desc.len() {
            let b = desc[i];
            if b == 0xFE {
                // long item: 0xFE, size, tag, data
                let size = *desc.get(i + 1).unwrap_or(&0) as usize;
                i += 3 + size;
                continue;
            }
            let size = match b & 3 {
                3 => 4,
                s => s as usize,
            };
            let typ = (b >> 2) & 3;
            let tag = b >> 4;
            if i + 1 + size > desc.len() {
                break;
            }
            let data = &desc[i + 1..i + 1 + size];
            let u = unsigned(data);
            let s = signed(data);
            i += 1 + size;

            match (typ, tag) {
                // ---- global items
                (1, 0) => page = u as u16,
                (1, 1) => lmin = s,
                (1, 2) => {
                    // A logical max is unsigned when the min is not negative.
                    lmax = if lmin >= 0 { u as i32 } else { s }
                }
                (1, 7) => rsize = u,
                (1, 8) => id = u as u8,
                (1, 9) => rcount = u,
                // ---- local items
                (2, 0) => {
                    if nu < usages.len() {
                        usages[nu] = split_usage(u, size, page);
                        nu += 1;
                    }
                }
                (2, 1) => umin = Some(split_usage(u, size, page)),
                (2, 2) => umax = Some(split_usage(u, size, page).1),
                // ---- main items
                (0, 8) => {
                    let constant = u & 1 != 0;
                    let variable = u & 2 != 0;
                    let start = offsets[id as usize];
                    if !constant {
                        if variable {
                            for k in 0..rcount {
                                let usage = if (k as usize) < nu {
                                    Some(usages[k as usize])
                                } else if nu > 0 && umin.is_none() {
                                    // the last usage repeats for the rest
                                    Some(usages[nu - 1])
                                } else if let Some((p, lo)) = umin {
                                    let v = lo as u32 + k;
                                    if umax.is_none_or(|hi| v <= hi as u32) {
                                        Some((p, v as u16))
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                };
                                if let Some((p, us)) = usage
                                    && let Some(kind) = classify(p, us)
                                {
                                    l.push(Field {
                                        id,
                                        bit: (start + k * rsize) as u16,
                                        size: rsize as u8,
                                        count: 1,
                                        min: lmin,
                                        max: lmax,
                                        kind,
                                    });
                                }
                            }
                        } else {
                            // array: keyboards list pressed keys here
                            let p = umin.map(|m| m.0).unwrap_or(if nu > 0 {
                                usages[0].0
                            } else {
                                page
                            });
                            if p == PAGE_KEYBOARD && rsize == 8 {
                                l.push(Field {
                                    id,
                                    bit: start as u16,
                                    size: 8,
                                    count: rcount.min(255) as u8,
                                    min: lmin,
                                    max: lmax,
                                    kind: Kind::Keys,
                                });
                            }
                        }
                    }
                    offsets[id as usize] = start + rsize * rcount;
                    nu = 0;
                    umin = None;
                    umax = None;
                }
                (0, _) => {
                    // Output, Feature, Collection, End Collection
                    nu = 0;
                    umin = None;
                    umax = None;
                }
                _ => {}
            }
        }
        l
    }

    /// Decode one input report (without its report ID byte).
    pub fn decode(&self, id: u8, data: &[u8]) -> Input {
        let mut inp = Input::default();
        let mut x = 0i32;
        let mut y = 0i32;
        for f in self.fields().filter(|f| f.id == id) {
            match f.kind {
                Kind::X => x = axis(f, data),
                Kind::Y => y = axis(f, data),
                Kind::Hat => {
                    // 8-way hat: 0 = up, then clockwise. Out of range = centred.
                    let v = bits(data, f.bit as u32, f.size as u32) as i32 - f.min;
                    let span = f.max - f.min + 1;
                    if (0..span).contains(&v) && span >= 4 {
                        let dir = v * 8 / span;
                        inp.up |= matches!(dir, 7 | 0 | 1);
                        inp.right |= matches!(dir, 1..=3);
                        inp.down |= matches!(dir, 3..=5);
                        inp.left |= matches!(dir, 5..=7);
                    }
                }
                Kind::DpadUp => inp.up |= flag(f, data),
                Kind::DpadDown => inp.down |= flag(f, data),
                Kind::DpadRight => inp.right |= flag(f, data),
                Kind::DpadLeft => inp.left |= flag(f, data),
                Kind::Button(n) => {
                    if flag(f, data) {
                        button(&mut inp, n);
                    }
                }
                Kind::Keys => {
                    for k in 0..f.count as u32 {
                        let key = bits(data, f.bit as u32 + k * 8, 8) as u8;
                        key_press(&mut inp, key);
                    }
                }
            }
        }
        // Sticks: a little over a third of full deflection counts as pressed.
        inp.left |= x < -40;
        inp.right |= x > 40;
        inp.up |= y < -40;
        inp.down |= y > 40;
        inp
    }
}

/// True if BLE advertising data announces a HID device: the HID service
/// (0x1812) in a 16-bit UUID list, or a HID appearance (keyboard, joystick,
/// gamepad and so on, 0x03C0..=0x03CF).
pub fn adv_is_hid(data: &[u8]) -> bool {
    let mut i = 0;
    while i < data.len() {
        let len = data[i] as usize;
        if len == 0 || i + 1 + len > data.len() {
            break;
        }
        let kind = data[i + 1];
        let body = &data[i + 2..i + 1 + len];
        match kind {
            // incomplete / complete list of 16-bit service UUIDs
            0x02 | 0x03 => {
                if body.as_chunks::<2>().0.contains(&[0x12, 0x18]) {
                    return true;
                }
            }
            // appearance
            0x19 if body.len() >= 2 => {
                let a = u16::from_le_bytes([body[0], body[1]]);
                if (0x03C0..=0x03CF).contains(&a) {
                    return true;
                }
            }
            _ => {}
        }
        i += 1 + len;
    }
    false
}

/// Merge two inputs (pressed on either one = pressed).
pub fn merge(a: Input, b: Input) -> Input {
    Input {
        up: a.up || b.up,
        down: a.down || b.down,
        left: a.left || b.left,
        right: a.right || b.right,
        mid: a.mid || b.mid,
        set: a.set || b.set,
        rst: a.rst || b.rst,
    }
}

/// Gamepad buttons. Numbering differs between pads, so several buttons
/// share each action:
/// - the four face buttons (1, 2, 4, 5) and Start (12): MID, start/resume
/// - Select (11): SET, pause
/// - Home (13): RST, back to the title
fn button(inp: &mut Input, n: u8) {
    match n {
        1 | 2 | 3 | 4 | 5 | 12 => inp.mid = true,
        11 => inp.set = true,
        13 => inp.rst = true,
        _ => {}
    }
}

/// Keyboard usages: arrows and WASD steer, Enter/Space start,
/// P/Esc pause, Backspace returns to the title.
fn key_press(inp: &mut Input, key: u8) {
    match key {
        0x52 | 0x1A => inp.up = true,         // Up, W
        0x51 | 0x16 => inp.down = true,       // Down, S
        0x50 | 0x04 => inp.left = true,       // Left, A
        0x4F | 0x07 => inp.right = true,      // Right, D
        0x28 | 0x2C | 0x58 => inp.mid = true, // Enter, Space, keypad Enter
        0x13 | 0x29 => inp.set = true,        // P, Esc
        0x2A => inp.rst = true,               // Backspace
        _ => {}
    }
}

fn classify(page: u16, usage: u16) -> Option<Kind> {
    match (page, usage) {
        (PAGE_DESKTOP, 0x30) => Some(Kind::X),
        (PAGE_DESKTOP, 0x31) => Some(Kind::Y),
        (PAGE_DESKTOP, 0x39) => Some(Kind::Hat),
        (PAGE_DESKTOP, 0x90) => Some(Kind::DpadUp),
        (PAGE_DESKTOP, 0x91) => Some(Kind::DpadDown),
        (PAGE_DESKTOP, 0x92) => Some(Kind::DpadRight),
        (PAGE_DESKTOP, 0x93) => Some(Kind::DpadLeft),
        (PAGE_BUTTON, 1..=32) => Some(Kind::Button(usage as u8)),
        _ => None,
    }
}

/// A 4-byte usage carries its own page in the high 16 bits.
fn split_usage(u: u32, size: usize, page: u16) -> (u16, u16) {
    if size == 4 {
        ((u >> 16) as u16, u as u16)
    } else {
        (page, u as u16)
    }
}

fn unsigned(d: &[u8]) -> u32 {
    d.iter().rev().fold(0u32, |a, &b| (a << 8) | b as u32)
}

fn signed(d: &[u8]) -> i32 {
    match d.len() {
        1 => d[0] as i8 as i32,
        2 => i16::from_le_bytes([d[0], d[1]]) as i32,
        4 => i32::from_le_bytes([d[0], d[1], d[2], d[3]]),
        _ => 0,
    }
}

/// Read `size` bits (LSB first) starting at bit `bit`. Missing bytes read 0.
fn bits(data: &[u8], bit: u32, size: u32) -> u32 {
    let mut v = 0u32;
    for k in 0..size.min(32) {
        let b = bit + k;
        let byte = *data.get((b / 8) as usize).unwrap_or(&0);
        if byte >> (b % 8) & 1 != 0 {
            v |= 1 << k;
        }
    }
    v
}

fn flag(f: &Field, data: &[u8]) -> bool {
    bits(data, f.bit as u32, f.size as u32) != 0
}

/// Axis value scaled to -100..=100 around the centre of its logical range.
fn axis(f: &Field, data: &[u8]) -> i32 {
    let raw = bits(data, f.bit as u32, f.size as u32);
    let v = if f.min < 0 && f.size < 32 && raw & (1 << (f.size - 1)) != 0 {
        // sign-extend
        raw as i32 - (1i32 << f.size)
    } else {
        raw as i32
    };
    let span = f.max - f.min;
    if span <= 0 {
        return 0;
    }
    ((v - f.min) * 200 / span) - 100
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A typical BLE gamepad: report ID 3, 16 buttons, hat, 4 8-bit axes.
    const GAMEPAD: &[u8] = &[
        0x05, 0x01, 0x09, 0x05, 0xA1, 0x01, 0x85, 0x03, // page desktop, gamepad, id 3
        0x05, 0x09, 0x19, 0x01, 0x29, 0x10, 0x15, 0x00, 0x25, 0x01, // buttons 1..16
        0x75, 0x01, 0x95, 0x10, 0x81, 0x02, // 16 x 1 bit
        0x05, 0x01, 0x09, 0x39, 0x15, 0x00, 0x25, 0x07, 0x75, 0x04, 0x95, 0x01, 0x81,
        0x42, // hat 0..7, 4 bits
        0x75, 0x04, 0x95, 0x01, 0x81, 0x03, // 4 bit pad
        0x09, 0x30, 0x09, 0x31, 0x09, 0x32, 0x09, 0x35, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08,
        0x95, 0x04, 0x81, 0x02, // X Y Z Rz 0..255
        0xC0,
    ];

    /// Boot-style keyboard with report ID 1.
    const KEYBOARD: &[u8] = &[
        0x05, 0x01, 0x09, 0x06, 0xA1, 0x01, 0x85, 0x01, // keyboard, id 1
        0x05, 0x07, 0x19, 0xE0, 0x29, 0xE7, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x08, 0x81,
        0x02, // modifiers
        0x95, 0x01, 0x75, 0x08, 0x81, 0x01, // reserved
        0x95, 0x06, 0x75, 0x08, 0x15, 0x00, 0x25, 0x65, 0x05, 0x07, 0x19, 0x00, 0x29, 0x65, 0x81,
        0x00, // 6 keys
        0xC0,
    ];

    #[test]
    fn gamepad_hat_buttons_and_stick() {
        let l = Layout::parse(GAMEPAD);
        assert!(l.has_report(3));
        // centred stick, hat neutral (8), nothing pressed
        let idle = l.decode(3, &[0, 0, 0x08, 128, 128, 128, 128]);
        assert_eq!(idle, Input::default());
        // hat = 2 (right), button 1
        let r = l.decode(3, &[0x01, 0, 0x02, 128, 128, 128, 128]);
        assert!(r.right && r.mid && !r.up && !r.down && !r.left);
        // hat = 7 (up-left)
        let ul = l.decode(3, &[0, 0, 0x07, 128, 128, 128, 128]);
        assert!(ul.up && ul.left);
        // stick hard down, Select (button 11)
        let d = l.decode(3, &[0, 0x04, 0x08, 128, 255, 128, 128]);
        assert!(d.down && d.set && !d.mid);
    }

    #[test]
    fn keyboard_keys() {
        let l = Layout::parse(KEYBOARD);
        assert!(l.has_report(1));
        let k = l.decode(1, &[0, 0, 0x52, 0x28, 0, 0, 0, 0]);
        assert!(k.up && k.mid && !k.down);
        let boot = Layout::boot_keyboard();
        assert!(boot.decode(0, &[0, 0, 0x50, 0, 0, 0, 0, 0]).left);
    }

    #[test]
    fn hid_advertising() {
        // flags, complete 16-bit UUIDs: 0x180F, 0x1812
        assert!(adv_is_hid(&[
            2, 0x01, 0x06, 5, 0x03, 0x0F, 0x18, 0x12, 0x18
        ]));
        // appearance: gamepad (0x03C4)
        assert!(adv_is_hid(&[3, 0x19, 0xC4, 0x03]));
        // heart-rate sensor only
        assert!(!adv_is_hid(&[3, 0x03, 0x0D, 0x18]));
        // truncated data must not panic
        assert!(!adv_is_hid(&[9, 0x03, 0x12]));
    }

    #[test]
    fn merge_ors_inputs() {
        let a = Input {
            up: true,
            ..Input::default()
        };
        let b = Input {
            mid: true,
            ..Input::default()
        };
        let m = merge(a, b);
        assert!(m.up && m.mid && !m.down);
    }
}
