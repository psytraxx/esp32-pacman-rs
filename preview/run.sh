#!/usr/bin/env sh
# Render PNG previews of the game screen on your PC (stable Rust + Pillow).
# The parent .cargo/config.toml targets the ESP32-S3, so force the host target.
set -e
cd "$(dirname "$0")"
HOST=$(rustc -vV | sed -n 's/^host: //p')
cargo run --release --target "$HOST" -- out
python3 to_png.py out
