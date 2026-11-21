// Glowmaze handheld case: two-part resin shell for JLC3DP (SLA).
//
// Parts: front shell (display + joystick), back shell (ESP32-S3 super mini,
// USB-C out of the top edge), and a small tree of two button caps (SET/RST).
// Every part dimension below is an ASSUMPTION; check it with calipers and
// edit the value before ordering. See case/README.md for the full table.
//
// Coordinates: x = across (case width), y = up (display at the top),
// z = depth, z = 0 is the front face, z = H is the back face.
//
// Render one part:  openscad -D 'part="front"' -o front.stl glowmaze_case.scad
// part = "front" | "back" | "caps" | "assembly" | "exploded"
part = "exploded";

$fn = 48;
eps = 0.01;

// ---------------------------------------------------------------------------
// JLC3DP SLA resin rules (jlc3dp.com/help/article/3d-printing-design-guideline)
fit = 0.2;       // min clearance for assembled parts, per side
move = 0.5;      // min clearance for moving parts, per side
hole_tol = 0.3;  // hole tolerance (holes print up to 0.3 mm small)
min_feat = 0.8;  // min embossed/engraved width and depth

// ---------------------------------------------------------------------------
// Case envelope
W = 50;          // outer width
L = 104;         // outer length
H = 16;          // total thickness
split = 9;       // z of the split plane between front and back shell
wall = 2.0;      // side and back walls (JLC: >=1.5 mm for ~100 mm parts)
plate = 1.8;     // front plate
r_out = 5;       // outer corner radius
tongue_w = 1.0;  // alignment tongue on the front shell
tongue_h = 1.5;

// Screws: 4x M2 x 10 self-tapping (PT/plastite style), from the back.
boss_d = 6.0;
pilot_d = 1.7;           // self-tapping pilot (holes can print 0.3 small)
screw_clear_d = 2.4;     // M2 clearance through the back shell
head_d = 4.4;            // M2 pan/cheese head is 3.8 mm
head_depth = 1.6;
boss_x = 19.5;
boss_y = L / 2 - wall - 3.5;

// ---------------------------------------------------------------------------
// Display: generic blue 1.9" ST7789 170x320 module, 8-pin header at the bottom
disp_pcb = [29.0, 62.0];   // PCB outline (done.land: 29 x 62 x 5.1 mm)
disp_pcb_t = 1.6;
lcm_t = 1.5;               // glass + backlight stack on the PCB
active = [22.7, 42.72];    // visible pixels (0.1335 mm pitch, 170 x 320)
active_off_y = 7.1;        // active-area centre above PCB centre (header end is lower)
window_margin = 0.6;       // window larger than active area, per side
window_chamfer = 1.0;      // outward 45 deg bevel on the window
disp_top_gap = 0.3;        // PCB top edge to inner top wall

// Joystick: 5-way module with SET/RST tact buttons, 41.5 x 25.5 mm
joy_pcb = [41.5, 25.5];
joy_pcb_t = 1.6;
joy_hole_inset = 2.5;      // mounting hole centre from each edge
joy_gap = 2.5;             // gap between display PCB and joystick PCB
joy_pcb_top_z = 8.0;       // z of the joystick PCB component face
stick_off = [6.0, 0.0];    // 5-way stick centre from module centre
stick_h = 10.0;            // stick top above PCB (sticks out 2 mm at z=8)
stick_hole_d = 9.0;        // opening for the stick to tilt
tact_pos = [[-13, 5], [-13, -5]];  // SET, RST from module centre
tact_h = 5.0;              // 6x6 tact switch, plunger top above PCB
standoff_d = 4.5;

// Button caps (SET/RST)
cap_d = 4.0;
cap_flange_d = 7.0;
cap_protrude = 1.2;        // how far the cap sticks out of the front

