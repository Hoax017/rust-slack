#!/usr/bin/env python3
"""Build the beat-synced 29.50s audio master from our Google Lyria 3.5 score + subtle UI foley.

Timeline alignment (total = 29.50s):
  0.00s - 15.50s : Lyria 3.5 [22.30s -> 37.80s] (taut intro -> crisp drop at 3.20s -> groove)
 15.50s - 21.00s : Lyria 3.5 [39.00s -> 44.50s] (minimalist breakdown -> uplifting swell at 17.50s)
 21.00s - 29.50s : Lyria 3.5 [51.00s -> 59.50s] (build -> peak climax chord at 23.00s -> 6.5s resonant tail)

Subtle studio foley cues (quiet, refined, never cheesy):
  3.50s : Crisp tactile launch tick as both apps cold-launch
  4.40s : Warm glassy green-lock chime when fast_slack finishes hydrating (0.90s)
 16.25s : Soft modern receive pop when Neevash's live message arrives in Deven's window
 19.35s : Soft modern receive pop when Deven's live reply arrives in Neevash's window
"""

import math
import os
import struct
import subprocess
import sys
import wave

SR = 48000
DUR = 29.50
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
            # Equal-power cosine/sine crossfade
            g_out = math.cos(t * math.pi * 0.5)
            g_in = math.sin(t * math.pi * 0.5)
            ol, or_ = out[base + i]
            il, ir = seg[i]
            out[base + i] = (ol * g_out + il * g_in, or_ * g_out + ir * g_in)
        out.extend(seg[n:])
    return out


def add_foley(buf: list[tuple[float, float]]) -> None:
    def mix(t_start: float, dur: float, fn, gain: float = 0.22):
        i0 = int(t_start * SR)
        count = int(dur * SR)
        for k in range(count):
            idx = i0 + k
            if 0 <= idx < len(buf):
                t = k / SR
                val = fn(t) * gain
                l, r = buf[idx]
                buf[idx] = (l + val, r + val)

    # 1. Crisp mechanical click on cold-start trigger (3.50s)
    mix(3.50, 0.045, lambda t: math.exp(-t * 140.0) * (0.7 * math.sin(2 * math.pi * 920 * t) + 0.3 * math.sin(2 * math.pi * 2400 * t)), gain=0.18)

    # 2. Clean glassy major-fifth chime when fast_slack locks ready at 0.90s (4.40s)
    mix(4.40, 0.45, lambda t: math.exp(-t * 8.5) * (0.65 * math.sin(2 * math.pi * 880 * t) + 0.35 * math.sin(2 * math.pi * 1318.5 * t)) * min(1.0, t / 0.008), gain=0.16)

    # 3. Delicate modern message receive pop (16.25s and 19.35s)
    for t_msg in (16.25, 19.35):
        mix(t_msg, 0.14, lambda t: math.exp(-t * 28.0) * math.sin(2 * math.pi * (620 + 260 * (t / 0.14)) * t) * min(1.0, t / 0.005), gain=0.13)


def main() -> None:
    scratch = sys.argv[1]
    mp3_path = os.path.join(scratch, "treg_assets", "lyria_score.mp3")
    raw_wav = os.path.join(scratch, "lyria_raw_29_5s.wav")
    master_wav = os.path.join(scratch, "lyria_master_29_5s.wav")

    xf = 0.16
    s1 = decode_segment(mp3_path, 22.30, 15.50 + xf)
    s2 = decode_segment(mp3_path, 39.00, 5.50 + xf)
    s3 = decode_segment(mp3_path, 51.00, 8.50 + 0.25)

    track = crossfade_concat([s1, s2, s3], xfade_s=xf)
    # Trim or pad to exact N_SAMPLES
    if len(track) < N_SAMPLES:
        track.extend([(0.0, 0.0)] * (N_SAMPLES - len(track)))
    else:
        track = track[:N_SAMPLES]

    # Subtle 0.12s fade-in and clean 0.65s tail fade-out to zero
    fade_in = int(0.12 * SR)
    for i in range(fade_in):
        g = i / fade_in
        track[i] = (track[i][0] * g, track[i][1] * g)
    fade_out = int(0.65 * SR)
    for i in range(fade_out):
        idx = N_SAMPLES - fade_out + i
        g = 1.0 - (i / fade_out)
        g = g * g
        track[idx] = (track[idx][0] * g, track[idx][1] * g)

    add_foley(track)

    # Write 16-bit PCM WAV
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

    # Master to -14 LUFS / -1 dBTP for X and LinkedIn
    subprocess.run([
        "ffmpeg", "-y", "-v", "error",
        "-i", raw_wav,
        "-af", "loudnorm=I=-14:TP=-1.0:LRA=10",
        "-ar", str(SR), "-ac", "2",
        master_wav,
    ], check=True)
    print(f"[ok] Mastered 29.50s Lyria 3.5 audio -> {master_wav}")


if __name__ == "__main__":
    main()
