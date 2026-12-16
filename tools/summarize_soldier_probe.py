#!/usr/bin/env python3
"""Summarize one M3R soldier-probe window without selecting a tier or capacity.

Frame measurements are checked inside the window. CSV structure, companion
trace join keys, probe ages, and process-wide VRAM samples are checked outside
it too.
"""

import csv
import math
from pathlib import Path
import re
import sys
from types import SimpleNamespace

EXIT_OK = 0
EXIT_INVALID = 2
EXIT_INCOMPLETE = 3
EXIT_OVER_BUDGET = 4

USAGE = "usage: python3 tools/summarize_soldier_probe.py OUT_DIR"
HELP = f"""{USAGE}

Summarize one retained M3R soldier-probe measurement window offline.
  -h, --help  Print this help without reading evidence.

OUT_DIR is one retained walker trial directory, usually
  target/playtest/walk-soldier-<trial>-r<repeat>-o<order>-<batch>
in the kept queue output. The directory name uses hyphens in place of the
trial argument's commas.

A complete summary requires probe.csv, frames.csv, game.log, host.txt and
adapter-matched VRAM samples in vram.csv. Whole-scene draw counts come from
draw-calls.csv when present, or the draw_calls column of probe.csv.

Trial exit statuses, in order of precedence:
  {EXIT_INVALID}  invalid evidence, harness failure or usage error
  {EXIT_INCOMPLETE}  incomplete evidence or missing measurements
  {EXIT_OVER_BUDGET}  over budget with valid, complete evidence
  {EXIT_OK}  complete and within the summary thresholds
Help exits {EXIT_OK}.

Example from the checkout root, if this retained trial is present:
  python3 -B tools/summarize_soldier_probe.py \\
    target/playtest/walk-soldier-fall-medium-close-5-flat-idle-r1-o4-example
"""

# Measurement window on the probe clock, in seconds: start inclusive, end exclusive.
WINDOW_START_S = 10.0
WINDOW_END_S = 40.0

# Thresholds. The comparison is part of each limit: percentiles and visible
# triangles are over budget when strictly above their limit, draw calls when at
# or above it.
FRAME_P95_LIMIT_MS = 16.6
FRAME_P99_LIMIT_MS = 22.0
POSE_SOLVER_P95_LIMIT_MS = 3.0
GPU_P95_LIMIT_MS = 15.0
DRAW_CALLS_LIMIT = 1_500
VISIBLE_TRIANGLES_LIMIT = 2_000_000

# Evidence floors.
GPU_FRESH_MIN_PERCENT = 90
VRAM_MIN_SAMPLES = 30

VIEW_SIZES = {"close": 40, "wide": 200, "fixture": 1}
TRIAL_COUNTS = {"1", "5", "10", "20", "40"}
TRIAL_SURFACES = {"flat", "lean", "moving", "rim", "seam", "disappearing"}
TRIAL_HITS = {"idle", "stride", "front", "rear", "offcentre"}
SOFTWARE_ADAPTERS = ("llvmpipe", "lavapipe", "swiftshader", "software")
SOLVER_STEP_CAP = 8

PROBE_COLUMNS = (
    "trial", "frame_index", "age_s", "elapsed_s", "tick", "width", "height",
    "present_mode", "ready_rigs", "activation", "active_rigs", "bodies", "joints",
    "steps", "dropped_steps", "frame_ms", "pose_ms", "solver_ms", "gpu_ms",
    "gpu_fresh", "visible_probe_rigs", "max_gap_m", "penetration_m",
    "peak_spin_rad_s", "settled", "sleeping", "cpu_visible_triangles",
    "gpu_clipper_primitives_out",
)
STOCK_TRACE_COLUMNS = ("frame_index", "elapsed_s", "tick")
DRAW_TRACE_COLUMNS = ("frame_index", "draw_calls")

_INTEGER = re.compile(r"[0-9]+", re.ASCII)
_DECIMAL = re.compile(r"[+-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?", re.ASCII)
_NONFINITE = frozenset(
    {"nan", "+nan", "-nan", "inf", "+inf", "-inf", "infinity", "+infinity", "-infinity"}
)
_MIB = re.compile(r"([0-9]+)(?:\s*MiB)?", re.ASCII)
_NO_READING = frozenset({"", "n/a", "[n/a]", "[not supported]"})

