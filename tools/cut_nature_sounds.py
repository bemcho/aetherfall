#!/usr/bin/env python3
"""Cut the approved excerpts. Requires ffmpeg with libvorbis, numpy and Pillow."""

import argparse
import json
from pathlib import Path
import re
import subprocess

import numpy as np
from PIL import Image, ImageDraw

RATE = 48_000
TITLES = {
    "field-cricket": "Field cricket",
    "tree-cricket-isolated": "Italian tree cricket, clear",
    "tree-cricket-slow": "Italian tree cricket, slower",
    "bush-cricket": "Great green bush-cricket (BioAcoustica 597 7 Tettigonia viridissima 003r5)",
    "scops-owl": "Scops owl",
    "nightjar": "Nightjar",
    "nightingale": "Nightingale",
    "marsh-frog": "Marsh frog",
    "blackbird": "Blackbird",
    "blackcap": "Blackcap",
    "chaffinch": "Chaffinch",
    "collared-dove": "Collared dove",
    "swallow": "Barn swallow",
    "swifts": "Swifts",
    "honeybee": "Honeybee (BioAcoustica 898 4 Apis mellifera (Honey Bee) 78)",
    "cicada-orni": "Cicada, one animal",
    "cicada-provence": "Cicada, Provence",
    "cicada-group-ithaca": "Many cicadas, Ithaca",
    "brook": "Gentle brook",
    "waterfall-small": "Small waterfall on rock",
}


def recordings(folder):
    sources = json.loads((folder / "SOURCES.json").read_text())["taken"]
    clips = json.loads((folder / "CLIPS.json").read_text())
    for name in TITLES:
        info = next(s for s in sources if s["name"] == name)
        clip = next(c for c in clips if c["name"] == name)
        path = folder / "raw" / info["file"]
        if path.stem != name or path.stat().st_size != info["bytes"]:
            raise ValueError(f"Unexpected recording for {name}")
        yield info, clip, path


def ffmpeg(*args, samples=None):
    return subprocess.run(
        ["ffmpeg", "-nostdin", "-hide_banner", "-threads", "1",
         "-filter_threads", "1", *args],
        input=samples, capture_output=True, check=True,
    )


def excerpt(path, clip):
    result = ffmpeg("-i", path, "-ss", str(clip["start_s"]), "-t", str(clip["length_s"]),
                    "-ac", "1", "-ar", str(RATE), "-f", "f32le", "-")
    return np.frombuffer(result.stdout, dtype="<f4")[:round(clip["length_s"] * RATE)]


