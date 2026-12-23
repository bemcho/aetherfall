import json
import os
from pathlib import Path
import resource
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
WALK = ROOT / "tools/walk_few_threads.sh"
COMMAND = 'bash "$PWQ_TREE/tools/walk_few_threads.sh"'
USABLE = sorted(os.sched_getaffinity(0))

GAME = r'''#!/usr/bin/env python3
import json, resource, sys
print(json.dumps({"open_files": resource.getrlimit(resource.RLIMIT_NOFILE)[0], "args": sys.argv[1:]}))
'''

WALKER = r'''#!/usr/bin/env python3
import json, os, resource, subprocess, sys
from pathlib import Path

args = sys.argv[1:]
cut = args.index("--")
options = dict(zip(args[:cut:2], args[1:cut:2]))
game = args[cut + 1:]
tag = options["-t"]
out = Path(options["-c"]) / "target/playtest" / ("walk-" + tag)
assert Path(options["-b"]).name == "aetherfall"
assert options["-r"] == "Home shown after"
assert os.environ["ROADSIDE_WALK_OUT"] == ""
assert os.environ["NO_COLOR"] == "1"
assert game[-4:-1] == ["--home", "--continue", "--home-save"]
save = Path(game[-1])
assert save.parent == out / "scratch" and save.read_text() == "the fixture save"
threads = len(os.sched_getaffinity(0))
started = json.loads(subprocess.run([options["-b"], *game], cwd=options["-c"], check=True,
                                    capture_output=True, text=True).stdout)
assert started["args"] == game
(out / "launch.json").write_text(json.dumps({
    "threads": threads, "city": os.environ["AETHERFALL_CITY_DIR"],
    "game_open_files": started["open_files"],
    "walker_open_files": resource.getrlimit(resource.RLIMIT_NOFILE)[0],
    "layout": os.environ["AETHERFALL_CITY_LAYOUT_DIR"],
    "settings": (out / "data/aetherfall/settings.txt").read_text().splitlines(),
}))

fault, _, only = os.environ.get("FEW_FAULT", "").partition(":")
if only and only != str(threads):
    fault = ""
pools = {4: "io 1, async compute 2, compute 2", 8: "io 2, async compute 4, compute 4"}[threads]
if fault == "threads":
    pools = "io 4, async compute 16, compute 24"
prefix = "2026-12-23T03:18:28.279128Z  INFO aetherfall: "
log = [prefix + "Task pool threads: " + pools]
in_force = max(started["open_files"], 4096)
if fault == "limit-not-raised":
    in_force = started["open_files"]
if fault != "no-limit-line":
    log.append(prefix.replace(": ", "::open_files: ")
               + f"Open files limit: {in_force} (was {started['open_files']})")
if fault != "no-quit-key":
    log.append(prefix + "Agent playtest quit shortcut: F12")
log.append(prefix + "New Rock City checked: 191 parts, loading")
status = 0
if fault == "abort":
    log += ["thread 'IO Task Pool (0)' (1015225) has overflowed its stack",
            "fatal runtime error: stack overflow, aborting"]
    status = 134
elif fault != "no-home":
    log.append(prefix + "Home shown after 1718 ms")
extra = {
    "panic": "thread 'main' panicked at crates/aetherfall/src/main.rs:1:1:",
    "error": "2026-12-23T03:18:28.279128Z ERROR bevy_asset::server: no such file",
    "expired": "2026-12-23T03:18:28.279128Z  WARN aetherfall::scene::cover: "
               "Home loading cover expired after 10s: 5 frames",
    "hold-given-up": "2026-12-23T03:18:28.279128Z  WARN aetherfall::home::art::city: "
                     "Home: the city waits no longer for its first picture: the wait for it ran out",
}
if fault in extra:
    log.append(extra[fault])
if fault != "no-log":
    (out / "game.log").write_text("\n".join(log) + "\n")
if fault != "no-picture":
    (out / f"{tag}-home.png").write_bytes(b"picture")
sys.exit(1 if fault == "no-quit" else status)
'''


