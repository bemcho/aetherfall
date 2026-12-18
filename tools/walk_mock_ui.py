#!/usr/bin/env python3
"""Capture and compare Aetherfall mock board states from pwq verify.

Use the reviewed U001 references/ directory and its manifest SHA-256, the
matching private art/render root, and the reviewed U002 compare.py and its
SHA-256. List each requested board/state explicitly with repeatable
--shot BOARD STATE INPUTS options, in capture order. Pass INPUTS as one
quoted argument, using '' for the default state. The whole batch is
checked before launch. The built binary comes from
PWQ_TREE/target/playtest/aetherfall.

Mock host contract:
  --mock-board N selects the isolated host, with the walker's --continue
  inert and its --agent-playtest enabling F12. Log "Mock ready board=N"
  after assets and layout settle. Resolve private assets read-only from
  AETHERFALL_MOCK_ASSET_DIR.
  AETHERFALL_MOCK_REQUESTED_STATE is a wait condition for the host. When
  two consecutive observations of the board's actual state match it and
  each other, atomically write AETHERFALL_MOCK_OBSERVED with board, state,
  viewport and regions keyed by stable ID, each with bounds, clipped and
  semantics. For the default shot, wait for the off-control pointer before
  publishing. Log "Mock observed board=N state=S" after publishing and
  invalidate the sidecar if the observation changes. The walk supplies the
  PNG hash to U002.

For a single shot, use --board with optional --state and --inputs. Give
each variant the walker actions that reach it from the default screen.
The helper moves the pointer off controls before the inputs and owns the
final wait and shot. Each shot keeps a fresh set of artifacts under
target/playtest/walk-mock-N/.
"""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile


VIEWPORT = [1600, 900]
BOARDS = range(1, 12)
THRESHOLDS = {"bounds_px": 1, "channel_delta": 12, "changed_fraction": 0.01}
BINARY = Path("target/playtest/aetherfall")
ANSI_COLOR = re.compile(r"\x1b\[[0-9;]*m")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def reject_constant(value):
    raise ValueError(f"invalid JSON number {value}")


def read_object(data, path):
    try:
        value = json.loads(
            data, object_pairs_hook=unique_object, parse_constant=reject_constant,
        )
        require(isinstance(value, dict), "expected a JSON object")
        return value
    except ValueError as error:
        raise ValueError(f"{path}: {error}") from error


def write_json(path, value):
    with path.open("x", encoding="utf-8") as stream:
        stream.write(json.dumps(value, ensure_ascii=False, indent=2, allow_nan=False) + "\n")


def pinned_bytes(path, expected):
    data = path.read_bytes()
    require(hashlib.sha256(data).hexdigest() == expected, f"{path}: SHA-256 mismatch")
    return data


def file_digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def check_output_directory(tree, directory):
    # Check ancestors first so lstat never walks through a redirected directory.
    path = tree
    for component in directory.relative_to(tree).parts:
        path /= component
        require(stat.S_ISDIR(path.lstat().st_mode), f"{path}: expected an output directory without links")


def check_evidence_file(path):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size > 0,
            f"{path}: expected a nonempty regular evidence file without links")


def reference_regions(metadata):
    """Translate U001's rectangles and keep all of its measured semantic fields."""
    regions = {}
    for entry in metadata["regions"]:
        region_id = entry["id"]
        require(isinstance(region_id, str) and region_id.strip(), "empty reference ID")
        require(region_id not in regions, f"duplicate reference ID {region_id!r}")
        regions[region_id] = {
            "bounds": [entry["original_rect"][k] for k in ("x", "y", "width", "height")],
            "clipped": [entry["rect"][k] for k in ("x", "y", "width", "height")],
            "semantics": {
                key: value for key, value in entry.items()
                if key not in {"id", "original_rect", "rect"}
            },
        }
    require(
        "background" in regions
        and regions.get("frame", {}).get("clipped") == [0, 0, *VIEWPORT],
        "reference needs a full-frame and background region",
    )
    return regions


