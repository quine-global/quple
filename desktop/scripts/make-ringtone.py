#!/usr/bin/env python3
"""Writes Quple's ringtone, desktop/src/ringtone.wav: a rising marimba-like
arpeggio played twice, then a pause, as one 3-second loop. The Mac app
plays it in a loop natively (src-tauri/src/ring.rs); the Linux app's
webview plays the same file (src/app.js).

    python3 desktop/scripts/make-ringtone.py

Only the standard library, so it runs anywhere."""

import math
import os
import struct
import wave

RATE = 22050
LOOP_S = 3.0
# E5 G#5 B5 E6, then the same again.
NOTES = [659.26, 830.61, 987.77, 1318.51]
STEP_S = 0.11
PHRASE_GAP_S = 0.62
NOTE_S = 0.6


def note(freq, t):
    """A struck bar: a fundamental plus its fourth partial (a marimba's
    bright overtone), a 4 ms attack and an exponential decay."""
    attack = min(1.0, t / 0.004)
    body = math.sin(2 * math.pi * freq * t) * math.exp(-t * 6)
    shine = 0.35 * math.sin(2 * math.pi * freq * 3.93 * t) * math.exp(-t * 22)
    return attack * (body + shine)


def main():
    samples = [0.0] * int(RATE * LOOP_S)
    starts = []
    for phrase in range(2):
        for i, freq in enumerate(NOTES):
            starts.append((phrase * PHRASE_GAP_S + i * STEP_S, freq))
    for start, freq in starts:
        first = int(start * RATE)
        for n in range(int(NOTE_S * RATE)):
            if first + n < len(samples):
                samples[first + n] += note(freq, n / RATE)

    peak = max(abs(s) for s in samples)
    scale = 0.85 * 32767 / peak
    frames = b"".join(struct.pack("<h", int(s * scale)) for s in samples)

    out = os.path.join(os.path.dirname(__file__), "..", "src", "ringtone.wav")
    with wave.open(out, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(frames)
    print(f"wrote {os.path.normpath(out)}")


if __name__ == "__main__":
    main()
