//! Framebuffer, palette, 3x5 font and sprite art for Glowmaze.
//!
//! Pixels are RGB565 stored **byte-swapped** (big-endian in memory), so the
//! whole buffer can be streamed to the ST7789 over SPI/DMA without conversion.

pub const W: i32 = 170;
pub const H: i32 = 320;
pub const FB_LEN: usize = (W * H) as usize;

/// RGB888 -> RGB565, byte-swapped for the panel.
pub const fn rgb(r: u8, g: u8, b: u8) -> u16 {
    let v = ((r as u16 & 0xF8) << 8) | ((g as u16 & 0xFC) << 3) | (b as u16 >> 3);
    v.swap_bytes()
}

/// Back from panel order to (r,g,b) – used by the PC preview tool.
pub const fn to_rgb888(px: u16) -> (u8, u8, u8) {
    let v = px.swap_bytes();
    let r = ((v >> 11) & 0x1F) as u8;
    let g = ((v >> 5) & 0x3F) as u8;
    let b = (v & 0x1F) as u8;
    (
        (r << 3) | (r >> 2),
        (g << 2) | (g >> 4),
        (b << 3) | (b >> 2),
    )
}

// ---------------------------------------------------------------- palette --
pub mod pal {
    use super::rgb;
    pub const BG: u16 = rgb(10, 8, 30);
    pub const WALL: u16 = rgb(86, 44, 180);
    pub const WALL_EDGE: u16 = rgb(240, 130, 255);
    pub const DOOR: u16 = rgb(255, 170, 60);
    pub const SPARK: u16 = rgb(255, 235, 170);
    pub const ORB: u16 = rgb(120, 255, 200);
    pub const ORB_GLOW: u16 = rgb(60, 190, 150);
    pub const TEXT: u16 = rgb(255, 255, 255);
    pub const TEXT_DIM: u16 = rgb(185, 175, 235);
    pub const ACCENT: u16 = rgb(255, 200, 60);

    // Glim the firefly
    pub const GLIM_WING: u16 = rgb(170, 220, 255);
    pub const GLIM_BODY: u16 = rgb(180, 235, 40);
    pub const GLIM_GLOW: u16 = rgb(240, 255, 120);
    pub const GLIM_EYE: u16 = rgb(20, 30, 10);

    // The four shades
    pub const EMBER: u16 = rgb(255, 90, 60);
    pub const FROST: u16 = rgb(90, 220, 255);
    pub const MOSS: u16 = rgb(110, 240, 90);
    pub const DUSK: u16 = rgb(255, 140, 215);
    pub const SCARED: u16 = rgb(80, 110, 255);
    pub const SCARED_FLASH: u16 = rgb(235, 235, 255);
    pub const EYE_WHITE: u16 = rgb(250, 250, 250);
    pub const PUPIL: u16 = rgb(10, 10, 40);
}

// ----------------------------------------------------------- framebuffer --
pub struct Fb<'a> {
    pub px: &'a mut [u16],
}

impl<'a> Fb<'a> {
    pub fn new(px: &'a mut [u16]) -> Self {
        debug_assert!(px.len() >= FB_LEN);
        Fb { px }
    }

    pub fn clear(&mut self, c: u16) {
        self.px[..FB_LEN].fill(c);
    }

