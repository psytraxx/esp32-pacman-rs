# Glowmaze

A maze-chase game for the ESP32-S3 super mini, a 1.9" 170x320 ST7789 IPS display and a 5-way joystick. You are **Glim**, a firefly collecting sparks in a dark maze while four shades (Ember, Frost, Moss and Dusk) hunt you. Eat a glowing orb and the shades turn blue for a few seconds, and then you can catch them.

![Title, play and power-orb screens](docs/preview.png)

The screenshots come from `preview/`. It builds the firmware's own `maze.rs`, `gfx.rs` and `game.rs` on your PC, so they show the real maze, palette and sprites at real pixel size (scaled 3x).

## Wiring

![Wiring diagram](wiring.svg)

| Part | Pin | ESP32-S3 super mini |
|---|---|---|
| Display | GND | GND |
| Display | VCC | 3V3 |
| Display | SCL | GPIO12 (FSPI CLK) |
| Display | SDA | GPIO11 (FSPI MOSI) |
| Display | RES | GPIO10 |
| Display | DC | GPIO9 |
| Display | CS | GPIO8 |
| Display | BLK | GPIO13 (LEDC PWM) |
| Joystick | COM | GND |
| Joystick | UP | GPIO1 |
| Joystick | DWN | GPIO2 |
| Joystick | LFT | GPIO3 |
| Joystick | RHT | GPIO4 |
| Joystick | MID | GPIO5 |
| Joystick | SET | GPIO6 |
| Joystick | RST | GPIO7 |

Everything runs at 3.3 V, so no level shifters or resistors are needed. The joystick lines use the chip's internal pull-ups and read active low.

Notes on the pin choice:
- The display uses the six pads next to 3V3/GND on one edge, and the joystick uses pads 1 to 7 on the other edge.
- GPIO 11/12 are the S3's native FSPI pins.
- No strapping pins (0, 45, 46) or USB pins (19/20) are used. GPIO3 is a strapping pin only when a JTAG eFuse is burned, so it is fine as a pulled-up input.
- GPIO 43/44 (TX/RX) stay free, and GPIO48 drives the on-board RGB LED.
- The wiring diagram draws both modules from their pin side. Wire by the printed labels, not by position, because header order differs between module batches.

## Case

`case/` has a two-part resin case for JLC3DP (50 x 104 x 16 mm), with STLs ready to order. Check the assumed part dimensions in [case/README.md](case/README.md) first.

![Case preview](case/img/preview.png)

## Controls

| Input | Action |
|---|---|
| Joystick UP/DWN/LFT/RHT | Steer Glim. Turns are buffered, so you can press a direction early. |
| MID | Start the game, or resume from pause |
| SET | Pause |
| RST | Return to the title screen |

If your joystick is mounted rotated, change `JOY_ROTATION` in `src/pins.rs`.

## Build and flash

You need the Espressif Rust toolchain (Xtensa) and espflash:

```sh
cargo install espup espflash
espup install            # installs the "esp" toolchain
. ~/export-esp.sh        # every new shell (path printed by espup)
cargo run --release      # build, flash and open the serial monitor
```

Every 5 seconds the serial monitor prints the frame rate and how many display lines were sent per frame.

The firmware is built on the `esp-generate` template: bare-metal `esp-hal` 1.2 with `esp-rtos`/embassy and no ESP-IDF. The template's Wi-Fi crates are still listed in `Cargo.toml`, but the game doesn't start Wi-Fi.

## How rendering works

- The full screen is drawn every frame into a 109 KB RGB565 framebuffer in internal RAM, with pixels stored in the panel's byte order.
- Each of the 320 lines is hashed. Only lines whose hash changed are sent to the panel, and nearby changed lines are merged into one SPI DMA burst.
- In normal play, only the lines around moving sprites and blinking orbs change, so the game runs at 60 fps with a 40 MHz SPI clock. You can try `SPI_MHZ = 80` in `src/pins.rs`; most of these panels handle it.
- Game logic runs on a fixed 60 Hz clock. If rendering ever falls behind, the game speed stays the same.

## Display troubleshooting

| Symptom | Fix (in `src/bin/main.rs` / `src/pins.rs`) |
|---|---|
| Colours inverted (dark looks light) | Remove the `0x21` (INVON) command |
| Red and blue swapped | Change MADCTL `0x36` data from `0x00` to `0x08` |
| Image shifted or garbage on one edge | Check `TFT_COL_OFFSET` (35 for 170x320 panels) |
| Black screen, backlight on | Check CS/DC/RES wiring, or try `SPI_MHZ = 20` |

## Project layout

```
src/
  bin/main.rs   hardware: SPI+DMA display driver, line diffing, joystick, backlight PWM
  game.rs       game rules, shade AI, rendering into the framebuffer
  maze.rs       the 21x35 maze layout
  gfx.rs        framebuffer, palette, 3x5 font, sprites
  pins.rs       pin map and tunables
preview/        PC renderer and soak test (./preview/run.sh, needs stable Rust and Pillow)
wiring.svg      wiring diagram
case/           3D-printable case (OpenSCAD source, STLs)
```

## The shades

| Shade | Behaviour |
|---|---|
| Ember (red) | Chases you directly |
| Frost (cyan) | Aims four tiles ahead of you to cut you off |
| Moss (green) | Bold from far away, retreats when it gets close |
| Dusk (pink) | Guards the orb nearest to you, then hunts once the orbs are gone |

The shades alternate between spreading out to their corners and hunting. The speeds and the power-orb duration get tougher on each level.