def load_manifest(args):
    manifest_path = args.references / "manifest.json"
    manifest_bytes = pinned_bytes(manifest_path, args.manifest_sha256)
    manifest = read_object(manifest_bytes, manifest_path)
    require(
        manifest.get("schema") == 1
        and [manifest.get("width"), manifest.get("height")] == VIEWPORT
        and manifest.get("device_scale_factor") == 1
        and manifest.get("color_space") == "sRGB",
        f"{manifest_path}: expected a U001 schema 1 manifest for unscaled 1600x900 sRGB",
    )
    require(isinstance(manifest.get("captures"), dict),
            f"{manifest_path}: expected a captures object")
    assets = manifest["assets"]
    require(isinstance(assets, dict) and assets, f"{manifest_path}: empty asset list")
    for name, expected in assets.items():
        relative = Path(name)
        require(
            relative.parts and not relative.is_absolute() and ".." not in relative.parts,
            f"{manifest_path}: invalid asset path {name!r}",
        )
        path = args.assets / relative
        require(file_digest(path) == expected, f"{path}: SHA-256 mismatch")
    return manifest, manifest_bytes


def load_reference(args, manifest):
    stem = f"{args.board}-{args.state}"
    capture = manifest["captures"].get(stem)
    require(isinstance(capture, dict), f"{args.references / 'manifest.json'}: no capture for {stem}")
    png = pinned_bytes(args.references / f"{stem}.png", capture["png_sha256"])
    metadata_path = args.references / f"{stem}.json"
    metadata_bytes = pinned_bytes(metadata_path, capture["json_sha256"])
    metadata = read_object(metadata_bytes, metadata_path)
    require(
        metadata.get("board") == args.board and metadata.get("state") == args.state
        and metadata.get("name") == manifest["board_order"][args.board - 1]
        and [metadata.get("width"), metadata.get("height")] == VIEWPORT,
        f"{metadata_path}: wrong board, state or viewport",
    )
    thresholds = {
        "bounds_px": metadata.get("box_tolerance_px"),
        "channel_delta": metadata.get("channel_delta"),
        "changed_fraction": metadata.get("max_changed_fraction"),
    }
    require(thresholds == THRESHOLDS, f"{metadata_path}: threshold budget changed")
    comparison = {
        "viewport": VIEWPORT, "png_sha256": capture["png_sha256"],
        "thresholds": thresholds, "regions": reference_regions(metadata),
    }
    return png, metadata_bytes, comparison


def check_game_log(path, ready, observed):
    messages = [ANSI_COLOR.sub("", line) for line in path.read_text(
        encoding="utf-8", errors="replace",
    ).splitlines()]
    for marker in (ready, observed, "Agent playtest quit shortcut: F12"):
        require(any(line.endswith(marker) for line in messages), f"{path}: missing {marker}")
    failure = next((line for line in messages if "Mock observation failed board=" in line), None)
    require(failure is None, f"{path}: {failure}")
    require(not any(line.endswith("Game ready") for line in messages), f"{path}: entered Match")


def compare_capture(comparator, tree, out, paths, label):
    outputs = (paths["diff"], paths["report"])
    for path in outputs:
        require(not os.path.lexists(path), f"{path}: preexisting comparison output")
    command = [sys.executable, "-B", str(comparator)]
    for option, path in paths.items():
        command.extend([f"--{option}", str(path)])
    command.extend(["--label", label])
    result = subprocess.run(command, cwd=out, stdout=subprocess.PIPE, text=True)
    check_output_directory(tree, out)
    verdict_lines = result.stdout.splitlines()
    passed = result.returncode == 0 and verdict_lines == [f"UI PASS {label}"]
    if passed:
        for path in outputs:
            check_evidence_file(path)

    verdict = out / "verdict.txt"
    with verdict.open("x", encoding="utf-8") as stream:
        stream.write(result.stdout)
    if result.returncode == 1 and verdict_lines == [f"UI FAIL {label}"]:
        print(f"UI FAIL {label}", flush=True)
    require(
        passed,
        f"comparison did not return one matching PASS (exit {result.returncode}); see {verdict}",
    )
    print(f"UI PASS {label}", flush=True)


def walk_environment(args):
    require(os.environ.get("PWQ_TREE"), "run this helper through pwq verify (PWQ_TREE is unset)")
    tree = Path(os.environ["PWQ_TREE"]).resolve()
    for executable in (args.walker, tree / BINARY):
        require(executable.is_file() and os.access(executable, os.X_OK),
                f"{executable}: missing executable")
    comparator = args.comparator.resolve()
    require(file_digest(comparator) == args.comparator_sha256,
            f"{comparator}: SHA-256 mismatch")
    return tree, comparator


