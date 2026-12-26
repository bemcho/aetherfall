"""Exercise the pixel checks using synthetic PNGs and no game or display."""

from pathlib import Path
import shutil
import tempfile
import unittest

from PIL import Image, ImageDraw

import check_rock_preview
from check_rock_preview import (
    MIN_BRASS_GAIN, PAUSE_RESUME_FACE, SIZE, SKY, brass_pixels, changed_percent, check_walk, percent_text,
)


# Fixture geometry comes from the ordinary walk captures.
BENCH_TRACK_X = (50, 271)
BENCH_TRACK_TOP, BENCH_TRACK_BOTTOM = 212, 220
BENCH_CAPTION_TOP = 195
CARD_FILL = (39, 48, 59)
BRASS = (200, 155, 60)
# The Table's sand under the warm Rock City sun, where the closed Resume face would be.
SUNLIT_SAND = (185, 150, 115)
PAUSE_SHOTS = ("home-start-later", "home-pause", "home-pause-later", "home-resumed")


def shot_path(directory, shot):
    return directory / f"rock-preview-{shot}.png"


def write_preview_frames(directory):
    directory.mkdir()

    def save(shot, image):
        image.save(shot_path(directory, shot))

    startup = Image.new("RGB", SIZE, (68, 87, 108))
    ImageDraw.Draw(startup).rectangle((25, 45, 1000, 480), fill=(146, 146, 146))
    save("home-start", startup)

    for shot, light in (("home-light-dawn", 114), ("home-light-night", 63)):
        frame = startup.copy()
        ImageDraw.Draw(frame).rectangle((25, 45, 1000, 480), fill=(light, light, light))
        save(shot, frame)
    shutil.copyfile(shot_path(directory, "home-light-night"), shot_path(directory, "home-light-night-before-battle"))

    # Restore the scene with slight RGB drift and a small area of moving detail.
    restored = startup.point(lambda value: value + 3)
    ImageDraw.Draw(restored).rectangle((500, 300, 555, 355), fill=(210, 210, 210))
    for shot in ("home-light-original", "home-closed", "home-return-1", "home-return-2"):
        save(shot, restored)

    save("home-start-later", startup)
    paused = startup.point(lambda value: value // 2)
    draw = ImageDraw.Draw(paused)
    # The centred menu is 449 px high. The first face starts after the border,
    # 18 px padding, 30 px title, 8 + 21 px hint and a 22 px gap.
    draw.rounded_rectangle((380, 136, 899, 584), radius=8, fill=(30, 39, 49))
    draw.text((405, 161), "Paused", fill="white")
    draw.text((405, 197), "Rock City is a preview. It has no saves.", fill="white")
    for top, label, fill in (
        (236, "Resume", (222, 179, 78)),
        (292, "Save game", (39, 48, 59)),
        (348, "Load game", (39, 48, 59)),
        (404, "Sound credits", (39, 48, 59)),
        (460, "Settings", (39, 48, 59)),
        (516, "Quit", (39, 48, 59)),
    ):
        draw.rounded_rectangle((405, top, 874, top + 43), radius=6, fill=fill)
        draw.text((426, top + 16), label, fill="black" if label == "Resume" else "white")
    save("home-pause", paused)
    save("home-pause-later", paused.point(lambda value: value + 3))
    save("home-resumed", restored)

    left, top, right, _ = SKY
    sky = startup.copy()
    ImageDraw.Draw(sky).rectangle((left, top, right - 1, top + 23), fill=(98, 117, 138))
    save("sky-on", sky)

    sky_off = Image.new("RGB", SIZE, (13, 13, 18))
    sky_off.paste(startup.crop((25, 45, 1001, 481)), (25, 45))
    save("sky-off", sky_off)

    # Both panels use the same chrome and card fills. Home adds an income row.
    def preview_panel(bottom, card_top, card_bottom):
        panel = startup.copy()
        draw = ImageDraw.Draw(panel)
        draw.rounded_rectangle((16, 48, 479, bottom), radius=8, fill=(30, 39, 49), outline=(79, 91, 103))
        for left, right in ((32, 241), (254, 462)):
            draw.rounded_rectangle(
                (left, card_top, right, card_bottom), radius=6, fill=CARD_FILL, outline=(79, 91, 103),
            )
        return panel

    overview = preview_panel(228, 148, 211)
    draw = ImageDraw.Draw(overview)
    draw.text((32, 68), "Home overview", fill="white")
    draw.text((32, 127), "125 Aether · Income +15 / day", fill="white")
    draw.text((44, 163), "Shelves · 0/2 built", fill="white")
    draw.text((44, 184), "ready on day 5", fill="white")
    draw.text((265, 163), "Discoveries", fill="white")
    draw.text((265, 184), "0 proved · 1 running", fill="white")
    save("home-overview", overview)

    for shot, completed, fill_width in (("bench-open", 1, 19), ("bench-progress", 2, 37), ("bench-return", 2, 37)):
        bench = preview_panel(252, 123, 236)
        draw = ImageDraw.Draw(bench)
        draw.text((32, 68), "Science Bench", fill="white")
        draw.text((32, 102), f"Year 340, Month 1, day {completed + 1}", fill="white")
        for hall, (x, project) in enumerate(zip(BENCH_TRACK_X, ("Long Count", "Mending nets"), strict=True), 1):
            draw.text((x, 138), f"Bench {hall} hall", fill="white")
            draw.text((x, 160), f"{project} {completed} / 10", fill="white")
            draw.text((x, BENCH_CAPTION_TOP), f"{10 - completed} days left", fill=BRASS)
            draw.rounded_rectangle(
                (x, BENCH_TRACK_TOP, x + 174, BENCH_TRACK_BOTTOM - 1), radius=4, fill=(70, 81, 93),
            )
            draw.rounded_rectangle(
                (x, BENCH_TRACK_TOP + 1, x + fill_width - 1, BENCH_TRACK_BOTTOM - 2), radius=1, fill=BRASS,
            )
        if shot == "bench-return":
            # Move enough background to fail a full-frame restoration comparison.
            draw.rectangle((500, 300, 750, 430), fill=(210, 210, 210))
        save(shot, bench)

    battle = Image.new("RGB", SIZE, (90, 116, 128))
    for shot in ("battle-1", "battle-2"):
        save(shot, battle)

    save("vista-start", restored)
    for shot, city, shore in (
        ("vista-wide", (430, 225, 840, 500), 430),
        ("vista-low", (450, 320, 820, 480), 530),
        ("vista-orbit", (380, 350, 670, 490), 480),
    ):
        vista = Image.new("RGB", SIZE, (68, 87, 108))
        draw = ImageDraw.Draw(vista)
        draw.rectangle((0, shore, 1279, 719), fill=(52, 94, 103))
        draw.rectangle(city, fill=(146, 146, 146))
        save(shot, vista)


class RockPreviewPixelTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        scratch = tempfile.TemporaryDirectory()
        cls.addClassCleanup(scratch.cleanup)
        cls.valid = Path(scratch.name) / "valid"
        write_preview_frames(cls.valid)

    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.frames = Path(scratch.name) / "walk-rock-preview"
        shutil.copytree(self.valid, self.frames)

    def test_accepts_visible_changes_and_restoration_with_small_drift(self):
        report = "\n".join(check_walk(self.frames))
        for label in (
            "F4 reset", "F6 sky off", "F6 sky on", "F6 restores sky", "F7 Home opening", "F7 Home differs from F8 Bench",
            "F9 restores Home 1", "F9 restores Home 2", "F8 restores Bench panel",
            "Bench closes before vista", "Wheel zooms out", "RMB lowers pitch", "RMB changes heading",
        ):
            self.assertIn(label, report)
        for hall in (1, 2):
            self.assertIn(f"F5 Bench {hall} progress (bench-open -> bench-progress): 110 -> 218 brass pixels", report)
            self.assertIn(
                f"F9 Bench {hall} retains progress (bench-open -> bench-progress -> bench-return): 110 -> 218 -> 218 brass pixels",
                report,
            )

    def test_accepts_legacy_walk_without_pause_samples(self):
        for shot in PAUSE_SHOTS:
            shot_path(self.frames, shot).unlink()
        report = "\n".join(check_walk(self.frames))
        self.assertIn("F9 restores Home 2", report)
        self.assertNotIn("Escape", report)

    def test_accepts_pause_sequence_with_still_home_and_resume_drift(self):
        report = "\n".join(check_walk(self.frames))
        for label in (
            "home-start -> home-start-later", "Escape opens Pause",
            "home-pause -> home-pause-later", "Escape restores Home (home-start -> home-resumed)",
        ):
            self.assertIn(label, report)

    def paint_resume_face(self, colour, *shots):
        left, top, right, bottom = PAUSE_RESUME_FACE
        for shot in shots:
            with Image.open(shot_path(self.frames, shot)) as frame:
                ImageDraw.Draw(frame).rectangle((left, top, right - 1, bottom - 1), fill=colour)
                frame.save(shot_path(self.frames, shot))

    def test_sand_under_the_closed_menu_is_not_an_open_pause(self):
        closed = [
            path.stem.removeprefix("rock-preview-") for path in self.frames.glob("*.png")
            if not path.stem.startswith("rock-preview-home-pause")
        ]
        self.paint_resume_face(SUNLIT_SAND, *closed)
        report = "\n".join(check_walk(self.frames))
        self.assertIn("(home-start-later -> home-pause): 0 -> 7840 Resume-face brass pixels", report)

    def test_rejects_a_sand_coloured_face_where_resume_should_be(self):
        self.paint_resume_face(SUNLIT_SAND, "home-pause", "home-pause-later")
        with self.assertRaisesRegex(ValueError, "Escape opens Pause .* 0 -> 0 Resume-face"):
            check_walk(self.frames)

    def test_counts_every_shade_of_the_brass_face_and_fill(self):
        # The accent, the top and bottom stops of the Brass rest face, and the face's median
        # in verify 0fe93fa7.
        for colour in (BRASS, (230, 194, 102), (169, 127, 43), (213, 168, 71)):
            with self.subTest(colour=colour):
                self.assertEqual(brass_pixels(Image.new("RGB", (4, 4), colour), (0, 0, 4, 4)), 16)

    def test_rejects_scrim_without_pause_overlay(self):
        with Image.open(shot_path(self.frames, "home-start")) as home:
            scrim_only = home.point(lambda value: value // 2)
        for shot in ("home-pause", "home-pause-later"):
            scrim_only.save(shot_path(self.frames, shot))
        with self.assertRaisesRegex(ValueError, "Escape opens Pause"):
            check_walk(self.frames)

    def test_rejects_local_movement_behind_settled_pause_overlay(self):
        path = shot_path(self.frames, "home-pause-later")
        with Image.open(path) as paused:
            ImageDraw.Draw(paused).rectangle((316, 269, 345, 298), fill=(120, 120, 120))
            paused.save(path)
        with self.assertRaisesRegex(ValueError, "Pause stays stable"):
            check_walk(self.frames)

    def test_rejects_failed_resume(self):
        for source in ("home-pause-later", "home-light-night"):
            with self.subTest(source=source):
                shutil.copyfile(shot_path(self.frames, source), shot_path(self.frames, "home-resumed"))
                with self.assertRaisesRegex(ValueError, "Escape restores Home"):
                    check_walk(self.frames)

    def test_rejects_incomplete_pause_samples(self):
        for shot in PAUSE_SHOTS:
            with self.subTest(shot=shot):
                path = shot_path(self.frames, shot)
                path.unlink()
                with self.assertRaisesRegex(ValueError, rf"rock-preview-{shot}\.png"):
                    check_walk(self.frames)
                shutil.copyfile(shot_path(self.valid, shot), path)

    def test_rejects_invalid_pause_samples(self):
        path = shot_path(self.frames, "home-pause-later")
        path.write_bytes(b"not a PNG")
        with self.assertRaisesRegex(ValueError, r"rock-preview-home-pause-later\.png: cannot decode PNG"):
            check_walk(self.frames)
        Image.new("RGB", (1280, 719)).save(path)
        with self.assertRaisesRegex(ValueError, r"rock-preview-home-pause-later\.png: expected 1280x720 PNG"):
            check_walk(self.frames)

    def test_rejects_duplicate_frames_at_visible_changes(self):
        cases = (
            ("home-start", "home-light-dawn", "F4 dawn"),
            ("home-light-dawn", "home-light-night", "F4 night on Table"),
            ("home-start", "home-light-night", "F4 night versus startup"),
            ("home-light-original", "sky-off", "F6 sky off"),
            ("sky-off", "sky-on", "F6 sky on"),
            ("sky-on", "home-overview", "F7 Home opening"),
            ("bench-open", "home-overview", "F7 Home differs from F8 Bench"),
            ("bench-progress", "home-overview", "F7 Home differs from F8 Bench"),
            ("home-light-original", "bench-open", "F8 Bench opening"),
            ("bench-open", "bench-progress", "F5 Bench 1 progress"),
            ("home-closed", "bench-progress", "F5 Bench panel stays open"),
            ("home-start", "home-light-night-before-battle", "F4 night before battle"),
            ("vista-start", "vista-wide", "Wheel zooms out"),
            ("vista-wide", "vista-low", "RMB lowers pitch"),
            ("vista-low", "vista-orbit", "RMB changes heading"),
        )
        for source, shot, label in cases:
            with self.subTest(shot=shot, source=source):
                path = shot_path(self.frames, shot)
                shutil.copyfile(shot_path(self.frames, source), path)
                with self.assertRaisesRegex(ValueError, label):
                    check_walk(self.frames)
                shutil.copyfile(shot_path(self.valid, shot), path)

    def test_rejects_hint_only_overview(self):
        for source, label in (
            ("sky-on", "F7 Home opening"),
            ("bench-open", "F7 Home differs from F8 Bench"),
        ):
            with self.subTest(source=source), Image.open(shot_path(self.frames, source)) as frame:
                overview = frame.point(lambda value: value + 3)
                draw = ImageDraw.Draw(overview)
                draw.rectangle((16, 16, 395, 42), fill=(30, 39, 49))
                draw.text((27, 21), "F7 Close Home", fill="white")
                if source == "bench-open":
                    draw.rectangle((29, 64, 190, 84), fill=(30, 39, 49))
                    draw.text((32, 68), "Home overview", fill="white")
                overview.save(shot_path(self.frames, "home-overview"))
                with self.assertRaisesRegex(ValueError, label):
                    check_walk(self.frames)

    def test_rejects_stuck_sky_even_when_most_of_frame_matches(self):
        # A third of the sky region changes, covering less than 2% of the full frame.
        left, top, right, bottom = SKY
        with Image.open(shot_path(self.frames, "home-light-original")) as sky:
            ImageDraw.Draw(sky).rectangle(
                (left, top, left + (right - left) // 3 - 1, bottom - 1), fill=(13, 13, 18),
            )
            sky.save(shot_path(self.frames, "sky-on"))
        with self.assertRaisesRegex(ValueError, "F6 restores sky"):
            check_walk(self.frames)

    def test_sky_toggle_keeps_the_table(self):
        for shot, label in (("sky-off", "F6 keeps Table with sky off"), ("sky-on", "F6 restores sky")):
            with self.subTest(shot=shot), Image.open(shot_path(self.valid, shot)) as frame:
                path = shot_path(self.frames, shot)
                ImageDraw.Draw(frame).rectangle((500, 200, 649, 249), fill=(58, 51, 42))
                frame.save(path)
                with self.assertRaisesRegex(ValueError, rf"{label} \(home-light-original -> {shot}\)"):
                    check_walk(self.frames)
                shutil.copyfile(shot_path(self.valid, shot), path)

    def test_rejects_empty_vista_after_camera_input(self):
        path = shot_path(self.frames, "vista-orbit")
        Image.new("RGB", SIZE, (68, 87, 108)).save(path)
        with self.assertRaisesRegex(ValueError, "RMB changes heading .* expected visible landscape detail"):
            check_walk(self.frames)

    def test_rejects_light_leak_after_reset_and_each_return(self):
        for shot, label in (
            ("home-light-original", "F4 reset"),
            ("home-return-1", "F9 restores Home 1"),
            ("home-return-2", "F9 restores Home 2"),
        ):
            with self.subTest(shot=shot):
                path = shot_path(self.frames, shot)
                shutil.copyfile(shot_path(self.frames, "home-light-night"), path)
                with self.assertRaisesRegex(ValueError, label):
                    check_walk(self.frames)
                shutil.copyfile(shot_path(self.valid, shot), path)

    def copy_bench_tracks(self, source, target, *halls):
        with (
            Image.open(shot_path(self.valid, source)) as reference,
            Image.open(shot_path(self.valid, target)) as frame,
        ):
            for hall in halls:
                x = BENCH_TRACK_X[hall - 1]
                region = (x, BENCH_TRACK_TOP, x + 175, BENCH_TRACK_BOTTOM)
                frame.paste(reference.crop(region), region)
            frame.save(shot_path(self.frames, target))

    def test_rejects_text_only_progress(self):
        self.copy_bench_tracks("bench-open", "bench-progress", 1, 2)
        with self.assertRaisesRegex(ValueError, "F5 Bench 1 progress.*110 -> 110 brass pixels"):
            check_walk(self.frames)

    def test_rejects_caption_gain_when_either_track_stalls(self):
        for stalled_hall in (1, 2):
            with self.subTest(stalled_hall=stalled_hall):
                self.copy_bench_tracks("bench-open", "bench-progress", stalled_hall)
                x = BENCH_TRACK_X[stalled_hall - 1]
                # The caption appears in bench-progress and would pass the gain check in the old crop.
                with (
                    Image.open(shot_path(self.valid, "bench-open")) as before,
                    Image.open(shot_path(self.frames, "bench-progress")) as after,
                ):
                    ImageDraw.Draw(before).rectangle(
                        (x, BENCH_CAPTION_TOP, x + 174, BENCH_TRACK_TOP - 1), fill=CARD_FILL,
                    )
                    before.save(shot_path(self.frames, "bench-open"))
                    old_crop = (x - 6, 199, x + 181, 207)
                    caption_gain = brass_pixels(after, old_crop) - brass_pixels(before, old_crop)
                    self.assertGreaterEqual(caption_gain, MIN_BRASS_GAIN)
                with self.assertRaisesRegex(ValueError, f"F5 Bench {stalled_hall} progress.*110 -> 110 brass pixels"):
                    check_walk(self.frames)

    def test_rejects_a_return_when_either_bar_loses_progress(self):
        for hall in (1, 2):
            with self.subTest(hall=hall):
                self.copy_bench_tracks("bench-open", "bench-return", hall)
                with self.assertRaisesRegex(ValueError, f"F9 Bench {hall} retains progress.*110 -> 218 -> 110 brass pixels"):
                    check_walk(self.frames)

    def test_rejects_empty_return_panel(self):
        path = shot_path(self.frames, "bench-return")
        with Image.open(shot_path(self.valid, "bench-return")) as returned:
            ImageDraw.Draw(returned).rectangle((32, 118, 463, 219), fill=(30, 39, 49))
            returned.save(path)
        with self.assertRaisesRegex(ValueError, "F9 Bench 1 retains progress.*110 -> 218 -> 0 brass pixels"):
            check_walk(self.frames)

        # A pair of restored tracks in the empty panel is still incomplete evidence.
        with Image.open(shot_path(self.valid, "bench-return")) as original, Image.open(path) as empty:
            region = (50, BENCH_TRACK_TOP, 446, BENCH_TRACK_BOTTOM)
            empty.paste(original.crop(region), region)
            empty.save(path)
        with self.assertRaisesRegex(ValueError, "F8 restores Bench panel"):
            check_walk(self.frames)

    def test_rejects_a_missing_initial_fill_even_when_progress_is_retained(self):
        x = BENCH_TRACK_X[0]
        path = shot_path(self.frames, "bench-open")
        with Image.open(shot_path(self.valid, "bench-open")) as frame:
            ImageDraw.Draw(frame).rectangle(
                (x, BENCH_TRACK_TOP, x + 174, BENCH_TRACK_BOTTOM - 1), fill=(70, 81, 93),
            )
            frame.save(path)
        with self.assertRaisesRegex(ValueError, "F9 Bench 1 retains progress.*0 -> 218 -> 218 brass pixels"):
            check_walk(self.frames)

    def test_rejects_corrupt_frames_including_a_truncated_png(self):
        for shot, content in (
            ("bench-progress", b"nonempty screenshot placeholder"),
            ("bench-return", b"nonempty screenshot placeholder"),
            ("battle-2", shot_path(self.valid, "battle-2").read_bytes()[:128]),
        ):
            with self.subTest(shot=shot):
                path = shot_path(self.frames, shot)
                path.write_bytes(content)
                with self.assertRaisesRegex(ValueError, rf"rock-preview-{shot}\.png: cannot decode PNG"):
                    check_walk(self.frames)
                shutil.copyfile(shot_path(self.valid, shot), path)

    def test_rejects_wrong_size_even_for_overview_evidence(self):
        Image.new("RGB", (1280, 719)).save(shot_path(self.frames, "home-overview"))
        with self.assertRaisesRegex(ValueError, r"rock-preview-home-overview\.png: expected 1280x720 PNG, got 1280x719"):
            check_walk(self.frames)

    def write_burst(self, shot, *frames):
        names = (shot, f"{shot}-settle-1", f"{shot}-settle-2")
        for name, frame in zip(names, frames, strict=True):
            frame.save(shot_path(self.frames, name))

    def moving_return(self, shot, offset):
        # Island pixels that shadows and lighting still move, like the flaky Home return.
        with Image.open(shot_path(self.valid, shot)) as frame:
            moving = frame.copy()
        ImageDraw.Draw(moving).rectangle((400 + offset, 150, 700 + offset, 300), fill=(240, 240, 240))
        return moving

    def test_a_burst_settles_on_the_first_frame_equal_to_its_successor(self):
        with Image.open(shot_path(self.valid, "home-return-2")) as settled:
            settled = settled.copy()
        self.write_burst("home-return-2", self.moving_return("home-return-2", 0), settled, settled.copy())
        report = "\n".join(check_walk(self.frames))
        self.assertIn("F9 restores Home 2 (home-start -> home-return-2): ", report)

    def test_a_burst_that_is_settled_from_the_start_passes(self):
        with Image.open(shot_path(self.valid, "home-return-1")) as settled:
            settled = settled.copy()
        self.write_burst("home-return-1", settled, settled.copy(), self.moving_return("home-return-1", 0))
        check_walk(self.frames)

    def test_a_burst_picks_a_moving_frame_only_when_it_repeats(self):
        # The unsettled first frame would fail the restoration limit, and so would a
        # settled but wrong frame: the pick is judged, not skipped.
        moving = self.moving_return("home-return-2", 0)
        self.write_burst("home-return-2", moving, moving.copy(), moving.copy())
        with self.assertRaisesRegex(ValueError, "F9 restores Home 2"):
            check_walk(self.frames)

    def test_a_burst_that_never_settles_fails_naming_the_smallest_difference(self):
        frames = [self.moving_return("home-return-2", offset) for offset in (0, 6, 12)]
        self.write_burst("home-return-2", *frames)
        with self.assertRaisesRegex(
            ValueError, r"^home-return-2 never settled: consecutive frames differ by \d+\.\d+% at least$",
        ):
            check_walk(self.frames)

    def test_an_unsettled_burst_reports_the_smaller_consecutive_difference(self):
        first, second, third = (self.moving_return("home-return-2", offset) for offset in (0, 6, 60))
        self.write_burst("home-return-2", first, second, third)
        with self.assertRaises(ValueError) as caught:
            check_walk(self.frames)
        reported = float(str(caught.exception).rsplit("by ", 1)[1].split("%")[0])
        self.assertAlmostEqual(
            min(changed_percent(first, second), changed_percent(second, third)), reported, places=2,
        )

    def test_a_partial_burst_is_incomplete_evidence(self):
        with Image.open(shot_path(self.valid, "home-return-2")) as settled:
            settled.save(shot_path(self.frames, "home-return-2-settle-1"))
        with self.assertRaisesRegex(ValueError, r"rock-preview-home-return-2-settle-2\.png: cannot decode PNG"):
            check_walk(self.frames)

    def test_a_walk_without_bursts_is_read_the_old_way(self):
        self.assertFalse(list(self.frames.glob("*settle*")))
        self.assertIn("F9 restores Home 2", "\n".join(check_walk(self.frames)))
        shutil.copyfile(shot_path(self.valid, "home-light-night"), shot_path(self.frames, "home-return-2"))
        with self.assertRaisesRegex(ValueError, "F9 restores Home 2"):
            check_walk(self.frames)

    def test_a_tiny_change_against_the_zero_limit_fails_and_prints_a_nonzero_value(self):
        with Image.open(shot_path(self.frames, "home-pause-later")) as frame:
            frame.putpixel((5, 5), (255, 255, 255))
            frame.save(shot_path(self.frames, "home-pause-later"))
        with self.assertRaises(ValueError) as caught:
            check_walk(self.frames)
        message = str(caught.exception)
        self.assertIn("Pause stays stable (home-pause -> home-pause-later): 0.000109% changed", message)
        self.assertNotIn(" 0.00% changed", message)
        self.assertIn("expected 0% to 0%", message)

    def test_percentages_stay_short_unless_they_would_round_to_zero(self):
        self.assertEqual("0.00%", percent_text(0))
        self.assertEqual("8.42%", percent_text(8.4213))
        self.assertEqual("0.01%", percent_text(0.01))
        self.assertEqual("0.004000%", percent_text(0.004))


def bench_day(tick):
    """The two lines of a bench day, in the order the game writes them."""
    return (
        f"Home {tick}: BenchDay {{ bench: BenchId(0), project: ProjectId(2) }}",
        f"Home {tick}: BenchDay {{ bench: BenchId(1), project: ProjectId(1) }}",
    )


def walk_messages(*, clocks=bench_day(420), before_f5=(), f5=bench_day(660), during_return=(), after_close=()):
    """The lines a walk logs around the Bench shots. F5's day follows its report."""
    return (
        *clocks, "Science Bench opened", *before_f5, "Science Bench advanced", *f5, "Science Bench closed",
        "Game ready", "Game ready",
        "Science Bench opened", *during_return, "Science Bench closed", *after_close,
    )


def info_log(messages):
    return "".join(f"2026-12-22T00:00:00.000000Z  INFO aetherfall::home: {line}\n" for line in messages)


# Excerpts of three walks of one build, which pressed F8 without waiting for the clock's day.
# In job 328a4ab8 the next day fell after the last close.
QUICK_RUN_LOG = """\
2026-12-21T23:17:45.206819Z  INFO aetherfall::home::driver: Home 180: BenchDay { bench: BenchId(0), project: ProjectId(2) }
2026-12-21T23:17:45.206821Z  INFO aetherfall::home::driver: Home 180: BenchDay { bench: BenchId(1), project: ProjectId(1) }
2026-12-21T23:18:17.662836Z  INFO aetherfall::home::preview: Science Bench opened
2026-12-21T23:18:20.215219Z  INFO aetherfall::home::preview: Science Bench advanced
2026-12-21T23:18:20.215264Z  INFO aetherfall::home::driver: Home 420: BenchDay { bench: BenchId(0), project: ProjectId(2) }
2026-12-21T23:18:20.215267Z  INFO aetherfall::home::driver: Home 420: BenchDay { bench: BenchId(1), project: ProjectId(1) }
2026-12-21T23:18:22.784213Z  INFO aetherfall::home::preview: Science Bench closed
2026-12-21T23:18:37.977780Z  INFO aetherfall::home::preview: Science Bench opened
2026-12-21T23:18:40.552931Z  INFO aetherfall::home::preview: Science Bench closed
2026-12-21T23:18:41.952094Z  INFO aetherfall::home::driver: Home 660: BenchDay { bench: BenchId(0), project: ProjectId(2) }
2026-12-21T23:18:41.952096Z  INFO aetherfall::home::driver: Home 660: BenchDay { bench: BenchId(1), project: ProjectId(1) }
"""
# Job cf440218: the clock's day fell while the returned Bench was on screen.
DAY_DURING_RETURN_LOG = """\
2026-12-21T23:18:57.717066Z  INFO aetherfall::home::driver: Home 180: BenchDay { bench: BenchId(0), project: ProjectId(2) }
2026-12-21T23:18:57.717068Z  INFO aetherfall::home::driver: Home 180: BenchDay { bench: BenchId(1), project: ProjectId(1) }
2026-12-21T23:19:30.498123Z  INFO aetherfall::home::preview: Science Bench opened
2026-12-21T23:19:33.070944Z  INFO aetherfall::home::preview: Science Bench advanced
2026-12-21T23:19:33.070984Z  INFO aetherfall::home::driver: Home 420: BenchDay { bench: BenchId(0), project: ProjectId(2) }
2026-12-21T23:19:33.070986Z  INFO aetherfall::home::driver: Home 420: BenchDay { bench: BenchId(1), project: ProjectId(1) }
2026-12-21T23:19:36.402016Z  INFO aetherfall::home::preview: Science Bench closed
2026-12-21T23:19:53.904141Z  INFO aetherfall::home::preview: Science Bench opened
2026-12-21T23:19:55.315846Z  INFO aetherfall::home::driver: Home 660: BenchDay { bench: BenchId(0), project: ProjectId(2) }
2026-12-21T23:19:55.315848Z  INFO aetherfall::home::driver: Home 660: BenchDay { bench: BenchId(1), project: ProjectId(1) }
2026-12-21T23:19:56.456106Z  INFO aetherfall::home::preview: Science Bench closed
"""
# Job ce04b966: the clock's day fell between opening the Bench and F5.
DAY_BEFORE_F5_LOG = """\
2026-12-21T23:20:21.749966Z  INFO aetherfall::home::driver: Home 180: BenchDay { bench: BenchId(0), project: ProjectId(2) }
2026-12-21T23:20:21.749967Z  INFO aetherfall::home::driver: Home 180: BenchDay { bench: BenchId(1), project: ProjectId(1) }
2026-12-21T23:21:13.009341Z  INFO aetherfall::home::preview: Science Bench opened
2026-12-21T23:21:15.394383Z  INFO aetherfall::home::driver: Home 420: BenchDay { bench: BenchId(0), project: ProjectId(2) }
2026-12-21T23:21:15.394397Z  INFO aetherfall::home::driver: Home 420: BenchDay { bench: BenchId(1), project: ProjectId(1) }
2026-12-21T23:21:15.771958Z  INFO aetherfall::home::preview: Science Bench advanced
2026-12-21T23:21:15.772224Z  INFO aetherfall::home::driver: Home 660: BenchDay { bench: BenchId(0), project: ProjectId(2) }
2026-12-21T23:21:15.772228Z  INFO aetherfall::home::driver: Home 660: BenchDay { bench: BenchId(1), project: ProjectId(1) }
2026-12-21T23:21:18.500506Z  INFO aetherfall::home::preview: Science Bench closed
2026-12-21T23:21:34.975687Z  INFO aetherfall::home::preview: Science Bench opened
2026-12-21T23:21:37.673285Z  INFO aetherfall::home::preview: Science Bench closed
"""


class RockPreviewBenchClockTests(unittest.TestCase):
    def check(self, **walk):
        return check_rock_preview.check_bench_clock(info_log(walk_messages(**walk)))

    def assert_refused(self, expected, **walk):
        with self.assertRaisesRegex(ValueError, expected):
            self.check(**walk)

    def test_accepts_f5s_day_one_day_after_the_clocks(self):
        self.assertEqual(
            ["F5 gave every Bench its own day at tick 660, one day after the clock's at tick 420"], self.check(),
        )

    def test_measures_from_the_last_day_before_the_bench_opens(self):
        self.check(clocks=(*bench_day(180), *bench_day(420)))

    def test_accepts_a_day_after_the_last_close(self):
        self.check(after_close=bench_day(900))

    def test_refuses_a_day_of_the_clock_between_opening_and_f5_as_too_slow(self):
        self.assert_refused(
            "too slow: the clock's own day fell among the Bench shots, between opening and F5, at tick 660$",
            before_f5=bench_day(660), f5=bench_day(900),
        )

    def test_refuses_a_day_of_the_clock_after_f5s_as_too_slow(self):
        # The Bench closes twice among the shots, so these run to the last close.
        self.assert_refused(
            "too slow: the clock's own day fell among the Bench shots, after F5's, at tick 900$",
            during_return=bench_day(900),
        )

    def test_one_line_of_a_second_day_is_enough_to_be_too_slow(self):
        self.assert_refused("too slow.*at tick 900$", during_return=bench_day(900)[:1])

    def test_refuses_a_wrong_number_of_bench_days_from_f5(self):
        first, second = bench_day(660)
        cases = {
            "no day": ((), "none"),
            "Bench 2 without its day": ((first,), "Bench 1"),
            "Bench 1 without its day": ((second,), "Bench 2"),
            "Bench 1 twice": ((first, first, second), "Bench 1, Bench 1, Bench 2"),
        }
        for name, (f5, benches) in cases.items():
            with self.subTest(name=name):
                self.assert_refused(
                    f"wrong number of bench days from F5: expected one for each of Bench 1, Bench 2; got {benches}$",
                    f5=f5,
                )

    def test_refuses_f5s_day_at_a_wrong_tick(self):
        for tick in (420, 900):
            with self.subTest(tick=tick):
                self.assert_refused(
                    f"F5's bench day is at tick {tick}, expected tick 660, one day after the clock's at tick 420$",
                    f5=bench_day(tick),
                )

    def test_refuses_a_bench_opened_before_any_natural_day(self):
        self.assert_refused("no natural bench day before the Science Bench opened", clocks=())

    def test_refuses_a_bench_that_f5_did_not_advance(self):
        messages = [line for line in walk_messages() if line != "Science Bench advanced"]
        with self.assertRaisesRegex(ValueError, "F5 did not advance the Science Bench"):
            check_rock_preview.check_bench_clock(info_log(messages))

    def test_refuses_a_log_whose_bench_did_not_open_and_close(self):
        for absent in ("Science Bench opened", "Science Bench closed"):
            messages = [line for line in walk_messages() if line != absent]
            with self.subTest(absent=absent):
                with self.assertRaisesRegex(ValueError, "the Science Bench did not both open and close"):
                    check_rock_preview.check_bench_clock(info_log(messages))

    def test_counts_only_info_lines(self):
        log = info_log(walk_messages()).replace(" INFO aetherfall::home: Home 420", " WARN x: Home 420")
        with self.assertRaisesRegex(ValueError, "no natural bench day"):
            check_rock_preview.check_bench_clock(log)

    def test_accepts_a_real_walk_that_finished_before_the_next_day(self):
        self.assertIn("tick 420", check_rock_preview.check_bench_clock(QUICK_RUN_LOG)[0])

    def test_refuses_the_real_walk_with_a_day_during_bench_return(self):
        with self.assertRaisesRegex(ValueError, "too slow.*after F5's, at tick 660$"):
            check_rock_preview.check_bench_clock(DAY_DURING_RETURN_LOG)

    def test_refuses_the_real_walk_with_a_day_between_opening_and_f5(self):
        with self.assertRaisesRegex(ValueError, "too slow.*between opening and F5, at tick 420$"):
            check_rock_preview.check_bench_clock(DAY_BEFORE_F5_LOG)


if __name__ == "__main__":
    unittest.main()
