"""Summarize shaped font runs from a retained game.log."""

import argparse
from collections import Counter
from pathlib import Path
import re


# font_audit.rs identifies these bundled files at face index zero.
BUNDLED_FACES = {
    ("Space Grotesk", 600, 0): "heading",
    ("Inter", 400, 0): "body",
    ("Inter", 500, 0): "body-medium",
    ("IBM Plex Mono", 500, 0): "mono",
}
RETAINED_ROLES = {"body", "mono"}
ANSI_COLOR = re.compile(r"\x1b\[[0-9;]*m")
RUN_MARKER = re.compile(r"\bFont audit run\b")
# The largest fields are 64-bit integers, which need at most 20 digits.
DECIMAL = r"(?:0|[1-9][0-9]{0,19})"
ENTITY = rf"(?:{DECIMAL}v{DECIMAL}|PLACEHOLDER)"
RUN_POSITION = rf" entity={ENTITY} line={DECIMAL} run={DECIMAL} "
BUNDLED = re.compile(RUN_POSITION + rf'face="([^"]+)" weight=({DECIMAL}) index=({DECIMAL})')
FALLBACK = re.compile(RUN_POSITION + rf"face=unknown-fallback blob=({DECIMAL}) index=({DECIMAL})")


def summarize(log, *, retained=False):
    bundled = Counter()
    fallbacks = Counter()
    malformed = 0
    read_error = None
    try:
        with log.open(encoding="utf-8", errors="replace") as lines:
            for line in lines:
                line = ANSI_COLOR.sub("", line.rstrip("\n"))
                marker = RUN_MARKER.search(line)
                if marker is None:
                    continue
                record = line[marker.end():]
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

    # The skeleton opens Settings. The examples only need fonts used by the Match HUD.
    required = {face for face, role in BUNDLED_FACES.items() if not retained or role in RETAINED_ROLES}
    missing = required - bundled.keys()
    unexpected = bundled.keys() - BUNDLED_FACES.keys()
    coverage = "incomplete" if missing else "complete"
    fallback = "observed" if fallbacks else "none-observed"
    if not bundled and not fallbacks:
        coverage = "absent"
        fallback = "unassessed"

    title = "Retained example" if retained else "Skeleton"
    report = [
        f"{title} font audit coverage={coverage} fallback={fallback}",
        f"Source {log}",
    ]
    if read_error:
        report.append(f"Cannot read game.log ({read_error})")
    elif coverage == "absent":
        report.append("No shaped-run evidence in game.log")

    for face, role in BUNDLED_FACES.items():
        runs = bundled[face]
        if not runs and face not in required:
            continue
        family, weight, index = face
        status = "OBSERVED" if runs else "MISSING"
        report.append(f'{status} {role} face="{family}" weight={weight} index={index} runs={runs}')
    for family, weight, index in sorted(unexpected):
        runs = bundled[family, weight, index]
        report.append(f'UNEXPECTED face="{family}" weight={weight} index={index} runs={runs}')
    for (blob, index), runs in sorted(fallbacks.items()):
        report.append(f"FALLBACK face=unknown-fallback blob={blob} index={index} runs={runs}")
    if malformed:
        report.append(f"MALFORMED audit records={malformed}")

    if not retained:
        report.append("Board 11 font evidence remains pending from its own walks.")
    failed = bool(missing or fallbacks or unexpected or malformed or read_error)
    return "\n".join(report) + "\n", failed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game_log", type=Path)
    parser.add_argument("--report", type=Path, help="also write the summary to this file")
    parser.add_argument(
        "--retained", action="store_true",
        help="require body and mono for a retained launch example (default: all four skeleton roles)",
    )
    args = parser.parse_args()

    report, failed = summarize(args.game_log, retained=args.retained)
    print(report, end="")
    if args.report:
        try:
            args.report.write_text(report, encoding="utf-8")
        except OSError as error:
            parser.exit(1, f"Cannot write font audit report {args.report} ({error.strerror})\n")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