def walk(args):
    tree, comparator = walk_environment(args)
    manifest, manifest_bytes = load_manifest(args)
    tag = f"mock-{args.board}"
    stem = f"{args.board}-{args.state}"
    label = f"board={args.board} state={args.state}"
    png, original, regions = load_reference(args, manifest)

    board_dir = tree / BINARY.parent / f"walk-{tag}"
    check_output_directory(tree, board_dir.parent)
    board_dir.mkdir(exist_ok=True)
    check_output_directory(tree, board_dir)
    run_dir = Path(tempfile.mkdtemp(prefix=f"{args.state}-", dir=board_dir))
    out = run_dir / "capture"  # The walker creates this directory and its private XDG data.
    observed_path = out / f"{stem}.observed.json"
    env = dict(os.environ, ROADSIDE_WALK_OUT=str(out), WINIT_X11_SCALE_FACTOR="1",
               XDG_DATA_HOME=str(run_dir / "xdg"),
               AETHERFALL_MOCK_ASSET_DIR=str(args.assets.resolve()),
               AETHERFALL_MOCK_OBSERVED=str(observed_path),
               AETHERFALL_MOCK_REQUESTED_STATE=args.state,
               RUST_LOG="warn,aetherfall=info,gt_playtest=info")
    ready = f"Mock ready board={args.board}"
    observed_message = f"Mock observed {label}"
    observed_pattern = observed_message.replace(" ", r"\s")
    steps = " ".join(["at:1599:899", *args.inputs.split(),
                      rf"waitlog:{observed_pattern}(?:\x1b\[[0-9;]*m)*$:30",
                      f"shot:{args.state}"])
    print(f"Mock walk {label} evidence: {out}", flush=True)
    walk_flags = subprocess.check_output(
        ["bash", Path(__file__).with_name("walk_flags.sh")], text=True
    ).splitlines()
    subprocess.run(
        [str(args.walker.resolve()), "-t", tag, "-S", "1600x900", "-c", str(tree),
         "-b", str(BINARY), "-r", ready, "-i", steps, "--", *walk_flags, "--mock-board", str(args.board)],
        cwd=tree, env=env, check=True,
    )
    check_output_directory(tree, out)

    paths = {
        "reference": out / f"{stem}.reference.png",
        "actual": out / f"{tag}-{args.state}.png",
        "regions": out / f"{stem}.regions.json",
        "observed": out / f"{stem}.actual.json",
        "diff": out / "diff.png",
        "report": out / "report.json",
    }
    game_log = out / "game.log"
    for path in (game_log, observed_path, paths["actual"]):
        check_evidence_file(path)
    for path, data in (
        (paths["reference"], png),
        (out / f"{stem}.reference.json", original),
        (out / "manifest.json", manifest_bytes),
        (out / "comparator.sha256", (args.comparator_sha256 + "\n").encode("ascii")),
    ):
        with path.open("xb") as stream:
            stream.write(data)
    write_json(paths["regions"], regions)
    check_game_log(game_log, ready, observed_message)

    observed = read_object(observed_path.read_bytes(), observed_path)
    require(
        observed.get("board") == args.board and observed.get("state") == args.state
        and observed.get("viewport") == VIEWPORT,
        f"{observed_path}: wrong board, state or viewport",
    )
    actual_digest = file_digest(paths["actual"])
    require(observed.get("png_sha256", actual_digest) == actual_digest,
            f"{observed_path}: PNG SHA-256 mismatch")
    write_json(paths["observed"], dict(observed, png_sha256=actual_digest))
    compare_capture(comparator, tree, out, paths, label)


def validate_shot(state, inputs):
    require(re.fullmatch(r"[a-z][a-z0-9_-]{0,63}", state),
            "state must be a walker shot name (lowercase letters, digits, _ or -)")
    steps = inputs.split()
    require(bool(steps) == (state != "default"), "provide inputs for a named variant only")
    require(all(not step.startswith("shot:") for step in steps),
            "the helper owns the shot; omit shot: steps from inputs")


