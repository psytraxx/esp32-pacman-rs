//! Glowmaze game logic and rendering. Hardware independent (`no_std`, no alloc):
//! the firmware feeds it an [`Input`] at 60 Hz and lets it draw into a
//! framebuffer; the PC preview tool uses the very same code.

use crate::gfx::{self, Fb, pal};
use crate::maze::{self, COLS, Cell, Maze, ROWS, TILE};

/// Zoom at power-on. Zoomed draws 16 px tiles and a camera scrolls to follow
/// Glim; unzoomed shows the whole maze at once (8 px tiles). Players can
/// switch it on the title screen with SET (pad Select).
pub const ZOOM_DEFAULT: bool = true;

/// Overall game speed in percent: scales how fast Glim and the shades move.
/// 100 is the original tempo; lower is slower.
pub const SPEED_PERCENT: i32 = 60;

/// The maze viewport sits between the top and bottom HUD bars.
const VIEW_Y: i32 = 20;
const VIEW_H: i32 = 280;
const HUD_BOTTOM_Y: i32 = VIEW_Y + VIEW_H;

/// Apply [`SPEED_PERCENT`] to a speed in sub-pixels per frame.
const fn tempo(v: i32) -> i32 {
    let s = v * SPEED_PERCENT / 100;
    if s < 1 { 1 } else { s }
}

/// Sub-pixel resolution: positions are in 1/16 px.
const SUB: i32 = 16;
const TILE_SUB: i32 = TILE * SUB;
const HALF_SUB: i32 = TILE_SUB / 2;
const MAZE_W_SUB: i32 = COLS as i32 * TILE_SUB;

pub const FPS: u32 = 60;

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Input {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    /// Start / confirm (pad face buttons or Start).
    pub mid: bool,
    /// Pause (pad Select).
    pub set: bool,
    /// Back to the title screen (pad Home).
    pub rst: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Up,
    Left,
    Down,
    Right,
}

impl Dir {
    /// Tie-break order used by the shades.
    const ALL: [Dir; 4] = [Dir::Up, Dir::Left, Dir::Down, Dir::Right];

    pub const fn delta(self) -> (i32, i32) {
        match self {
            Dir::Up => (0, -1),
            Dir::Left => (-1, 0),
            Dir::Down => (0, 1),
            Dir::Right => (1, 0),
        }
    }
    pub const fn rev(self) -> Dir {
        match self {
            Dir::Up => Dir::Down,
            Dir::Down => Dir::Up,
            Dir::Left => Dir::Right,
            Dir::Right => Dir::Left,
        }
    }
}

fn center_sub(c: i32, r: i32) -> (i32, i32) {
    (c * TILE_SUB + HALF_SUB, r * TILE_SUB + HALF_SUB)
}

#[derive(Clone, Copy)]
struct Mover {
    x: i32,
    y: i32,
    dir: Dir,
}

impl Mover {
    fn at(c: i32, r: i32, dir: Dir) -> Self {
        let (x, y) = center_sub(c, r);
        Mover { x, y, dir }
    }
    fn tile(&self) -> (i32, i32) {
        (self.x.div_euclid(TILE_SUB), self.y.div_euclid(TILE_SUB))
    }
    fn at_center(&self) -> bool {
        self.x.rem_euclid(TILE_SUB) == HALF_SUB && self.y.rem_euclid(TILE_SUB) == HALF_SUB
    }
    /// Distance (sub-px) to the next tile centre in the current direction.
    fn dist_to_center(&self) -> i32 {
        let (dx, dy) = self.dir.delta();
        let along = if dx != 0 { self.x } else { self.y };
        let sign = dx + dy;
        let off = along.rem_euclid(TILE_SUB) - HALF_SUB; // -64..63
        if off == 0 {
            TILE_SUB
        } else if sign > 0 {
            if off < 0 { -off } else { TILE_SUB - off }
        } else if off > 0 {
            off
        } else {
            TILE_SUB + off
        }
    }
    fn step(&mut self, d: i32) {
        let (dx, dy) = self.dir.delta();
        self.x = (self.x + dx * d).rem_euclid(MAZE_W_SUB);
        self.y += dy * d;
    }
    fn px(&self) -> (i32, i32) {
        (self.x / SUB, self.y / SUB)
    }
    /// Move straight towards a sub-pixel point, ignoring walls (nest moves).
    /// Returns true once reached.
    fn glide_to(&mut self, tx: i32, ty: i32, speed: i32) -> bool {
        let mut budget = speed;
        if self.x != tx {
            let d = (tx - self.x).abs().min(budget);
            self.dir = if tx > self.x { Dir::Right } else { Dir::Left };
            self.x += d * (tx - self.x).signum();
            budget -= d;
        }
        if self.x == tx && self.y != ty && budget > 0 {
            let d = (ty - self.y).abs().min(budget);
            self.dir = if ty > self.y { Dir::Down } else { Dir::Up };
            self.y += d * (ty - self.y).signum();
        }
        self.x == tx && self.y == ty
    }
}

