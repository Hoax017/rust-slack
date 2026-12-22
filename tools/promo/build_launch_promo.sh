#!/usr/bin/env bash
set -euo pipefail

SCRATCH="${1:?Usage: build_launch_promo.sh <scratch_dir>}"
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT_DIR="$ROOT/docs/promo"
CONF_DIR="$SCRATCH/conformed"
mkdir -p "$OUT_DIR" "$CONF_DIR"

echo "==> 1. Building beat-synced 29.50s Google Lyria 3.5 audio master (-14 LUFS)"
python3 "$ROOT/tools/promo/build_launch_audio.py" "$SCRATCH"

echo "==> 2. Conforming 60fps source streams (seamless ping-pong Veo loop + Retina captures)"
# Seamless 32s ping-pong loop of Veo 3.1 obsidian glass ribbons at 60fps (zero jump cuts!)
ffmpeg -y -v error -i "$SCRATCH/treg_assets/veo_glass_8s.mp4" \
  -filter_complex "[0:v]fps=60,split[a][b];[b]reverse[br];[a][br]concat=n=2:v=1:a=0,loop=loop=1:size=960:start=0,trim=duration=30.0,setpts=PTS-STARTPTS[v]" \
  -map "[v]" -c:v h264_videotoolbox -b:v 18M -pix_fmt yuv420p "$CONF_DIR/veo_loop_60.mp4"

# Conform real Retina desktop captures cleanly to CFR 60fps (2400px wide = 1.25x+ supersampled over 1080p!)
ffmpeg -y -v error -i "$SCRATCH/captures/raw_slack_cold.mp4" \
  -vf "fps=60,scale=2400:-2" -c:v h264_videotoolbox -b:v 22M -pix_fmt yuv420p "$CONF_DIR/slack_cold_60.mp4"

ffmpeg -y -v error -i "$SCRATCH/captures/raw_rust_cold.mp4" \
  -vf "fps=60,scale=2400:-2" -c:v h264_videotoolbox -b:v 22M -pix_fmt yuv420p "$CONF_DIR/rust_cold_60.mp4"

ffmpeg -y -v error -i "$SCRATCH/captures/raw_two_client_dm.mp4" \
  -vf "fps=60,scale=2400:-2" -c:v h264_videotoolbox -b:v 22M -pix_fmt yuv420p "$CONF_DIR/two_client_60.mp4"

echo "==> 3. Compiling Swift 60fps cinema compositor"
swiftc -O "$ROOT/tools/promo/compose_launch_video.swift" -o "$SCRATCH/compose_launch_video"

echo "==> 4. Rendering 29.50s 1920x1080 @ 60fps H.264 High + AAC (-14 LUFS) for X & LinkedIn"
"$SCRATCH/compose_launch_video" "$SCRATCH" "$OUT_DIR/fast_slack_thumbnail.png" \
  | ffmpeg -y -v warning -stats \
      -f rawvideo -pix_fmt bgra -s 1920x1080 -r 60 -i - \
      -i "$SCRATCH/lyria_master_29_5s.wav" \
      -c:v libx264 -preset medium -crf 17 -profile:v high -level 4.2 \
      -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 \
      -movflags +faststart \
      -c:a aac -b:a 192k -ar 48000 \
      -shortest \
      "$OUT_DIR/fast_slack_launch_16x9.mp4"

echo "==> 5. Verifying final deliverable"
ls -lh "$OUT_DIR/fast_slack_launch_16x9.mp4" "$OUT_DIR/fast_slack_thumbnail.png"
ffprobe -v error -show_entries format=duration,size,bit_rate:stream=codec_name,profile,width,height,r_frame_rate,pix_fmt,sample_rate -of compact=p=0 "$OUT_DIR/fast_slack_launch_16x9.mp4"
