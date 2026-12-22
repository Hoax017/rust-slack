#!/usr/bin/env python3
"""Build the beat-synced 28.50s audio master from Google Lyria 3.5 + subtle tactile foley.

Timeline alignment (total = 28.50s — opens directly into the side-by-side app launch!):
  0.00s - 13.50s : Lyria 3.5 [25.10s -> 38.60s] (starts right on the crisp beat drop as apps launch!)
 13.50s - 20.00s : Lyria 3.5 [39.00s -> 45.50s] (clean breakdown -> swell as live DM messages land)
 20.00s - 28.50s : Lyria 3.5 [51.00s -> 59.50s] (build -> climax chord at 22.00s -> 6.5s resonant tail)

Subtle tactile cues:
  0.40s : Soft launch tick when Slack.app & fast_slack cold-launch together
  1.30s : Quiet confirmation tick when fast_slack finishes hydrating (0.90s)
 14.30s : Soft message pop when Neevash's live message lands in Deven's window
 17.40s : Soft message pop when Deven's live reply lands in Neevash's window
"""

import math
import os
import struct
import subprocess
import sys
import wave

SR = 48000
DUR = 28.50
N_SAMPLES = int(SR * DUR)


def decode_segment(mp3_path: str, start_s: float, dur_s: float) -> list[tuple[float, float]]:
    raw = subprocess.check_output([
        "ffmpeg", "-v", "error",
        "-ss", f"{start_s:.3f}", "-t", f"{dur_s:.3f}",
        "-i", mp3_path,
        "-ac", "2", "-ar", str(SR), "-f", "f32le", "-"
    ])
    floats = struct.unpack(f"<{len(raw)//4}f", raw)
    return [(floats[i], floats[i + 1]) for i in range(0, len(floats) - 1, 2)]


def crossfade_concat(segments: list[list[tuple[float, float]]], xfade_s: float = 0.16) -> list[tuple[float, float]]:
    xf = int(SR * xfade_s)
    out = list(segments[0])
    for seg in segments[1:]:
        n = min(xf, len(out), len(seg))
        base = len(out) - n
        for i in range(n):
            t = i / max(1, n - 1)
            g_out = math.cos(t * math.pi * 0.5)
            g_in = math.sin(t * math.pi * 0.5)
            ol, or_ = out[base + i]
            il, ir = seg[i]
            out[base + i] = (ol * g_out + il * g_in, or_ * g_out + ir * g_in)
        out.extend(seg[n:])
    return out


def add_foley(buf: list[tuple[float, float]]) -> None:
    def mix(t_start: float, dur: float, fn, gain: float = 0.16):
        i0 = int(t_start * SR)
        count = int(dur * SR)
        for k in range(count):
            idx = i0 + k
            if 0 <= idx < len(buf):
                t = k / SR
                val = fn(t) * gain
                l, r = buf[idx]
                buf[idx] = (l + val, r + val)

    # Tactile click on launch (0.40s)
    mix(0.40, 0.04, lambda t: math.exp(-t * 150.0) * math.sin(2 * math.pi * 980 * t), gain=0.14)
    # Clean understated chime when fast_slack is ready at 0.90s (t = 1.30s)
    mix(1.30, 0.35, lambda t: math.exp(-t * 10.0) * (0.7 * math.sin(2 * math.pi * 880 * t) + 0.3 * math.sin(2 * math.pi * 1318.5 * t)) * min(1.0, t / 0.008), gain=0.12)
    # Subtle message arrive pops (14.30s and 17.40s)
    for t_msg in (14.30, 17.40):
        mix(t_msg, 0.12, lambda t: math.exp(-t * 30.0) * math.sin(2 * math.pi * (600 + 240 * (t / 0.12)) * t) * min(1.0, t / 0.005), gain=0.11)


def main() -> None:
    scratch = sys.argv[1]
    mp3_path = os.path.join(scratch, "treg_assets", "lyria_score.mp3")
    raw_wav = os.path.join(scratch, "lyria_raw_28_5s.wav")
    master_wav = os.path.join(scratch, "lyria_master_28_5s.wav")

    xf = 0.16
    s1 = decode_segment(mp3_path, 25.10, 13.50 + xf)
    s2 = decode_segment(mp3_path, 39.00, 6.50 + xf)
    s3 = decode_segment(mp3_path, 51.00, 8.50 + 0.25)

    track = crossfade_concat([s1, s2, s3], xfade_s=xf)
    if len(track) < N_SAMPLES:
        track.extend([(0.0, 0.0)] * (N_SAMPLES - len(track)))
    else:
        track = track[:N_SAMPLES]

    fade_in = int(0.08 * SR)
    for i in range(fade_in):
        g = i / fade_in
        track[i] = (track[i][0] * g, track[i][1] * g)
    fade_out = int(0.75 * SR)
    for i in range(fade_out):
        idx = N_SAMPLES - fade_out + i
        g = 1.0 - (i / fade_out)
        g = g * g
        track[idx] = (track[idx][0] * g, track[idx][1] * g)

    add_foley(track)

    with wave.open(raw_wav, "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        frames = bytearray(N_SAMPLES * 4)
        for i, (l, r) in enumerate(track):
            li = max(-32767, min(32767, int(l * 30000.0)))
            ri = max(-32767, min(32767, int(r * 30000.0)))
            struct.pack_into("<hh", frames, i * 4, li, ri)
        wf.writeframes(frames)

    subprocess.run([
        "ffmpeg", "-y", "-v", "error",
        "-i", raw_wav,
        "-af", "loudnorm=I=-14:TP=-1.0:LRA=10",
        "-ar", str(SR), "-ac", "2",
        master_wav,
    ], check=True)
    print(f"[ok] Mastered 28.50s Lyria 3.5 audio -> {master_wav}")


if __name__ == "__main__":
    main()
