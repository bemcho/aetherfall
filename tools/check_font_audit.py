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
HOME_READY = re.compile(r"(?:\S+\s+INFO\s+aetherfall::home:\s+)?Home ready")
MATCH_READY = re.compile(r"(?:\S+\s+INFO\s+gt_playtest::plugin:\s+)?Game ready")
# The largest fields are 64-bit integers, which need at most 20 digits.
DECIMAL = r"(?:0|[1-9][0-9]{0,19})"
ENTITY = rf"{DECIMAL}v{DECIMAL}"
RUN_POSITION = rf" entity={ENTITY} line={DECIMAL} run={DECIMAL} "
BUNDLED = re.compile(RUN_POSITION + rf'face="([^"]+)" weight=({DECIMAL}) index=({DECIMAL})')
FALLBACK = re.compile(RUN_POSITION + rf"face=unknown-fallback blob=({DECIMAL}) index=({DECIMAL})")


def summarize(log, *, retained=False, home=False, home_strict=False):
    home = home or home_strict
    bundled = Counter()
    fallbacks = Counter()
    malformed = 0
    read_error = None
    home_ready = match_ready = False
    try:
        with log.open(encoding="utf-8", errors="replace") as lines:
            for line in lines:
                line = ANSI_COLOR.sub("", line.rstrip("\n"))
                if home:
                    # Match logs readiness on entry, before Last audits its shaped text.
                    if MATCH_READY.fullmatch(line):
                        match_ready = True
                        break
                    if HOME_READY.fullmatch(line):
                        home_ready = True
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

    boundary_error = None
    if home and not read_error:
        if not match_ready:
            boundary_error = "Missing first Game ready boundary"
        elif not home_ready:
            boundary_error = "Missing Home ready before first Game ready boundary"
    if home and (boundary_error or read_error):
        bundled.clear()
        fallbacks.clear()
        malformed = 0

    # Retained examples require Match HUD roles. Both Home modes report all four roles.
    required = {face for face, role in BUNDLED_FACES.items() if not retained or role in RETAINED_ROLES}
    missing = required - bundled.keys()
    unexpected = bundled.keys() - BUNDLED_FACES.keys()
    coverage = "incomplete" if missing else "complete"
    fallback = "observed" if fallbacks else "none-observed"
    if not bundled and not fallbacks:
        coverage = "absent"
        fallback = "unassessed"

    title = "Rock City startup" if home else "Retained example" if retained else "Skeleton"
    report = [
        f"{title} font audit coverage={coverage} fallback={fallback}",
        f"Source {log}",
    ]
    if home:
        report.extend((
            "Scope runs from process startup up to the first Game ready marker.",
            "Counts are cumulative across startup and preview activity. The runtime logs each "
            "entity, line, run, font blob and face index combination once per process.",
        ))
    if read_error:
        report.append(f"Cannot read game.log ({read_error})")
    elif boundary_error:
        report.append(f"{boundary_error} in game.log. Home evidence could not be established.")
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
    failed = bool(
        (missing and (home_strict or not home)) or coverage == "absent"
        or fallbacks or unexpected or malformed or read_error or boundary_error
    )
    return "\n".join(report) + "\n", failed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game_log", type=Path)
    parser.add_argument("--report", type=Path, help="also write the summary to this file")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--retained", action="store_true",
        help="require body and mono for a retained launch example (default: all four skeleton roles)",
    )
    mode.add_argument(
        "--home", action="store_true",
        help="report ordinary Rock City startup through the pre-battle previews; allow missing roles",
    )
    mode.add_argument(
        "--home-strict", action="store_true",
        help="require all four roles before the first Game ready marker in the full Rock City walk",
    )
    args = parser.parse_args()

    report, failed = summarize(
        args.game_log, retained=args.retained, home=args.home, home_strict=args.home_strict,
    )
    print(report, end="")
    if args.report:
        try:
            args.report.write_text(report, encoding="utf-8")
        except OSError as error:
            parser.exit(1, f"Cannot write font audit report {args.report} ({error.strerror})\n")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
