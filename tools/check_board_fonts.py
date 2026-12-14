"""Check packaged faces and Unicode coverage for sampled Board 11 text offline."""

from pathlib import Path
import sys

from check_font_audit import BUNDLED_FACES


FONT_DIR = Path(__file__).resolve().parents[1] / "assets" / "fonts"

# Visible text transcribed from Elevation.dc.html. SOURCES.md records the CSS
# sizes and the states in which these runs appear.
BOARD_SAMPLES = {
    "heading": (
        "SpaceGrotesk-SemiBold.ttf",
        "SemiBold",
        (
            "Elevation and motion",
            "0 · Flush",
            "Storm cells on hot Jupiters",
            "Break the seal on Long Count?",
        ),
    ),
    "body": (
        "Inter-Regular.ttf",
        "Regular",
        (
            "ELEVATION SCALE",
            "hover, press, focus · ease out",
            "The Sink floods at 520 m. Move squads off the lower decks.",
            "Brass and slate, raised: light from above, layered shadows, short eased motion. "
            "Every effect maps to Bevy 0.20.1 UI.",
        ),
    ),
    "body-medium": (
        "Inter-Medium.ttf",
        "Medium",
        (
            "Flat (approved mocks)",
            "Break the seal",
            "Not enough Aether",
            "Real science",
            "Peak tide in 20 s",
        ),
    ),
    "mono": (
        "IBMPlexMono-Medium.ttf",
        "Medium",
        ("0 1 2 · 0 3 8", "reduce · 0", "200"),
    ),
}


def check_fonts(font_dir):
    from fontTools.ttLib import TTFont, TTLibError

    report = []
    failed = False
    for (family, weight, _index), role in BUNDLED_FACES.items():
        filename, subfamily, samples = BOARD_SAMPLES[role]
        problems = []
        try:
            with TTFont(font_dir / filename) as font:
                names = font["name"]
                actual_family = names.getBestFamilyName()
                actual_subfamily = names.getBestSubFamilyName()
                actual_weight = font["OS/2"].usWeightClass
                if (actual_family, actual_subfamily) != (family, subfamily):
                    problems.append(
                        f"expected names {family!r} / {subfamily!r}, "
                        f"found {actual_family!r} / {actual_subfamily!r}"
                    )
                if actual_weight != weight:
                    problems.append(f"expected OS/2 weight {weight}, found {actual_weight}")
                if "fvar" in font:
                    problems.append("expected a static face, found a variable font")

                cmap = font.getBestCmap() or {}
                missing_glyph = font.getGlyphName(0)
                for sample in samples:
                    missing = [
                        f"U+{ord(char):04X} {char!r}"
                        for char in sorted(set(sample))
                        if cmap.get(ord(char)) in (None, missing_glyph)
                    ]
                    if missing:
                        problems.append(f"missing glyphs in {sample!r}: {', '.join(missing)}")
        except (OSError, TTLibError, KeyError) as error:
            problems.append(f"cannot read font tables: {error}")

        if problems:
            failed = True
            report.extend(f"FAIL {role} {filename}: {problem}" for problem in problems)
        else:
            report.append(
                f"PASS {role} {filename}: {family} {subfamily} {weight}, {len(samples)} samples"
            )
    return report, failed


def main():
    try:
        report, failed = check_fonts(FONT_DIR)
    except ModuleNotFoundError as error:
        if error.name != "fontTools":
            raise
        print("Board 11 static font check requires local fontTools.", file=sys.stderr)
        return 1
    print("\n".join(report))
    print(f"Board 11 static font check {'FAIL' if failed else 'PASS'}")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
