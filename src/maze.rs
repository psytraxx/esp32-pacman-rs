//! Glowmaze level layout. 21 x 35 tiles of 8 px.
//!
//! Legend: `#` wall, `.` spark, `o` power orb, `-` nest door,
//! `G` nest interior, space = empty floor (no spark).

pub const COLS: usize = 21;
pub const ROWS: usize = 35;
pub const TILE: i32 = 8;

/// Tunnel row: walking off one side brings you out on the other.
pub const TUNNEL_ROW: i32 = 10;

pub const PLAYER_START: (i32, i32) = (10, 28);
/// Tile just above the nest door, where shades leave and return.
pub const NEST_EXIT: (i32, i32) = (10, 8);
pub const NEST_ROW: i32 = 10;
pub const NEST_LEFT: i32 = 8;
pub const NEST_RIGHT: i32 = 12;

pub static LAYOUT: [[u8; COLS]; ROWS] = [
    *b"#####################", // 0
    *b"#.........#.........#", // 1
    *b"#o##.####.#.####.##o#", // 2
    *b"#.##.####.#.####.##.#", // 3
    *b"#...................#", // 4
    *b"#.##.#.#######.#.##.#", // 5
    *b"#....#....#....#....#", // 6
    *b"####.####.#.####.####", // 7
    *b"####.#.........#.####", // 8
    *b"####.#.###-###.#.####", // 9
    *b"      .#GGGGG#.      ", // 10
    *b"####.#.#######.#.####", // 11
    *b"####.#.........#.####", // 12
    *b"####.#.###.###.#.####", // 13
    *b"#...................#", // 14
    *b"#.##.####.#.####.##.#", // 15
    *b"#o.#.............#.o#", // 16
    *b"##.#.#.#######.#.#.##", // 17
    *b"#....#....#....#....#", // 18
    *b"#.#######.#.#######.#", // 19
    *b"#...................#", // 20
    *b"#.##.#.#######.#.##.#", // 21
    *b"#.##.#....#....#.##.#", // 22
    *b"#....####.#.####....#", // 23
    *b"####.#.........#.####", // 24
    *b"####.#.###.###.#.####", // 25
    *b"#...................#", // 26
    *b"#.##.####.#.####.##.#", // 27
    *b"#o.#.....   .....#.o#", // 28
    *b"##.#.#.#######.#.#.##", // 29
    *b"#....#....#....#....#", // 30
    *b"#.#######.#.#######.#", // 31
    *b"#.#######.#.#######.#", // 32
    *b"#...................#", // 33
    *b"#####################", // 34
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cell {
    Wall,
    Floor,
    Spark,
    Orb,
    Door,
    Nest,
}

impl Cell {
    fn from_byte(b: u8) -> Cell {
        match b {
            b'#' => Cell::Wall,
            b'.' => Cell::Spark,
            b'o' => Cell::Orb,
            b'-' => Cell::Door,
            b'G' => Cell::Nest,
            _ => Cell::Floor,
        }
    }
}

pub struct Maze {
    cells: [[Cell; COLS]; ROWS],
    pub sparks_left: u16,
}

impl Maze {
    pub const fn empty() -> Self {
        Maze {
            cells: [[Cell::Wall; COLS]; ROWS],
            sparks_left: 0,
        }
    }

    pub fn reset(&mut self) {
        self.sparks_left = 0;
        for (row, layout_row) in self.cells.iter_mut().zip(LAYOUT.iter()) {
            for (cell, &b) in row.iter_mut().zip(layout_row.iter()) {
                *cell = Cell::from_byte(b);
                if matches!(*cell, Cell::Spark | Cell::Orb) {
                    self.sparks_left += 1;
                }
            }
        }
    }

    /// Cell at (col,row). Columns wrap (for the tunnel), rows outside are walls.
    #[inline]
    pub fn get(&self, c: i32, r: i32) -> Cell {
        if r < 0 || r >= ROWS as i32 {
            return Cell::Wall;
        }
        let c = c.rem_euclid(COLS as i32);
        self.cells[r as usize][c as usize]
    }

    /// Remove whatever is edible at (c,r) and return what it was.
    pub fn eat(&mut self, c: i32, r: i32) -> Cell {
        let cell = self.get(c, r);
        if matches!(cell, Cell::Spark | Cell::Orb) {
            let c = c.rem_euclid(COLS as i32) as usize;
            self.cells[r as usize][c] = Cell::Floor;
            self.sparks_left -= 1;
        }
        cell
    }

    /// Remaining orbs, used by the shade that guards them.
    pub fn orbs(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        (0..ROWS).flat_map(move |r| {
            (0..COLS).filter_map(move |c| {
                if self.cells[r][c] == Cell::Orb {
                    Some((c as i32, r as i32))
                } else {
                    None
                }
            })
        })
    }
}
