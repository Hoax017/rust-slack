#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$ROOT_DIR/target/release/fast_slack"
USER_A="${1:-neevash}"
USER_B="${2:-deven}"

if [[ ! -x "$BIN" ]]; then
  echo "Building release binary first..."
  cargo build --manifest-path "$ROOT_DIR/Cargo.toml" --release --bin fast_slack
fi

echo "Launching two native Rust Slack clients side-by-side ($USER_A & $USER_B)..."
(cd "$ROOT_DIR" && "$BIN" --profile "$USER_A" --left >"/tmp/rust_slack_${USER_A}.log" 2>&1 &)
PID_A=$!
sleep 0.5
(cd "$ROOT_DIR" && "$BIN" --profile "$USER_B" --right >"/tmp/rust_slack_${USER_B}.log" 2>&1 &)
PID_B=$!
echo "Launched $USER_A (PID $PID_A) & $USER_B (PID $PID_B)."
