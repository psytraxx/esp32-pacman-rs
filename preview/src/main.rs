//! Renders the game screen to PPM files on your PC, using the firmware's own
//! `maze.rs`, `gfx.rs` and `game.rs`. Also soak-tests the game logic.
//!
//!     cargo run --release -- out_dir
//!
//! then `python3 preview/to_png.py out_dir` makes scaled PNGs.

#[path = "../../src/game.rs"]
mod game;
#[path = "../../src/gfx.rs"]
mod gfx;
#[path = "../../src/maze.rs"]
mod maze;
// Only the firmware uses the HID decoder; built here so its unit tests run on the PC.
#[cfg(test)]
#[path = "../../src/hid.rs"]
mod hid;

use game::{Game, Input};
use std::io::Write;

fn save(fb: &[u16], path: &str) {
    let mut f = std::fs::File::create(path).unwrap();
    write!(f, "P6\n{} {}\n255\n", gfx::W, gfx::H).unwrap();
    let mut buf = Vec::with_capacity(fb.len() * 3);
    for &p in fb {
        let (r, g, b) = gfx::to_rgb888(p);
        buf.extend_from_slice(&[r, g, b]);
    }
    f.write_all(&buf).unwrap();
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    std::fs::create_dir_all(&out).unwrap();
    let mut px = vec![0u16; gfx::FB_LEN];

    let mut g = Game::new();
    g.init();
    g.render(&mut gfx::Fb::new(&mut px));
    save(&px, &format!("{out}/title.ppm"));

    g.demo_scene(false);
    g.render(&mut gfx::Fb::new(&mut px));
    save(&px, &format!("{out}/play.ppm"));

    g.demo_scene(true);
    g.render(&mut gfx::Fb::new(&mut px));
    save(&px, &format!("{out}/scared.ppm"));

    // Unzoomed view (whole maze on screen).
    g.zoom = false;
    g.demo_scene(false);
    g.render(&mut gfx::Fb::new(&mut px));
    save(&px, &format!("{out}/play_1x.ppm"));

    // Soak test: random input for a few hours of game time.
    let mut g = Game::new();
    g.init();
    let mut seed = 0x9e37_79b9u32;
    let mut inp = Input::default();
    let mut max_score = 0;
    for f in 0..60 * 60 * 120u32 {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        if f % 20 == 0 {
            inp = Input::default();
            match seed % 5 {
                0 => inp.up = true,
                1 => inp.down = true,
                2 => inp.left = true,
                3 => inp.right = true,
                _ => {}
            }
            inp.mid = seed.is_multiple_of(7);
            // now and then toggle the zoom on the title screen / pause
            inp.set = seed.is_multiple_of(53);
        }
        g.update(inp);
        if f % 7 == 0 {
            g.render(&mut gfx::Fb::new(&mut px));
        }
        max_score = max_score.max(g.score_for_test());
    }
    // Sanity: start a game, stand still, all four shades should leave the nest
    // and somebody should catch Glim.
    let mut g = Game::new();
    g.init();
    g.update(Input {
        mid: true,
        ..Input::default()
    });
    let mut max_roam = 0;
    let mut died = false;
    for _ in 0..60 * 20 {
        g.update(Input::default());
        max_roam = max_roam.max(g.roaming_for_test());
        died |= g.phase_for_test() == "dying";
    }
    assert_eq!(max_roam, 4, "all shades should leave the nest");
    assert!(died, "shades should catch an idle player");
    println!("soak ok, best score with random input: {max_score}");
}
