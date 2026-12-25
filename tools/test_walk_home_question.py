"""Check the Home question walk's Library dismissal evidence on synthetic pictures. No test needs X or the game."""

import contextlib
import io
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

from PIL import Image, ImageDraw

TOOLS = Path(__file__).resolve().parent
CHECKER = TOOLS / "check_library_closed.py"
WALK = TOOLS / "walk_home_question.sh"
PICK = TOOLS / "home_world_pick.sh"
sys.path.insert(0, str(TOOLS))
import check_library_closed  # noqa: E402

TABLE = (176, 150, 100)
LIBRARY = (28, 34, 44)


def board(path, library_share=0.0):
    """A 1280x720 picture of the Table; `library_share` of the panel's rows are covered by the Library."""
    image = Image.new("RGB", (1280, 720), TABLE)
    draw = ImageDraw.Draw(image)
    draw.rectangle((20, 20, 300, 200), fill=(90, 70, 40))  # Another window, outside the panel.
    left, top, right, bottom = check_library_closed.PANEL_BOX
    if library_share:
        covered = top + round((bottom - top) * library_share)
        draw.rectangle((left, top, right, covered), fill=LIBRARY)
    image.save(path)
    return path


def run_checker(reference, *captures):
    return subprocess.run(
        [sys.executable, "-B", str(CHECKER), str(reference), *map(str, captures)],
        capture_output=True, text=True, check=False)


