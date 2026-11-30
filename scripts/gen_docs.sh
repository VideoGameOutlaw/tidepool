#!/bin/sh
# Regenerate the pictures in docs/ from the program itself.
set -eu
cd "$(dirname "$0")/.."
tidepool="${CARGO_TARGET_DIR:-target}/release/tidepool"
cargo build --release --locked
"$tidepool" --render-svg 1440 900 200 --seed 4 --hour 15.5 --out docs/hero.svg
"$tidepool" --render-svg 1800 1080 200 --seed 4 --hour 15.5 --panels --out docs/panels.svg
