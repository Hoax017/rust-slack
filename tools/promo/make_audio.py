#!/usr/bin/env python3
"""Synthesize clean, subtle UI foley sound design for the 22s fast_slack promo video."""

import math
import struct
import sys
import wave

SR = 48000
DUR = 22.0
N = int(SR * DUR)
buf = [0.0] * N


def add_tone(t0: float, dur: float, f0: float, f1: float, amp: float, decay: float = 12.0):
    i0 = int(t0 * SR)
    count = int(dur * SR)
    phase = 0.0
    for i in range(count):
        idx = i0 + i
        if idx >= N:
            break
        u = i / max(1, count - 1)
        freq = f0 + (f1 - f0) * u
        env = math.sin(min(1.0, u * 18.0) * math.pi / 2.0) * math.exp(-u * decay)
        phase += 2.0 * math.pi * freq / SR
        buf[idx] += math.sin(phase) * amp * env


def add_click(t0: float, amp: float = 0.22):
    # Crisp, soft macOS trackpad click
    add_tone(t0, 0.022, 1650.0, 420.0, amp, decay=9.0)
    add_tone(t0, 0.012, 3200.0, 900.0, amp * 0.45, decay=12.0)


def add_keystroke(t0: float, pitch: float = 1.0):
    add_tone(t0, 0.016, 1100.0 * pitch, 340.0 * pitch, 0.055, decay=11.0)


def add_chime(t0: float, notes: list[float], amp: float = 0.14):
    for i, freq in enumerate(notes):
        add_tone(t0 + i * 0.085, 0.36, freq, freq, amp, decay=5.5)


# 1. Dock click (2.42s) + subtle whoosh launch (2.75s)
add_click(2.42, amp=0.25)
add_tone(2.75, 0.42, 220.0, 520.0, 0.09, decay=4.0)
add_chime(2.95, [523.25, 659.25], amp=0.09)

# 2. Split transition swoosh (5.85s)
add_tone(5.85, 0.55, 180.0, 390.0, 0.07, decay=3.5)

# 3. Alice typing cadence (7.25s -> 9.75s)
t = 7.25
step = 0
while t < 9.75:
    add_keystroke(t, 0.92 + (step % 5) * 0.04)
    t += 0.068 + (step % 3) * 0.012
    step += 1

# 4. Alice clicks Send (10.12s) -> Bob receives warm Slack-like dual-tone pop (10.42s)
add_click(10.12, amp=0.22)
add_chime(10.42, [587.33, 880.0], amp=0.14)

# 5. Bob reacts 🚀 (11.45s), types quickly, sends (12.62s) -> Alice receives (12.90s)
add_click(11.45, amp=0.16)
t = 11.65
step = 0
while t < 12.50:
    add_keystroke(t, 1.05 + (step % 4) * 0.03)
    t += 0.062
    step += 1
add_click(12.62, amp=0.22)
add_chime(12.90, [659.25, 987.77], amp=0.14)

# 6. End-screen keynote chord swell (14.6s -> 19.5s)
for freq, amp in [(130.81, 0.08), (196.00, 0.06), (261.63, 0.055), (329.63, 0.045), (392.00, 0.035)]:
    add_tone(14.6, 5.2, freq, freq, amp, decay=1.4)

# Soft ticks as metric cards pop in
for delay in [0.35, 0.50, 0.65, 0.80, 0.95, 1.10]:
    add_tone(14.5 + delay, 0.04, 880.0, 1174.0, 0.045, decay=9.0)

if len(sys.argv) < 2:
    raise SystemExit(f"Usage: {sys.argv[0]} <output.wav>")
out_path = sys.argv[1]
with wave.open(out_path, "wb") as wf:
    wf.setnchannels(2)
    wf.setsampwidth(2)
    wf.setframerate(SR)
    frames = bytearray()
    for s in buf:
        v = max(-0.95, min(0.95, s))
        iv = int(v * 32767.0)
        frames += struct.pack("<hh", iv, iv)
    wf.writeframes(frames)

print(f"[ok] Synthesized subtle promo audio track -> {out_path}")