// ESP32-S3 super mini: 22.5 x 18 x 1.0 mm, USB-C on a short edge,
// mounted component side towards the back wall, USB-C out of the top edge.
esp = [18.0, 22.5];
esp_t = 1.0;
usb = [8.94, 3.26];        // USB-C receptacle width x height
usb_h = 3.3;               // receptacle height above the ESP board
usb_into_wall = 1.0;       // receptacle mouth sits 1 mm inside the outer face
usb_open = [usb[0] + 0.86, usb[1] + 0.74];  // 9.8 x 4.0 opening

// ---------------------------------------------------------------------------
// Derived positions
yt = L / 2 - wall;                              // inner top wall
disp_c = [0, yt - disp_top_gap - disp_pcb[1] / 2];
active_c = [0, disp_c[1] + active_off_y];
joy_c = [0, disp_c[1] - disp_pcb[1] / 2 - joy_gap - joy_pcb[1] / 2];
disp_back_z = plate + lcm_t + disp_pcb_t;       // 4.9
esp_back_z = H - wall - 0.2;                    // component side, faces back wall
usb_z0 = esp_back_z - usb_h;                    // bottom of receptacle (= board top)
esp_z0 = usb_z0 - esp_t;                        // board front face
usb_zc = usb_z0 + usb_h / 2;
esp_y1 = L / 2 - usb_into_wall;                 // board/receptacle top edge
esp_y0 = esp_y1 - esp[1];

boss_pos = [[-boss_x, -boss_y], [boss_x, -boss_y],
            [-boss_x, boss_y], [boss_x, boss_y]];

// ---------------------------------------------------------------------------
module rrect(size, r) {
    offset(r = r) square([size[0] - 2 * r, size[1] - 2 * r], center = true);
}

module rbox(size, r, z0, z1) {
    translate([0, 0, z0]) linear_extrude(z1 - z0) rrect(size, r);
}

module inner_outline(grow = 0) {
    rrect([W - 2 * wall + 2 * grow, L - 2 * wall + 2 * grow], r_out - wall + grow);
}

module rounded_slot(size, depth) {
    // slot along y, rounded ends in x-z
    r = size[1] / 2;
    rotate([-90, 0, 0]) linear_extrude(depth)
        hull() for (sx = [-1, 1]) translate([sx * (size[0] / 2 - r), 0]) circle(r);
}

