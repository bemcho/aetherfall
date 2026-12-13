#!/usr/bin/env python3
"""Check retained M3R timing trials for one configuration, per soldier-probe.md.

    python3 -B tools/check_soldier_matrix.py --tier medium --view close TRIAL_DIR ...

Supply the original walk-soldier-* trial directories, including failed runs.
Choose one tier, surface and hit. The defaults are flat and idle. Supply one
capsule baseline per repeat (its count label has no effect) and matching
animation and fall trials at each count. Use repeat numbers 1, 2 and 3. Trials
can come from separate batches, with only one capture per case and repeat.
Each trial needs its own probe.csv and frames.csv. Links to another trial's
raw traces do not count as independent evidence.
Each repeat needs matching CPU model, architecture and power profile, and a
native display query that confirms the current resolution is 1920x1080.
Use --view both for independent close and wide matrices with matching build,
host, adapter, assets and settings. The common prefix is the lower view prefix.

Exit 2 means invalid evidence or a harness failure, 3 means incomplete, and 4
means over budget, in that order. Exit 0 means the baseline and every pair
through 20 pass in each selected view. The 40-rig stress pair has its own
result and does not affect that exit code or candidate capacity. The tool
reports a timing candidate. Stock and scale comparison, motion review and
the natural-battle walk still require separate evidence and review.
"""

import argparse
from collections import defaultdict
from dataclasses import dataclass, field
from pathlib import Path
import re
import stat
import sys

import summarize_soldier_probe as probe


CAPACITY_COUNTS = (1, 5, 10, 20)
MIN_CAPACITY = 5
STRESS_COUNT = 40
COUNTS = (*CAPACITY_COUNTS, STRESS_COUNT)
REPEATS = (1, 2, 3)
MODES = ("animated", "fall")
VIEWS = ("close", "wide")
BASELINE = ("capsule", 0)
DISPLAY_SIZE = "1920x1080"
STATUS = {
    "complete": probe.EXIT_OK,
    "invalid": probe.EXIT_INVALID,
    "harness-failed": probe.EXIT_INVALID,
    "incomplete": probe.EXIT_INCOMPLETE,
    "over-budget": probe.EXIT_OVER_BUDGET,
}
RESULT = {0: "within budget", 2: "invalid", 3: "incomplete", 4: "over budget"}
DIRECTORY = re.compile(
    r"walk-soldier-([^-]+)-([^-]+)-([^-]+)-([^-]+)-([^-]+)-([^-]+)"
    r"-r([1-3])-o([0-9]+)-(.+)"
)
ACCEPTANCE = "M3R acceptance: undecided pending stock and scale, motion and natural-battle review."


@dataclass(frozen=True)
class Trial:
    path: Path
    report: probe.Report
    is_stress: bool


@dataclass
class ViewEvidence:
    trials: dict[tuple[tuple[str, int], int], list[Trial]] = field(
        default_factory=lambda: defaultdict(list)
    )
    primary: dict[str, set[str]] = field(default_factory=lambda: defaultdict(set))
    stress: dict[str, set[str]] = field(default_factory=lambda: defaultdict(set))
    input_errors: list[str] = field(default_factory=list)
    stress_errors: list[str] = field(default_factory=list)


@dataclass(frozen=True)
class ViewResult:
    code: int
    prefix: int
    configuration: dict[str, set[str]]
    lines: list[str]


def combine(codes):
    codes = set(codes)
    precedence = (probe.EXIT_INVALID, probe.EXIT_INCOMPLETE, probe.EXIT_OVER_BUDGET)
    return next((code for code in precedence if code in codes), probe.EXIT_OK)


def read_fields(path, keys, report, separator="="):
    return parse_fields(probe.read_text(path), path.name, keys, report, separator)


def parse_fields(contents, name, keys, report, separator="="):
    if contents is None:
        report.needs(False, f"{name} missing")
        return {}
    fields = {}
    for line in contents.splitlines():
        key, sep, value = line.partition(separator)
        if not sep or key not in keys:
            continue
        report.require(key not in fields, f"{name}: duplicate {key}")
        fields[key] = value.strip()
    for key in keys:
        report.needs(bool(fields.get(key)), f"{name}: missing {key}")
    return fields


