#!/usr/bin/env python3
"""Build a single, continuous, UNCUT 25.50s audio master from Google Lyria 3.5.

ZERO splices, ZERO loops: extracts one unbroken 25.50s musical run from lyria_score.mp3
(34.00s -> 59.50s) so the peak climax hit lands naturally at 19.00s (53.0s in source) right
as all 6 metric cards snap into place, followed by Lyria's unbroken 6.50-second resonant tail.
"""

import os
import subprocess
import sys


def main() -> None:
    scratch = sys.argv[1]
    mp3_path = os.path.join(scratch, "treg_assets", "lyria_score.mp3")
    master_wav = os.path.join(scratch, "lyria_master_25_5s.wav")

    subprocess.run([
        "ffmpeg", "-y", "-v", "error",
        "-ss", "34.000", "-t", "25.500",
        "-i", mp3_path,
        "-af", "afade=t=in:st=0:d=0.20,afade=t=out:st=24.70:d=0.80,loudnorm=I=-14:TP=-1.0:LRA=10",
        "-ar", "48000", "-ac", "2",
        master_wav,
    ], check=True)
    print(f"[ok] Mastered continuous uncut 25.50s Lyria 3.5 audio -> {master_wav}")


if __name__ == "__main__":
    main()
