#!/usr/bin/env python3
"""Cut Rock City footfalls from the local listening test. No network access."""
import argparse
import hashlib
import json
from pathlib import Path
import re

import numpy as np

from cut_nature_sounds import PCM, RATE, excerpt, ffmpeg

# LISTEN.html order. Start times are milliseconds within the heard excerpt.
# Stop before the next strike. Short tails receive silence after the fade.
# Number, group, source, title, starts, maximum material length in ms.
TAKES = [
    (22, "paving", "stone-boots", "Stone, boots",
     [99, 696, 1259, 1810, 2399, 3017], 450),
    (23, "stairs", "stone-stairs", "Stone stairs, shoes",
     [3773, 16653, 17245, 17948, 18949, 20108, 20694, 21290], 420),
    (24, "gravel", "gravel-boots", "Gravel, boots",
     [103, 863, 1564, 2233], 430),
    (25, "gravel", "gravel-outdoor", "Gravel, outdoors", [4254, 18835], 380),
    (26, "gravel", "gravel-studio", "Gravel, studio", [2423, 14604], 375),
    (27, "earth", "dirt-outdoor", "Dirt, outdoors", [950, 12030, 13901, 15449], 350),
    (28, "earth", "hard-dirt", "Hard dirt at night", [10266, 11844, 20634, 21079], 305),
    (30, "grass", "grass", "Grass, boots", [108, 808, 1496, 2280, 3060, 3801], 460),
    (31, "planks", "planks", "Planks, boots", [102, 537, 937, 1401, 1827, 2263], 335),
]
# Hash the actual listening-test sources, including the Freesound MP3 previews.
SOURCE_HASHES = {
    22: "62a89ab50b329495d917a553846795f967c76391aaed5a28419781adcd41efdf",
    23: "0a1291ca97d6c63ea00777d20e27ff39cd48093c6a3a0da74dc47b21b9a56bf0",
    24: "085013ce436bc00838d28cf18bc90ac797c65db2aa49869f728c7dd10f3ded17",
    25: "9de533d2e1c5276cb24efc50b8f985c658de312c94a0da12968f233adf6730fd",
    26: "44237b5bb27a5e5690acb8b816a0a737d51cf6cdc47adcedcf27e3b1499c88f3",
    27: "b9137a29bb95cc2a71e35d5a54685689d57407deab08c2073acf0bb45dbb3112",
    28: "61f8caca058186e5f5a56bb949d1452452f132141a846d1c1a56cf189e1743ec",
    30: "13657d6ebcce7616163ff2aae46c8f55bf337ea92e7ce8f1d710a5b2c4a96f36",
    31: "f85c345b33d91da886f6c118d1c0c080c39b074c0ac053bcce58f46a6e407e86",
}
MS = RATE // 1000
FRAMES = 460 * MS
TARGET = -31.0
CC0 = "https://creativecommons.org/publicdomain/zero/1.0/"
BY = "https://creativecommons.org/licenses/by/4.0/"
EDITS = "single contacts cut, mixed to mono, high-pass filtered, faded, level adjusted and encoded to Vorbis"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def sources(folder):
    info = {s["name"]: s for s in json.loads((folder / "SOURCES.json").read_text())["taken"]}
    clips = {c["name"]: c for c in json.loads((folder / "CLIPS.json").read_text())}
    page = (folder / "LISTEN.html").read_text()
    for number, group, key, title, starts, length in TAKES:
        name = "step-" + key
        source, clip = info[name], clips[name]
        path = folder / "raw" / source["file"]
        block = page.partition(f'id="n{number}">')[2].partition("</li>")[0]
        if not block.startswith(f"{number}. {title} ") or source["page"] not in block:
            raise ValueError(f"Listening page mismatch at {number}")
        if path.parent != folder / "raw" or path.stem != name or path.stat().st_size != source["bytes"]:
            raise ValueError(f"Wrong source for {name}")
        if sha(path) != SOURCE_HASHES[number] or clip["start_s"] != 0:
            raise ValueError(f"Unverified source or window for {name}")
        licence = source["licence"]
        if licence in ("CC0", "creativecommons.org/publicdomain/zero/1.0"):
            rights = ("CC0", CC0)
        elif licence == "creativecommons.org/licenses/by/4.0":
            rights = ("CC BY 4.0", BY)
        else:
            raise ValueError(f"Unknown licence for {name}")
        if not source["author"] or source["author"] not in block:
            raise ValueError(f"Missing credit for {name}")
        credit = (title, source["author"], *rights, source["page"], EDITS)
        yield number, group, starts, length, path, clip, credit