    #[inline]
    pub fn set(&mut self, x: i32, y: i32, c: u16) {
        if (x as u32) < W as u32 && (y as u32) < H as u32 {
            self.px[(y * W + x) as usize] = c;
        }
    }

    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + w).min(W);
        let y1 = (y + h).min(H);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for yy in y0..y1 {
            let row = (yy * W) as usize;
            self.px[row + x0 as usize..row + x1 as usize].fill(c);
        }
    }

    pub fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, c: u16) {
        self.rect(x, y, w, 1, c);
        self.rect(x, y + h - 1, w, 1, c);
        self.rect(x, y, 1, h, c);
        self.rect(x + w - 1, y, 1, h, c);
    }

    /// Draw text with the 3x5 font. Each glyph cell is 4*scale wide.
    pub fn text(&mut self, x: i32, y: i32, s: &str, scale: i32, c: u16) {
        let mut cx = x;
        for ch in s.bytes() {
            let g = glyph(ch);
            for row in 0..5 {
                let bits = (g >> ((4 - row) * 3)) & 0b111;
                for col in 0..3 {
                    if bits & (0b100 >> col) != 0 {
                        self.rect(cx + col * scale, y + row * scale, scale, scale, c);
                    }
                }
            }
            cx += 4 * scale;
        }
    }

    pub fn text_centered(&mut self, cx: i32, y: i32, s: &str, scale: i32, c: u16) {
        let w = text_width(s, scale);
        self.text(cx - w / 2, y, s, scale, c);
    }

    pub fn number(&mut self, x: i32, y: i32, n: u32, digits: usize, scale: i32, c: u16) {
        let mut buf = [b' '; 10];
        let s = fmt_u32(n, digits, &mut buf);
        self.text(x, y, s, scale, c);
    }

    /// Blit an ASCII-art sprite. `map(ch)` returns the colour for a char
    /// (None = transparent). Origin is the sprite's top-left.
    /// Like [`Fb::sprite`] but every art pixel becomes a `scale` x `scale` block.
    pub fn sprite_scaled(
        &mut self,
        x: i32,
        y: i32,
        art: &[&[u8]],
        scale: i32,
        map: impl Fn(u8) -> Option<u16>,
    ) {
        for (ry, row) in art.iter().enumerate() {
            for (rx, &ch) in row.iter().enumerate() {
                if let Some(c) = map(ch) {
                    self.rect(
                        x + rx as i32 * scale,
                        y + ry as i32 * scale,
                        scale,
                        scale,
                        c,
                    );
                }
            }
        }
    }

    pub fn sprite(&mut self, x: i32, y: i32, art: &[&[u8]], map: impl Fn(u8) -> Option<u16>) {
        for (ry, row) in art.iter().enumerate() {
            for (rx, &ch) in row.iter().enumerate() {
                if let Some(c) = map(ch) {
                    self.set(x + rx as i32, y + ry as i32, c);
                }
            }
        }
    }
}

pub fn text_width(s: &str, scale: i32) -> i32 {
    let n = s.len() as i32;
    if n == 0 { 0 } else { n * 4 * scale - scale }
}

/// Right-aligned decimal into `buf`, padded with spaces to `digits`.
pub fn fmt_u32(mut n: u32, digits: usize, buf: &mut [u8; 10]) -> &str {
    let digits = digits.clamp(1, 10);
    let mut i = 10;
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 || i == 0 {
            break;
        }
    }
    let start = i.min(10 - digits);
    for b in buf[start..i].iter_mut() {
        *b = b' ';
    }
    core::str::from_utf8(&buf[start..]).unwrap_or("")
}

/// 3x5 glyphs, 15 bits: row 0 in bits 14..12.
const fn g(r0: u16, r1: u16, r2: u16, r3: u16, r4: u16) -> u16 {
    (r0 << 12) | (r1 << 9) | (r2 << 6) | (r3 << 3) | r4
}