def nonnegative_seconds(value):
    seconds = float(value)
    require(math.isfinite(seconds) and seconds >= 0, "expected finite nonnegative seconds")
    return seconds


def positive_int(value):
    require(int(value) > 0, "expected a positive integer")


# The walker forwards these actions to xinput.py, which opens an X display.
# Check their arguments here so a malformed late shot cannot start the batch.
INPUT_ARGUMENTS = {
    "at": (int, int), "move": (int, int), "scroll": (int,),
    "click": (positive_int,), "drag": (positive_int, int, int, nonnegative_seconds),
    "key": (str, nonnegative_seconds), "down": (str,), "up": (str,),
    "sleep": (nonnegative_seconds,), "center": (str,),
    "center-id": (lambda value: int(value, 0),),
    "resize": (str, positive_int, positive_int),
    "resize-id": (lambda value: int(value, 0), positive_int, positive_int),
}


def validate_batch_inputs(inputs):
    for step in inputs.split():
        try:
            require("\0" not in step, "input contains a NUL byte")
            operation, _, payload = step.partition(":")
            if operation == "waitlog":
                # Match the walker's last-colon timeout syntax.
                pattern, separator, seconds = payload.rpartition(":")
                if not separator:
                    pattern, seconds = payload, "30"
                require(pattern, "expected a waitlog pattern")
                require(nonnegative_seconds(seconds) > 0, "expected a positive timeout")
                re.compile(pattern)
                continue
            fields = INPUT_ARGUMENTS.get(operation)
            values = payload.split(":")
            require(fields and len(fields) == len(values) and all(values),
                    "expected a walker action with its arguments")
            for convert, value in zip(fields, values):
                convert(value)
        except (ValueError, re.error, OverflowError) as error:
            raise ValueError(f"invalid walker input {step!r}: {error}") from error


def batch_shots(args):
    seen = set()
    shots = []
    for index, (board_text, state, inputs) in enumerate(args.shot, start=1):
        try:
            board = int(board_text)
            require(board in BOARDS, "board must be in 1..11")
            require((board, state) not in seen, "duplicate board/state")
            validate_shot(state, inputs)
            validate_batch_inputs(inputs)
        except ValueError as error:
            raise ValueError(f"--shot {index} ({board_text} {state}): {error}") from error
        seen.add((board, state))
        shots.append(argparse.Namespace(**dict(vars(args), board=board, state=state, inputs=inputs)))
    return shots


def main(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    selection = parser.add_mutually_exclusive_group(required=True)
    selection.add_argument("--board", type=int, choices=BOARDS)
    selection.add_argument("--shot", action="append", nargs=3, metavar=("BOARD", "STATE", "INPUTS"),
                           help="repeat in capture order; give default shots empty INPUTS")
    parser.add_argument("--state", help="state for --board (default: default)")
    parser.add_argument("--inputs", help="walker actions for a --board variant")
    parser.add_argument("--references", required=True, type=Path)
    parser.add_argument("--manifest-sha256", required=True)
    parser.add_argument("--assets", required=True, type=Path)
    parser.add_argument("--comparator", required=True, type=Path)
    parser.add_argument("--comparator-sha256", required=True)
    factory = Path(os.environ.get("DF_FACTORY")
                   or Path.home() / "Projects/agentic/XPerimental/dark-factory")
    parser.add_argument("--walker", type=Path,
                        default=factory / "integrations/roadside/walk/walk.sh")
    args = parser.parse_args(argv)
    try:
        if args.shot:
            require(args.state is None and args.inputs is None, "--state and --inputs require --board")
            shots = batch_shots(args)
        else:
            args.state = "default" if args.state is None else args.state
            args.inputs = "" if args.inputs is None else args.inputs
            validate_shot(args.state, args.inputs)
            shots = [args]
    except ValueError as error:
        parser.error(str(error))
    try:
        if args.shot:
            # Validate every reference before launch. walk() rechecks the pins at use.
            walk_environment(args)
            manifest, _ = load_manifest(args)
            for shot in shots:
                load_reference(shot, manifest)
        for shot in shots:
            walk(shot)
    except (OSError, ValueError, KeyError, TypeError, IndexError, subprocess.SubprocessError) as error:
        print(f"walk_mock_ui: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
