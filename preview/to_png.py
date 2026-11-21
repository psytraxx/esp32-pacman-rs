#!/usr/bin/env python3
"""Convert the preview tool's PPM frames to 3x-scaled PNGs (needs Pillow)."""
import sys, pathlib
from PIL import Image

out = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "out")
for ppm in sorted(out.glob("*.ppm")):
    im = Image.open(ppm)
    im.resize((im.width * 3, im.height * 3), Image.NEAREST).save(ppm.with_suffix(".png"))
    print("wrote", ppm.with_suffix(".png"))