def check_host_configuration(contents, native, report):
    config = parse_fields(contents, "host.txt", ("Architecture", "Model name"), report, ":")
    if contents is None:
        return config

    # The walker appends powerprofilesctl and xrandr output to the host record.
    profiles = re.findall(r"^(balanced|performance|power-saver)[ \t]*$", contents, re.M)
    report.needs(bool(profiles), "host.txt: missing power profile")
    report.require(len(profiles) <= 1, "host.txt: multiple power profiles")
    if len(profiles) == 1:
        config["power profile"] = profiles[0]

    if native:
        sizes = re.findall(r"^Screen [0-9]+: [^\n]*, current ([0-9]+) x ([0-9]+),", contents, re.M)
        report.needs(bool(sizes), "host.txt: missing native display resolution")
        report.require(len(sizes) <= 1, "host.txt: multiple native display resolutions")
        if len(sizes) == 1:
            size = "x".join(sizes[0])
            config["native display resolution"] = size
            report.require(
                size == DISPLAY_SIZE,
                f"host.txt: native display resolution is {size}, expected {DISPLAY_SIZE}",
            )
    return config


def check_status(out, report):
    fields = read_fields(
        out / "trial-status.txt",
        ("tag", "status", "code", "walker_exit", "summary_exit", "sampler_exit"),
        report,
    )
    if fields.get("tag"):
        report.require(
            fields["tag"] == out.name.removeprefix("walk-"), "status tag disagrees with directory"
        )
    if fields.get("walker_exit"):
        report.require(fields["walker_exit"] == "0", f"walker exit {fields['walker_exit']}")
    if fields.get("sampler_exit"):
        report.require(
            fields["sampler_exit"] in ("0", "143", "not-run"), f"sampler exit {fields['sampler_exit']}"
        )
    code = STATUS.get(fields.get("status"))
    if fields.get("status"):
        report.require(code is not None, f"unknown retained status {fields['status']!r}")
    if code is not None and fields.get("code"):
        report.require(fields["code"] == str(code), "retained status and code disagree")
    if code == probe.EXIT_INVALID:
        report.require(False, f"retained trial status {fields['status']}")
    elif code is not None and fields.get("summary_exit"):
        report.require(fields["summary_exit"] == str(code), "retained summary exit and status disagree")
    if str(probe.EXIT_OVER_BUDGET) in (fields.get("code"), fields.get("summary_exit")):
        report.over_budget.append("retained trial exceeded a measured limit")
    # A previous incomplete summary may become complete with a retained draw-calls.csv.
    # The fresh summary still checks the raw files and applies all measurement limits.


def check_trial(out, label, repeat, order):
    report = probe.summarize(out)
    config = {}
    try:
        check_status(out, report)
        host_text = probe.read_text(out / "host.txt")
        host = parse_fields(
            host_text,
            "host.txt",
            ("trial", "repeat", "order", "sha", "display_kind", "display", "asset_root"),
            report,
        )
        for field, expected in (("trial", label), ("repeat", repeat), ("order", order)):
            if host.get(field):
                report.require(host[field] == expected, f"host {field} disagrees with directory")
        sha = host.get("sha")
        if sha:
            report.require(bool(re.fullmatch(r"[a-f0-9]{40}(?:[a-f0-9]{24})?", sha)), "invalid build SHA")
        config.update({key: host.get(key) for key in ("sha", "display_kind", "display", "asset_root")})
        native = host.get("display_kind") == "native"
        config.update(check_host_configuration(host_text, native, report))

        settings = read_fields(
            out / "settings.txt", ("display.mode", "display.size", "display.vsync"), report, " = "
        )
        for key, expected in (("display.size", DISPLAY_SIZE), ("display.vsync", "off")):
            if settings.get(key):
                report.require(settings[key] == expected, f"expected {key} = {expected}")
        if native and settings.get("display.mode"):
            report.require(
                settings["display.mode"] == "fullscreen", "native trial did not request fullscreen"
            )
        config.update(settings)

        log = probe.read_text(out / "game.log") or ""
        adapters = set(re.findall(r"Soldier probe adapter ([^\r\n]+)", log))
        report.require(len(adapters) <= 1, "conflicting adapter or driver details")
        if len(adapters) == 1:
            config["adapter and driver"] = adapters.pop().strip()
        report.needs(bool(probe.read_text(out / "walker.log")), "walker.log missing or empty")
    except probe.EvidenceError as error:
        report.require(False, str(error))
    return report, config


