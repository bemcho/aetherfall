"""Offline contract tests for the default Home walk and city refusals. Never start the game."""

import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
FIXTURE = Path("data/home/saves/board_day8.ron")
HASH = "fc46364c22de369c"
# The game's graphics memory lines as walk 58 logged them, at quit also with the mark of an early
# reading. "memory" holds every allowed form; each other case holds one line that must stay an event.
SHOWN_MEMORY = ("Home: graphics memory moment=home-shown use_mib=1745 first_budget_mib=14706 "
                "card_mib=16311")
QUIT_MEMORY = SHOWN_MEMORY.replace("home-shown use_mib", "quit peak_mib")
EARLY = " reading=may-be-before-the-moment"
BAD_MEMORY = {
    "memory-trailing": SHOWN_MEMORY + " extra",
    "memory-early-quit": QUIT_MEMORY + EARLY,
    "memory-wrong-amount": SHOWN_MEMORY.replace("use_mib", "peak_mib"),
    "memory-no-number": SHOWN_MEMORY.replace("1745", "many"),
    "memory-other-moment": SHOWN_MEMORY.replace("home-shown", "gardens-fitted quality=off plants_mib=0"),
}
MEMORY_LINES = {"memory": [SHOWN_MEMORY, SHOWN_MEMORY + EARLY, QUIT_MEMORY],
                **{case: [line] for case, line in BAD_MEMORY.items()}}


PLACES = [
    ("bench_hall_1", "588:386", -141, 279),
    ("bench_hall_2", "596:344", -263, 235),
    ("covenant_lamp", "723:360", -34, 244),
    ("tally_wall", "630:324", -62, 141),
    ("plot_2", "577:256", -251, -241),
    ("plot_1", "619:360", -309, -241),
    ("weigh_house", "763:403", 9, -108),
    ("vault", "709:342", 203, -175),
    ("watch_stair", "718:336", 420, -240),
    ("cradle", "581:462", 271, 73),
    ("tree_wall", "644:406", 283, 222),
]

PRESETS = [
    ("bracketleft", "terrace_ne", 101, -210),
    ("bracketright", "terrace_e", 100, -183),
    ("KP_Divide", "street_ne", 120, -223),
    ("KP_Multiply", "street_e", 138, -183),
    ("KP_Add", "north_row", 175, -235),
    ("KP_Subtract", "compass_vault", 205, -132),
]


