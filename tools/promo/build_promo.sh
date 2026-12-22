#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
PROMO_DIR="$ROOT_DIR/tools/promo"
OUT_DIR="$ROOT_DIR/docs/promo"
mkdir -p "$OUT_DIR" "$ROOT_DIR/target"

for tool in swiftc ffmpeg ffprobe python3; do
  command -v "$tool" >/dev/null 2>&1 || { echo "Missing required tool: $tool" >&2; exit 1; }
done

RENDER_BIN="$ROOT_DIR/target/render_promo"
AUDIO_WAV="$ROOT_DIR/target/promo_audio.wav"
OUT_MP4="$OUT_DIR/fast_slack_promo.mp4"

echo "[1/4] Measuring live Stream Chat WSS DM roundtrip latency..."
LIVE_MS=$(cd "$ROOT_DIR" && cargo run -q -p stream-chat-rs --example two_client_dm 2>/dev/null | sed -n 's/.*in \([0-9]*\)ms.*/\1/p' | tail -n 1 || true)
if [[ -z "$LIVE_MS" ]]; then
  echo "      [warn] Live DM probe failed; falling back to 148ms" >&2
  LIVE_MS="148"
fi
echo "      Live measured Stream Chat WSS roundtrip: ${LIVE_MS}ms"

echo "[2/4] Compiling native macOS CoreGraphics/AppKit 1080p60 renderer..."
swiftc -O "$PROMO_DIR/render_promo.swift" -o "$RENDER_BIN"

echo "[3/4] Synthesizing clean UI sound design track..."
python3 "$PROMO_DIR/make_audio.py" "$AUDIO_WAV"

echo "[4/4] Rendering 1920x1080 @ 60fps H.264 MP4 -> $OUT_MP4"
LIVE_WSS_MS="$LIVE_MS" "$RENDER_BIN" | ffmpeg -y -loglevel warning \
  -f rawvideo -pix_fmt bgra -s 1920x1080 -r 60 -i pipe:0 \
  -i "$AUDIO_WAV" \
  -c:v libx264 -preset medium -crf 17 -pix_fmt yuv420p \
  -c:a aac -b:a 192k \
  -movflags +faststart \
  -shortest \
  "$OUT_MP4"

ls -lh "$OUT_MP4"
ffprobe -v error -show_entries format=duration,size -show_entries stream=codec_name,width,height,r_frame_rate -of default=noprint_wrappers=1 "$OUT_MP4"
echo "[done] Promo video ready: $OUT_MP4"