def check_distinct_traces(trials):
    traces = defaultdict(dict)
    for trial in trials:
        for name in ("probe.csv", "frames.csv"):
            path = trial.path / name
            try:
                info = path.stat()
            except FileNotFoundError:
                # The trial summary already handles missing files and dangling links.
                continue
            except OSError as error:
                trial.report.require(False, f"{name}: cannot identify raw trace ({error})")
                continue
            if stat.S_ISREG(info.st_mode):
                traces[info.st_dev, info.st_ino].setdefault(trial.path, (path, trial))

    for references in traces.values():
        if len(references) < 2:
            continue
        # A stress trial can invalidate another stress trial, but never a primary one.
        (first_path, first), *others = sorted(references.values(), key=lambda entry: entry[1].is_stress)
        for path, trial in others:
            message = f"shared raw trace: {first_path} and {path} refer to the same file"
            trial.report.require(False, message)
            if trial.is_stress == first.is_stress:
                first.report.require(False, message)


def candidate_capacity(prefix):
    candidate = str(prefix) if prefix >= MIN_CAPACITY else "none"
    return f"{candidate} (minimum {MIN_CAPACITY}, target 10, ceiling 20)"


def check_view(evidence: ViewEvidence) -> ViewResult:
    lines = ["\nRepeat coverage"]
    cases = {}
    for case in [BASELINE, *((mode, n) for n in COUNTS for mode in MODES)]:
        mode, count = case
        name = f"{mode} {count}" if count else "capsule baseline"
        codes = []
        for repeat in REPEATS:
            runs = evidence.trials.get((case, repeat), [])
            if not runs:
                lines.append(f"INCOMPLETE: {name}, missing repeat {repeat}")
                codes.append(probe.EXIT_INCOMPLETE)
            elif len(runs) > 1:
                duplicate_paths = ", ".join(str(run.path) for run in runs)
                lines.append(f"INVALID: {name}, duplicate repeat {repeat}: {duplicate_paths}")
                codes.append(probe.EXIT_INVALID)
            else:
                codes.append(runs[0].report.code)
        cases[case] = combine(codes)
        lines.append(f"{name} repeats 1–3: {', '.join(RESULT[code] for code in codes)}")

    input_errors = list(evidence.input_errors)
    for key, values in sorted(evidence.primary.items()):
        if len(values) > 1:
            input_errors.append(f"mixed matrix {key}: {', '.join(sorted(values))}")
    lines.extend(f"INVALID: {error}" for error in input_errors)
    stress_errors = list(evidence.stress_errors)
    stress_errors.extend(
        f"mixed {key}" for key, values in sorted(evidence.stress.items())
        if len(values | evidence.primary.get(key, set())) > 1
    )
    lines.extend(f"INVALID: 40-rig stress: {error}" for error in stress_errors)

    baseline = cases[BASELINE]
    prefix = 0
    if not input_errors and baseline == probe.EXIT_OK:
        for count in CAPACITY_COUNTS:
            if any(cases[mode, count] != probe.EXIT_OK for mode in MODES):
                break
            prefix = count
    lines.append(f"Contiguous measured prefix (rigs): {prefix}")
    lines.append(f"Timing candidate capacity: {candidate_capacity(prefix)}")
    stress_code = probe.EXIT_INVALID if stress_errors else combine(cases[mode, STRESS_COUNT] for mode in MODES)
    lines.append(f"40-rig stress only: {RESULT[stress_code]} (exit {stress_code})")
    capacity_codes = (cases[mode, n] for n in CAPACITY_COUNTS for mode in MODES)
    code = probe.EXIT_INVALID if input_errors else combine((baseline, *capacity_codes))
    lines.append(f"Capacity measurements: {RESULT[code]} (exit {code})")
    return ViewResult(code, prefix, evidence.primary, lines)