def city_inputs(steps, out, tag, mode, lines):
    from PIL import Image

    # Check the actual waits against independent game lines before corrupting evidence.
    def wait(line):
        token = next(steps)
        assert token.startswith("waitlog:"), token
        pattern = token.removeprefix("waitlog:").rsplit(":", 1)[0]
        assert re.search(pattern, "INFO aetherfall: " + line), (token, line)
        assert not re.search(pattern, line + " extra"), token

    def inputs(sequence):
        for token in sequence.split():
            assert next(steps) == token, token

    def shot(name, index):
        inputs(f"sleep:1 shot:{name}")
        path = out / f"{tag}-{name}.png"
        if (index == 2 and mode == "missing") or mode == f"missing-{name}":
            return
        size = (640, 360) if mode == "size" else (1280, 720)
        picture = Image.new("RGB", size, "grey")
        if mode != "blank":
            repeat = mode in ("repeat", f"repeat-{name}")
            picture.putpixel((0, 0), (0 if repeat else index, 10, 20))
        picture.save(path)
        if index == 2 and mode == "stale":
            os.utime(path, (1, 1))

    wait("Home: new city ready")
    inputs("at:640:360")
    shot("opening", 0)
    inputs("key:F1:0.2")
    lines.append("Home windows: Hidden")
    wait(lines[-1])
    inputs("key:L:0.2")
    lines.append("City names: Hidden")
    wait(lines[-1])
    events = []
    for key, pixel, x, y in PLACES:
        inputs(f"at:640:360 sleep:0.3 scroll:-36 sleep:1 at:{pixel} sleep:0.3 drag:1:0:0:0.2")
        for line in (f"Home picked {key}", f"Home fly to {key}",
                     f"Home arrived {key} x={x} y={y} distance=300"):
            wait(line)
            events.append(line)
    inputs("at:640:360")
    for index, (button, name, x, y) in enumerate(PRESETS, 1):
        inputs(f"key:{button}:0.2")
        events.append(f"Home arrived {name} x={x} y={y} distance=40")
        wait(events[-1])
        shot_name = name.replace("_", "-")
        if mode == f"wrong-{shot_name}":
            events[-1] = events[-1].replace(f"x={x}", f"x={x + 1}")
        elif mode == f"distance-{shot_name}":
            events[-1] = events[-1].replace("distance=40", "distance=41")
        elif mode == f"no-arrival-{shot_name}":
            events.pop()
        shot(shot_name, index)
    # Back next to the opening's focus, the selection cleared, names and windows shown and the
    # tree wall board closed, then the five label poses.
    inputs("at:640:360 sleep:0.3 scroll:-36 sleep:1 at:537:448 sleep:0.3 drag:1:0:0:0.2")
    for line in ("Home picked tally_wall", "Home fly to tally_wall",
                 "Home arrived tally_wall x=-62 y=141 distance=300"):
        wait(line)
        events.append(line)
    inputs("at:640:360 scroll:-6 sleep:1 at:60:400 sleep:0.3 drag:1:0:0:0.2 sleep:0.5 key:F1:0.2")
    events.append("Home windows: Shown")
    wait(events[-1])
    # A count taken while the walk's own setup covers the Table: --after must pass over it.
    covered = "Labels fanned: shown=17 hidden=6 overlaps=0 far=15"
    lines.append(covered)
    inputs("at:280:146 sleep:0.3 drag:1:0:0:0.2 sleep:0.5 key:L:0.2")
    lines.append("City names: Shown")
    wait(lines[-1])
    if mode == "board-left-open":
        lines.append(covered)
    shot("labels-opening", 7)
    inputs(" ".join(["at:900:420 drag:3:0:280:0.3"] * 3))
    shot("labels-topdown", 8)
    inputs(" ".join(["at:900:420 drag:3:0:-280:0.3"] * 3))
    shot("labels-low", 9)
    inputs("at:900:420 drag:3:0:200:0.3 at:640:360 scroll:7")
    shot("labels-222m", 10)
    inputs("scroll:-36")
    shot("labels-2400m", 11)
    if mode != "no-fan-count":
        lines.append(f"Labels fanned: shown=24 hidden=0 overlaps={int(mode == 'fan-overlap')} far=0")
    assert not list(steps)
    if mode == "request-only":
        events.pop(2)
    elif mode == "no-pick":
        events.pop(0)
    elif mode == "no-flight":
        events.pop(1)
    elif mode == "duplicate":
        events.insert(4, events[3])
    elif mode == "order":
        events[0], events[1] = events[1], events[0]
    elif mode == "building-order":
        events[-2], events[-1] = events[-1], events[-2]
    elif mode == "focus":
        events[2] = events[2].replace("-141", "-140")
    lines.extend(events)