fn player_can_enter(m: &Maze, c: i32, r: i32) -> bool {
    !matches!(m.get(c, r), Cell::Wall | Cell::Door | Cell::Nest)
}

fn in_tunnel(c: i32, r: i32) -> bool {
    r == maze::TUNNEL_ROW && (c <= 5 || c >= COLS as i32 - 6)
}

// ------------------------------------------------------------------ shades --
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ShadeState {
    /// Waiting in the nest, pacing left/right.
    Nest,
    /// Gliding out through the door.
    Leaving,
    /// Hunting in the maze.
    Roam,
    /// Caught: only the eye is left, racing back home.
    Eaten,
    /// Gliding back down into the nest.
    Entering,
}

pub const SHADE_NAMES: [&str; 4] = ["EMBER", "FROST", "MOSS", "DUSK"];
pub const SHADE_COLORS: [u16; 4] = [pal::EMBER, pal::FROST, pal::MOSS, pal::DUSK];
const SCATTER_CORNERS: [(i32, i32); 4] = [(20, -3), (0, -3), (0, 38), (20, 38)];

#[derive(Clone, Copy)]
struct Shade {
    m: Mover,
    state: ShadeState,
    scared: bool,
    last_decision: (i32, i32),
    release_at: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    Title,
    Ready(u32),
    Play,
    Dying(u32),
    Clear(u32),
    GameOver(u32),
}

pub struct Game {
    /// 2x zoom with a scrolling camera (true) or the whole maze (false).
    pub zoom: bool,
    maze: Maze,
    phase: Phase,
    paused: bool,
    t: u32,
    play_t: u32,
    rng: u32,
    prev: Input,

    player: Mover,
    want: Dir,
    moving: bool,
    stall: u8,

    shades: [Shade; 4],
    fright: u32,
    chain: u32,
    mode_t: u32,
    mode_idx: usize,

    score: u32,
    best: u32,
    lives: u8,
    level: u32,
    extra_given: bool,
    popup: Option<(i32, i32, u32, u32)>, // x, y, points, frames left
}

/// Scatter/chase schedule in seconds (alternating, starting with scatter).
const MODES: [u32; 7] = [7, 20, 7, 20, 5, 20, 5];

impl Game {
    pub const fn new() -> Self {
        Game {
            zoom: ZOOM_DEFAULT,
            maze: Maze::empty(),
            phase: Phase::Title,
            paused: false,
            t: 0,
            play_t: 0,
            rng: 0x1234_5678,
            prev: Input {
                up: false,
                down: false,
                left: false,
                right: false,
                mid: false,
                set: false,
                rst: false,
            },
            player: Mover {
                x: 0,
                y: 0,
                dir: Dir::Left,
            },
            want: Dir::Left,
            moving: false,
            stall: 0,
            shades: [Shade {
                m: Mover {
                    x: 0,
                    y: 0,
                    dir: Dir::Left,
                },
                state: ShadeState::Nest,
                scared: false,
                last_decision: (-1, -1),
                release_at: 0,
            }; 4],
            fright: 0,
            chain: 0,
            mode_t: 0,
            mode_idx: 0,
            score: 0,
            best: 0,
            lives: 3,
            level: 1,
            extra_given: false,
            popup: None,
        }
    }

    pub fn init(&mut self) {
        self.maze.reset();
        self.reset_actors();
    }

    pub fn seed(&mut self, s: u32) {
        self.rng ^= s | 1;
    }

