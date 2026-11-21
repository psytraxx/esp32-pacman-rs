#!/usr/bin/env sh
# Run before every commit: formatting and clippy for the firmware and the
# host preview tool. Firmware clippy needs the "esp" toolchain (espup) and
# ~/export-esp.sh sourced.
set -e
cd "$(dirname "$0")/.."

cargo fmt --all -- --check
(cd preview && cargo fmt -- --check)

cargo clippy --release -- -D warnings

HOST=$(rustc +stable -vV | sed -n 's/^host: //p')
(cd preview && cargo +stable clippy --release --target "$HOST" -- -D warnings)

echo "fmt + clippy OK"