def refusal(out, kind, save, mode):
    art = Path(os.environ["AETHERFALL_CITY_DIR"])
    layout = Path(os.environ["AETHERFALL_CITY_LAYOUT_DIR"])
    assert art == out / "art" and layout == out / "layout"
    if kind == "missing":
        assert not art.exists() and not layout.exists()
    else:
        assert kind == "invalid"
        for path in (art / "threshold/placement.json", art / "release-2c4e6706/parts.json",
                     layout / "table_city.ron", layout / "heights.bin"):
            assert path.read_bytes() == b"invalid\n"
    refused = f"Home: city unavailable reason={kind}"
    stopped = "Home: city stopped steps=0 writes=0 renames=0"
    lines = [refused, stopped]
    if mode == "crash":
        sys.exit(101)
    elif mode == "unrelated":
        lines = ["Home: pack unavailable", stopped]
    elif mode == "wrong-reason":
        lines[0] = "Home: city unavailable reason=other"
    elif mode == "no-counters":
        lines.pop()
    elif mode == "reversed":
        lines.reverse()
    elif mode in ("steps", "writes", "renames"):
        lines[1] = stopped.replace(mode + "=0", mode + "=1")
    elif mode == "malformed":
        lines[1] += " extra"
    elif mode == "rewrite":
        save.write_bytes(save.read_bytes())
    elif mode == "replace":
        copy = save.with_suffix(".tmp")
        copy.write_bytes(save.read_bytes())
        copy.replace(save)
    elif mode == "metadata":
        save.chmod(0o400)
    elif mode == "changed":
        save.write_text("changed on quit")
    elif mode == "aside":
        save.rename(save.with_suffix(".bad"))
    elif mode == "slots":
        (save.parent / (save.stem + "-slots")).mkdir()
    elif mode == "sidecar":
        (save.parent / ".tmp").touch()
    extras = {
        "ready": "Home: new city ready",
        "shown": "Home shown after 820 ms",
        "live": f"Home view: live Home at tick 1800 hash {HASH}",
        "save": f"Home 1800: saved {save} hash {HASH}",
        "step": "Home 1801 hash 123",
        "aside-log": "Home: damaged save was kept as backup",
        "panic": "thread main panicked at startup",
        "fallback": "falling back to old city",
        "duplicate": stopped,
    }
    if mode in extras:
        lines.append(extras[mode])
    return lines


def fake_walk(args):
    tree = Path.cwd()
    tag = args[1]
    out = tree / "target/playtest" / f"walk-{tag}"
    kind = tag.split(".")[0].removeprefix("home-city-")
    target, _, case = os.environ["CASE"].partition(":")
    mode = case if target == kind else "ok"
    ready = "Home shown after" if kind == "live" else f"Home: city unavailable reason={kind}"
    with Path("calls").open("a") as calls:
        print(kind, file=calls)
    assert args[:15] == [
        "-t", tag, "-c", str(tree), "-b", "target/playtest/aetherfall",
        "-S", "1280x720", "-T", "600", "-F", "0", "-r", ready, "-i",
    ]
    assert not {"DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "XDG_DATA_HOME",
                "XDG_CONFIG_HOME"} & os.environ.keys()
    assert os.environ["ROADSIDE_WALK_OUT"] == ""
    assert (out / "data/aetherfall/settings.txt").read_text() == (
        "game.gfx_aa = smaa\ngame.gardens = off\ngame.clouds = off\ngame.tooltips = off\ngame.next_step = off\n")
    save = out / "scratch" / FIXTURE.name
    assert save.read_bytes() == FIXTURE.read_bytes() and not save.samefile(FIXTURE)
    flags = ["--", "--no-frame-rate", "--no-edge-pan", "--short-splash",
             "--no-sky-flashes", "--no-sound", "--still-people", "--no-sky", "--home", "--continue", "--home-save", str(save)]
    assert args[16:] == flags
    key = "Q" if mode == "quit-q" else "F12"
    shortcut = "" if mode == "no-shortcut" else f"Agent playtest quit shortcut: {key}\n"
    if kind != "live":
        assert args[15] == "sleep:1"
        lines = ["Home news: no digest", *refusal(out, kind, save, mode)]
        (out / "game.log").write_text(shortcut +
                                      "".join(f"INFO aetherfall: {line}\n" for line in lines))
        return
    assert os.environ["AETHERFALL_CITY_DIR"] == os.environ["EXPECTED_CITY_ART"]
    assert os.environ["AETHERFALL_CITY_LAYOUT_DIR"] == os.environ["EXPECTED_CITY_LAYOUT"]
    save.write_text("changed on exit")
    if mode == "walker":
        sys.exit(7)

    digest = "f" * 16 if mode == "parity" else HASH
    loaded = FIXTURE if mode == "wrong-path" else save
    tick = 1801 if mode == "tick" else 1800
    view = "Rock City" if mode == "preview" else "live Home"
    lines = [
        f"Home {tick}: loaded {loaded} hash {digest}",
        f"Home view: {view} at tick {tick} hash {'0' * 16 if mode == 'live' else digest}",
        "Home shown after 820 ms",
    ]
    if mode != "missing-ready":
        lines.append("Home: new city ready")
    if mode == "load-only-wrong":
        lines[0] = lines[0].replace(HASH, "0" * 16)
    if mode == "malformed":
        lines[0] += " extra"
    if mode == "no-load":
        lines.pop(0)
    extras = {
        "fallback": "New Rock City unavailable, the old city stays: bad layout",
        "preview-later": f"Home view: Rock City at tick 1800 hash {digest}",
        "extra-load": lines[0],
        "wrong-save": f"Home 1800: saved elsewhere hash {digest}",
        "expired": "Home loading cover expired",
        "error": "ERROR render failure",
        "clock": "Home speed: 1x",
    }
    if mode in extras:
        lines.append(extras[mode])
    steps = iter(args[15].split())
    live = next(steps)
    assert live.startswith("waitlog:") and re.search(
        live[8:].rsplit(":", 1)[0], f"Home view: live Home at tick 1800 hash {HASH}")
    city_inputs(steps, out, tag, mode, lines)
    if mode == "late-load":
        lines.append(lines.pop(0))
    elif mode != "load-first":
        lines.insert(1, "Home ready")
        lines.insert(0, lines.pop(2))
    lines.insert(0, "WARN winit: error setting XSETTINGS")
    lines.insert(0, "WARN renderer: using fallback font")
    lines.append(f"Home 1800: saved {save} hash {digest}")
    lines += MEMORY_LINES.get(mode, [])
    log = out / "game.log"
    prefix = f"INFO aetherfall: {shortcut}" if shortcut else ""
    log.write_text(prefix + "".join(f"INFO aetherfall::home: {line}\n" for line in lines))
    if mode == "stale-log":
        os.utime(log, (1, 1))


