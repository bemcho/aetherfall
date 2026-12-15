"""Test the offline inventory against temporary retained job directories."""

from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib

from PIL import Image


SCRIPT = Path(__file__).with_name("check_firefight_evidence.py").resolve()
REQUIRED = (
    "firefight-start.png",
    "firefight-selected.png",
    "firefight-recalled.png",
    "firefight-attack_mode.png",
    "firefight-advancing.png",
    "firefight-contact.png",
    "firefight-holding.png",
    "firefight-late.png",
)
ZOOM_FRAMES = {
    "firefight-200m": ("firefight-200m-contact.png", "firefight-200m-tracers.png"),
    "firefight-1500m": ("firefight-1500m-contact.png", "firefight-1500m-tracers.png"),
}


def png_chunk(kind, data):
    chunk = kind + data
    return struct.pack(">I", len(data)) + chunk + struct.pack(">I", zlib.crc32(chunk))


def write_16bit_capture(path, color_type, pixel, last_pixel, *, interlaced=False):
    pixel = struct.pack(f">{len(pixel)}H", *pixel)
    last_pixel = struct.pack(f">{len(last_pixel)}H", *last_pixel)
    last_delta = bytes((last - base) % 256 for last, base in zip(last_pixel, pixel))
    # These are the Adam7 pass sizes for the fixture's fixed 1280x720 dimensions.
    passes = ((160, 90), (160, 90), (320, 90), (320, 180), (640, 180), (640, 360), (1280, 360))
    rows = bytearray()
    for columns, height in passes if interlaced else ((1280, 720),):
        # The first row of each pass uses None. The remaining rows use Up.
        rows.extend(b"\0" + pixel * columns)
        rows.extend((b"\x02" + bytes(columns * len(pixel))) * (height - 1))
    rows[-len(pixel):] = last_delta
    header = struct.pack(">IIBBBBB", 1280, 720, 16, color_type, 0, 0, interlaced)
    compressed = zlib.compress(rows)
    midpoint = len(compressed) // 2
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", header)
                     + png_chunk(b"IDAT", compressed[:midpoint])
                     + png_chunk(b"IDAT", compressed[midpoint:]) + png_chunk(b"IEND", b""))


class FirefightEvidenceTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.job = Path(scratch.name) / "retained job"
        self.playtest = self.job / "out/target/playtest"
        self.walk = self.playtest / "walk-firefight"
        self.ping = self.playtest / "walk-firefight-ping" / "firefight-ping-ping.png"
        self.ping_companion = self.ping.with_name("firefight-ping-contact.png")

    def inventory(self, *options):
        return subprocess.run(
            [sys.executable, str(SCRIPT), str(self.job), *options],
            capture_output=True, text=True,
        )

    def write_captures(self, *, varied=False):
        for name in REQUIRED:
            self.write_capture(self.walk / name, varied=varied)

    def write_zoom_captures(self, *, varied=False):
        for tag, names in ZOOM_FRAMES.items():
            for name in names:
                self.write_capture(self.playtest / f"walk-{tag}" / name, varied=varied)

    def write_capture(self, path, *, size=(1280, 720), format="PNG", varied=False):
        path.parent.mkdir(parents=True, exist_ok=True)
        with Image.new("RGB", size) as capture:
            if varied:
                capture.putpixel((size[0] - 1, size[1] - 1), (0, 0, 1))
            capture.save(path, format=format)

    def test_historical_inventory_succeeds_by_default_and_reports_missing_optional_stills(self):
        self.write_captures()

        result = self.inventory()

        self.assertEqual(result.returncode, 0, result.stderr)
        for name in REQUIRED:
            self.assertIn(f"PRESENT  {name}", result.stdout)
        self.assertIn("Capture inventory complete (8/8 required stills present)", result.stdout)
        self.assertIn("0/4 zoom stills present, optional", result.stdout)
        for tag, names in ZOOM_FRAMES.items():
            self.assertIn(str(self.playtest / f"walk-{tag}"), result.stdout)
            for name in names:
                self.assertIn(f"MISSING  {name}", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)
        for item in (
            "tracers", "readouts", "high cover", "hidden East squads", "box selection",
            "under-attack ping", "attack-move halt",
        ):
            self.assertIn(item, result.stdout)
        self.assertIn(str(self.ping.parent), result.stdout)
        self.assertIn(f"MISSING  {self.ping.name}", result.stdout)
        self.assertIn(f"MISSING  {self.ping_companion.name}", result.stdout)
        self.assertIn("0/1 ping stills present, optional", result.stdout)

        strict = self.inventory("--require-zoom")

        self.assertEqual(strict.returncode, 1, strict.stderr)
        self.assertIn("0/4 zoom stills present, required", strict.stdout)

    def test_required_ping_uses_the_dedicated_ping_still(self):
        self.write_captures()
        self.write_capture(self.walk / "firefight-ping.png")
        self.write_capture(self.ping_companion)

        result = self.inventory("--require-ping")

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(f"MISSING  {self.ping.name}", result.stdout)
        self.assertIn(f"PRESENT  {self.ping_companion.name}", result.stdout)
        self.assertIn("0/1 ping stills present, required", result.stdout)

    def test_strict_inventory_reports_valid_and_corrupt_optional_ping_companions(self):
        self.write_captures()
        self.write_zoom_captures()
        self.write_capture(self.ping)
        self.write_capture(self.ping_companion)

        result = self.inventory("--require-zoom", "--require-ping")

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"PRESENT  {self.ping_companion.name}", result.stdout)
        self.assertIn("1/1 ping stills present, required", result.stdout)
        _, _, checklist = result.stdout.partition("Human review pending for all T13 checks")
        self.assertIn(self.ping.name, checklist)
        self.assertIn(f"optional {self.ping_companion.name}", checklist)
        self.assertIn("Confirm in live play", checklist)

        self.ping_companion.write_bytes(b"corrupt capture")
        result = self.inventory("--require-zoom", "--require-ping")

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertRegex(
            result.stdout, rf"INVALID PNG \([^\n]*\)  {self.ping_companion.name}"
        )
        self.assertIn("1/1 ping stills present, required", result.stdout)

    def test_broken_ping_still_fails_only_when_required(self):
        self.write_captures()
        self.ping.parent.mkdir(parents=True)
        for status in ("EMPTY", "NOT A REGULAR FILE"):
            if status == "EMPTY":
                self.ping.touch()
            else:
                self.ping.unlink()
                self.ping.mkdir()
            for options, returncode, requirement in (
                ((), 0, "optional"), (("--require-ping",), 1, "required"),
            ):
                with self.subTest(status=status, options=options):
                    result = self.inventory(*options)

                    self.assertEqual(result.returncode, returncode, result.stderr)
                    self.assertIn(f"{status}  {self.ping.name}", result.stdout)
                    self.assertIn(f"0/1 ping stills present, {requirement}", result.stdout)

    def test_zoom_and_ping_requirements_are_independent(self):
        self.write_captures()
        self.write_capture(self.ping)

        for options, returncode, requirement in (
            ((), 0, "optional"),
            (("--require-ping",), 0, "required"),
            (("--require-zoom", "--require-ping"), 1, "required"),
        ):
            with self.subTest(options=options):
                result = self.inventory(*options)

                self.assertEqual(result.returncode, returncode, result.stderr)
                self.assertIn(f"PRESENT  {self.ping.name}", result.stdout)
                self.assertIn(f"1/1 ping stills present, {requirement}", result.stdout)

        self.write_zoom_captures()
        result = self.inventory("--require-zoom", "--require-ping")

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("4/4 zoom stills present, required", result.stdout)
        self.assertIn("1/1 ping stills present, required", result.stdout)
        self.assertIn(f"MISSING  {self.ping_companion.name}", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)
        self.assertIn("Confirm in live play", result.stdout)
        self.assertNotIn("A staged off-screen attack is missing", result.stdout)

        self.ping.unlink()
        result = self.inventory("--require-zoom", "--require-ping")

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("4/4 zoom stills present, required", result.stdout)
        self.assertIn("0/1 ping stills present, required", result.stdout)

    def test_complete_strict_inventory_still_requires_human_review(self):
        self.write_captures()
        self.write_zoom_captures()

        result = self.inventory("--require-zoom")

        self.assertEqual(result.returncode, 0, result.stderr)
        for names in ZOOM_FRAMES.values():
            for name in names:
                self.assertIn(f"PRESENT  {name}", result.stdout)
        self.assertIn("4/4 zoom stills present, required", result.stdout)
        self.assertIn("Inventory checks for decodable 1280x720 PNGs", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)
        self.assertNotIn("Dedicated captures at 200 m and 1,500 m are missing", result.stdout)

    def test_blank_check_is_opt_in_for_required_rgb_stills(self):
        self.write_captures(varied=True)
        path = self.walk / "firefight-contact.png"
        with Image.new("RGB", (1280, 720), (24, 42, 18)) as capture:
            capture.save(path)

        legacy = self.inventory()
        self.assertEqual(legacy.returncode, 0, legacy.stderr)
        self.assertIn(f"PRESENT  {path.name}", legacy.stdout)

        strict = self.inventory("--reject-blank")
        self.assertEqual(strict.returncode, 1, strict.stderr)
        self.assertIn(f"BLANK  {path.name}", strict.stdout)
        self.assertIn("7/8 required stills present", strict.stdout)

    def test_blank_check_resolves_palette_and_transparency(self):
        self.write_captures(varied=True)
        with Image.new("P", (1280, 720)) as capture:
            capture.putpalette([24, 42, 18, 24, 42, 18, 24, 42, 19])
            capture.putpixel((1279, 719), 1)
            capture.save(self.walk / "firefight-selected.png")
            capture.putpixel((1279, 719), 2)
            capture.save(self.walk / "firefight-recalled.png")
            capture.save(self.walk / "firefight-attack_mode.png", transparency=b"\0\0\0")
            capture.save(self.walk / "firefight-advancing.png", transparency=b"\0\0\x01")
        with Image.new("RGBA", (1280, 720), (24, 42, 18, 0)) as capture:
            capture.putpixel((1279, 719), (24, 42, 19, 0))
            capture.save(self.walk / "firefight-holding.png")
        with Image.new("I;16", (1280, 720), 1024) as capture:
            capture.putpixel((1279, 719), 1025)
            capture.save(self.walk / "firefight-late.png")

        result = self.inventory("--reject-blank")

        self.assertEqual(result.returncode, 1, result.stderr)
        for label in ("selected", "attack_mode", "holding"):
            self.assertIn(f"BLANK  firefight-{label}.png", result.stdout)
        for label in ("recalled", "advancing", "late"):
            self.assertIn(f"PRESENT  firefight-{label}.png", result.stdout)
        self.assertIn("5/8 required stills present", result.stdout)

    def test_blank_check_keeps_low_byte_variation_in_16bit_pngs(self):
        self.write_captures(varied=True)
        rgb = (0x1234, 0x3456, 22136)
        for color_type, pixel, last_pixel, interlaced in (
            (2, rgb, (*rgb[:2], 22137), False),
            (6, (*rgb, 0), (*rgb, 1), False),
            (4, (1024, 0), (1024, 1), False),
            (6, (*rgb, 0), (*rgb, 1), True),
        ):
            with self.subTest(color_type=color_type, interlaced=interlaced):
                path = self.walk / "firefight-contact.png"
                write_16bit_capture(path, color_type, pixel, last_pixel, interlaced=interlaced)

                result = self.inventory("--reject-blank")

                self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
                self.assertIn(f"PRESENT  {path.name}", result.stdout)

    def test_blank_check_rejects_uniform_and_fully_transparent_16bit_pngs(self):
        self.write_captures(varied=True)
        rgb = (0x1234, 0x3456, 22136)
        write_16bit_capture(self.walk / "firefight-start.png", 2, rgb, rgb, interlaced=True)
        write_16bit_capture(self.walk / "firefight-contact.png", 6,
                            (*rgb, 0), (*rgb[:2], 0xABCD, 0))
        write_16bit_capture(self.walk / "firefight-late.png", 4, (1024, 0), (1025, 0))

        result = self.inventory("--reject-blank")

        self.assertEqual(result.returncode, 1, result.stderr)
        for label in ("start", "contact", "late"):
            self.assertIn(f"BLANK  firefight-{label}.png", result.stdout)
        self.assertIn("5/8 required stills present", result.stdout)

    def test_blank_zoom_and_ping_stills_fail_only_when_required(self):
        self.write_captures(varied=True)
        self.write_zoom_captures(varied=True)
        zoom = self.playtest / "walk-firefight-200m" / "firefight-200m-contact.png"
        for path in (zoom, self.ping, self.ping_companion):
            self.write_capture(path)

        for options, returncode in (
            ((), 0), (("--require-zoom",), 1), (("--require-ping",), 1),
        ):
            with self.subTest(options=options):
                result = self.inventory("--reject-blank", *options)

                self.assertEqual(result.returncode, returncode, result.stderr)
                for path in (zoom, self.ping, self.ping_companion):
                    self.assertIn(f"BLANK  {path.name}", result.stdout)
                self.assertIn("3/4 zoom stills present", result.stdout)
                self.assertIn("0/1 ping stills present", result.stdout)

        for path in (zoom, self.ping):
            self.write_capture(path, varied=True)
        result = self.inventory("--reject-blank", "--require-zoom", "--require-ping")

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"BLANK  {self.ping_companion.name}", result.stdout)
        self.assertIn("4/4 zoom stills present, required", result.stdout)
        self.assertIn("1/1 ping stills present, required", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)

    def test_partial_zoom_set_fails_only_in_strict_mode(self):
        self.write_captures()
        near = self.playtest / "walk-firefight-200m"
        far = self.playtest / "walk-firefight-1500m"
        self.write_capture(near / "firefight-200m-contact.png")
        self.write_capture(far / "firefight-1500m-tracers.png")

        for options, returncode, requirement in (
            ((), 0, "optional"), (("--require-zoom",), 1, "required"),
        ):
            with self.subTest(options=options):
                result = self.inventory(*options)

                self.assertEqual(result.returncode, returncode, result.stderr)
                self.assertIn("PRESENT  firefight-200m-contact.png", result.stdout)
                self.assertIn("MISSING  firefight-200m-tracers.png", result.stdout)
                self.assertIn("MISSING  firefight-1500m-contact.png", result.stdout)
                self.assertIn("PRESENT  firefight-1500m-tracers.png", result.stdout)
                self.assertIn(f"2/4 zoom stills present, {requirement}", result.stdout)

    def test_broken_zoom_files_fail_strict_inventory(self):
        self.write_captures()
        self.write_zoom_captures()
        near = self.playtest / "walk-firefight-200m"
        (near / "firefight-200m-contact.png").write_bytes(b"")
        tracers = near / "firefight-200m-tracers.png"
        tracers.unlink()
        tracers.mkdir()

        result = self.inventory("--require-zoom")

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("EMPTY  firefight-200m-contact.png", result.stdout)
        self.assertIn("NOT A REGULAR FILE  firefight-200m-tracers.png", result.stdout)
        self.assertIn("2/4 zoom stills present, required", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)

    def test_incomplete_inventory_reports_all_unusable_captures(self):
        self.write_captures()
        self.write_zoom_captures()
        (self.walk / "firefight-contact.png").unlink()
        (self.walk / "firefight-holding.png").write_bytes(b"")
        late = self.walk / "firefight-late.png"
        late.unlink()
        late.mkdir()
        (self.walk / "firefight-other.png").write_bytes(b"extra capture")
        self.write_capture(self.ping)

        result = self.inventory("--require-zoom", "--require-ping")

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("MISSING  firefight-contact.png", result.stdout)
        self.assertIn("EMPTY  firefight-holding.png", result.stdout)
        self.assertIn("NOT A REGULAR FILE  firefight-late.png", result.stdout)
        self.assertIn("Capture inventory incomplete (5/8 required stills present)", result.stdout)
        self.assertIn("4/4 zoom stills present, required", result.stdout)
        self.assertIn("1/1 ping stills present, required", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)

    def test_required_capture_has_wrong_dimensions(self):
        self.write_captures()
        path = self.walk / "firefight-contact.png"
        self.write_capture(path, size=(1280, 719))

        result = self.inventory()

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(f"WRONG SIZE (1280x719, expected 1280x720)  {path.name}", result.stdout)
        self.assertIn("7/8 required stills present", result.stdout)

    def test_required_capture_is_corrupt_or_truncated(self):
        self.write_captures()
        path = self.walk / "firefight-contact.png"
        png = path.read_bytes()
        for label, payload in (
            ("arbitrary bytes", b"nonempty capture stand-in"),
            ("truncated image data", png[:len(png) // 2]),
            ("truncated final checksum", png[:-1]),
        ):
            with self.subTest(label=label):
                path.write_bytes(payload)

                result = self.inventory()

                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertRegex(result.stdout, rf"INVALID PNG \([^\n]*\)  {path.name}")
                self.assertIn("7/8 required stills present", result.stdout)

    def test_required_capture_must_decode_even_with_valid_chunk_checksums(self):
        self.write_captures(varied=True)
        path = self.walk / "firefight-contact.png"
        png = path.read_bytes()
        start = png.index(b"IDAT") - 4
        length = int.from_bytes(png[start:start + 4], "big")
        end = start + length + 12
        invalid_data = b"invalid compressed data"
        chunk = b"IDAT" + invalid_data
        replacement = (
            len(invalid_data).to_bytes(4, "big") + chunk + zlib.crc32(chunk).to_bytes(4, "big")
        )
        path.write_bytes(png[:start] + replacement + png[end:])

        with Image.open(path) as capture:
            capture.verify()

        for options in ((), ("--reject-blank",)):
            with self.subTest(options=options):
                result = self.inventory(*options)

                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertRegex(result.stdout, rf"INVALID PNG \([^\n]*\)  {path.name}")
                self.assertIn("7/8 required stills present", result.stdout)

    def test_other_image_formats_fail_optional_checks_only_when_required(self):
        self.write_captures()
        self.write_zoom_captures()
        zoom = self.playtest / "walk-firefight-200m" / "firefight-200m-contact.png"
        self.write_capture(zoom, format="JPEG")
        self.write_capture(self.ping, format="JPEG")

        for options, returncode in (
            ((), 0), (("--require-zoom",), 1), (("--require-ping",), 1),
        ):
            with self.subTest(options=options):
                result = self.inventory(*options)

                self.assertEqual(result.returncode, returncode, result.stderr)
                for path in (zoom, self.ping):
                    self.assertRegex(result.stdout, rf"INVALID PNG \([^\n]*\)  {path.name}")
                self.assertIn("3/4 zoom stills present", result.stdout)
                self.assertIn("0/1 ping stills present", result.stdout)

    def test_absent_retained_directory_lists_every_missing_capture(self):
        result = self.inventory()

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(str(self.walk), result.stdout)
        for name in REQUIRED:
            self.assertIn(f"MISSING  {name}", result.stdout)
        self.assertIn("Capture inventory incomplete (0/8 required stills present)", result.stdout)


if __name__ == "__main__":
    unittest.main()
