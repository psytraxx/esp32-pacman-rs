# Glowmaze case

A two-part handheld shell (front + back) for resin printing at JLC3DP, plus a
small tree of two button caps for SET and RST. Outer size is **50 x 104 x 16 mm**.

![Front, inside and back views](img/preview.png)

| File | What it is |
|---|---|
| `glowmaze_case.scad` | Parametric OpenSCAD model. All dimensions are at the top. |
| `stl/front.stl` | Front shell: display window, joystick opening, button holes, screw bosses |
| `stl/back.stl` | Back shell, back face down: ESP32-S3 cradle, USB-C opening, display hold-down pins |
| `stl/caps.stl` | SET/RST button caps on a runner. Cut them off after printing. |
| `render.sh` | Re-exports the STLs and `img/preview.png` (needs OpenSCAD 2021+ and Pillow) |

## Check these dimensions before ordering

The module sizes below come from seller listings and panel datasheets, not
from your parts. Clone boards vary, so measure yours with calipers and change
the named parameter in `glowmaze_case.scad`, then run `./render.sh`.

### Display (1.9" ST7789 170x320, blue PCB, 8-pin header)

| Parameter | Assumed | What to measure |
|---|---|---|
| `disp_pcb` | 29.0 x 62.0 mm | PCB outline (done.land lists the module as 29 x 62 x 5.1 mm) |
| `disp_pcb_t` | 1.6 mm | PCB thickness |
| `lcm_t` | 1.5 mm | Glass + backlight stack, from the PCB front to the glass front |
| `active` | 22.7 x 42.72 mm | Lit pixel area (0.1335 mm pitch, from the panel datasheet) |
| `active_off_y` | +7.1 mm | Centre of the lit area above the PCB centre, away from the header |
| header | bottom short edge | The header end faces the joystick |

The display sits face down in four corner ribs with 0.2 mm clearance, and
four pins on the back shell press it against the front. They leave a 0.3 mm
gap, so a thin foam pad or a strip of tape takes up any slack.

If the picture appears upside down because your header is at the other end,
turn the module around and flip the screen in firmware (MADCTL), or change
`active_off_y` to a negative value.

### Joystick (5-way module with SET/RST, 41.5 x 25.5 mm)

| Parameter | Assumed | What to measure |
|---|---|---|
| `joy_pcb` | 41.5 x 25.5 mm | PCB outline |
| `joy_hole_inset` | 2.5 mm | Mounting hole centre from each edge (holes 36.5 x 20.5 mm apart) |
| `stick_off` | (+6.0, 0) mm | Stick centre from the PCB centre. Positive x is the left side when you look at the front |
| `stick_h` | 10.0 mm | Stick top above the PCB face. It sticks 2 mm out of the case |
| `tact_pos` | (-13, +5) SET, (-13, -5) RST | Tact switch centres from the PCB centre (they end up on the right, seen from the front) |
| `tact_h` | 5.0 mm | Tact plunger top above the PCB face |

The module screws face down onto four standoffs with M2 self-tapping screws.
Its PCB face sits 8.0 mm behind the front face (`joy_pcb_top_z`).

### ESP32-S3 super mini

| Parameter | Assumed | What to measure |
|---|---|---|
| `esp` | 18.0 x 22.5 mm | Board outline |
| `esp_t` | 1.0 mm | Board thickness |
| `usb` | 8.94 x 3.26 mm | USB-C receptacle (standard size), flush with the board edge |
| `usb_h` | 3.3 mm | Receptacle height above the board |

The board lies component side towards the back wall, with USB-C pointing out
of the top edge. The board edge slides into a pocket in the top wall, and the
far end rests on two small posts. A piece of double-sided foam tape on those
posts holds it in place. The receptacle mouth is 1 mm inside the outer face,
and the opening is 9.8 x 4.0 mm, so standard USB-C cables reach it. Very
bulky plug housings may not.

## JLC3DP resin rules used

From [JLC3DP's 3D printing design guideline](https://jlc3dp.com/help/article/3d-printing-design-guideline), SLA resin section:

| Rule | JLC3DP minimum | This design |
|---|---|---|
| Wall thickness (~100 mm part) | 1.5 mm | 2.0 mm walls, 1.8 mm front plate |
| Snaps, bosses, locating features | > 1.5 mm | 6 mm screw bosses, 1.2 mm ribs (low, non-load-bearing) |
| Clearance, assembled parts | 0.2 mm | 0.2 mm around PCBs and the front/back alignment tongue |
| Clearance, moving parts | 0.5 mm | 0.5 mm around the button caps |
| Hole tolerance | ±0.3 mm | Screw clearance 2.4 mm (M2), pilots 1.7 mm, deeper than needed |
| Embossed/engraved detail | 0.8 mm wide and deep | Labels engraved 0.8 mm, strokes ~1 mm |
| Minimum part size | 5x5x5 or 10x2x2 mm | Caps joined on a 19 mm runner |
| General tolerance | ±0.2 mm up to 100 mm | Covered by the clearances above |

Any of JLC3DP's standard resins works (for example 9000R/9600, 8001 or Imagine
Black). The part is solid, so no escape holes are needed.

## Assembly

1. Solder wires to the display and joystick per the main README. Use wires
   rather than male pin headers on the joystick, because header pins would
   hit the back shell. The display header has room for short header pins.
2. Drop the two caps (flange first) into the SET/RST holes from inside.
3. Screw the joystick face down onto its standoffs with 4x M2 x 6 self-tapping
   screws.
4. Lay the display face down into the corner ribs.
5. Push the ESP32 board edge into the top-wall pocket, USB-C first, and tape
   the far end to the posts in the back shell.
6. Close the case and fit 4x M2 x 10 self-tapping screws from the back.

Self-tapping screws into resin: drive them slowly and stop as soon as they
seat, because cured resin is brittle and a boss can crack if you over-tighten.

## Hardware

- 4x M2 x 10 self-tapping (PT or plastite type), pan head up to 4 mm wide: case
- 4x M2 x 6 self-tapping: joystick
- Thin double-sided foam tape
