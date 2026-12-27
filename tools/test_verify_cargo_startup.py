import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import unittest
import zlib


LAUNCHER = Path(__file__).with_name("verify_cargo_startup.sh").resolve()
SAVED = "display.mode = windowed\ndisplay.size = 1920x1080\n"
FORMS = ("root", "member", "package")

WALKER = r'''#!/usr/bin/env python3
import os
from pathlib import Path
import shutil
import subprocess
import sys

args = sys.argv[1:]
options = dict(zip(args[:12:2], args[1:12:2]))
tree = Path(options["-c"])
tag = options["-t"]
form = tag.removeprefix("cargo-")
out = Path(os.environ["ROADSIDE_WALK_OUT"])
assert out == Path(os.environ["PWQ_OUT"]) / "cargo-startup" / form
assert os.environ["XDG_DATA_HOME"] == str(out.parent)
assert os.environ["XAUTHORITY"] == "/dev/null"
assert os.environ["PWQ_GPU_TARGET"] == ""
assert "DISPLAY" not in os.environ and "WAYLAND_DISPLAY" not in os.environ
assert options["-r"] == "Home shown after" and options["-S"] == "2560x1440"
assert options["-b"] == str(tree / "tools/verify_cargo_startup.sh")
assert args[12:] == ["--", "--launch", form, "--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--no-sky"]

out.mkdir()
steps = options["-i"].split()
(out / "steps.txt").write_text("\n".join(steps) + "\n")
env = dict(os.environ, DISPLAY=":77", XDG_DATA_HOME=str(out / "data"))
with (out / "game.log").open("w") as log:
    game = subprocess.run([options["-b"], *args[13:], "--agent-playtest", "--continue"],
                          env=env, stdout=log, stderr=subprocess.STDOUT)
if game.returncode:
    sys.exit(game.returncode)

fault = os.environ["PROBE_FAULT"] if form == os.environ["PROBE_FORM"] else ""
launch_time = (out / "launch.txt").stat().st_mtime_ns
shots = [step.removeprefix("shot:") for step in steps if step.startswith("shot:")]
for index, name in enumerate(shots, start=1):
    shot_fault = fault if name == os.environ["PROBE_SHOT"] else ""
    if shot_fault == "missing":
        continue
    frame = {"dimensions": "small", "pause": "pause", "home": "startup"}.get(shot_fault, name)
    if shot_fault in ("header-only", "bad-pixels", "short-end", "bad-crc"):
        frame = shot_fault
    source = Path(os.environ["PROBE_FRAMES"]) / f"{frame}.png"
    capture = out / f"{tag}-{name}.png"
    if shot_fault == "symlink":
        capture.symlink_to(source)
        continue
    shutil.copyfile(source, capture)
    # Model the delays between captures without sleeping in the fake walk.
    offsets = {"stale": -1_000_000_000, "out-of-order": 500_000_000}
    timestamp = launch_time + offsets.get(shot_fault, index * 1_000_000_000)
    os.utime(capture, ns=(timestamp, timestamp))
sys.exit(23 if fault == "walk-exit" else 0)
'''

CARGO = r'''#!/usr/bin/env python3
import os
from pathlib import Path
import sys

args = sys.argv[1:]
tree = Path(os.environ["PWQ_TREE"])
if args == ["build", "-p", "aetherfall"]:
    assert Path.cwd() == tree
    sys.exit(0)

out = Path(os.environ["ROADSIDE_WALK_OUT"])
form = out.name
assert Path.cwd() == (tree / "crates/aetherfall" if form == "member" else tree)
selection = ["-p", "aetherfall"] if form == "package" else []
assert args == ["run", *selection, "--", "--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--no-sky", "--agent-playtest", "--continue"]
assert os.environ["DISPLAY"] == ":77"
assert os.environ["WINIT_X11_SCALE_FACTOR"] == "1"
for name in ("data", "config", "cache", "state", "runtime"):
    assert os.environ[f"XDG_{name.upper()}_HOME" if name != "runtime" else "XDG_RUNTIME_DIR"] == str(out / name)
for name in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DBUS_SESSION_BUS_ADDRESS", "BEVY_ASSET_ROOT"):
    assert name not in os.environ
settings = out / "data/aetherfall/settings.txt"
saved = "display.mode = windowed\ndisplay.size = 1920x1080\n"
assert settings.read_text() == (out / "settings.before.txt").read_text() == saved
if form == "root" and os.environ.get("PROBE_ROOT") in ("skip", "failed-after-start"):
    if os.environ["PROBE_ROOT"] == "failed-after-start":
        print("Home ready")
    print("error: `cargo run` could not determine which binary to run.")
    sys.exit(101)

fault = os.environ["PROBE_FAULT"] if form == os.environ["PROBE_FORM"] else ""
window = "1280x720" if fault == "fallback" else "1920x1080"
print(f"Display settings: file={settings} mode=windowed size=1920x1080 window={window}")
print("Home ready")
view = "Rock City" if fault == "rock-city" else "live Home"
print(f"Home view: {view} at tick 0 hash 0123456789abcdef")
print("Home shown after 2500 ms")
print("Game ready")
if fault != "no-quit":
    print("Agent playtest quit shortcut: F12")
if fault == "lost-settings":
    settings.unlink()
'''