    fn rand(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    fn reset_actors(&mut self) {
        let (pc, pr) = maze::PLAYER_START;
        self.player = Mover::at(pc, pr, Dir::Left);
        // Start between tiles 9/10 is classic-looking; we keep it simple and centred.
        self.want = Dir::Left;
        self.moving = false;
        let (ec, er) = maze::NEST_EXIT;
        let release_gap = (FPS * 3).saturating_sub(self.level * 20).max(FPS);
        for (i, shade) in self.shades.iter_mut().enumerate() {
            let m = if i == 0 {
                Mover::at(ec, er, Dir::Left)
            } else {
                Mover::at(
                    maze::NEST_LEFT + i as i32,
                    maze::NEST_ROW,
                    if i.is_multiple_of(2) {
                        Dir::Left
                    } else {
                        Dir::Right
                    },
                )
            };
            *shade = Shade {
                m,
                state: if i == 0 {
                    ShadeState::Roam
                } else {
                    ShadeState::Nest
                },
                scared: false,
                last_decision: (-1, -1),
                release_at: release_gap * i as u32,
            };
        }
        self.fright = 0;
        self.chain = 0;
        self.mode_t = 0;
        self.mode_idx = 0;
        self.play_t = 0;
        self.popup = None;
    }

    fn new_game(&mut self) {
        self.score = 0;
        self.lives = 3;
        self.level = 1;
        self.extra_given = false;
        self.maze.reset();
        self.reset_actors();
        self.phase = Phase::Ready(FPS * 2);
    }

    // ------------------------------------------------------------ update --
    pub fn update(&mut self, inp: Input) {
        let pressed = |now: bool, before: bool| now && !before;
        let mid = pressed(inp.mid, self.prev.mid);
        let set = pressed(inp.set, self.prev.set);
        let rst = pressed(inp.rst, self.prev.rst);
        self.prev = inp;
        self.t = self.t.wrapping_add(1);

        if inp.up {
            self.want = Dir::Up;
        }
        if inp.down {
            self.want = Dir::Down;
        }
        if inp.left {
            self.want = Dir::Left;
        }
        if inp.right {
            self.want = Dir::Right;
        }

        if rst {
            self.best = self.best.max(self.score);
            self.maze.reset();
            self.reset_actors();
            self.paused = false;
            self.phase = Phase::Title;
            return;
        }

        match self.phase {
            Phase::Title => {
                if set {
                    self.zoom = !self.zoom;
                } else if mid {
                    self.seed(self.t.wrapping_mul(2_654_435_761));
                    self.new_game();
                }
            }
            Phase::Ready(n) => {
                self.phase = if n <= 1 {
                    Phase::Play
                } else {
                    Phase::Ready(n - 1)
                };
            }
            Phase::Play => {
                if set || (self.paused && mid) {
                    self.paused = !self.paused;
                }
                if !self.paused {
                    self.tick_play();
                }
            }
            Phase::Dying(n) => {
                if n <= 1 {
                    if self.lives == 0 {
                        self.best = self.best.max(self.score);
                        self.phase = Phase::GameOver(FPS * 4);
                    } else {
                        self.reset_actors();
                        self.phase = Phase::Ready(FPS * 2);
                    }
                } else {
                    self.phase = Phase::Dying(n - 1);
                }
            }
            Phase::Clear(n) => {
                if n <= 1 {
                    self.level += 1;
                    self.maze.reset();
                    self.reset_actors();
                    self.phase = Phase::Ready(FPS * 2);
                } else {
                    self.phase = Phase::Clear(n - 1);
                }
            }
            Phase::GameOver(n) => {
                if n <= 1 || (n < FPS * 3 && mid) {
                    self.phase = Phase::Title;
                    self.maze.reset();
                    self.reset_actors();
                } else {
                    self.phase = Phase::GameOver(n - 1);
                }
            }
        }
    }

    fn player_speed(&self) -> i32 {
        let base = 20 + (self.level as i32 - 1).min(6);
        tempo(if self.fright > 0 { base + 2 } else { base })
    }

    fn shade_speed(&self, s: &Shade) -> i32 {
        let (c, r) = s.m.tile();
        tempo(match s.state {
            ShadeState::Eaten => 40,
            ShadeState::Nest | ShadeState::Leaving | ShadeState::Entering => 10,
            ShadeState::Roam => {
                if in_tunnel(c, r) {
                    9
                } else if s.scared {
                    11
                } else {
                    18 + (self.level as i32 - 1).min(7)
                }
            }
        })
    }

    fn fright_frames(&self) -> u32 {
        let secs_x10 = 70u32.saturating_sub(self.level * 8).max(20);
        secs_x10 * FPS / 10
    }

    fn tick_play(&mut self) {
        self.play_t += 1;
        if let Some((x, y, p, n)) = self.popup {
            self.popup = if n > 1 { Some((x, y, p, n - 1)) } else { None };
        }

        // scatter / chase clock (paused while frightened)
        if self.fright > 0 {
            self.fright -= 1;
            if self.fright == 0 {
                for s in self.shades.iter_mut() {
                    s.scared = false;
                }
            }
        } else if self.mode_idx < MODES.len() {
            self.mode_t += 1;
            if self.mode_t >= MODES[self.mode_idx] * FPS {
                self.mode_t = 0;
                self.mode_idx += 1;
                for s in self.shades.iter_mut() {
                    if s.state == ShadeState::Roam {
                        s.m.dir = s.m.dir.rev();
                        s.last_decision = (-1, -1);
                    }
                }
            }
        }

        self.move_player();
        if matches!(self.phase, Phase::Clear(_)) {
            return;
        }
        if self.check_collisions() {
            return;
        }
        for i in 0..4 {
            self.move_shade(i);
        }
        self.check_collisions();
    }

    fn move_player(&mut self) {
        // Reverse instantly at any time.
        if self.want == self.player.dir.rev() {
            self.player.dir = self.want;
            self.moving = true;
        }
        if self.stall > 0 {
            // brief pause after eating, gives shades a tiny edge
            self.stall -= 1;
            return;
        }
        let mut budget = self.player_speed();
        loop {
            if self.player.at_center() {
                let (c, r) = self.player.tile();
                let (wdx, wdy) = self.want.delta();
                if player_can_enter(&self.maze, c + wdx, r + wdy) {
                    self.player.dir = self.want;
                    self.moving = true;
                } else {
                    let (dx, dy) = self.player.dir.delta();
                    if !player_can_enter(&self.maze, c + dx, r + dy) {
                        self.moving = false;
                    }
                }
                self.eat_at(c, r);
                if matches!(self.phase, Phase::Clear(_)) {
                    return;
                }
            }
            if !self.moving || budget <= 0 {
                break;
            }
            let d = self.player.dist_to_center();
            if budget < d {
                self.player.step(budget);
                break;
            }
            self.player.step(d);
            budget -= d;
        }
        // also eat when merely passing over a tile (between centres)
        let (c, r) = self.player.tile();
        self.eat_at(c, r);
    }

    fn eat_at(&mut self, c: i32, r: i32) {
        match self.maze.eat(c, r) {
            Cell::Spark => {
                self.add_score(10);
                self.stall = 1;
            }
            Cell::Orb => {
                self.add_score(50);
                self.stall = 3;
                self.fright = self.fright_frames();
                self.chain = 0;
                for s in self.shades.iter_mut() {
                    if s.state == ShadeState::Roam {
                        s.scared = true;
                        s.m.dir = s.m.dir.rev();
                        s.last_decision = (-1, -1);
                    } else if matches!(s.state, ShadeState::Nest | ShadeState::Leaving) {
                        s.scared = true;
                    }
                }
            }
            _ => return,
        }
        if self.maze.sparks_left == 0 {
            self.add_score(1000);
            self.phase = Phase::Clear(FPS * 2);
        }
    }

    fn add_score(&mut self, p: u32) {
        self.score += p;
        if !self.extra_given && self.score >= 10_000 {
            self.extra_given = true;
            self.lives = (self.lives + 1).min(6);
        }
        self.best = self.best.max(self.score);
    }

    fn shade_target(&self, i: usize) -> (i32, i32) {
        let s = &self.shades[i];
        if s.state == ShadeState::Eaten {
            return maze::NEST_EXIT;
        }
        let scatter = self.mode_idx < MODES.len() && self.mode_idx.is_multiple_of(2);
        if scatter {
            return SCATTER_CORNERS[i];
        }
        let (pc, pr) = self.player.tile();
        let (dx, dy) = self.player.dir.delta();
        match i {
            // Ember: straight at you.
            0 => (pc, pr),
            // Frost: cuts you off four tiles ahead.
            1 => (pc + dx * 4, pr + dy * 4),
            // Moss: bold from afar, timid up close.
            2 => {
                let (sc, sr) = s.m.tile();
                let d2 = (sc - pc).pow(2) + (sr - pr).pow(2);
                if d2 > 64 {
                    (pc, pr)
                } else {
                    SCATTER_CORNERS[2]
                }
            }
            // Dusk: guards the orb closest to you, then hunts.
            _ => {
                let mut best = None;
                let mut bd = i32::MAX;
                for (oc, or) in self.maze.orbs() {
                    let d = (oc - pc).pow(2) + (or - pr).pow(2);
                    if d < bd {
                        bd = d;
                        best = Some((oc, or));
                    }
                }
                match best {
                    Some((oc, or)) if bd > 9 => ((oc + pc) / 2, (or + pr) / 2),
                    _ => (pc - dx * 2, pr - dy * 2),
                }
            }
        }
    }

    fn move_shade(&mut self, i: usize) {
        let speed = self.shade_speed(&self.shades[i]);
        let (door_x, exit_y) = center_sub(maze::NEST_EXIT.0, maze::NEST_EXIT.1);
        let (_, nest_y) = center_sub(0, maze::NEST_ROW);
        match self.shades[i].state {
            ShadeState::Nest => {
                let s = &mut self.shades[i];
                let (lx, _) = center_sub(maze::NEST_LEFT, 0);
                let (rx, _) = center_sub(maze::NEST_RIGHT, 0);
                let tx = if s.m.dir == Dir::Left { lx } else { rx };
                if s.m.glide_to(tx, nest_y, tempo(6)) {
                    s.m.dir = s.m.dir.rev();
                }
                if self.play_t >= s.release_at {
                    s.state = ShadeState::Leaving;
                }
            }
            ShadeState::Leaving => {
                let s = &mut self.shades[i];
                // to the door column, then up and out
                let done = if s.m.x != door_x {
                    s.m.glide_to(door_x, nest_y, speed);
                    false
                } else {
                    s.m.glide_to(door_x, exit_y, speed)
                };
                if done {
                    s.state = ShadeState::Roam;
                    s.m.dir = Dir::Up;
                    s.last_decision = (-1, -1);
                }
            }
            ShadeState::Entering => {
                let s = &mut self.shades[i];
                if s.m.glide_to(door_x, nest_y, speed) {
                    s.state = ShadeState::Leaving;
                    s.scared = false;
                }
            }
            ShadeState::Roam | ShadeState::Eaten => {
                let target = self.shade_target(i);
                let scared = self.shades[i].scared;
                let mut budget = speed;
                loop {
                    let s = self.shades[i];
                    if s.m.at_center() {
                        let tile = s.m.tile();
                        if s.state == ShadeState::Eaten && tile == maze::NEST_EXIT {
                            self.shades[i].state = ShadeState::Entering;
                            return;
                        }
                        if tile != s.last_decision {
                            let nd = self.choose_dir(&s, target, scared);
                            let sh = &mut self.shades[i];
                            sh.m.dir = nd;
                            sh.last_decision = tile;
                        }
                    }
                    if budget <= 0 {
                        break;
                    }
                    let sh = &mut self.shades[i];
                    let d = sh.m.dist_to_center();
                    if budget < d {
                        sh.m.step(budget);
                        break;
                    }
                    sh.m.step(d);
                    budget -= d;
                }
            }
        }
    }

    fn choose_dir(&mut self, s: &Shade, target: (i32, i32), scared: bool) -> Dir {
        let (c, r) = s.m.tile();
        let mut opts = [Dir::Up; 4];
        let mut n = 0;
        for d in Dir::ALL {
            if d == s.m.dir.rev() {
                continue;
            }
            let (dx, dy) = d.delta();
            if matches!(
                self.maze.get(c + dx, r + dy),
                Cell::Wall | Cell::Door | Cell::Nest
            ) {
                continue;
            }
            opts[n] = d;
            n += 1;
        }
        if n == 0 {
            return s.m.dir.rev();
        }
        if scared && s.state == ShadeState::Roam {
            return opts[(self.rand() % n as u32) as usize];
        }
        let mut best = opts[0];
        let mut bd = i32::MAX;
        for &d in &opts[..n] {
            let (dx, dy) = d.delta();
            let nc = c + dx;
            let nr = r + dy;
            let dist = (nc - target.0).pow(2) + (nr - target.1).pow(2);
            if dist < bd {
                bd = dist;
                best = d;
            }
        }
        best
    }

    /// Returns true if the player died.
    fn check_collisions(&mut self) -> bool {
        let (px, py) = self.player.px();
        for i in 0..4 {
            let s = self.shades[i];
            if s.state != ShadeState::Roam {
                continue;
            }
            let (sx, sy) = s.m.px();
            if (sx - px).abs() < 6 && (sy - py).abs() < 6 {
                if s.scared {
                    self.chain += 1;
                    let pts = 200u32 << (self.chain - 1).min(3);
                    self.add_score(pts);
                    self.popup = Some((sx, sy, pts, FPS));
                    let sh = &mut self.shades[i];
                    sh.state = ShadeState::Eaten;
                    sh.scared = false;
                    sh.last_decision = (-1, -1);
                } else {
                    self.lives = self.lives.saturating_sub(1);
                    self.phase = Phase::Dying(FPS * 3 / 2);
                    return true;
                }
            }
        }
        false
    }

    // ------------------------------------------------------------ render --
    /// Camera offset in scaled world pixels: keeps Glim centred, clamped to
    /// the maze edges.
    /// Uses sub-pixel positions, so at 2x the camera moves in 1 px screen
    /// steps instead of 2 px jumps.
    fn camera(&self) -> (i32, i32) {
        let k = self.scale();
        let px = self.player.x * k / SUB;
        let py = self.player.y * k / SUB;
        let cx = (px - gfx::W / 2).clamp(0, (self.world_w() - gfx::W).max(0));
        let cy = (py - VIEW_H / 2).clamp(0, (self.world_h() - VIEW_H).max(0));
        (cx, cy)
    }

    /// Screen pixels per maze pixel: 2 when zoomed, else 1.
    fn scale(&self) -> i32 {
        if self.zoom { 2 } else { 1 }
    }

    /// Maze size in screen pixels at the current zoom.
    fn world_w(&self) -> i32 {
        COLS as i32 * TILE * self.scale()
    }

    fn world_h(&self) -> i32 {
        ROWS as i32 * TILE * self.scale()
    }

    /// Horizontal centring when the whole maze fits on screen (unzoomed).
    fn view_x(&self) -> i32 {
        (gfx::W - self.world_w()).max(0) / 2
    }

    /// Sub-pixel world position to screen pixel (full screen resolution).
    fn sub_to_screen(&self, cam: (i32, i32), m: &Mover) -> (i32, i32) {
        let k = self.scale();
        (
            self.view_x() + m.x * k / SUB - cam.0,
            VIEW_Y + m.y * k / SUB - cam.1,
        )
    }

    /// World pixel (unscaled maze coordinates) to screen pixel.
    fn to_screen(&self, cam: (i32, i32), wx: i32, wy: i32) -> (i32, i32) {
        let k = self.scale();
        (self.view_x() + wx * k - cam.0, VIEW_Y + wy * k - cam.1)
    }

    pub fn render(&self, fb: &mut Fb) {
        fb.clear(pal::BG);
        let cam = self.camera();
        let flash_walls = matches!(self.phase, Phase::Clear(n) if (n / 10) % 2 == 0);
        self.draw_maze(fb, flash_walls, cam);

        // world-space layer
        match self.phase {
            Phase::Title | Phase::GameOver(_) => {}
            Phase::Ready(_) | Phase::Play => {
                self.draw_actors(fb, cam);
                if let Some((x, y, p, _)) = self.popup {
                    let mut buf = [b' '; 10];
                    let s = gfx::fmt_u32(p, 1, &mut buf);
                    let (sx, sy) = self.to_screen(cam, x, y);
                    fb.text_centered(sx, sy - 3 * self.scale(), s, self.scale(), pal::FROST);
                }
            }
            Phase::Dying(n) => self.draw_dying(fb, n, cam),
            Phase::Clear(_) => self.draw_glim(fb, cam),
        }

        // screen-space layer: HUD bars cover anything the maze drew under them
        fb.rect(0, 0, gfx::W, VIEW_Y, pal::BG);
        fb.rect(0, HUD_BOTTOM_Y, gfx::W, gfx::H - HUD_BOTTOM_Y, pal::BG);
        self.draw_hud(fb);
        match self.phase {
            Phase::Title => self.draw_title(fb),
            Phase::Ready(_) => self.banner(fb, "GET READY", pal::ACCENT),
            Phase::Play if self.paused => self.banner(fb, "PAUSED", pal::TEXT),
            Phase::GameOver(_) => self.banner(fb, "GAME OVER", pal::EMBER),
            _ => {}
        }
    }

    fn banner(&self, fb: &mut Fb, s: &str, c: u16) {
        let y = VIEW_Y + 80;
        let w = gfx::text_width(s, 2) + 8;
        fb.rect(85 - w / 2, y - 3, w, 16, pal::BG);
        fb.frame(85 - w / 2, y - 3, w, 16, pal::WALL_EDGE);
        fb.text_centered(85, y, s, 2, c);
    }

    fn draw_maze(&self, fb: &mut Fb, flash: bool, cam: (i32, i32)) {
        let (fill, edge) = if flash {
            (pal::WALL_EDGE, pal::TEXT)
        } else {
            (pal::WALL, pal::WALL_EDGE)
        };
        let blink = (self.t / 12).is_multiple_of(2);
        let k = self.scale();
        let ts = TILE * k;
        // only the tiles inside the viewport
        let c0 = (cam.0 / ts).max(0);
        let c1 = ((cam.0 + gfx::W) / ts + 1).min(COLS as i32);
        let r0 = (cam.1 / ts).max(0);
        let r1 = ((cam.1 + VIEW_H) / ts + 1).min(ROWS as i32);
        for r in r0..r1 {
            for c in c0..c1 {
                let (bx, by) = self.to_screen(cam, c * TILE, r * TILE);
                // rect/dot in 8x8 tile units, scaled to the screen
                let mut t = |x: i32, y: i32, w: i32, h: i32, col: u16| {
                    fb.rect(bx + x * k, by + y * k, w * k, h * k, col)
                };
                match self.maze.get(c, r) {
                    Cell::Wall => {
                        let open = |dc: i32, dr: i32| {
                            let rr = r + dr;
                            let cc = c + dc;
                            if cc < 0 || cc >= COLS as i32 || rr < 0 || rr >= ROWS as i32 {
                                return false;
                            }
                            !matches!(self.maze.get(cc, rr), Cell::Wall)
                        };
                        t(0, 0, TILE, TILE, fill);
                        if open(0, -1) {
                            t(0, 0, TILE, 1, edge);
                        }
                        if open(0, 1) {
                            t(0, TILE - 1, TILE, 1, edge);
                        }
                        if open(-1, 0) {
                            t(0, 0, 1, TILE, edge);
                        }
                        if open(1, 0) {
                            t(TILE - 1, 0, 1, TILE, edge);
                        }
                        // diagonal-only openings get a corner dot for a rounded look
                        if open(-1, -1) && !open(-1, 0) && !open(0, -1) {
                            t(0, 0, 1, 1, edge);
                        }
                        if open(1, -1) && !open(1, 0) && !open(0, -1) {
                            t(TILE - 1, 0, 1, 1, edge);
                        }
                        if open(-1, 1) && !open(-1, 0) && !open(0, 1) {
                            t(0, TILE - 1, 1, 1, edge);
                        }
                        if open(1, 1) && !open(1, 0) && !open(0, 1) {
                            t(TILE - 1, TILE - 1, 1, 1, edge);
                        }
                    }
                    Cell::Door => {
                        t(0, 3, TILE, 2, pal::DOOR);
                    }
                    Cell::Spark => {
                        t(3, 3, 2, 2, pal::SPARK);
                    }
                    Cell::Orb => {
                        if blink || self.phase == Phase::Title {
                            t(1, 2, 6, 4, pal::ORB_GLOW);
                            t(2, 1, 4, 6, pal::ORB_GLOW);
                            t(2, 2, 4, 4, pal::ORB);
                            t(3, 3, 1, 1, pal::TEXT);
                        } else {
                            t(2, 2, 4, 4, pal::ORB_GLOW);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn draw_hud(&self, fb: &mut Fb) {
        fb.text(3, 2, "SCORE", 1, pal::TEXT_DIM);
        fb.number(3, 9, self.score, 1, 2, pal::TEXT);
        fb.text(
            167 - gfx::text_width("BEST", 1),
            2,
            "BEST",
            1,
            pal::TEXT_DIM,
        );
        let mut buf = [b' '; 10];
        let s = gfx::fmt_u32(self.best, 1, &mut buf);
        fb.text(167 - gfx::text_width(s, 2), 9, s, 2, pal::ACCENT);
        fb.text_centered(85, 2, "LEVEL", 1, pal::TEXT_DIM);
        let s = gfx::fmt_u32(self.level, 1, &mut buf);
        fb.text_centered(85, 9, s, 2, pal::TEXT);

        // lives
        let y = HUD_BOTTOM_Y + 6;
        for i in 0..self.lives.min(6) as i32 {
            fb.sprite(4 + i * 12, y, &gfx::GLIM_B, glim_colors);
        }
        let label = "GLOWMAZE";
        fb.text(
            167 - gfx::text_width(label, 1),
            y + 2,
            label,
            1,
            pal::TEXT_DIM,
        );
    }

    fn draw_actors(&self, fb: &mut Fb, cam: (i32, i32)) {
        for i in 0..4 {
            self.draw_shade(fb, i, cam);
        }
        self.draw_glim(fb, cam);
    }

    fn draw_glim(&self, fb: &mut Fb, cam: (i32, i32)) {
        let flap = self.moving && (self.t / 4).is_multiple_of(2);
        let art = if flap { &gfx::GLIM_A } else { &gfx::GLIM_B };
        let (dx, dy) = self.player.dir.delta();
        let s = self.scale();
        let ww = self.world_w();
        for wrap in [0, -ww, ww] {
            let (cx, cy) = self.sub_to_screen(cam, &self.player);
            let sx = cx + wrap - 4 * s;
            let sy = cy - 4 * s;
            if !(-9 * s..=gfx::W).contains(&sx) {
                continue;
            }
            fb.sprite_scaled(sx, sy, art, s, glim_colors);
            // eyes look where Glim is heading
            fb.rect(sx + (3 + dx) * s, sy + (4 + dy) * s, s, s, pal::GLIM_EYE);
            fb.rect(sx + (5 + dx) * s, sy + (4 + dy) * s, s, s, pal::GLIM_EYE);
        }
    }

    fn draw_shade(&self, fb: &mut Fb, i: usize, cam: (i32, i32)) {
        let s = &self.shades[i];
        let flicker = (self.t / 8 + i as u32).is_multiple_of(2);
        let ending =
            self.fright > 0 && self.fright < FPS * 2 && (self.fright / 10).is_multiple_of(2);
        let body = if s.scared {
            if ending {
                pal::SCARED_FLASH
            } else {
                pal::SCARED
            }
        } else {
            SHADE_COLORS[i]
        };
        let eaten = matches!(s.state, ShadeState::Eaten | ShadeState::Entering);
        let art: &[&[u8]] = if eaten {
            &gfx::SHADE_EYE
        } else if flicker {
            &gfx::SHADE_A
        } else {
            &gfx::SHADE_B
        };
        let eye = if s.scared {
            pal::SCARED_FLASH
        } else {
            pal::EYE_WHITE
        };
        let (dx, dy) = s.m.dir.delta();
        let k = self.scale();
        let ww = self.world_w();
        for wrap in [0, -ww, ww] {
            let (cx, cy) = self.sub_to_screen(cam, &s.m);
            let sx = cx + wrap - 4 * k;
            let sy = cy - 4 * k;
            if !(-9 * k..=gfx::W).contains(&sx) {
                continue;
            }
            fb.sprite_scaled(sx, sy, art, k, |ch| match ch {
                b'x' => Some(body),
                b'e' => Some(eye),
                _ => None,
            });
            if !s.scared {
                fb.rect(sx + (4 + dx) * k, sy + (4 + dy) * k, k, k, pal::PUPIL);
            } else {
                fb.rect(sx + 3 * k, sy + 4 * k, k, k, pal::PUPIL);
                fb.rect(sx + 5 * k, sy + 4 * k, k, k, pal::PUPIL);
            }
        }
    }

    fn draw_dying(&self, fb: &mut Fb, n: u32, cam: (i32, i32)) {
        let total = FPS * 3 / 2;
        let k = (total - n) as i32; // 0..90
        let (cx, cy) = self.sub_to_screen(cam, &self.player);
        if k < 30 {
            // flicker in place, shades freeze
            for i in 0..4 {
                self.draw_shade(fb, i, cam);
            }
            if k % 6 < 3 {
                self.draw_glim(fb, cam);
            }
        } else {
            // burst of sparks drifting outwards and fading
            let sc = self.scale();
            let rad = (k - 30) * sc / 3;
            let c = if k < 70 {
                pal::GLIM_GLOW
            } else {
                pal::GLIM_BODY
            };
            const DIRS: [(i32, i32); 8] = [
                (2, 0),
                (-2, 0),
                (0, 2),
                (0, -2),
                (1, 1),
                (-1, 1),
                (1, -1),
                (-1, -1),
            ];
            for (ddx, ddy) in DIRS {
                fb.rect(cx + ddx * rad - sc, cy + ddy * rad - sc, 2 * sc, 2 * sc, c);
            }
        }
    }

    fn draw_title(&self, fb: &mut Fb) {
        // dim panel over the maze
        let top = VIEW_Y + 24;
        fb.rect(12, top, 146, 220, pal::BG);
        fb.frame(12, top, 146, 220, pal::WALL_EDGE);
        fb.frame(14, top + 2, 142, 216, pal::WALL);

        let pulse =
            [pal::GLIM_GLOW, pal::ACCENT, pal::GLIM_GLOW, pal::ORB][((self.t / 15) % 4) as usize];
        fb.text_centered(85, top + 14, "GLOWMAZE", 4, pulse);
        fb.text_centered(85, top + 40, "A FIREFLY IN THE DARK", 1, pal::TEXT_DIM);

        // cast
        let mut y = top + 60;
        fb.sprite(34, y, &gfx::GLIM_A, glim_colors);
        fb.text(52, y + 2, "GLIM - YOU", 1, pal::GLIM_GLOW);
        y += 16;
        for i in 0..4 {
            let c = SHADE_COLORS[i];
            fb.sprite(
                34,
                y,
                if (self.t / 8 + i as u32).is_multiple_of(2) {
                    &gfx::SHADE_A
                } else {
                    &gfx::SHADE_B
                },
                |ch| match ch {
                    b'x' => Some(c),
                    b'e' => Some(pal::EYE_WHITE),
                    _ => None,
                },
            );
            fb.set(38, y + 4, pal::PUPIL);
            fb.text(52, y + 2, SHADE_NAMES[i], 1, c);
            y += 14;
        }

        y += 6;
        fb.rect(38, y + 1, 2, 2, pal::SPARK);
        fb.text(52, y, "SPARK   10", 1, pal::TEXT);
        y += 12;
        fb.rect(36, y - 1, 6, 6, pal::ORB);
        fb.text(52, y, "ORB     50", 1, pal::TEXT);
        y += 12;
        fb.text(52, y, "SHADE 200+", 1, pal::TEXT);

        let zoom = if self.zoom {
            "SELECT: ZOOM 2X"
        } else {
            "SELECT: ZOOM 1X"
        };
        fb.text_centered(85, top + 182, zoom, 1, pal::TEXT_DIM);
        if (self.t / 30).is_multiple_of(2) {
            fb.text_centered(85, top + 196, "PRESS START", 2, pal::ACCENT);
        }
    }
}

fn glim_colors(ch: u8) -> Option<u16> {
    match ch {
        b'w' => Some(pal::GLIM_WING),
        b'b' => Some(pal::GLIM_BODY),
        b'g' => Some(pal::GLIM_GLOW),
        _ => None,
    }
}

impl Default for Game {
    fn default() -> Self {
        Self::new()
    }
}

// --------------------------------------------------------- preview hooks --
impl Game {
    /// A hand-placed mid-game scene, used by the PC preview renderer.
    /// `scared` shows the shades in their frightened colours.
    pub fn demo_scene(&mut self, scared: bool) {
        self.init();
        self.phase = Phase::Play;
        self.t = 0;
        // pretend Glim already cleared a few corridors
        for c in 1..20 {
            self.maze.eat(c, 26);
            self.maze.eat(c, 28);
            self.maze.eat(c, 33);
        }
        for r in 26..34 {
            self.maze.eat(1, r);
            self.maze.eat(4, r);
            self.maze.eat(16, r);
        }
        for r in 14..27 {
            self.maze.eat(4, r);
        }
        self.maze.eat(1, 28);
        self.score = 1_370;
        self.best = 12_480;
        self.level = 2;
        self.lives = 3;
        self.player = Mover::at(4, 20, Dir::Up);
        self.player.y += 3 * SUB;
        self.moving = true;
        let place = [
            (9, 18, Dir::Left),
            (4, 24, Dir::Up),
            (9, 10, Dir::Right),
            (7, 14, Dir::Down),
        ];
        for (i, (c, r, d)) in place.into_iter().enumerate() {
            let s = &mut self.shades[i];
            s.m = Mover::at(c, r, d);
            s.state = if i == 2 {
                ShadeState::Nest
            } else {
                ShadeState::Roam
            };
            s.scared = scared && i != 2;
        }
        self.fright = if scared { FPS * 4 } else { 0 };
        self.mode_idx = 1;
    }
}

#[cfg(not(target_os = "none"))]
impl Game {
    pub fn score_for_test(&self) -> u32 {
        self.score
    }
    pub fn roaming_for_test(&self) -> usize {
        self.shades
            .iter()
            .filter(|s| s.state == ShadeState::Roam)
            .count()
    }
    pub fn phase_for_test(&self) -> &'static str {
        match self.phase {
            Phase::Title => "title",
            Phase::Ready(_) => "ready",
            Phase::Play => "play",
            Phase::Dying(_) => "dying",
            Phase::Clear(_) => "clear",
            Phase::GameOver(_) => "over",
        }
    }
}