// ---------------------------------------------------------------------------
module front_shell() {
    difference() {
        union() {
            // shell
            difference() {
                rbox([W, L], r_out, 0, split);
                rbox([W - 2 * wall, L - 2 * wall], r_out - wall, plate, split + eps);
            }
            // alignment tongue that slips inside the back shell
            difference() {
                translate([0, 0, split - eps]) linear_extrude(tongue_h + eps)
                    difference() { inner_outline(-fit); inner_outline(-fit - tongue_w); }
                for (p = boss_pos) translate([p[0], p[1], split - 1])
                    cylinder(d = boss_d + 2 * fit, h = tongue_h + 2);
                // leave room for the ESP board at the USB end
                translate([-esp[0] / 2 - 2, yt - 3, split - 1]) cube([esp[0] + 4, 4, tongue_h + 2]);
            }
            // screw bosses with a web to the side wall
            for (p = boss_pos) {
                translate([p[0], p[1], plate - eps]) cylinder(d = boss_d, h = split - plate + eps);
                translate([p[0] > 0 ? p[0] : -(W / 2 - wall / 2), p[1] - 1, plate - eps])
                    cube([W / 2 - wall / 2 - abs(p[0]), 2, split - plate]);
            }
            // display locating corners (L-shaped ribs around the PCB)
            for (sx = [-1, 1], sy = [-1, 1])
                translate([disp_c[0] + sx * (disp_pcb[0] / 2 + fit), disp_c[1] + sy * (disp_pcb[1] / 2 + fit), plate - eps])
                    mirror([sx < 0 ? 1 : 0, 0, 0]) mirror([0, sy < 0 ? 1 : 0, 0])
                        linear_extrude(disp_back_z - plate + eps)
                            difference() {
                                translate([-5, -5]) square([6.2, 6.2]);
                                translate([-6, -6]) square([6, 6]);
                            }
            // joystick standoffs
            for (sx = [-1, 1], sy = [-1, 1])
                translate([joy_c[0] + sx * (joy_pcb[0] / 2 - joy_hole_inset),
                           joy_c[1] + sy * (joy_pcb[1] / 2 - joy_hole_inset), plate - eps])
                    cylinder(d1 = standoff_d + 2, d2 = standoff_d, h = joy_pcb_top_z - plate + eps);
        }
        // display window with outward bevel
        hull() {
            translate([active_c[0], active_c[1], plate - eps])
                linear_extrude(eps) square([active[0] + 2 * window_margin, active[1] + 2 * window_margin], center = true);
            translate([active_c[0], active_c[1], -eps])
                linear_extrude(eps) square([active[0] + 2 * (window_margin + window_chamfer),
                                            active[1] + 2 * (window_margin + window_chamfer)], center = true);
        }
        // joystick stick opening (bevelled)
        translate([joy_c[0] + stick_off[0], joy_c[1] + stick_off[1], -eps])
            cylinder(d1 = stick_hole_d + 2, d2 = stick_hole_d, h = plate + 2 * eps);
        // button cap holes
        for (t = tact_pos)
            translate([joy_c[0] + t[0], joy_c[1] + t[1], -1])
                cylinder(d = cap_d + 2 * move, h = plate + 2);
        // screw pilots
        for (p = boss_pos) translate([p[0], p[1], plate + 0.8]) cylinder(d = pilot_d, h = split);
        // joystick standoff pilots
        for (sx = [-1, 1], sy = [-1, 1])
            translate([joy_c[0] + sx * (joy_pcb[0] / 2 - joy_hole_inset),
                       joy_c[1] + sy * (joy_pcb[1] / 2 - joy_hole_inset), plate + 0.8])
                cylinder(d = pilot_d, h = joy_pcb_top_z);
        // engraved labels next to the buttons
        for (i = [0, 1])
            translate([joy_c[0] + tact_pos[i][0] - 7.5, joy_c[1] + tact_pos[i][1], -eps])
                linear_extrude(min_feat + eps)
                    mirror([1, 0]) text(i == 0 ? "S" : "R", size = 3.4, font = "Liberation Sans:style=Bold",
                                        halign = "center", valign = "center");
    }
}

// ---------------------------------------------------------------------------
module back_shell() {
    difference() {
        union() {
            difference() {
                rbox([W, L], r_out, split, H);
                rbox([W - 2 * wall, L - 2 * wall], r_out - wall, split - eps, H - wall);
            }
            // screw bosses
            for (p = boss_pos) translate([p[0], p[1], split]) cylinder(d = boss_d, h = H - split - eps);
            // display hold-down pins (leave 0.3 mm for a foam pad / tolerance)
            for (sx = [-1, 1], yy = [disp_c[1] + disp_pcb[1] / 2 - 3, disp_c[1] - disp_pcb[1] / 2 + 6])
                translate([sx * (disp_pcb[0] / 2 - 1.7), yy, disp_back_z + 0.3])
                    cylinder(d1 = 3.5, d2 = 6.0, h = H - wall - disp_back_z - 0.3 + eps);
            // ESP support posts at the far end (component side rests on them)
            for (sx = [-1, 1])
                translate([sx * (esp[0] / 2 - 1.0) - 0.75, esp_y0 + 0.2, usb_z0])
                    cube([1.5, 2.0, H - wall - usb_z0 + eps]);
            // side guides for the ESP board
            for (sx = [-1, 1])
                translate([sx * (esp[0] / 2 + fit + 0.6) - 0.6, esp_y0 + 2, esp_z0 - 0.5])
                    cube([1.2, esp[1] - 4, H - wall - esp_z0 + 0.5 + eps]);
        }
        // USB-C opening through the top wall
        translate([0, L / 2 - wall - 1, usb_zc]) rounded_slot(usb_open, wall + 2);
        // pocket in the wall for the board edge and receptacle
        translate([-esp[0] / 2 - fit, L / 2 - wall - 1, esp_z0 - fit])
            cube([esp[0] + 2 * fit, wall - usb_into_wall + 1, esp_t + usb_h + 2 * fit]);
        // screw clearance + counterbore for the heads
        for (p = boss_pos) {
            translate([p[0], p[1], split - 1]) cylinder(d = screw_clear_d, h = H);
            translate([p[0], p[1], H - head_depth]) cylinder(d = head_d, h = head_depth + 1);
        }
        // engraved name on the back (reads correctly from behind)
        translate([0, 8, H - min_feat])
            linear_extrude(min_feat + eps)
                text("GLOWMAZE", size = 6, font = "Liberation Sans:style=Bold",
                     halign = "center", valign = "center");
    }
}

