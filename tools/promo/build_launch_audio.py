#!/usr/bin/env python3
"""Build a single, continuous, UNCUT 28.50s audio master from Google Lyria 3.5.

ZERO splices, ZERO loops: extracts one unbroken 28.50s musical run from lyria_score.mp3
(31.00s -> 59.50s) that drives cleanly through the cold-start race, showcase, and live DM,
peaks naturally at 22.00s (53.0s in source) right as the metrics land, and resolves into
Lyria's own unbroken 6.50-second resonant chord tail (22.00s -> 28.50s).
"""

import os
import subprocess
import sys


def main() -> None:
    scratch = sys.argv[1]
    mp3_path = os.path.join(scratch, "treg_assets", "lyria_score.mp3")
    master_wav = os.path.join(scratch, "lyria_master_28_5s.wav")

    # Single unbroken 28.50s slice (31.00s -> 59.50s), gentle 0.25s fade-in, clean 0.8s tail fade, -14 LUFS
    subprocess.run([
        "ffmpeg", "-y", "-v", "error",
        "-ss", "31.000", "-t", "28.500",
        "-i", mp3_path,
        "-af", "afade=t=in:st=0:d=0.25,afade=t=out:st=27.70:d=0.80,loudnorm=I=-14:TP=-1.0:LRA=10",
        "-ar", "48000", "-ac", "2",
        master_wav,
    ], check=True)
    print(f"[ok] Mastered continuous uncut 28.50s Lyria 3.5 audio -> {master_wav}")


if __name__ == "__main__":
    main()
