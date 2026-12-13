"""Summarize shaped font runs from the skeleton walk's game.log."""

import argparse
from collections import Counter
from pathlib import Path
import re


# The skeleton opens Settings, which exercises all four UiTheme faces.
# font_audit.rs identifies these bundled files at face index zero.
SKELETON_FACES = {
    ("Space Grotesk", 600, 0): "heading",
    ("Inter", 400, 0): "body",
    ("Inter", 500, 0): "body-medium",
    ("IBM Plex Mono", 500, 0): "mono",
}
ANSI_COLOR = re.compile(r"\x1b\[[0-9;]*m")
RUN_POSITION = r"entity=\S+ line=[0-9]+ run=[0-9]+ "
BUNDLED = re.compile(RUN_POSITION + r'face="([^"]+)" weight=([0-9]+) index=([0-9]+)')
FALLBACK = re.compile(RUN_POSITION + r"face=unknown-fallback blob=([0-9]+) index=([0-9]+)")


def summarize(log):
    bundled = Counter()
    fallbacks = Counter()
    malformed = 0
    read_error = None
    try:
        with log.open(encoding="utf-8", errors="replace") as lines:
            for line in lines:
                _, marker, record = ANSI_COLOR.sub("", line).partition("Font audit run ")
                if not marker:
                    continue
                record = record.strip()
                if match := BUNDLED.fullmatch(record):
                    family, weight, index = match.groups()
                    bundled[family, int(weight), int(index)] += 1
                elif match := FALLBACK.fullmatch(record):
                    blob, index = map(int, match.groups())
                    fallbacks[blob, index] += 1
                else:
                    malformed += 1
    except OSError as error:
        read_error = error.strerror

    missing = SKELETON_FACES.keys() - bundled.keys()
    unexpected = bundled.keys() - SKELETON_FACES.keys()
    coverage = "incomplete" if missing else "complete"
    fallback = "observed" if fallbacks else "none-observed"
    if not bundled and not fallbacks:
        coverage = "absent"
        fallback = "unassessed"

    report = [
        f"Skeleton font audit coverage={coverage} fallback={fallback}",
        f"Source {log}",
    ]
    if read_error:
        report.append(f"Cannot read game.log ({read_error})")
    elif coverage == "absent":
        report.append("No shaped-run evidence in game.log")

    for (family, weight, index), role in SKELETON_FACES.items():
        runs = bundled[family, weight, index]
        status = "OBSERVED" if runs else "MISSING"
        report.append(f'{status} {role} face="{family}" weight={weight} index={index} runs={runs}')
    for family, weight, index in sorted(unexpected):
        runs = bundled[family, weight, index]
        report.append(f'UNEXPECTED face="{family}" weight={weight} index={index} runs={runs}')
    for (blob, index), runs in sorted(fallbacks.items()):
        report.append(f"FALLBACK face=unknown-fallback blob={blob} index={index} runs={runs}")
    if malformed:
        report.append(f"MALFORMED audit records={malformed}")

    report.append("Board 11 font evidence remains pending from its own walks.")
    failed = bool(missing or fallbacks or unexpected or malformed or read_error)
    return "\n".join(report) + "\n", failed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game_log", type=Path)
    parser.add_argument("--report", type=Path, help="also write the summary to this file")
    args = parser.parse_args()

    report, failed = summarize(args.game_log)
    print(report, end="")
    if args.report:
        try:
            args.report.write_text(report, encoding="utf-8")
        except OSError as error:
            parser.exit(1, f"Cannot write font audit report {args.report} ({error.strerror})\n")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