RESULTS = {
    EXIT_OK: (
        "RESULT: complete and within thresholds (exit 0). Review the M3R thresholds "
        "and motion across the three repeats; no tier or capacity is chosen here."
    ),
    EXIT_INVALID: "RESULT: invalid evidence or harness failure (exit 2).",
    EXIT_INCOMPLETE: "RESULT: incomplete evidence, not an acceptance (exit 3).",
    EXIT_OVER_BUDGET: "RESULT: measured over budget (exit 4).",
}


class EvidenceError(Exception):
    """The evidence is malformed, so this window cannot be trusted."""


class Report:
    """Findings for one window. Invalid beats incomplete beats over budget."""

    def __init__(self):
        self.lines = []
        self.invalid = []
        self.incomplete = []
        self.over_budget = []

    @property
    def code(self):
        if self.invalid:
            return EXIT_INVALID
        if self.incomplete:
            return EXIT_INCOMPLETE
        if self.over_budget:
            return EXIT_OVER_BUDGET
        return EXIT_OK

    def say(self, line):
        self.lines.append(line)

    def require(self, condition, message):
        """A consistency check; failing it makes the evidence invalid."""
        if not condition:
            self.invalid.append(message)

    def needs(self, condition, message):
        """Evidence that must be present; lacking it makes the window incomplete."""
        if not condition:
            self.incomplete.append(message)

    def render(self):
        lines = list(self.lines)
        lines += [f"INVALID: {message}" for message in dict.fromkeys(self.invalid)]
        lines += [f"INCOMPLETE: {message}" for message in dict.fromkeys(self.incomplete)]
        lines += [f"OVER BUDGET: {message}" for message in dict.fromkeys(self.over_budget)]
        lines.append(RESULTS[self.code])
        return "\n".join(lines)


def parse_real(text):
    """A finite float from strict decimal text. ValueError says why it is refused."""
    if not text:
        raise ValueError("missing value")
    if _DECIMAL.fullmatch(text):
        value = float(text)
        if not math.isfinite(value):
            raise ValueError(f"nonfinite value {text!a}")
        return value
    if text.lower() in _NONFINITE:
        raise ValueError(f"nonfinite value {text!a}")
    raise ValueError(f"malformed number {text!a}")


class Row:
    """One CSV record. Cells are parsed on demand and strictly."""

    __slots__ = ("file", "line", "cells")

    def __init__(self, file, line, cells):
        self.file = file
        self.line = line
        self.cells = cells

    def problem(self, field, message):
        return EvidenceError(f"{self.file} line {self.line} {field}: {message}")

    def text(self, field):
        return self.cells[field].strip()

    def integer(self, field):
        text = self.text(field)
        if not _INTEGER.fullmatch(text):
            raise self.problem(
                field, "missing value" if not text else f"expected a whole number, got {text!a}"
            )
        return int(text)

    def flag(self, field):
        text = self.text(field)
        if text not in ("0", "1"):
            raise self.problem(field, f"expected 0 or 1, got {text!a}")
        return int(text)

    def real(self, field):
        """A finite, nonnegative number."""
        try:
            value = parse_real(self.text(field))
        except ValueError as error:
            raise self.problem(field, error) from None
        if value < 0:
            raise self.problem(field, f"{value:g} is negative")
        return value

    def positive(self, field):
        value = self.real(field)
        if value <= 0:
            raise self.problem(field, f"{value:g} is not positive")
        return value

    def measured(self, field, parse):
        """A positive sample, with blank and zero reserved for absent readings."""
        return (parse(field) or None) if self.text(field) else None


def read_table(path, columns):
    """The rows of a CSV file, or None when the file is absent.

    A file with no header yields no rows. Unreadable files, missing columns and
    rows whose cell count differs from the header raise EvidenceError.
    """
    try:
        with path.open(newline="", encoding="utf-8-sig") as stream:
            reader = csv.reader(stream, strict=True)
            header = next(reader, None)
            if header is None:
                return []
            header = [name.strip() for name in header]
            absent = [name for name in columns if name not in header]
            if absent:
                raise EvidenceError(f"{path.name}: missing column {', '.join(absent)}")
            if len(set(header)) != len(header):
                raise EvidenceError(f"{path.name}: duplicate column names")
            rows = []
            for cells in reader:
                if not cells:
                    continue
                if len(cells) != len(header):
                    raise EvidenceError(
                        f"{path.name} line {reader.line_num}: "
                        f"expected {len(header)} cells, got {len(cells)}"
                    )
                rows.append(Row(path.name, reader.line_num, dict(zip(header, cells))))
            return rows
    except FileNotFoundError:
        return None
    except (OSError, UnicodeError, csv.Error) as error:
        raise EvidenceError(f"{path.name}: unreadable ({error})") from error