class LiveCityWalk(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tree = tree = Path(tmp.name).resolve()
        binary = tree / "target/playtest/aetherfall"
        walker = tree / "integrations/roadside/walk/walk.sh"
        for path in (binary, walker, tree / FIXTURE, tree / "layout/table_city.ron",
                     tree / "layout/heights.bin"):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.touch()
        binary.chmod(0o700)
        walker.write_text(f"#!{sys.executable}\n" + Path(__file__).read_text())
        walker.chmod(0o700)
        (tree / FIXTURE).write_bytes((TOOLS.parent / FIXTURE).read_bytes())
        (tree / "art").mkdir()
        self.env = dict(os.environ, DF_FACTORY=str(tree), PWQ_TREE=str(tree), PWQ_OUT=str(tree),
                        PWQ_GPU_TARGET="90", AETHERFALL_CITY_WALK_DIR=str(tree / "art"),
                        AETHERFALL_CITY_WALK_LAYOUT_DIR=str(tree / "layout"),
                        EXPECTED_CITY_ART=str(tree / "art"), EXPECTED_CITY_LAYOUT=str(tree / "layout"),
                        DISPLAY="host", WAYLAND_DISPLAY="host", WAYLAND_SOCKET="host",
                        XDG_DATA_HOME="host", XDG_CONFIG_HOME="host", ROADSIDE_WALK_OUT="host",
                        AETHERFALL_CITY_DIR="host", AETHERFALL_CITY_LAYOUT_DIR="host")

    def walk(self, case):
        return subprocess.run(["bash", TOOLS / "walk_home_new_city.sh"], cwd=self.tree,
                              env=dict(self.env, CASE=case), capture_output=True, text=True)

    def test_default_and_refusals(self):
        result = self.walk("ok")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.tree / "calls").read_text().splitlines(), ["live", "missing", "invalid"])
        self.assertIn(f"tick 1800 hash {HASH}", result.stdout)
        self.assertIn("Manual review", result.stdout)
        self.assertEqual((self.tree / FIXTURE).read_bytes(), (TOOLS.parent / FIXTURE).read_bytes())

    def test_installed_defaults_and_independent_overrides(self):
        # The fake walker compares path strings without opening installed city files.
        # The installed release under the player's own HOME, never the retired city folder.
        self.env["HOME"] = "/player home"
        default = "/player home/.local/share/aetherfall/release-2c4e6706-r26/city"
        art = "AETHERFALL_CITY_WALK_DIR"
        layout = "AETHERFALL_CITY_WALK_LAYOUT_DIR"
        for overrides, expected_art, expected_layout in [
            ({}, default, default),
            ({art: "", layout: ""}, default, default),
            ({art: "/fake city/art"}, "/fake city/art", default),
            ({layout: "/fake city/layout"}, default, "/fake city/layout"),
        ]:
            with self.subTest(overrides=overrides):
                self.env.pop(art, None)
                self.env.pop(layout, None)
                self.env.update(overrides, EXPECTED_CITY_ART=expected_art,
                                EXPECTED_CITY_LAYOUT=expected_layout)
                result = self.walk("ok")
                self.assertEqual(result.returncode, 0, result.stderr)

    def test_load_first(self):
        result = self.walk("live:load-first")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_fixture_drift(self):
        (self.tree / FIXTURE).write_text("drift")
        result = self.walk("ok")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Unexpected board_day8 fixture", result.stderr)
        self.assertFalse((self.tree / "calls").exists())

    def test_requires_f12_in_each_run(self):
        for kind in ("live", "missing", "invalid"):
            for case in ("no-shortcut", "quit-q"):
                with self.subTest(kind=kind, case=case):
                    result = self.walk(f"{kind}:{case}")
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(f"Home {kind} evidence", result.stdout)
                    self.assertIn("missing F12 quit contract", result.stderr)

    def test_bad_refusal(self):
        for index, case in enumerate((
                "crash", "unrelated", "wrong-reason", "no-counters", "reversed", "steps",
                "writes", "renames", "malformed", "rewrite", "replace", "metadata", "changed",
                "aside", "slots", "sidecar", "ready", "shown", "live", "save", "step",
                "aside-log", "panic", "fallback", "duplicate")):
            kind = ("missing", "invalid")[index % 2]
            with self.subTest(case=case):
                result = self.walk(f"{kind}:{case}")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"Home {kind} evidence", result.stdout)
                self.assertNotIn("Traceback", result.stderr)

    def test_the_games_memory_lines_are_no_events(self):
        result = self.walk("live:memory")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_any_other_memory_line_stays_an_event(self):
        for case in BAD_MEMORY:
            with self.subTest(case=case):
                result = self.walk("live:" + case)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("expected ordered live view", result.stderr)

    def test_building_arrival_order(self):
        result = self.walk("live:building-order")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("expected ordered live view", result.stderr)

    def test_each_street_and_building_requires_exact_arrival_and_distinct_picture(self):
        for shot in ("street-ne", "street-e", "north-row", "compass-vault"):
            for case, reason in (
                    (f"no-arrival-{shot}", "expected ordered live view"),
                    (f"distance-{shot}", "expected ordered live view"),
                    (f"wrong-{shot}", "expected ordered live view"),
                    (f"missing-{shot}", "Missing, stale or out-of-order evidence"),
                    (f"repeat-{shot}", "Blank or repeated picture")):
                with self.subTest(case=case):
                    result = self.walk("live:" + case)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(reason, result.stderr)

    def test_the_label_poses_need_the_games_fan_count_clean(self):
        for case, reason in (("fan-overlap", "overlaps=1"),
                             ("board-left-open", "hidden=6"),
                             ("no-fan-count", "no 'Labels fanned' line"),
                             ("missing-labels-topdown", "Missing, stale or out-of-order evidence"),
                             ("repeat-labels-low", "Blank or repeated picture")):
            with self.subTest(case=case):
                result = self.walk("live:" + case)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)

    def test_bad_evidence(self):
        for case in ("walker", "parity", "wrong-path", "tick", "preview", "live", "missing-ready",
                     "load-only-wrong", "malformed", "no-load", "late-load", "fallback", "preview-later", "extra-load", "wrong-save",
                     "expired", "error", "clock", "stale-log", "request-only", "no-pick",
                     "no-flight", "duplicate", "order", "focus", "distance-terrace-e", "missing", "size",
                     "blank", "repeat", "stale"):
            with self.subTest(case=case):
                result = self.walk("live:" + case)
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn("Traceback", result.stderr)


if __name__ == "__main__":
    if Path(__file__).name == "walk.sh":
        fake_walk(sys.argv[1:])
    else:
        unittest.main()
