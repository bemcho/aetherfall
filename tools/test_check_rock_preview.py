"""Exercise the pixel checks using synthetic PNGs and no game or display."""

from pathlib import Path
import shutil
import tempfile
import unittest

from PIL import Image, ImageDraw

from check_rock_preview import SIZE, SKY, check_walk


def shot_path(directory, shot):
    return directory / f"rock-preview-{shot}.png"


def write_preview_frames(directory):
    directory.mkdir()

    def save(shot, image):
        image.save(shot_path(directory, shot))

    startup = Image.new("RGB", SIZE, (15, 17, 22))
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

    sky = startup.copy()
    ImageDraw.Draw(sky).rectangle((1010, 500, 1279, 719), fill=(68, 87, 108))
    save("sky-on", sky)

    sky_off = restored.point(lambda value: value + 3)
    left, top, _, _ = SKY
    ImageDraw.Draw(sky_off).rectangle((left, top, left + 19, top + 19), fill=(68, 87, 108))
    save("sky-off", sky_off)

    # Give both panels the same chrome and card fills. Only the content differs.
    panel = startup.copy()
    draw = ImageDraw.Draw(panel)
    draw.rounded_rectangle((16, 48, 415, 181), radius=8, fill=(30, 39, 49), outline=(79, 91, 103))
    for left, right in ((29, 205), (215, 402)):
        draw.rounded_rectangle((left, 125, right, 174), radius=6, fill=(39, 48, 59), outline=(79, 91, 103))

    overview = panel.copy()
    draw = ImageDraw.Draw(overview)
    draw.text((32, 68), "Home overview", fill="white")
    draw.text((32, 114), "125 Aether · Income +15 / day", fill="white")
    draw.text((40, 133), "Shelves · 0/2 built", fill="white")
    draw.text((40, 152), "ready on day 5", fill="white")
    draw.text((226, 133), "Discoveries", fill="white")
    draw.text((226, 152), "0 proved · 1 running", fill="white")
    save("home-overview", overview)

    for shot, fill_width in (("bench-open", 10), ("bench-progress", 19)):
        bench = panel.copy()
        draw = ImageDraw.Draw(bench)
        draw.text((32, 68), "Science Bench", fill="white")
        for x, hall, project in ((40, 1, "Long Count"), (226, 2, "Mending nets")):
            draw.text((x, 129), f"Bench {hall} hall", fill="white")
            draw.text((x, 141), project, fill="white")
            draw.rectangle((x, 155, x + 95, 162), fill=(70, 81, 93))
            draw.rectangle((x, 155, x + fill_width - 1, 162), fill=(200, 155, 60))
        save(shot, bench)

    battle = Image.new("RGB", SIZE, (90, 116, 128))
    for shot in ("battle-1", "battle-2"):
        save(shot, battle)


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
            "F4 reset", "F6 sky (", "F6 restores sky", "F7 Home opening", "F7 Home differs from F8 Bench",
            "F5 Bench 1 progress", "F5 Bench 2 progress", "F9 restores Home 1", "F9 restores Home 2",
        ):
            self.assertIn(label, report)

    def test_rejects_duplicate_frames_at_visible_changes(self):
        cases = (
            ("home-start", "home-light-dawn", "F4 dawn"),
            ("home-light-dawn", "home-light-night", "F4 night on Table"),
            ("home-start", "home-light-night", "F4 night versus startup"),
            ("home-light-original", "sky-on", "F6 sky"),
            ("sky-off", "home-overview", "F7 Home opening"),
            ("bench-open", "home-overview", "F7 Home differs from F8 Bench"),
            ("bench-progress", "home-overview", "F7 Home differs from F8 Bench"),
            ("home-light-original", "bench-open", "F8 Bench opening"),
            ("bench-open", "bench-progress", "F5 Bench 1 progress"),
            ("home-start", "home-light-night-before-battle", "F4 night before battle"),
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
            ("sky-off", "F7 Home opening"),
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
                (left, top, left + (right - left) // 3 - 1, bottom - 1), fill=(68, 87, 108),
            )
            sky.save(shot_path(self.frames, "sky-on"))
            sky.save(shot_path(self.frames, "sky-off"))
        with self.assertRaisesRegex(ValueError, "F6 restores sky"):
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

    def test_rejects_progress_when_only_one_bar_grows(self):
        path = shot_path(self.frames, "bench-progress")
        with Image.open(shot_path(self.frames, "bench-open")) as opened, Image.open(path) as progress:
            region = (222, 151, 326, 167)
            progress.paste(opened.crop(region), region)
            progress.save(path)
        with self.assertRaisesRegex(ValueError, "F5 Bench 2 progress"):
            check_walk(self.frames)

    def test_rejects_corrupt_frames_including_a_truncated_png(self):
        for shot, content in (
            ("bench-progress", b"nonempty screenshot placeholder"),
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


if __name__ == "__main__":
    unittest.main()
