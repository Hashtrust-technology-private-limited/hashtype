#!/usr/bin/env python3
"""Generates Hashtype's sounds. Run: python3 src-tauri/sounds/generate.py

Every sound is synthesised here from sine waves, so nothing is sampled or licensed from
anyone else, and the results are covered by the project's MIT license. There are three
sets with the same eight moments, so people can pick the one they like in Settings:

  soft   pure, rounded tones
  wood   short, marimba-like notes
  glass  light, bell-like notes

Needs only the Python standard library.
"""
import math
import struct
import wave
from pathlib import Path

RATE = 44_100
OUT = Path(__file__).parent


def silence(seconds):
    return [0.0] * int(RATE * seconds)


def envelope(n, attack, decay):
    """Quick fade in, exponential fade out, and a last short fade so it never clicks."""
    a = max(1, int(RATE * attack))
    tail = max(1, int(RATE * 0.004))
    out = []
    for i in range(n):
        up = min(1.0, i / a)
        down = math.exp(-i / (RATE * decay))
        end = min(1.0, (n - i) / tail)
        out.append(up * down * end)
    return out


def note(freq, seconds, timbre, level=1.0, glide_to=None):
    """One note. `glide_to` slides the pitch, for the rising and falling ticks."""
    n = int(RATE * seconds)
    partials, attack, decay = TIMBRES[timbre]
    env = envelope(n, attack, decay * seconds)
    phase = [0.0] * len(partials)
    out = []
    for i in range(n):
        t = i / max(1, n - 1)
        f = freq if glide_to is None else freq + (glide_to - freq) * t
        s = 0.0
        for k, (ratio, amp, fade) in enumerate(partials):
            phase[k] += 2 * math.pi * f * ratio / RATE
            # Higher partials die away faster, which is what makes a note sound struck.
            s += amp * math.exp(-fade * i / RATE) * math.sin(phase[k])
        out.append(level * env[i] * s)
    return out


# timbre: (partials as (frequency ratio, loudness, extra fade per second), attack s, decay as a share of length)
TIMBRES = {
    "soft": ([(1, 1.0, 0), (2, 0.12, 8)], 0.008, 0.45),
    "wood": ([(1, 1.0, 0), (4, 0.35, 40), (10, 0.08, 90)], 0.002, 0.28),
    "glass": ([(1, 1.0, 0), (2.76, 0.4, 14), (5.4, 0.18, 30)], 0.001, 0.38),
}
# Each set sits in its own register so the three are easy to tell apart.
OCTAVE = {"soft": 1.0, "wood": 1.0, "glass": 2.0}


def mix(*parts):
    """Plays parts one after another."""
    out = []
    for p in parts:
        out.extend(p)
    return out


def layer(a, b, offset_seconds):
    """Plays b over a, starting a little later."""
    off = int(RATE * offset_seconds)
    out = a + [0.0] * max(0, off + len(b) - len(a))
    for i, s in enumerate(b):
        out[off + i] += s
    return out


def build(timbre):
    o = OCTAVE[timbre]
    n = lambda f, s, level=1.0, glide_to=None: note(f * o, s, timbre, level, None if glide_to is None else glide_to * o)
    chime = layer(layer(n(523.25, 0.9, 0.8), n(659.25, 0.8, 0.7), 0.11), n(783.99, 0.7, 0.7), 0.22)
    return {
        # name: (samples, peak loudness 0..1)
        "start": (n(520, 0.07, glide_to=780), 0.45),
        "stop": (n(780, 0.07, glide_to=520), 0.45),
        "typed": (n(1200, 0.03), 0.16),
        "todo": (mix(n(659.25, 0.09), n(880.0, 0.14)), 0.45),
        "learning": (layer(n(392.0, 0.28), n(196.0, 0.28, 0.5), 0.0), 0.45),
        "ticked": (layer(n(1760, 0.02), n(880, 0.05, 0.7), 0.012), 0.38),
        "error": (mix(n(220, 0.07), silence(0.05), n(196, 0.08)), 0.42),
        "reminder": (chime, 0.5),
    }


def write(path, samples, peak):
    top = max(abs(s) for s in samples) or 1.0
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(RATE)
        w.writeframes(b"".join(struct.pack("<h", int(s / top * peak * 32767)) for s in samples))


if __name__ == "__main__":
    for timbre in TIMBRES:
        folder = OUT / timbre
        folder.mkdir(exist_ok=True)
        for name, (samples, peak) in build(timbre).items():
            write(folder / f"{name}.wav", samples, peak)
            print(f"{timbre}/{name}.wav  {len(samples) / RATE:.2f}s")
