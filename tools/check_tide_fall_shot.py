"""Verify that the faded walk captured section 13 during its fall."""

import os
import re
import sys
from datetime import datetime
from pathlib import Path


def event_time(log, event):
    for line in log.splitlines():
        if line.endswith(event):
            return datetime.fromisoformat(line.split()[0]).timestamp()
    sys.exit(f"falling shot: missing log event {event}")


def main(walk):
    log = re.sub(r"\x1b\[[0-9;]*m", "", (walk / "game.log").read_text())
    detached = event_time(log, "Sim 1199: SectionDetached { section: SectionId(13) }")
    gone = event_time(log, "Sim 1377: SectionGone { section: SectionId(13) }")

    written = (walk / "tide-fall-under-falling.png").stat().st_mtime
    # ImageMagick reads the window before writing the PNG. The walker's timeout
    # bounds the whole successful capture, so the file time is an upper bound
    # and the file time minus the timeout is a conservative lower bound.
    earliest = written - float(os.environ["WALK_CAPTURE_TIMEOUT"])
    timing = (
        f"falling shot: capture {earliest - detached:+.3f} to {written - detached:+.3f}s "
        f"after detach, section gone at +{gone - detached:.3f}s"
    )
    # The detach event is emitted on step 1199. Leave time for the new state
    # to reach the window, and require the PNG to be written before step 1377.
    if not detached + 0.1 < earliest <= written < gone:
        sys.exit(f"{timing} (outside the falling window)")
    print(timing)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