def read_text(path):
    """Free-form text, or None when the file is absent."""
    try:
        return path.read_text(encoding="utf-8", errors="replace")
    except FileNotFoundError:
        return None
    except OSError as error:
        raise EvidenceError(f"{path.name}: unreadable ({error})") from error


def index_rows(rows):
    """Rows keyed by a unique frame_index."""
    indexed = {}
    for row in rows:
        index = row.integer("frame_index")
        if index in indexed:
            raise row.problem("frame_index", f"duplicate frame {index}")
        indexed[index] = row
    return indexed


def in_window(rows):
    """Rows whose age is inside the window. A blank age has no place in any window."""
    selected = []
    for row in rows:
        if not row.text("age_s"):
            continue
        if WINDOW_START_S <= row.real("age_s") < WINDOW_END_S:
            selected.append(row)
    return selected


def parse_frame(row):
    fresh = row.flag("gpu_fresh")
    gpu_ms = row.measured("gpu_ms", row.real)
    pose_solver_ms = row.real("pose_ms") + row.real("solver_ms")
    if not math.isfinite(pose_solver_ms):
        raise row.problem("pose_ms + solver_ms", "nonfinite total")
    return SimpleNamespace(
        trial=row.text("trial"),
        index=row.integer("frame_index"),
        age=row.real("age_s"),
        elapsed=row.real("elapsed_s"),
        tick=row.integer("tick"),
        width=row.integer("width"),
        height=row.integer("height"),
        present_mode=row.text("present_mode"),
        ready=row.integer("ready_rigs"),
        activation=row.flag("activation"),
        active=row.integer("active_rigs"),
        bodies=row.integer("bodies"),
        joints=row.integer("joints"),
        steps=row.integer("steps"),
        dropped=row.integer("dropped_steps"),
        frame_ms=row.positive("frame_ms"),
        pose_solver_ms=pose_solver_ms,
        # A stale value on a frame without a fresh GPU timing is not a measurement.
        gpu_ms=gpu_ms if fresh else None,
        visible=row.integer("visible_probe_rigs"),
        max_gap=row.real("max_gap_m"),
        penetration=row.real("penetration_m"),
        spin=row.real("peak_spin_rad_s"),
        settled=row.integer("settled"),
        sleeping=row.integer("sleeping"),
        triangles=row.measured("cpu_visible_triangles", row.integer),
        clipper=row.measured("gpu_clipper_primitives_out", row.real),
        draws=row.measured("draw_calls", row.integer) if "draw_calls" in row.cells else None,
    )


def percentile(values, pct):
    """Nearest-rank percentile for a whole-number pct, using exact integer ranks."""
    if isinstance(pct, bool) or not isinstance(pct, int) or not 0 < pct <= 100:
        raise ValueError(f"percentile must be a whole number in 1..100, got {pct!a}")
    if not values:
        raise ValueError("no samples")
    if not all(math.isfinite(value) for value in values):
        raise ValueError("nonfinite sample")
    rank = (pct * len(values) + 99) // 100
    return sorted(values)[rank - 1]


def percentiles(values):
    if not values:
        return "missing"
    return " / ".join(f"{percentile(values, pct):.3f}" for pct in (50, 95, 99))


def trial_setup(label):
    fields = label.split("/")
    if len(fields) != 6:
        raise EvidenceError(f"malformed trial label {label!a}")
    mode, tier, view, count, surface, hit = fields
    if (
        mode not in ("capsule", "animated", "fall")
        or tier not in ("high", "medium", "stock")
        or view not in VIEW_SIZES
        or count not in TRIAL_COUNTS
        or surface not in TRIAL_SURFACES
        or hit not in TRIAL_HITS
        or (view == "fixture" and count != "1")
        or (tier == "stock" and view != "fixture")
    ):
        raise EvidenceError(f"malformed trial label {label!a}")
    size = 0 if mode == "capsule" else VIEW_SIZES[view]
    target = int(count) if mode == "fall" else 0
    return tier, surface, size, target


