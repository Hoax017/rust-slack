#!/usr/bin/env python3
"""Build a single, continuous, UNCUT 25.50s modern orchestral master from Google Lyria 3.5.

ZERO splices, ZERO loops: extracts one unbroken 25.50s orchestral movement from
lyria_orchestral.mp3 (103.50s -> 129.00s):
  0.0s -  5.0s (103.5s - 108.5s): Crisp chamber strings building into the cold-start reveal
  5.0s         (108.5s)         : Full orchestral swell right on the cut into 120fps flick scrolling
  5.0s - 13.0s (108.5s - 116.5s): Driving modern strings through scrolling + live DM
 13.5s - 18.5s (117.0s - 122.0s): Intimate piano & strings as Neevash & Deven message live
 19.0s - 25.5s (122.5s - 129.0s): Warm resolving chord & natural concert-hall decay tail
"""

import os
import subprocess
import sys


def main() -> None:
    scratch = sys.argv[1]
    mp3_path = os.path.join(scratch, "treg_assets", "lyria_orchestral.mp3")
    master_wav = os.path.join(scratch, "lyria_master_25_5s.wav")

    subprocess.run([
        "ffmpeg", "-y", "-v", "error",
        "-ss", "103.500", "-t", "25.500",
        "-i", mp3_path,
        "-af", "afade=t=in:st=0:d=0.18,afade=t=out:st=24.80:d=0.70,loudnorm=I=-14:TP=-1.0:LRA=11",
        "-ar", "48000", "-ac", "2",
        master_wav,
    ], check=True)
    print(f"[ok] Mastered continuous uncut 25.50s orchestral score -> {master_wav}")


if __name__ == "__main__":
    main()
