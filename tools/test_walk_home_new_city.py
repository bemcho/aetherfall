"""Offline contract tests for the two live Home walks. Never start the game."""

import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
FIXTURE = Path("data/home/saves/board_day8.ron")
HASH = "0123456789abcdef"


PLACES = [
    ("bench_hall_1", "588:382", -141, 279),
    ("bench_hall_2", "596:341", -263, 235),
    ("covenant_lamp", "724:355", -34, 244),
    ("tally_wall", "626:325", -71, 172),
    ("plot_2", "561:242", -309, -228),
    ("plot_1", "640:347", -309, -270),
    ("weigh_house", "764:386", 9, -108),
    ("vault", "710:332", 203, -175),
    ("watch_stair", "719:333", 420, -240),
    ("cradle", "581:459", 271, 73),
    ("tree_wall", "645:403", 283, 222),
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
        if index == 2 and mode == "missing":
            return
        size = (640, 360) if mode == "size" else (1280, 720)
        picture = Image.new("RGB", size, "grey")
        if mode != "blank":
            picture.putpixel((0, 0), (0 if mode == "repeat" else index, 10, 20))
        picture.save(path)
        if index == 2 and mode == "stale":
            os.utime(path, (1, 1))

    wait("Home: new city ready")
    inputs("at:640:360")
    shot("opening", 0)
    inputs("key:F1:0.2")
    lines.append("Home windows: Hidden")
    wait(lines[-1])
    events = []
    for key, pixel, x, y in PLACES:
        inputs(f"at:640:360 sleep:0.3 scroll:-36 sleep:1 at:{pixel} sleep:0.3 drag:1:0:0:0.2")
        for line in (f"Home picked {key}", f"Home fly to {key}",
                     f"Home arrived {key} x={x} y={y} distance=300"):
            wait(line)
            events.append(line)
    for index, (button, name, x, y) in enumerate(
            [("left", "ne", 101, -210), ("right", "e", 100, -183)], 1):
        inputs(("at:640:360 " if index == 1 else "") + f"key:bracket{button}:0.2")
        events.append(f"Home arrived terrace_{name} x={x} y={y} distance=40")
        wait(events[-1])
        shot(f"terrace-{name}", index)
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
    elif mode == "focus":
        events[2] = events[2].replace("-141", "-140")
    elif mode == "terrace":
        events[-1] = events[-1].replace("distance=40", "distance=41")
    lines.extend(events)


def fake_walk(args):
    tree = Path.cwd()
    tag = args[1]
    out = tree / "target/playtest" / f"walk-{tag}"
    new = tag.startswith("home-new-city.")
    mode = os.environ["CASE"] if new else "baseline"
    assert args[:15] == [
        "-t", tag, "-c", str(tree), "-b", "target/playtest/aetherfall",
        "-S", "1280x720", "-T", "600", "-F", "0", "-r", "Home shown after", "-i",
    ]
    assert not {"DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "XDG_DATA_HOME",
                "XDG_CONFIG_HOME"} & os.environ.keys()
    assert os.environ["ROADSIDE_WALK_OUT"] == ""
    assert os.environ["AETHERFALL_CITY_DIR"] == str(tree / "art")
    assert os.environ["AETHERFALL_CITY_LAYOUT_DIR"] == str(tree / "layout")
    save = out / FIXTURE.name
    assert save.read_bytes() == FIXTURE.read_bytes() and not save.samefile(FIXTURE)
    flags = ["--", "--no-frame-rate", "--no-edge-pan", "--short-splash",
             "--no-sky-flashes", "--no-sound", "--no-sky", "--home", "--continue", "--home-save", str(save)]
    assert args[16:] == flags + (["--new-city"] if new else [])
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
    if (new and mode != "missing-ready") or (not new and os.environ["CASE"] == "both-new"):
        lines.append("Home: new city ready")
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
    if new:
        city_inputs(steps, out, tag, mode, lines)
    else:
        assert not list(steps)
    log = out / "game.log"
    log.write_text("".join(f"INFO aetherfall::home: {line}\n" for line in lines))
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
                        DISPLAY="host", WAYLAND_DISPLAY="host", WAYLAND_SOCKET="host",
                        XDG_DATA_HOME="host", XDG_CONFIG_HOME="host", ROADSIDE_WALK_OUT="host",
                        AETHERFALL_CITY_DIR="host", AETHERFALL_CITY_LAYOUT_DIR="host")

    def walk(self, case):
        return subprocess.run(["bash", TOOLS / "walk_home_new_city.sh"], cwd=self.tree,
                              env=dict(self.env, CASE=case), capture_output=True, text=True)

    def test_live_pair(self):
        result = self.walk("ok")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"tick 1800 hash {HASH}", result.stdout)
        self.assertIn("Manual review", result.stdout)
        self.assertEqual((self.tree / FIXTURE).read_bytes(), (TOOLS.parent / FIXTURE).read_bytes())

    def test_bad_evidence(self):
        for case in ("walker", "parity", "wrong-path", "tick", "preview", "live", "missing-ready",
                     "both-new", "fallback", "preview-later", "extra-load", "wrong-save",
                     "expired", "error", "clock", "stale-log", "request-only", "no-pick",
                     "no-flight", "duplicate", "order", "focus", "terrace", "missing", "size",
                     "blank", "repeat", "stale"):
            with self.subTest(case=case):
                result = self.walk(case)
                self.assertNotEqual(result.returncode, 0)
                self.assertNotIn("Traceback", result.stderr)


if __name__ == "__main__":
    if Path(__file__).name == "walk.sh":
        fake_walk(sys.argv[1:])
    else:
        unittest.main()
