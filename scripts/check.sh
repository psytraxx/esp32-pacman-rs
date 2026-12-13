#!/usr/bin/env sh
# Run before every commit: formatting and clippy for the firmware and the
# host preview tool. Firmware clippy needs the toolchain rust-toolchain.toml names (espup) and
# ~/export-esp.sh sourced.
set -e
cd "$(dirname "$0")/.."

cargo fmt --all -- --check
(cd preview && cargo fmt -- --check)

cargo clippy --release -- -D warnings

HOST=$(rustc +stable -vV | sed -n 's/^host: //p')
(cd preview && cargo +stable clippy --release --all-targets --target "$HOST" -- -D warnings)
(cd preview && cargo +stable test --release --target "$HOST")

echo "fmt + clippy + tests OK"
