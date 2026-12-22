#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$ROOT_DIR/target/release/fast_slack"

if [[ ! -x "$BIN" ]]; then
  echo "Building release binary first..."
  cargo build --manifest-path "$ROOT_DIR/Cargo.toml" --release --bin fast_slack
fi

echo "Launching two native Rust fast_slack clients side-by-side (alice & bob)..."
(cd "$ROOT_DIR" && "$BIN" --profile alice --left &)
sleep 0.5
(cd "$ROOT_DIR" && "$BIN" --profile bob --right &)
echo "Both clients launched. Open DM 'Bob Martinez' / 'Alice Chen' to test live messaging, Canvas sync, and Huddles!"
