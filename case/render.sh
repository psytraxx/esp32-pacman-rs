#!/bin/sh
# Export the STLs and the preview image. Needs OpenSCAD 2021+ (and xvfb-run
# on a headless machine) plus Python Pillow for the combined preview.
set -e
cd "$(dirname "$0")"
mkdir -p stl img
for p in front back caps; do
    openscad -D "part=\"$p\"" -o "stl/$p.stl" glowmaze_case.scad
done
run() { if command -v xvfb-run >/dev/null; then xvfb-run -a "$@"; else "$@"; fi; }
O="--imgsize=1200,1500 --colorscheme=Tomorrow --autocenter --viewall"
run openscad $O -D 'view="front"' --camera=0,0,0,25,0,-15,0 -o img/view_front.png preview_views.scad
run openscad $O -D 'view="back"' --camera=0,0,0,-25,0,15,0 -o img/view_back.png preview_views.scad
run openscad --imgsize=1600,1500 --colorscheme=Tomorrow --autocenter --viewall -D 'view="inside"' --camera=0,0,0,30,0,0,0 -o img/view_inside.png preview_views.scad
python3 - <<'PY'
from PIL import Image, ImageDraw, ImageFont
names = [("img/view_front.png", "Front"), ("img/view_inside.png", "Inside (front shell | back shell)"), ("img/view_back.png", "Back")]
ims = [Image.open(n).convert("RGB") for n, _ in names]
h = 900
ims = [im.resize((int(im.width * h / im.height), h)) for im in ims]
out = Image.new("RGB", (sum(i.width for i in ims), h + 60), (248, 248, 248))
d = ImageDraw.Draw(out)
try:
    f = ImageFont.truetype("/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf", 34)
except OSError:
    f = ImageFont.load_default()
x = 0
for im, (_, label) in zip(ims, names):
    out.paste(im, (x, 60))
    d.text((x + im.width // 2, 30), label, fill=(40, 40, 40), font=f, anchor="mm")
    x += im.width
out.save("img/preview.png")
PY
rm -f img/view_front.png img/view_back.png img/view_inside.png