def cut(samples, start_ms, length_ms):
    start = start_ms * MS
    stop = min(start + length_ms * MS, len(samples))
    if start < 0 or not 200 * MS <= stop - start <= FRAMES:
        raise ValueError("Contact missing or outside listening window")
    x = samples[start:stop].copy()
    # Keep the attack. Longer tapers at the tail suppress room noise and scuffs.
    x[:MS] *= np.linspace(0, 1, MS)
    tail = min(100 * MS, len(x) // 3)
    x[-tail:] *= np.linspace(1, 0, tail) ** 2
    return np.pad(x, (0, FRAMES - len(x))), stop


def loudness(samples):
    result = ffmpeg(*PCM, "-af", "ebur128=peak=true", "-f", "null", "-",
                    samples=samples.tobytes())
    integrated = re.findall(rb"I:\s+(-?[\d.]+) LUFS", result.stderr)
    peak = re.findall(rb"Peak:\s+(-?[\d.]+) dBFS", result.stderr)
    return float(integrated[-1]), float(peak[-1])


def onset_ms(samples):
    frames = samples[:len(samples) // MS * MS].reshape(-1, MS)
    power = np.mean(frames ** 2, axis=1)
    if not np.isfinite(power).all() or power.max() <= 0:
        raise ValueError("Invalid or silent contact")
    return int(np.flatnonzero(power >= power.max() * .01)[0])


def measure(path):
    audio = ffmpeg("-i", path, "-f", "f32le", "-")
    samples = np.frombuffer(audio.stdout, dtype="<f4")
    level, peak = loudness(samples)
    return dict(lufs=level, true_peak_db=peak, attack_ms=onset_ms(samples),
                frames=len(samples), sha256=sha(path))


def encode(path, samples):
    level, _ = loudness(samples)
    gain = TARGET - level
    for _ in range(3):
        data = (samples * 10 ** (gain / 20)).astype("<f4")
        ffmpeg(*PCM, "-map_metadata", "-1", "-c:a", "libvorbis", "-q:a", "6",
               "-bitexact", "-y", path, samples=data.tobytes())
        stats = measure(path)
        if abs(stats["lufs"] - TARGET) <= .3:
            return stats
        gain += TARGET - stats["lufs"]
    raise ValueError(f"Cannot level {path}")


def append_credits(path, rows):
    # This file also contains the nature and walking credits.
    old = path.read_text()
    if not old.endswith("\n]\n"):
        raise ValueError("Expected the existing RON credit list")
    missing = [row for row in rows if row not in old.splitlines()]
    if missing:
        path.write_text(old[:-2] + "\n".join(missing) + "\n]\n")


def build(folder, output, credits, report):
    output.mkdir(parents=True, exist_ok=True)
    records, rows, counts = [], [], {}
    for number, group, starts, length, path, clip, credit in sources(folder):
        source_hash = sha(path)
        audio = excerpt(path, clip)
        # Filter the entire approved window once to avoid startup transients per take.
        filtered = ffmpeg(*PCM, "-af", "highpass=f=55", "-f", "f32le", "-", samples=audio.tobytes())
        samples = np.frombuffer(filtered.stdout, dtype="<f4")[:len(audio)]
        rows.append("    (" + ", ".join(map(json.dumps, credit)) + "),")
        for start in starts:
            counts[group] = counts.get(group, 0) + 1
            file = output / f"{group}-{counts[group]}.ogg"
            contact, stop = cut(samples, start, length)
            stats = encode(file, contact)
            print(file.name, stats["lufs"], stats["true_peak_db"], stats["attack_ms"], flush=True)
            records.append(dict(file=file.name, number=number, source=path.name,
                                source_sha256=source_hash, window_start_s=clip["start_s"],
                                window_length_s=clip["length_s"], start_ms=start,
                                end_ms=stop // MS, **stats))
    report.write_text(json.dumps(records, indent=2) + "\n")
    if max(r["lufs"] for r in records) - min(r["lufs"] for r in records) > 1.5:
        raise ValueError("Loudness spread exceeds 1.5 LU")
    if len({r["sha256"] for r in records}) != len(records):
        raise ValueError("Repeated encoded contact")
    for row in records:
        if row["attack_ms"] > 5 or row["true_peak_db"] > -3 or not .4 <= row["frames"] / RATE <= .7:
            raise ValueError(f"Attack, peak or duration outside limits in {row['file']}")
    if credits is not None:
        append_credits(credits, rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("listening_test", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--credits", type=Path, help="append missing rows to the existing credits.ron")
    parser.add_argument("--report", type=Path, required=True)
    args = parser.parse_args()
    build(args.listening_test, args.output, args.credits, args.report)
