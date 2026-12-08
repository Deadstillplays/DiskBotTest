#!/usr/bin/env bash
set -euo pipefail

ATHERIUM_DIR="${ATHERIUM_DIR:-/home/deadstillplays/Downloads/AtheriumV2 copy/Atherium}"
ATHERIUM_BIN="${ATHERIUM_BIN:-$ATHERIUM_DIR/build/atherium}"
ATHERIUM_LIB="${ATHERIUM_LIB:-$ATHERIUM_DIR/lib}"

if [ -x "$ATHERIUM_BIN" ]; then
    echo "[1/2] Compiling Atherium backend -> backend/fight_engine"
    "$ATHERIUM_BIN" native --lib "$ATHERIUM_LIB" backend/fight_engine.ath -o backend/fight_engine
else
    echo "Warning: Atherium compiler not found at $ATHERIUM_BIN; skipping Atherium rebuild."
fi

echo "[2/2] Building Rust runtime..."
cargo build --release
echo "Done! Run with: ./target/release/diskbot_atherium"