@unittest.skipIf(len(USABLE) < 8, "the walk needs 8 processor threads")
class FewThreadsWalkTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        scratch = Path(directory.name)
        self.tree = scratch / "queue checkout"
        fixture = self.tree / "data/home/saves/board_day8.ron"
        fixture.parent.mkdir(parents=True)
        fixture.write_text("the fixture save")
        walker = scratch / "factory/integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(WALKER)
        walker.chmod(0o755)
        game = self.tree / "target/playtest/aetherfall"
        game.parent.mkdir(parents=True)
        game.write_text(GAME)
        game.chmod(0o755)
        self.env = dict(os.environ, PWQ_TREE=str(self.tree), DF_FACTORY=str(scratch / "factory"),
                        AETHERFALL_CITY_WALK_DIR="/other/art", AETHERFALL_CITY_WALK_LAYOUT_DIR="/other/layout")

    def walk(self, fault="", before=()):
        return subprocess.run([*before, "bash", WALK], env=dict(self.env, FEW_FAULT=fault),
                              capture_output=True, text=True, timeout=60)

    def assert_walk_fails(self, fault, message):
        result = self.walk(fault)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(message, result.stderr)

    def launch(self, threads):
        return json.loads((self.tree / f"target/playtest/walk-few-threads-{threads}/launch.json").read_text())

    def test_opens_home_once_on_four_and_once_on_eight_threads(self):
        result = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        for threads in (4, 8):
            with self.subTest(threads=threads):
                launch = self.launch(threads)
                self.assertEqual(launch["threads"], threads)
                self.assertEqual((launch["city"], launch["layout"]), ("/other/art", "/other/layout"))
                self.assertIn("game.gardens = ultra", launch["settings"])

    def test_only_the_game_starts_with_room_for_256_open_files(self):
        self.assertEqual(self.walk().returncode, 0)
        own_limit = resource.getrlimit(resource.RLIMIT_NOFILE)[0]
        for threads in (4, 8):
            with self.subTest(threads=threads):
                launch = self.launch(threads)
                self.assertEqual(launch["game_open_files"], 256)
                self.assertEqual(launch["walker_open_files"], own_limit)

    def test_fails_when_the_game_does_not_report_a_raised_limit(self):
        for fault in ("no-limit-line", "limit-not-raised"):
            for threads in (4, 8):
                with self.subTest(fault=fault, threads=threads):
                    self.assert_walk_fails(f"{fault}:{threads}", "no line 'Open files limit: 4096")

    def test_accepts_a_city_that_stopped_waiting_for_its_first_picture(self):
        result = self.walk("hold-given-up")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_fails_when_the_game_aborts(self):
        for threads in (4, 8):
            with self.subTest(threads=threads):
                self.assert_walk_fails(f"abort:{threads}", "has overflowed its stack")

    def test_fails_when_home_does_not_show(self):
        self.assert_walk_fails("no-home", "no line 'Home shown after")

    def test_fails_when_the_game_had_another_number_of_threads(self):
        for threads in (4, 8):
            with self.subTest(threads=threads):
                self.assert_walk_fails(f"threads:{threads}", "no line 'Task pool threads: io")

    def test_fails_when_the_game_does_not_end_by_its_own_quit(self):
        self.assert_walk_fails("no-quit", "end by its own quit")
        self.assert_walk_fails("no-quit-key", "no line 'Agent playtest quit shortcut: F12'")

    def test_fails_on_any_failure_in_the_log(self):
        for fault, message in (("panic", "panicked at"), ("error", "ERROR bevy_asset"),
                               ("expired", "loading cover expired")):
            with self.subTest(fault=fault):
                self.assert_walk_fails(fault, message)

    def test_an_earlier_runs_log_and_picture_prove_nothing(self):
        for fault, message in (("no-log", "no game log"), ("no-picture", "missing ")):
            with self.subTest(fault=fault):
                self.assertEqual(self.walk().returncode, 0)
                self.assert_walk_fails(fault, message)

    def test_refuses_a_computer_with_fewer_than_eight_threads(self):
        result = self.walk(before=("taskset", "-c", ",".join(map(str, USABLE[:7]))))
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("needs 8 processor threads, this walk may use 7", result.stderr)


class RegistrationTests(unittest.TestCase):
    def test_is_registered_as_its_own_group_that_keeps_its_evidence(self):
        verify = json.loads((ROOT / "pwq.json").read_text())["phases"]["verify"]
        index = verify["run"].index(COMMAND)
        self.assertIn([index, index], verify["walk_groups"])
        self.assertIn("target/playtest/walk-*/**", verify["keep"])


if __name__ == "__main__":
    unittest.main()
