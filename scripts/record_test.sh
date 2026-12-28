#!/bin/sh
# Record the test window. usage: sh scripts/record_test.sh <folder> <seconds> [demo]
# It covers the main screen and moves the mouse; Esc closes it.
set -e
cargo build --release -q -p ree-cord -p ree-cord-capture --bins --examples
mkdir -p "$1"
target/release/examples/test_target "$(($2 + 3))" $3 > "$1/clicks.txt" &
sleep 1
target/release/ree-cord record --out "$1" --seconds "$2"
wait