// ---------------------------------------------------------------------------
// Two caps joined by a runner (each cap alone is below JLC's 5 mm min size).
// Snap or cut the runner off after printing and sand the stub.
cap_flange_t = 1.1;
plunger_z = joy_pcb_top_z - tact_h;            // tact plunger top (3.0)
cap_len = plunger_z + cap_protrude;             // flange rests on the plunger

module cap() {
    cylinder(d = cap_flange_d, h = cap_flange_t);
    cylinder(d = cap_d, h = cap_len - 0.6);
    translate([0, 0, cap_len - 0.6]) cylinder(d1 = cap_d, d2 = cap_d - 1.2, h = 0.6);
}

module caps() {
    for (sx = [-1, 1]) translate([sx * 6, 0, 0]) cap();
    translate([-6, -0.75, 0]) cube([12, 1.5, 1.0]);
}

// ---------------------------------------------------------------------------
// Rough stand-ins for the electronics (assembly views only)
module parts_dummy() {
    color("royalblue") translate([disp_c[0], disp_c[1], plate + lcm_t])
        linear_extrude(disp_pcb_t) square(disp_pcb, center = true);
    color("black") translate([active_c[0], active_c[1], plate])
        linear_extrude(lcm_t) square([active[0] + 3, active[1] + 7], center = true);
    color("seagreen") translate([joy_c[0], joy_c[1], joy_pcb_top_z])
        linear_extrude(joy_pcb_t) square(joy_pcb, center = true);
    color("dimgray") translate([joy_c[0] + stick_off[0], joy_c[1] + stick_off[1], joy_pcb_top_z - stick_h])
        cylinder(d = 4, h = stick_h);
    color("dimgray") for (t = tact_pos) translate([joy_c[0] + t[0] - 3, joy_c[1] + t[1] - 3, joy_pcb_top_z - 3.5])
        cube([6, 6, 3.5]);
    color("darkslategray") translate([-esp[0] / 2, esp_y0, esp_z0]) cube([esp[0], esp[1], esp_t]);
    color("silver") translate([-usb[0] / 2, esp_y1 - 7.3, usb_z0]) cube([usb[0], 7.3, usb[1]]);
}

module placed_caps(dz = 0) {
    color("gold") for (t = tact_pos)
        translate([joy_c[0] + t[0], joy_c[1] + t[1], plunger_z + dz]) mirror([0, 0, 1]) cap();
}

if (part == "front") front_shell();
else if (part == "back") translate([0, 0, H]) rotate([180, 0, 0]) back_shell();  // back face down
else if (part == "caps") caps();
else if (part == "assembly") {
    color("mediumpurple", 0.9) front_shell();
    color("slateblue", 0.9) back_shell();
    parts_dummy();
    placed_caps();
} else if (part == "exploded") {
    color("mediumpurple") front_shell();
    parts_dummy();
    placed_caps();
    color("slateblue") translate([0, 0, 22]) back_shell();
}