def plot(sheet, row, name, samples, cuts):
    # One column per 20 ms, up to 16 kHz.
    count = len(samples) // 960
    frames = samples[:count * 960].reshape(count, 960) * np.hanning(960)
    spectrum = np.abs(np.fft.rfft(frames))[:, :320]
    db = 20 * np.log10(spectrum / spectrum.max() + 1e-8)
    pixels = np.clip((db + 68) * 4, 0, 255).astype("uint8")
    top = row * 116
    sheet.paste(Image.fromarray(pixels.T[::-1]).resize((count, 88)), (155, top))
    draw = ImageDraw.Draw(sheet)
    draw.text((5, top + 32), name, fill="white")
    for sec in range(1 + count // 50):
        x = 155 + sec * 50
        draw.text((x, top + 90), str(sec), fill="white")
        draw.line((x, top + 85, x, top + 89), fill="white")
    for i, (start, end) in enumerate(cuts):
        a, b = 155 + start // 960, 155 + end // 960
        y = top + (i % 3) * 5
        draw.rectangle((a, y, b, y + 75), outline=("#68ffd7", "#ffd363", "#ff8fc6")[i % 3])


# Phrase boundaries in seconds from the start of each listening excerpt.
PHRASES = {
    "field-cricket": [(0.4, 4.1), (4.2, 8), (8.2, 12.1), (12.2, 16.4), (16.5, 21.3)],
    "tree-cricket-isolated": [(0.7, 4.3), (4.4, 8), (9, 12.6), (12.7, 16.5), (16.6, 20.1)],
    "tree-cricket-slow": [(0.3, 3.9), (4.4, 7.6), (8.2, 12.4), (12.45, 16.6), (16.7, 21.6)],
    "bush-cricket": [(0.9, 4.3), (4.4, 8.2), (8.25, 12.6), (12.7, 16.6), (16.7, 21.5)],
    "scops-owl": [(2, 3.8), (5, 6.9), (10.7, 12.6), (13.7, 15.6), (17, 18.8), (19.8, 21.9)],
    "nightjar": [(0.4, 5.3), (5.5, 10.9), (11.4, 17.1)],
    "nightingale": [(0.6, 3.6), (5, 8.4), (9.45, 12.85), (13.5, 16.9)],
    "marsh-frog": [(2.6, 5.7), (6.2, 9.6), (11, 14.7), (14.8, 17.4), (17.5, 21.95)],
    "blackbird": [(0.6, 4.8), (7.1, 10.8), (13.4, 17.7)],
    "blackcap": [(0.05, 2.8), (2.9, 7.4), (13.35, 19.1)],
    "chaffinch": [(2, 5.5), (7.2, 10.3), (11.3, 14.2), (15.1, 18.5)],
    "collared-dove": [(0, 3.08)],
    "swallow": [(1.2, 5.5), (5.7, 8.95), (9.1, 13.1), (13.2, 17.8)],
    "swifts": [(1.6, 5.3), (5.5, 7.3), (7.35, 12.6), (14.6, 18.4), (18.45, 21.98)],
    "honeybee": [(11.4, 13), (13.35, 14.95), (15.3, 16.9)],
    "cicada-orni": [(0.4, 6.05)],
    "cicada-provence": [(0.5, 6), (8.3, 13.8), (15.2, 20.7)],
    "cicada-group-ithaca": [(0.1, 5.6), (6.8, 12.3), (15.3, 20.8)],
}


def cuts_for(name, samples):
    if name not in TITLES:
        raise ValueError(f"Unapproved recording: {name}")
    if name in ("brook", "waterfall-small"):
        if len(samples) < 22 * RATE:
            raise ValueError(f"Short water excerpt: {name}")
        # The two-second crossfade must never play the same source samples twice.
        return [(0, 11 * RATE), (11 * RATE, 22 * RATE)]

    # Minimise energy over the fades within 100 ms of the chosen gap.
    energy = np.r_[0, np.cumsum(np.square(samples, dtype=np.float64))]

    def quiet(t, width):
        lo = max(0, round(t * RATE) - RATE // 10)
        hi = min(len(samples) - width, round(t * RATE) + RATE // 10)
        a = np.arange(lo, hi + 1)
        cost = energy[a + width] - energy[a]
        return lo + int(np.argmin(cost))

    cuts = []
    for start, end in PHRASES[name]:
        if end * RATE > len(samples):
            raise ValueError(f"Short excerpt: {name}")
        a = quiet(start, RATE // 200)
        b = quiet(end - 0.03, RATE * 3 // 100) + RATE * 3 // 100
        if name == "collared-dove":
            a, b = 0, len(samples)
        cuts.append((a, b))
    return cuts


def fade(samples):
    result = samples.copy()
    attack, release = RATE // 200, RATE * 3 // 100
    result[:attack] *= np.linspace(0, 1, attack)
    result[-release:] *= np.linspace(1, 0, release)
    return result


PCM = ["-f", "f32le", "-ar", str(RATE), "-ac", "1", "-i", "-"]


def level(samples):
    if len(samples) < 3 * RATE:
        return 10 * np.log10(np.mean(samples ** 2))
    result = ffmpeg(*PCM, "-af", "ebur128", "-f", "null", "-", samples=samples.tobytes())
    return float(re.findall(rb"I:\s+(-?[\d.]+) LUFS", result.stderr)[-1])


def encode(samples, path):
    samples = fade(samples)
    samples *= 10 ** ((-23 - level(samples)) / 20)
    # Check after lossy coding too. Vorbis can change peaks and the level.
    for _ in range(4):
        ffmpeg(*PCM, "-map_metadata", "-1", "-c:a", "libvorbis", "-b:a", "96k",
               "-bitexact", "-y", path, samples=samples.tobytes())
        decoded = np.frombuffer(ffmpeg("-i", path, "-f", "f32le", "-").stdout, dtype="<f4")
        peak = 20 * np.log10(np.max(np.abs(decoded)))
        loudness = level(decoded)
        if peak <= -3 and (abs(loudness + 23) <= 0.2 or (peak > -3.3 and loudness < -23)):
            print(f"{path.name} {len(samples)/RATE:.3f}s {loudness:.2f} peak {peak:.2f}")
            return
        samples *= 10 ** (min(-3.3 - peak, -23 - loudness) / 20)
    raise ValueError(f"Cannot level {path}")


def credit(source):
    licence = source["licence"]
    if "zero" in licence:
        label, url = "CC0", "https://creativecommons.org/publicdomain/zero/1.0/"
    elif licence == "Public domain":
        label, url = licence, source["page"]
    elif "/by/" in licence:
        version = licence.split("/by/")[1].strip("/")
        label, url = f"CC BY {version}", f"https://creativecommons.org/licenses/by/{version}/"
    else:
        raise ValueError(f"Unknown licence: {licence}")
    return (TITLES[source["name"]], source["author"] or "Natural History Museum, London",
            label, url, source["page"], "cut, made mono, level adjusted, faded")


def append_credits(path, rows):
    """Nature, movement and walking data share a single credits list."""
    old = path.read_text() if path.exists() else "[\n]\n"
    if not old.startswith("[\n") or not old.endswith("\n]\n"):
        raise ValueError("Expected a RON credit list")
    present = set(old.splitlines())
    missing = [row for row in dict.fromkeys(rows) if row not in present]
    if missing:
        path.write_text(old[:-2] + "\n".join(missing) + "\n]\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("listening_test", type=Path)
    parser.add_argument("output", type=Path, help="directory for the Vorbis files")
    parser.add_argument("--sheet", type=Path, required=True)
    parser.add_argument("--credits", type=Path, required=True)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    sheet = Image.new("RGB", (1280, len(TITLES) * 116), "#0d1d30")
    credits = []
    for row, (source, clip, path) in enumerate(recordings(args.listening_test)):
        name = source["name"]
        samples = excerpt(path, clip)
        cuts = cuts_for(name, samples)
        plot(sheet, row, name, samples, cuts)
        for i, (start, end) in enumerate(cuts, 1):
            encode(samples[start:end], args.output / f"{name}-{i}.ogg")
        credits.append("    (" + ", ".join(map(json.dumps, credit(source))) + "),")
    if sum(p.stat().st_size for p in args.output.glob("*.ogg")) > 6_000_000:
        raise ValueError("Clips exceed 6 MB")
    sheet.save(args.sheet)
    append_credits(args.credits, credits)


if __name__ == "__main__":
    main()