def write_frame(path, width=1920, faces=(), bad_pixels=False):
    def chunk(name, data):
        payload = name + data
        return struct.pack(">I", len(data)) + payload + struct.pack(">I", zlib.crc32(payload))

    height = 1080
    rows = bytearray((1 + width * 3) * height)
    for left, top, face_width, face_height in faces:
        for y in range(top, top + face_height):
            offset = y * (1 + width * 3) + 1 + left * 3
            rows[offset:offset + face_width * 3] = bytes((214, 169, 71)) * face_width
    if bad_pixels:
        rows[0] = 255  # Invalid PNG scanline filter with correct chunk checksums.
    path.write_bytes(b"\x89PNG\r\n\x1a\n"
                     + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


class CargoStartupTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        directory = tempfile.TemporaryDirectory()
        cls.addClassCleanup(directory.cleanup)
        cls.frames = Path(directory.name)
        write_frame(cls.frames / "startup.png")
        write_frame(cls.frames / "settings.png", faces=(
            (705, 36, 75, 32), (705, 90, 510, 38), (705, 324, 510, 44),
        ))
        write_frame(cls.frames / "pause.png", faces=((720, 470, 480, 40),))
        write_frame(cls.frames / "small.png", width=1919)
        write_frame(cls.frames / "bad-pixels.png", bad_pixels=True)
        startup = (cls.frames / "startup.png").read_bytes()
        (cls.frames / "header-only.png").write_bytes(startup[:24])
        (cls.frames / "short-end.png").write_bytes(startup[:-4])
        bad_crc = bytearray(startup)
        bad_crc[-13] ^= 1  # Last byte of the IDAT checksum, before IEND.
        (cls.frames / "bad-crc.png").write_bytes(bad_crc)

    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        scratch = Path(directory.name)
        tree = scratch / "queue checkout"
        self.launcher = tree / "tools" / LAUNCHER.name
        self.launcher.parent.mkdir(parents=True)
        shutil.copy2(LAUNCHER, self.launcher)
        shutil.copy2(LAUNCHER.with_name("walk_flags.sh"), self.launcher.parent)
        (tree / "crates/aetherfall").mkdir(parents=True)
        factory = scratch / "factory"
        self.executable(factory / "integrations/roadside/walk/walk.sh", WALKER)
        self.executable(scratch / "bin/cargo", CARGO)
        self.personal = scratch / "inherited-data/aetherfall/settings.txt"
        self.personal.parent.mkdir(parents=True)
        self.personal.write_text("sentinel\n")
        self.env = dict(os.environ, PWQ_TREE=str(tree), DF_FACTORY=str(factory), PWQ_JOBS="1",
                        XDG_DATA_HOME=str(self.personal.parents[1]), DISPLAY=":8",
                        WAYLAND_DISPLAY="inherited", WAYLAND_SOCKET="3",
                        DBUS_SESSION_BUS_ADDRESS="inherited", BEVY_ASSET_ROOT="inherited",
                        PROBE_FRAMES=str(self.frames), PROBE_ROOT="", PROBE_FAULT="",
                        PROBE_FORM="member", PROBE_SHOT="settings",
                        PATH=f"{scratch / 'bin'}:{os.environ['PATH']}")
        self.output = scratch / "output"

    @staticmethod
    def executable(path, script):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(script)
        path.chmod(0o755)

    def probe(self, output=None, **options):
        output = output or self.output
        output.mkdir(exist_ok=True)
        return subprocess.run([self.launcher], env=dict(self.env, PWQ_OUT=str(output), **options),
                              capture_output=True, text=True, timeout=30)

    def test_supported_forms_capture_home_and_settings_in_order(self):
        result = self.probe()
        self.assertEqual(result.returncode, 0, result.stderr)
        for form in FORMS:
            with self.subTest(form=form):
                out = self.output / "cargo-startup" / form
                self.assertIn(f"PASS form={form}", result.stdout)
                steps = (out / "steps.txt").read_text().splitlines()
                self.assertEqual([step for step in steps if not step.startswith("sleep:")], [
                    "shot:startup", "key:Escape:0.1", "key:Up:0.1", "key:Up:0.1", "key:Return:0.1",
                    "at:4:4", "shot:settings", "key:Escape:0.1", "key:Escape:0.1", "key:F9:0.2",
                    r"waitlog:Game\sready:30",
                ])
                for name in ("startup", "settings"):
                    self.assertEqual((out / f"cargo-{form}-{name}.png").read_bytes(),
                                     (self.frames / f"{name}.png").read_bytes())
                self.assertEqual((out / "data/aetherfall/settings.txt").read_text(), SAVED)
        self.assertEqual(self.personal.read_text(), "sentinel\n")

    def test_root_cargo_selection_skip_is_distinct_from_a_failed_walk(self):
        for root, outcome, status in (("skip", "SKIP", 0), ("failed-after-start", "FAIL", 1)):
            with self.subTest(root=root):
                result = self.probe(self.output.with_name(root), PROBE_ROOT=root)
                self.assertEqual(result.returncode, status, result.stderr)
                self.assertIn(f"{outcome} form=root", result.stdout + result.stderr)
                self.assertIn("PASS form=member", result.stdout)
                self.assertIn("PASS form=package", result.stdout)

    def test_rejects_missing_wrong_size_or_wrong_screen_settings_capture(self):
        for fault, message in (("missing", "missing PNG capture"), ("dimensions", "1919x1080"),
                               ("pause", "Settings Display panel"), ("home", "Settings Display panel")):
            with self.subTest(fault=fault):
                result = self.probe(self.output.with_name(fault), PROBE_FAULT=fault)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn("FAIL form=member", result.stderr)
                self.assertIn("cargo-member-settings.png", result.stderr)
                self.assertIn(message, result.stderr)
                self.assertIn("PASS form=package", result.stdout)

    def test_requires_fresh_decodable_ordered_captures(self):
        cases = (
            ("member", "startup", "header-only", "cannot decode PNG"),
            ("package", "settings", "short-end", "cannot decode PNG"),
            ("package", "startup", "bad-pixels", "cannot decode PNG"),
            ("member", "startup", "bad-crc", "cannot decode PNG"),
            ("member", "settings", "symlink", "not a regular PNG file"),
            ("package", "startup", "symlink", "not a regular PNG file"),
            ("member", "startup", "stale", "not written after this Cargo launch"),
            ("package", "settings", "stale", "not written after this Cargo launch"),
            ("package", "settings", "out-of-order", "must be captured after"),
            ("package", "startup", "dimensions", "1919x1080"),
            ("member", "startup", "missing", "missing PNG capture"),
        )
        for form, name, fault, message in cases:
            with self.subTest(form=form, name=name, fault=fault):
                result = self.probe(self.output.with_name(f"{form}-{name}-{fault}"),
                                    PROBE_FORM=form, PROBE_SHOT=name, PROBE_FAULT=fault)
                self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                self.assertIn(f"FAIL form={form}", result.stderr)
                self.assertIn(f"cargo-{form}-{name}.png", result.stderr)
                self.assertIn(message, result.stderr)
                self.assertNotIn(f"PASS form={form}", result.stdout)

    def test_rejects_reuse_of_complete_previous_evidence(self):
        result = self.probe()
        self.assertEqual(result.returncode, 0, result.stderr)
        previous = self.output / "cargo-startup/summary.txt"
        summary = previous.read_bytes()
        result = self.probe(PROBE_FAULT="missing")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("mkdir:", result.stderr)
        self.assertNotIn("PASS form=", result.stdout)
        self.assertEqual(previous.read_bytes(), summary)

    def test_preserves_failure_checks_after_the_new_capture(self):
        faults = (("fallback", "FALLBACK"), ("lost-settings", "saved display values were lost"),
                  ("no-quit", "no F12 quit shortcut"), ("rock-city", "did not open live Home"),
                  ("walk-exit", "F12 shutdown failed"))
        for fault, message in faults:
            with self.subTest(fault=fault):
                result = self.probe(self.output.with_name(fault), PROBE_FAULT=fault)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn("FAIL form=member", result.stderr)
                self.assertIn(message, result.stderr)


if __name__ == "__main__":
    unittest.main()
