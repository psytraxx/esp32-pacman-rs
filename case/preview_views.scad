// Views for img/preview.png (see render.sh). view = "front" | "back" | "inside"
include <glowmaze_case.scad>
part = "none";
view = "front";

module front_up() rotate([0, 180, 0]) children();  // front face towards +z, y stays up

if (view == "front") front_up() {
    color("mediumpurple") front_shell();
    color("slateblue") back_shell();
    parts_dummy();
    placed_caps();
}
if (view == "back") {
    color("slateblue") back_shell();
}
if (view == "inside") {
    // front shell with parts, and the back shell opened beside it
    color("mediumpurple") front_shell();
    parts_dummy();
    placed_caps();
    translate([W + 12, 0, H]) rotate([0, 180, 0]) color("slateblue") back_shell();
}
