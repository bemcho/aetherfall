"""Signal when a fresh walker preview shows the Table after the splash closes."""

from pathlib import Path
import sys
import time

from PIL import Image


def table_visible(preview, earliest):
    try:
        if preview.is_symlink() or preview.stat().st_mtime < earliest:
            return False
        with Image.open(preview, formats=("JPEG",)) as frame:
            width, height = frame.size
            # Between the HUD and foreground, even grey fallback geometry lights 5%.
            table = frame.crop((width // 4, height // 5, 3 * width // 4, 3 * height // 5))
            lit_pixels = sum(table.convert("L").histogram()[64:])
            return lit_pixels * 20 >= table.width * table.height
    except FileNotFoundError:
        return False  # The walker publishes watch.jpg atomically after X11 discovery.


def wait_for_table(out):
    log = out / "game.log"
    while "Splash closed after" not in log.read_text(errors="replace"):
        time.sleep(0.05)
    # The closure log comes one presented frame early. 0.5 s covers frames up to 250 ms.
    earliest = time.time() + 0.5
    while not table_visible(out / "watch.jpg", earliest):
        time.sleep(0.25)


if __name__ == "__main__":
    wait_for_table(Path(sys.argv[1]))
    print(sys.argv[2])
