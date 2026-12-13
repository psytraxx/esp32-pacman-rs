# Glowmaze

A maze-chase game for the LilyGo T-Display S3 (ESP32-S3 with a built-in 1.9" 170x320 ST7789 IPS display) and a Bluetooth LE gamepad. You are **Glim**, a firefly collecting sparks in a dark maze while four shades (Ember, Frost, Moss and Dusk) hunt you. Eat a glowing orb and the shades turn blue for a few seconds, and then you can catch them.

![Title, play and power-orb screens](docs/preview.png)

The screenshots come from `preview/`. It builds the firmware's own `maze.rs`, `gfx.rs` and `game.rs` on your PC, so they show the real maze, palette and sprites at real pixel size (scaled 3x).

## Hardware

The game runs on a [LilyGo T-Display S3](https://github.com/Xinyuan-LilyGO/T-Display-S3): an ESP32-S3 board with a built-in 1.9" 170x320 ST7789 IPS display. Nothing needs wiring. The only other part is a Bluetooth LE gamepad or keyboard.

The display sits on an 8-bit parallel bus. The firmware uses these pins:

| Function | GPIO |
|---|---|
| LCD D0-D7 | 39, 40, 41, 42, 45, 46, 47, 48 |
| LCD WR | 8 |
| LCD RD (held high) | 9 |
| LCD DC | 7 |
| LCD CS (held low) | 6 |
| LCD RES | 5 |
| LCD power (held high) | 15 |
| Backlight (held high) | 38 |

GPIO15 powers the display. The board's buttons (GPIO0 and GPIO14) are not used.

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
| `LCD_MHZ` | `src/pins.rs` | Display bus write clock. The default is 10. At 20 the panel misses writes and frames flash with green-tinted bands; LilyGo's own examples use 6.5. |

## Build and flash

You need the Espressif Rust toolchain (Xtensa) and espflash:

```sh
cargo install espup espflash
espup install --name esp-1.100 --toolchain-version 1.100.0.0   # the version rust-toolchain.toml pins
. ~/export-esp.sh        # every new shell (path printed by espup)
cargo run --release      # build, flash and open the serial monitor
```

Every 5 seconds the serial monitor prints the frame rate.

The firmware is built on the `esp-generate` template: bare-metal `esp-hal` 1.3 with `esp-rtos`/embassy and no ESP-IDF. `esp-radio` keeps the template's `wifi` feature, but the game doesn't start Wi-Fi.

## How rendering works

- The display is driven by [`lcd-async`](https://github.com/okhsunrog/lcd-async) through the ESP32-S3's LCD_CAM peripheral in 8-bit parallel (i8080) mode with DMA. After the standard ST7789 init, the firmware sends LilyGo's panel settings for this board (voltages and gamma), as in their T-Display-S3 examples.
- One 109 KB RGB565 framebuffer in internal RAM, with pixels stored in the panel's byte order, is also the DMA buffer. Each frame the game is drawn into it, and then the whole frame goes to the panel in a single DMA transfer, without a copy. Splitting a frame over several transfers shifts the panel by a byte at each transfer, which shows as bands with a green tint.
- The maze is drawn at 2x (16 px tiles) and a camera follows Glim, scrolling across a world twice the size of the screen. A full frame takes about 11 ms to send at the default 10 MHz bus clock, which fits the 60 fps frame budget. The camera follows Glim at full screen resolution (1 px steps).
- Game logic runs on a fixed 60 Hz clock with catch-up steps, so the game speed stays the same even when the frame rate drops.

## Display troubleshooting

| Symptom | Fix (in `src/bin/main.rs` / `src/pins.rs`) |
|---|---|
| Colours inverted (dark looks light) | Change `.invert_colors(ColorInversion::Inverted)` to `Normal` |
| Red and blue swapped | Add `.color_order(ColorOrder::Bgr)` to the display `Builder` |
| Image shifted or garbage on one edge | Check `TFT_COL_OFFSET` (35 for 170x320 panels) |
| Bands with a green tint | A frame was sent in more than one DMA transfer; see "How rendering works" |
| Flashing green-tinted bands, or garbage pixels | Lower `LCD_MHZ` in `src/pins.rs` |

## Project layout

```
src/
  bin/main.rs   hardware: display setup and frame loop, backlight
  bin/i8080.rs  lcd-async interface for the parallel display bus (LCD_CAM + DMA)
  bin/ble.rs    Bluetooth LE gamepad/keyboard (HID over GATT, trouble-host)
  hid.rs        HID report-map parser and decoder (unit-tested in preview/)
  game.rs       game rules, shade AI, rendering into the framebuffer
  maze.rs       the 21x35 maze layout
  gfx.rs        framebuffer, palette, 3x5 font, sprites
  pins.rs       pin map and tunables
preview/        PC renderer and soak test (./preview/run.sh, needs stable Rust and Pillow)
```

## The shades

| Shade | Behaviour |
|---|---|
| Ember (red) | Chases you directly |
| Frost (cyan) | Aims four tiles ahead of you to cut you off |
| Moss (green) | Bold from far away, retreats when it gets close |
| Dusk (pink) | Guards the orb nearest to you, then hunts once the orbs are gone |

The shades alternate between spreading out to their corners and hunting. The speeds and the power-orb duration get tougher on each level.
