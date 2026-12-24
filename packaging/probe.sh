#!/bin/sh
# Builds the one program that tries things against the real Slack, signs it
# with the same certificate and name each time (so the Keychain asks once),
# and runs it.
set -e
cd "$(dirname "$0")/.."
~/.cargo/bin/cargo build -q -p fast-slack-core --example probe 2>&1 | grep -E -A14 "^error" && exit 1
codesign -f -s "$(cat packaging/.identity 2>/dev/null || echo "Fast Slack Local")" -i com.fastslack.probe target/debug/examples/probe 2>/dev/null
RUST_LOG=off exec target/debug/examples/probe "$@"