class LibraryDismissal(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.addCleanup(self.directory.cleanup)
        self.root = Path(self.directory.name)
        self.reference = board(self.root / "proved.png")

    def capture(self, number, library_share):
        return board(self.root / f"library-closed-{number}.png", library_share)

    def test_close_dismissed_on_the_first_capture_passes(self):
        captures = [self.capture(1, 0.0), self.capture(2, 0.0)]
        result = run_checker(self.reference, *captures)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("capture 1 of 2", result.stdout)

    def test_delayed_close_dismissed_on_a_later_capture_passes(self):
        captures = [self.capture(1, 1.0), self.capture(2, 1.0), self.capture(3, 0.0), self.capture(4, 0.0)]
        result = run_checker(self.reference, *captures)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("capture 3 of 4", result.stdout)
        self.assertIn("library-closed-3.png", result.stdout)

    def test_persistent_failure_names_the_failed_step_and_the_last_capture(self):
        captures = [self.capture(number, 1.0) for number in range(1, 5)]
        result = run_checker(self.reference, *captures)
        self.assertEqual(result.returncode, 1)
        self.assertIn("Library close not dismissed", result.stderr)
        self.assertIn("none of 4 captures", result.stderr)
        self.assertIn(str(captures[-1]), result.stderr)
        self.assertNotIn("reopen", result.stderr)

    def test_a_faded_library_still_covering_half_the_panel_is_not_dismissed(self):
        result = run_checker(self.reference, self.capture(1, 0.5))
        self.assertEqual(result.returncode, 1)

    def test_changes_outside_the_panel_do_not_count(self):
        capture = board(self.root / "library-closed-1.png")
        with Image.open(capture) as image:
            image = image.convert("RGB")
            ImageDraw.Draw(image).rectangle((20, 20, 300, 200), fill=(250, 250, 250))
            image.save(capture)
        self.assertEqual(run_checker(self.reference, capture).returncode, 0)

    def test_a_missing_capture_is_unevaluated_not_dismissed(self):
        result = run_checker(self.reference, self.capture(1, 0.0), self.root / "library-closed-2.png")
        self.assertEqual(result.returncode, 2)
        self.assertIn("Library close not evaluated", result.stderr)
        self.assertIn("library-closed-2.png", result.stderr)

    def test_a_capture_of_the_wrong_size_is_unevaluated(self):
        small = self.root / "library-closed-1.png"
        Image.new("RGB", (640, 360), TABLE).save(small)
        result = run_checker(self.reference, small)
        self.assertEqual(result.returncode, 2)
        self.assertIn("expected 1280x720", result.stderr)

    def test_missing_pillow_is_unevaluated_not_dismissed(self):
        script = ("import runpy, sys; sys.modules['PIL'] = None; "
                  f"sys.argv = [{str(CHECKER)!r}, *sys.argv[1:]]; "
                  f"runpy.run_path({str(CHECKER)!r}, run_name='__main__')")
        result = subprocess.run([sys.executable, "-B", "-c", script, str(self.reference), str(self.reference)],
                                capture_output=True, text=True, check=False)
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("Library close not evaluated: Pillow is not installed", result.stderr)

    def test_an_unexpected_failure_of_the_tool_is_unevaluated_not_dismissed(self):
        def explode(capture, reference):
            raise RuntimeError("boom")

        original = check_library_closed.changed_share
        check_library_closed.changed_share = explode
        self.addCleanup(setattr, check_library_closed, "changed_share", original)
        stderr = io.StringIO()
        with contextlib.redirect_stderr(stderr):
            status = check_library_closed.main([str(self.reference), str(self.reference)])
        self.assertEqual(status, 2)
        self.assertIn("Library close not evaluated: unexpected RuntimeError: boom", stderr.getvalue())

    def test_a_file_that_is_no_picture_is_unevaluated(self):
        broken = self.root / "library-closed-1.png"
        broken.write_text("not a png")
        self.assertEqual(run_checker(self.reference, broken).returncode, 2)


LIBRARY_CHIP_STEP = r"atlog:Name\schip:\sLibrary\s:15"


class WalkScript(unittest.TestCase):
    """The script's order of steps and its handling of a failed walk, read from its text."""

    @classmethod
    def setUpClass(cls):
        cls.script = WALK.read_text()

    def test_script_parses(self):
        self.assertEqual(subprocess.run(["sh", "-n", str(WALK)], check=False).returncode, 0)

    def test_close_captures_come_between_the_close_click_and_the_marker_click(self):
        close = self.script.index("center:roadside sleep:0.3 at:$library_close")
        captures = self.script.index("shot:library-closed-$n")
        marker = self.script.index(LIBRARY_CHIP_STEP)
        self.assertLess(close, captures)
        self.assertLess(captures, marker)

    def test_the_names_start_over_before_the_library_chip_is_clicked(self):
        # The fan keeps a chip where the modals pushed it; L hides the names and forgets every spot
        # (widgets.rs forget_the_spot_of_a_label_off_the_scene), so the click meets the measured layout.
        closed = self.script.index("shot:library-closed-$n")
        hidden = self.script.index("key:L:0.2 waitlog:City\\snames:\\sHidden\\$:15")
        shown = self.script.index("key:L:0.2 waitlog:City\\snames:\\sShown\\$:15")
        marker = self.script.index(LIBRARY_CHIP_STEP)
        self.assertLess(closed, hidden)
        self.assertLess(hidden, shown)
        self.assertLess(shown, marker)
        self.assertIn("shot:library-chip", self.script[shown:marker])

    def test_the_walk_has_no_fixed_library_pixel_left(self):
        for pixel in ("world_library_marker", "555:196", "479:183"):
            self.assertNotIn(pixel, self.script)
        shot = self.script.index("shot:library-chip")
        reopened = self.script.index("shot:library-from-marker")
        clicked = self.script[shot:reopened]
        self.assertIn(LIBRARY_CHIP_STEP + " drag:1:0:0:0.1", clicked)
        self.assertNotRegex(clicked, r"\bat:")

    def test_reopen_assertion_is_kept_after_the_marker_click(self):
        marker = self.script.index(LIBRARY_CHIP_STEP)
        reopen = self.script.index("waitlog:Home\\slibrary:\\sopened\\s:15 sleep:0.5 shot:library-from-marker")
        self.assertLess(marker, reopen)
        self.assertIn('[ "$pages" = "$picked $first_classic" ]', self.script)

    def test_dismissal_is_judged_before_the_walk_status_is_reported(self):
        judged = self.script.index('require_library_dismissed "$walk_status"')
        reported = self.script.index("the reload walk failed with status")
        self.assertLess(judged, reported)

    def test_focus_is_restored_with_the_walkers_centre_step_before_the_close_click(self):
        link = self.script.index("shot:link-followed")
        centre = self.script.index("center:roadside sleep:0.3 at:$library_close")
        self.assertLess(link, centre)
        self.assertNotIn("window_centre", self.script)

    def test_the_bound_is_four_captures_half_a_second_apart(self):
        captures = int(re.search(r"^library_close_captures=(\d+)$", self.script, re.M).group(1))
        interval = float(re.search(r"^library_close_interval=([\d.]+)$", self.script, re.M).group(1))
        self.assertEqual((captures, interval), (4, 0.5))

    def fund_steps(self):
        """The fund phase's step list as the script spells it, one assignment per line."""
        return re.findall(r'^fund_steps="\$fund_steps (.*)"$', self.script, re.M)

    def test_each_enter_on_the_bench_panel_follows_a_click_on_idle(self):
        # A free Bench opens on its first free job, so an Enter on the untouched panel would assign it.
        steps = " ".join(re.findall(r'^(?:fund|reload)_steps="\$(?:fund|reload)_steps (.*)"$', self.script, re.M))
        click = "drag:1:0:0:0.1 sleep:0.5"
        for sequence in (
            f"at:$bench_1_idle {click} key:Return:0.1 sleep:1 shot:day16",
            f"shot:bench-2-free at:$bench_2_idle {click} key:Return:0.1",
            f"at:$bench_1_idle {click} scroll:-30",
            f"at:$bench_2_idle_at_the_end {click} key:Return:0.1 sleep:1 shot:proved",
        ):
            self.assertIn(sequence, steps)

    def test_tree_wall_is_picked_through_the_shared_definition_and_has_no_pixel_of_its_own(self):
        self.assertIn(". \"$(dirname \"$0\")/walk_home_news.sh\"", self.script)
        for pixel in ("world_tree_wall=", "903:375", "930:400"):
            self.assertNotIn(pixel, self.script)
        self.assertIn("$(tree_wall_pick_steps) sleep:0.5 shot:tree-wall", "\n".join(self.fund_steps()))

    def test_shared_pick_waits_for_the_pick_line_after_the_click(self):
        steps = PICK.read_text()
        self.assertRegex(steps, r'at:\$world_tree_wall drag:1:0:0:0\.1 waitlog:Home\\\\spicked\\\\stree_wall\\\$:15"')

    def test_shared_pick_is_on_the_building_not_on_the_flat_tables_footprint(self):
        pick = re.search(r"^world_tree_wall=(\d+):(\d+)\b", PICK.read_text(), re.M)
        x, y = map(int, pick.groups())
        # The Tree wall label chip's centre is 903:350 and its roof spans x 880-925, y 365-384.
        self.assertTrue(880 <= x <= 925 and 365 <= y <= 384, f"{x}:{y} is off the roof")
        self.assertNotEqual((x, y), (930, 400), "the stale pick of the flat table")

    def test_shared_pick_comment_names_where_the_pixel_comes_from(self):
        text = PICK.read_text()
        comment = text[:text.index("world_tree_wall=")]
        for source in ("table_city.ron", "opening camera", "Home picked", "0cded0c8"):
            self.assertIn(source, comment)

    def test_the_open_assertion_and_its_capture_name_are_kept(self):
        self.assertIn("\ncheck_tree_wall_shots\n", self.script)
        self.assertIn("shot:tree-wall", self.script)

    def test_function_runs_under_sh_and_reports_the_failed_step_instead_of_a_reopen_timeout(self):
        """Runs require_library_dismissed itself, on a stand-in tree, for a persistent failure."""
        function = re.search(r"^library_close_evaluated=yes\nrequire_library_dismissed\(\) \{\n.*?^\}\n",
                             self.script, re.M | re.S).group(0)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "tools").mkdir()
            (root / "tools" / "check_library_closed.py").write_text(CHECKER.read_text())
            out = root / "out"
            out.mkdir()
            board(out / "home-question-reload-proved.png")
            for number in range(1, 5):
                board(out / f"home-question-reload-library-closed-{number}.png", 1.0)
            harness = (
                "set -eu\n"
                f"tree={root}\nreload_out={out}\nlibrary_close_captures=4\n"
                "fail() { printf 'home-question: %s\\n' \"$*\" >&2; exit 1; }\n"
                f"{function}\nrequire_library_dismissed \"$1\"\necho passed evaluated=$library_close_evaluated\n")
            for walk_failed in ("0", "1"):
                with self.subTest(walk_failed=walk_failed):
                    result = subprocess.run(["sh", "-c", harness, "sh", walk_failed],
                                            capture_output=True, text=True, check=False)
                    self.assertEqual(result.returncode, 1, result.stdout)
                    self.assertIn("home-question: Library close not dismissed", result.stderr)
                    self.assertIn("home-question-reload-library-closed-4.png", result.stderr)

            board(out / "home-question-reload-library-closed-2.png", 0.0)
            result = subprocess.run(["sh", "-c", harness, "sh", "0"], capture_output=True, text=True, check=False)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("capture 2 of 4", result.stdout)

            (out / "home-question-reload-library-closed-3.png").unlink()
            missing_ok = subprocess.run(["sh", "-c", harness, "sh", "1"], capture_output=True, text=True, check=False)
            self.assertEqual(missing_ok.returncode, 0, "a failed walk's missing capture is left to its own report")
            self.assertIn("home-question-reload: Library close not evaluated", missing_ok.stderr)
            self.assertIn("evaluated=no", missing_ok.stdout)
            missing = subprocess.run(["sh", "-c", harness, "sh", "0"], capture_output=True, text=True, check=False)
            self.assertEqual(missing.returncode, 1)
            self.assertIn("not evaluated", missing.stderr)

    def test_a_failed_walk_names_what_is_known_about_the_library_close(self):
        """Runs the script's final report of a failed reload walk, for a close that was and was not evaluated."""
        report = re.search(r'^if \[ "\$walk_status" -ne 0 \]; then\n.*?^fi\n', self.script, re.M | re.S).group(0)
        harness = ("set -eu\n"
                   "fail() { printf 'home-question: %s\\n' \"$*\" >&2; exit 1; }\n"
                   f"walk_status=7 library_close_evaluated=$1\n{report}echo reported\n")
        cases = {"yes": "status 7 after the Library closed",
                 "no": "status 7 before the Library close was evaluated"}
        for evaluated, message in cases.items():
            with self.subTest(evaluated=evaluated):
                result = subprocess.run(["sh", "-c", harness, "sh", evaluated],
                                        capture_output=True, text=True, check=False)
                self.assertEqual(result.returncode, 1, result.stdout)
                self.assertIn(message, result.stderr)
                self.assertNotIn("reported", result.stdout)


if __name__ == "__main__":
    os.environ.setdefault("PYTHONDONTWRITEBYTECODE", "1")
    unittest.main()