fn glyph(ch: u8) -> u16 {
    match ch.to_ascii_uppercase() {
        b'0' => g(0b111, 0b101, 0b101, 0b101, 0b111),
        b'1' => g(0b010, 0b110, 0b010, 0b010, 0b111),
        b'2' => g(0b111, 0b001, 0b111, 0b100, 0b111),
        b'3' => g(0b111, 0b001, 0b111, 0b001, 0b111),
        b'4' => g(0b101, 0b101, 0b111, 0b001, 0b001),
        b'5' => g(0b111, 0b100, 0b111, 0b001, 0b111),
        b'6' => g(0b111, 0b100, 0b111, 0b101, 0b111),
        b'7' => g(0b111, 0b001, 0b001, 0b010, 0b010),
        b'8' => g(0b111, 0b101, 0b111, 0b101, 0b111),
        b'9' => g(0b111, 0b101, 0b111, 0b001, 0b111),
        b'A' => g(0b010, 0b101, 0b111, 0b101, 0b101),
        b'B' => g(0b110, 0b101, 0b110, 0b101, 0b110),
        b'C' => g(0b011, 0b100, 0b100, 0b100, 0b011),
        b'D' => g(0b110, 0b101, 0b101, 0b101, 0b110),
        b'E' => g(0b111, 0b100, 0b110, 0b100, 0b111),
        b'F' => g(0b111, 0b100, 0b110, 0b100, 0b100),
        b'G' => g(0b011, 0b100, 0b101, 0b101, 0b011),
        b'H' => g(0b101, 0b101, 0b111, 0b101, 0b101),
        b'I' => g(0b111, 0b010, 0b010, 0b010, 0b111),
        b'J' => g(0b001, 0b001, 0b001, 0b101, 0b010),
        b'K' => g(0b101, 0b101, 0b110, 0b101, 0b101),
        b'L' => g(0b100, 0b100, 0b100, 0b100, 0b111),
        b'M' => g(0b101, 0b111, 0b111, 0b101, 0b101),
        b'N' => g(0b110, 0b101, 0b101, 0b101, 0b101),
        b'O' => g(0b010, 0b101, 0b101, 0b101, 0b010),
        b'P' => g(0b110, 0b101, 0b110, 0b100, 0b100),
        b'Q' => g(0b010, 0b101, 0b101, 0b110, 0b011),
        b'R' => g(0b110, 0b101, 0b110, 0b101, 0b101),
        b'S' => g(0b011, 0b100, 0b010, 0b001, 0b110),
        b'T' => g(0b111, 0b010, 0b010, 0b010, 0b010),
        b'U' => g(0b101, 0b101, 0b101, 0b101, 0b111),
        b'V' => g(0b101, 0b101, 0b101, 0b101, 0b010),
        b'W' => g(0b101, 0b101, 0b111, 0b111, 0b101),
        b'X' => g(0b101, 0b101, 0b010, 0b101, 0b101),
        b'Y' => g(0b101, 0b101, 0b010, 0b010, 0b010),
        b'Z' => g(0b111, 0b001, 0b010, 0b100, 0b111),
        b'-' => g(0b000, 0b000, 0b111, 0b000, 0b000),
        b'!' => g(0b010, 0b010, 0b010, 0b000, 0b010),
        b':' => g(0b000, 0b010, 0b000, 0b010, 0b000),
        b'.' => g(0b000, 0b000, 0b000, 0b000, 0b010),
        b'/' => g(0b001, 0b001, 0b010, 0b100, 0b100),
        b'+' => g(0b000, 0b010, 0b111, 0b010, 0b000),
        b'>' => g(0b100, 0b010, 0b001, 0b010, 0b100),
        _ => 0,
    }
}

// ---------------------------------------------------------------- sprites --
// 9x9, drawn centred on the entity position.
//   w wing  b body  g glow
pub static GLIM_A: [&[u8]; 9] = [
    b"ww.....ww",
    b"www...www",
    b".wwbbbww.",
    b".bbbbbbb.",
    b"bbgggggbb",
    b"bgggggggb",
    b"bgggggggb",
    b".bgggggb.",
    b"..bbbbb..",
];
pub static GLIM_B: [&[u8]; 9] = [
    b".........",
    b".........",
    b"wwbbbbbww",
    b"wbbbbbbbw",
    b"bbgggggbb",
    b"bgggggggb",
    b"bgggggggb",
    b".bgggggb.",
    b"..bbbbb..",
];

//   x body  e eye white
pub static SHADE_A: [&[u8]; 9] = [
    b"....x....",
    b"...xxx...",
    b"..xxxxx..",
    b".xxeeexx.",
    b".xxeeexx.",
    b"xxxeeexxx",
    b"xxxxxxxxx",
    b"x.xxxxx.x",
    b"x..x.x..x",
];
pub static SHADE_B: [&[u8]; 9] = [
    b"....x....",
    b"...xxx...",
    b"..xxxxx..",
    b".xxeeexx.",
    b".xxeeexx.",
    b"xxxeeexxx",
    b"xxxxxxxxx",
    b".xx.x.xx.",
    b"..x...x..",
];
/// Eye only – a shade that was caught drifts home like this.
pub static SHADE_EYE: [&[u8]; 9] = [
    b".........",
    b".........",
    b".........",
    b"...eee...",
    b"...eee...",
    b"...eee...",
    b".........",
    b".........",
    b".........",
];