def check_matrix(paths, tier, view, surface="flat", hit="idle"):
    views = VIEWS if view == "both" else (view,)
    evidence = {name: ViewEvidence() for name in views}
    unassigned = ViewEvidence() if view == "both" else evidence[view]
    trials = []
    for out in sorted(map(Path, paths)):
        match = DIRECTORY.fullmatch(out.name)
        if match is None:
            unassigned.input_errors.append(f"{out}: expected a walk-soldier trial directory name")
            continue
        mode, trial_tier, trial_view, count, trial_surface, trial_hit, repeat, order, _ = match.groups()
        fields = (mode, trial_tier, trial_view, count, trial_surface, trial_hit)
        view_evidence = evidence.get(trial_view, unassigned)
        is_stress = count == str(STRESS_COUNT) and mode in MODES
        case_errors = view_evidence.stress_errors if is_stress else view_evidence.input_errors
        try:
            probe.trial_setup("/".join(fields))
        except probe.EvidenceError as error:
            case_errors.append(f"{out}: {error}")
            continue
        if trial_view not in evidence or (trial_tier, trial_surface, trial_hit) != (tier, surface, hit):
            case_errors.append(f"{out}: trial belongs to a different configuration")
            continue
        case = BASELINE if mode == "capsule" else (mode, int(count))
        report, config = check_trial(out, ",".join(fields), repeat, order)
        trial = Trial(out, report, is_stress)
        view_evidence.trials[case, int(repeat)].append(trial)
        trials.append(trial)
        configuration = view_evidence.stress if is_stress else view_evidence.primary
        for key, value in config.items():
            if value:
                configuration[key].add(value)

    check_distinct_traces(trials)
    results = {name: check_view(trials) for name, trials in evidence.items()}
    lines = []
    if view == "both":
        close, wide = (results[name] for name in VIEWS)
        errors = list(unassigned.input_errors)
        for key in sorted(close.configuration.keys() & wide.configuration.keys()):
            if close.configuration[key] != wide.configuration[key]:
                values = close.configuration[key] | wide.configuration[key]
                errors.append(f"mixed close/wide {key}: {', '.join(sorted(values))}")
        code = probe.EXIT_INVALID if errors else combine((close.code, wide.code))
        prefix = 0 if errors else min(close.prefix, wide.prefix)
        lines.append(f"M3R timing matrix for {tier}/both/{surface}/{hit}")
        lines.extend(f"INVALID: {error}" for error in errors)
        lines.extend(f"INVALID: 40-rig stress: {error}" for error in unassigned.stress_errors)
        lines.append(f"Common contiguous measured prefix (rigs): {prefix}")
        lines.append(f"Common timing candidate capacity: {candidate_capacity(prefix)}")
        lines.append(f"Common capacity measurements: {RESULT[code]} (exit {code})\n")
    else:
        code = results[view].code

    for name, result in results.items():
        lines.append(f"M3R timing matrix for {tier}/{name}/{surface}/{hit}")
        lines.extend(result.lines)
    details = []
    for trial in trials:
        details.extend((f"\n{trial.path}", trial.report.render()))
    return code, "\n".join([*lines, ACCEPTANCE, *details])


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tier", choices=("high", "medium"), required=True)
    parser.add_argument("--view", choices=(*VIEWS, "both"), required=True)
    parser.add_argument("--surface", choices=sorted(probe.TRIAL_SURFACES), default="flat")
    parser.add_argument("--hit", choices=sorted(probe.TRIAL_HITS), default="idle")
    parser.add_argument("trial_dirs", type=Path, nargs="+")
    args = parser.parse_args(argv)
    code, report = check_matrix(args.trial_dirs, args.tier, args.view, args.surface, args.hit)
    print(report)
    return code


if __name__ == "__main__":
    sys.exit(main())
