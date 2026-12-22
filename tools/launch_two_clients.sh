#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$ROOT_DIR/target/release/fast_slack"

if [[ ! -x "$BIN" ]]; then
  echo "Building release binary first..."
  cargo build --manifest-path "$ROOT_DIR/Cargo.toml" --release --bin fast_slack
fi

echo "Launching two native Rust fast_slack clients side-by-side (alice & bob)..."
(cd "$ROOT_DIR" && "$BIN" --profile alice --left >/tmp/fast_slack_alice.log 2>&1 &)
ALICE_PID=$!
sleep 0.5
(cd "$ROOT_DIR" && "$BIN" --profile bob --right >/tmp/fast_slack_bob.log 2>&1 &)
BOB_PID=$!
echo "Launched alice (PID $ALICE_PID, /tmp/fast_slack_alice.log) & bob (PID $BOB_PID, /tmp/fast_slack_bob.log)."