def game_adapter(game_log, report):
    if game_log is None:
        return None
    report.require("panicked at" not in game_log, "game log reports a panic")
    # The probe logs backend, adapter name, driver, then driver info.
    adapters = {
        name.strip()
        for name in re.findall(r"Soldier probe adapter [^,\n]+, ([^,\n]+),", game_log)
        if name.strip()
    }
    if not adapters:
        report.require(False, "missing hardware-adapter line in game log")
        return None
    if len(adapters) != 1:
        report.require(False, "conflicting hardware adapters in game log")
        return None
    name = next(iter(adapters))
    report.require(
        not any(tag in name.lower() for tag in SOFTWARE_ADAPTERS),
        f"game log reports a software adapter {name!a}",
    )
    return name


def _memory_mib(cell, line):
    """Whole MiB from a vram.csv cell, or None for an explicit no-reading marker."""
    text = cell.strip()
    if text.lower() in _NO_READING:
        return None
    match = _MIB.fullmatch(text)
    if not match:
        raise EvidenceError(f"vram.csv line {line}: malformed memory reading {text!a}")
    return int(match.group(1))


def peak_vram(out, adapter):
    """((peak used MiB, minimum headroom MiB), None), or (None, why it is missing)."""
    adapters = set()
    samples = []
    try:
        with (out / "vram.csv").open(newline="", encoding="utf-8-sig") as stream:
            reader = csv.reader(stream, strict=True)
            for cells in reader:
                if not cells:
                    continue
                line = reader.line_num
                if len(cells) != 7:
                    raise EvidenceError(f"vram.csv line {line}: expected 7 cells, got {len(cells)}")
                timestamp, index, name, _, total, used, _ = (cell.strip() for cell in cells)
                if line == 1 and (timestamp, index, name) == ("timestamp", "index", "name"):
                    continue
                if not _INTEGER.fullmatch(index) or not name:
                    raise EvidenceError(f"vram.csv line {line}: invalid adapter index or name")
                total, used = _memory_mib(total, line), _memory_mib(used, line)
                if total == 0 or (total is not None and used is not None and used > total):
                    raise EvidenceError(f"vram.csv line {line}: {used} MiB used of {total} MiB total")
                if name == adapter:
                    adapters.add(int(index))
                    if total is not None and used is not None:
                        samples.append((total, used))
    except FileNotFoundError:
        return None, "vram.csv missing"
    except (OSError, UnicodeError, csv.Error) as error:
        raise EvidenceError(f"vram.csv: unreadable ({error})") from error
    if len(adapters) != 1:
        return None, "vram.csv does not identify a unique index for the game adapter"
    if len(samples) < VRAM_MIN_SAMPLES:
        return None, f"vram.csv has {len(samples)} usable samples, need {VRAM_MIN_SAMPLES}"
    return (max(used for _, used in samples), min(total - used for total, used in samples)), None


