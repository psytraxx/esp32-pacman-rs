# Glowmaze

A maze-chase game for the ESP32-S3 super mini, a 1.9" 170x320 ST7789 IPS display and a Bluetooth LE gamepad. You are **Glim**, a firefly collecting sparks in a dark maze while four shades (Ember, Frost, Moss and Dusk) hunt you. Eat a glowing orb and the shades turn blue for a few seconds, and then you can catch them.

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
| Display | BLK | GPIO13 (held high) |

Everything runs at 3.3 V, so no level shifters or resistors are needed. The only other part is a Bluetooth LE gamepad or keyboard, which needs no wiring.

Notes on the pin choice:
- The display uses the six pads next to 3V3/GND on one edge. Pads 1 to 7 on the other edge are free.
- GPIO 11/12 are the S3's native FSPI pins.
- No strapping pins (0, 45, 46) or USB pins (19/20) are used.
- GPIO 43/44 (TX/RX) stay free, and GPIO48 drives the on-board RGB LED.
- The wiring diagram draws both modules from their pin side. Wire by the printed labels, not by position, because header order differs between module batches.

## Controls

You play with a Bluetooth LE gamepad or keyboard. At boot the ESP32-S3 scans for any device that advertises itself as a HID device, then connects and pairs without a PIN. Watch the serial monitor for `BLE:` lines.

| Gamepad | Keyboard | Action |
|---|---|---|
| D-pad, hat switch or left stick | Arrows or WASD | Steer Glim. Turns are buffered, so you can press a direction early. |
| Face buttons 1 to 4, or Start | Enter or Space | Start the game, or resume from pause |
| Select | P or Esc | Pause. On the title screen: switch between 2x zoom and the whole maze. |
| Home | Backspace | Return to the title screen |

- The ESP32-S3 only has Bluetooth LE, not Classic Bluetooth. Most 8BitDo pads connect over Classic in their Switch, X-input and Android modes, and those modes won't work. Use a pad or mode that pairs over BLE. Some 8BitDo models, such as the Micro and the Zero 2, have a BLE keyboard mode.
- Put the pad into pairing mode after the ESP32 boots. Pairings are kept in RAM only, so pair again after each reboot.
- Both LE Secure Connections and LE Legacy pairing are supported.

## Tuning

| Constant | File | Effect |
|---|---|---|
| `SPEED_PERCENT` | `src/game.rs` | Overall speed of Glim and the shades. 100 is the original tempo and the default is 60. |
| `ZOOM_DEFAULT` | `src/game.rs` | Zoom at power-on. `true` (default) draws 2x with a scrolling camera; `false` shows the whole maze at once. Players can switch it on the title screen. |
| `SPI_MHZ` | `src/pins.rs` | Display SPI clock. 80 is the default; use 40 if the panel shows garbage. |

## Build and flash

You need the Espressif Rust toolchain (Xtensa) and espflash:

```sh
cargo install espup espflash
espup install --name esp-1.97 --toolchain-version 1.97.0.0   # the version rust-toolchain.toml pins
. ~/export-esp.sh        # every new shell (path printed by espup)
cargo run --release      # build, flash and open the serial monitor
```

Every 5 seconds the serial monitor prints the frame rate.

The firmware is built on the `esp-generate` template: bare-metal `esp-hal` 1.2 with `esp-rtos`/embassy and no ESP-IDF. The template's Wi-Fi crates are still listed in `Cargo.toml`, but the game doesn't start Wi-Fi.

## How rendering works

- The display is driven by [`lcd-async`](https://github.com/okhsunrog/lcd-async) over async SPI DMA.
- Rendering works like the `lcd-async` ST7789 example: one 109 KB RGB565 framebuffer in internal RAM, with pixels stored in the panel's byte order. Each frame the game is drawn into it, and then the whole frame is sent with a single `show_raw_data` call.
- The maze is drawn at 2x (16 px tiles) and a camera follows Glim, scrolling across a world twice the size of the screen. The full frame takes about 11 ms to send at the default 80 MHz SPI clock, which fits inside one panel refresh. If you see garbage pixels, set `SPI_MHZ = 40` in `src/pins.rs`. The camera follows Glim at full screen resolution (1 px steps).
- Game logic runs on a fixed 60 Hz clock with catch-up steps, so the game speed stays the same even when the frame rate drops.

## Display troubleshooting

| Symptom | Fix (in `src/bin/main.rs` / `src/pins.rs`) |
|---|---|
| Colours inverted (dark looks light) | Change `.invert_colors(ColorInversion::Inverted)` to `Normal` |
| Red and blue swapped | Add `.color_order(ColorOrder::Bgr)` to the display `Builder` |
| Image shifted or garbage on one edge | Check `TFT_COL_OFFSET` (35 for 170x320 panels) |
| Black screen, backlight on | Check CS/DC/RES wiring, or try `SPI_MHZ = 20` |

## Project layout

```
src/
  bin/main.rs   hardware: lcd-async display over SPI DMA, backlight
  bin/ble.rs    Bluetooth LE gamepad/keyboard (HID over GATT, trouble-host)
  hid.rs        HID report-map parser and decoder (unit-tested in preview/)
  game.rs       game rules, shade AI, rendering into the framebuffer
  maze.rs       the 21x35 maze layout
  gfx.rs        framebuffer, palette, 3x5 font, sprites
  pins.rs       pin map and tunables
preview/        PC renderer and soak test (./preview/run.sh, needs stable Rust and Pillow)
wiring.svg      wiring diagram
```

## The shades

| Shade | Behaviour |
|---|---|
| Ember (red) | Chases you directly |
| Frost (cyan) | Aims four tiles ahead of you to cut you off |
| Moss (green) | Bold from far away, retreats when it gets close |
| Dusk (pink) | Guards the orb nearest to you, then hunts once the orbs are gone |

The shades alternate between spreading out to their corners and hunting. The speeds and the power-orb duration get tougher on each level.