def _summarize(out, report):
    if not out.is_dir():
        raise EvidenceError(f"{str(out)!a} is not a directory")
    draw_trace = read_table(out / "draw-calls.csv", DRAW_TRACE_COLUMNS)
    columns = PROBE_COLUMNS if draw_trace is not None else PROBE_COLUMNS + ("draw_calls",)
    probe = read_table(out / "probe.csv", columns)
    stock = read_table(out / "frames.csv", STOCK_TRACE_COLUMNS)
    game_log = read_text(out / "game.log")
    host = read_text(out / "host.txt")
    require, needs = report.require, report.needs
    for name, found in (
        ("probe.csv", probe),
        ("frames.csv", stock),
        ("game.log", game_log),
        ("host.txt", host),
    ):
        needs(found is not None, f"{name} missing")
    if host is not None:
        needs(
            any(line.strip() == "display_kind=native" for line in host.splitlines()),
            "uncapped native repeat",
        )
    stock_by_index = index_rows(stock) if stock is not None else None
    draw_by_index = index_rows(draw_trace) if draw_trace is not None else None
    vram, vram_missing = peak_vram(out, game_adapter(game_log, report))
    needs(vram is not None, f"adapter-matched VRAM samples ({vram_missing})")
    if probe is None:
        return
    window = in_window(probe)
    if not window:
        report.incomplete.append(
            f"no frames in the {WINDOW_START_S:g}-{WINDOW_END_S:g} s measurement window"
        )
        return
    frames = [parse_frame(row) for row in window]
    label = frames[0].trial
    tier, surface, size, target = trial_setup(label)
    # Walk metadata names the requested trial in CLI form; the probe uses slashes.
    if host is not None:
        requested = [
            line.removeprefix("trial=") for line in host.splitlines() if line.startswith("trial=")
        ]
        require(
            not requested or requested == [label.replace("/", ",")],
            "host trial does not match probe trial",
        )

    start, end = frames[0].age, frames[-1].age
    span = end - start
    require(span >= 29.8 and start <= 10.1 and end >= 39.9, "incomplete 30 s time span")
    ages = [frame.age for frame in frames]
    require(ages == sorted(ages), "probe clock moved backwards")
    ids = [frame.index for frame in frames]
    require(all(b == a + 1 for a, b in zip(ids, ids[1:])), "probe frame gap")
    require(all(frame.trial == label for frame in frames), "trial changed")
    if stock_by_index is not None:
        for frame in frames:
            row = stock_by_index.get(frame.index)
            require(
                row is not None and (row.real("elapsed_s"), row.integer("tick")) == (
                    frame.elapsed, frame.tick,
                ),
                "stock trace join failed",
            )
    ticks = [frame.tick for frame in frames]
    require(
        ticks == sorted(ticks) and abs(ticks[-1] - ticks[0] - span * 20) <= 2,
        "match clock deviated from 20 Hz",
    )
    require(
        all(
            (frame.width, frame.height, frame.present_mode) == (1920, 1080, "AutoNoVsync")
            for frame in frames
        ),
        "unexpected physical extent or requested present mode",
    )
    require(all(frame.ready == size for frame in frames), "skinned roster incomplete")

    activations = [frame for frame in frames if frame.activation == 1]
    active = [frame.active for frame in frames]
    empty = active.count(0)
    require(
        max(active) == target and all(n in (0, target) for n in active),
        "unexpected concurrent rig count",
    )
    require(
        all(frame.bodies == 12 * frame.active and frame.joints == 11 * frame.active for frame in frames),
        "unexpected part or joint occupancy",
    )
    steps = sum(frame.steps for frame in frames)
    require(
        all(0 <= frame.steps <= SOLVER_STEP_CAP for frame in frames), "solver catch-up cap exceeded"
    )
    require(sum(frame.dropped for frame in frames) == 0, "physics steps dropped")
    if target:
        require(
            len(activations) == 5 and empty == 5,
            "expected five synchronized activations and one empty frame per reset",
        )
        require(
            all(frame.steps == 0 for frame in frames if frame.active == 0),
            "solver ran on an empty reset frame",
        )
        # Both halves of each reset must be inside the measured window.
        require(
            not frames[0].activation
            and frames[-1].active == target
            and all(
                (current.active == target and current.activation == 1)
                if previous.active == 0 else not current.activation
                for previous, current in zip(frames, frames[1:])
            ),
            "activation does not match reset transition",
        )
        # Each reset deliberately skips the containing render interval.
        discarded = sum(frame.frame_ms for frame in frames if frame.active == 0)
        if frames[0].active != 0:
            discarded += frames[0].frame_ms
        require(
            abs(steps - (span - discarded / 1000) * 120) <= 16, "physics clock deviated from 120 Hz"
        )
        height = 1.84 if tier == "stock" else 1.65
        require(
            max(frame.max_gap for frame in frames) <= height * 0.01, "joint gap above 1% of height"
        )
        if surface == "flat":
            for i, frame in enumerate(frames):
                if frame.active == 0 and i:
                    require(frames[i - 1].settled == target, "flat cohort missed supported rest")
            require(frames[-1].settled == target, "final flat cohort missed supported rest")
        else:
            needs(False, "motion review of edge case")
    else:
        require(not activations and steps == 0, "physics ran during a control")

    frame_ms = [frame.frame_ms for frame in frames]
    pose_solver_ms = [frame.pose_solver_ms for frame in frames]
    gpu_ms = [frame.gpu_ms for frame in frames if frame.gpu_ms is not None]
    visible = [frame.visible for frame in frames]
    triangles = [frame.triangles for frame in frames if frame.triangles is not None]
    clipper = [frame.clipper for frame in frames if frame.clipper is not None]
    if draw_by_index is not None:
        draw_rows = [draw_by_index.get(frame.index) for frame in frames]
        draws = [row.measured("draw_calls", row.integer) for row in draw_rows if row is not None]
    else:
        draws = [frame.draws for frame in frames]
    draws = [value for value in draws if value is not None]

    needs(
        len(gpu_ms) * 100 >= len(frames) * GPU_FRESH_MIN_PERCENT,
        f"fresh GPU timings for at least {GPU_FRESH_MIN_PERCENT}% of frames",
    )
    needs(
        len(triangles) == len(frames) and len(clipper) > 0,
        "CPU visibility and GPU clipper evidence",
    )
    needs(len(draws) == len(frames), "exact draw counts for the complete window")
    require(size == 0 or max(visible) >= min(size, 5), "probe roster out of view")

    # Over-budget findings come only from samples that were measured.
    for samples, pct, limit, name in (
        (frame_ms, 95, FRAME_P95_LIMIT_MS, "frame interval p95"),
        (frame_ms, 99, FRAME_P99_LIMIT_MS, "frame interval p99"),
        (pose_solver_ms, 95, POSE_SOLVER_P95_LIMIT_MS, "pose plus solver CPU p95"),
        (gpu_ms, 95, GPU_P95_LIMIT_MS, "GPU p95"),
    ):
        if samples and percentile(samples, pct) > limit:
            report.over_budget.append(f"{name} above {limit:g} ms")
    if draws and max(draws) >= DRAW_CALLS_LIMIT:
        report.over_budget.append(f"peak draw count at or above {DRAW_CALLS_LIMIT:,}")
    if triangles and max(triangles) > VISIBLE_TRIANGLES_LIMIT:
        report.over_budget.append("peak CPU-visible triangles above 2 million")

    say = report.say
    say(
        f"{label} | {len(frames)} frames over {span:.3f} s | "
        f"match ticks {ticks[-1] - ticks[0]} | solver steps {steps}"
    )
    for name, samples in (
        ("frame interval", frame_ms),
        ("pose + solver CPU", pose_solver_ms),
        ("GPU", gpu_ms),
    ):
        say(f"{name} p50 / p95 / p99 ms ({len(samples)} samples) = {percentiles(samples)}")
    if activations:
        position = {frame.index: i for i, frame in enumerate(frames)}
        following = (frames[min(position[frame.index] + 1, len(frames) - 1)] for frame in activations)
        say(
            "worst frame interval after synchronized activation = "
            f"{max(frame.frame_ms for frame in following):.3f} ms"
        )
    say(f"peak simultaneous rigs = {max(active)}, visible skinned rigs = {min(visible)}-{max(visible)}")
    say(
        f"peak bodies = {max(frame.bodies for frame in frames)}, "
        f"joints = {max(frame.joints for frame in frames)}"
    )
    for name, series in (
        ("max_gap_m", [frame.max_gap for frame in frames]),
        ("penetration_m", [frame.penetration for frame in frames]),
        ("peak_spin_rad_s", [frame.spin for frame in frames]),
        ("settled", [frame.settled for frame in frames]),
        ("sleeping", [frame.sleeping for frame in frames]),
    ):
        say(f"peak {name} = {max(series):.6g}")
    for name, series in (
        ("CPU-visible triangles", triangles),
        ("draw calls", draws),
    ):
        say(f"peak {name} = {max(series) if series else 'missing'}")
    say(
        f"peak GPU clipper primitives out = {max(clipper):.0f}"
        if clipper else "peak GPU clipper primitives out = missing"
    )
    if vram is not None:
        say(f"VRAM peak = {vram[0]} MiB, minimum headroom = {vram[1]} MiB")
    else:
        say(f"VRAM = missing ({vram_missing})")


def summarize(out):
    """Findings for the trial in `out`. Never raises: any failure is invalid evidence."""
    report = Report()
    try:
        _summarize(Path(out), report)
    except EvidenceError as error:
        report.invalid.append(str(error))
    except Exception as error:  # Unknown failures are invalid and never an acceptance.
        report.invalid.append(f"unexpected {type(error).__name__}: {error}")
    return report


def main(argv=None):
    args = sys.argv[1:] if argv is None else list(argv)
    if len(args) != 1:
        print(USAGE, file=sys.stderr)
        return EXIT_INVALID
    try:
        if args[0] in ("-h", "--help"):
            print(HELP, end="", flush=True)
            return EXIT_OK
        report = summarize(Path(args[0]))
        print(report.render())
        sys.stdout.flush()
        return report.code
    except Exception as error:  # Even a failed print must not look like success.
        try:
            print(f"INVALID: unexpected {type(error).__name__}: {error}", file=sys.stderr)
        except Exception:
            pass
        return EXIT_INVALID


if __name__ == "__main__":
    sys.exit(main())
