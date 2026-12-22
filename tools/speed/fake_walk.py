#!/usr/bin/env python3
"""Stands in for the DF walker and the card in the measurements' tests: no game runs.

As the walker it plays a walk's steps in made-up time and writes the game log, one still a shot, a
frame trace with -f and the card's log. What is drawn and what a frame costs follow the settings
and the keys pressed so far: FRAME_MS plus each feature's share. FAKE_* variables break one part;
those that name a run take "run" or "run:value". FAKE_NOT_DRAWN names a feature (steam, stone,
water) that no still shows."""
from datetime import datetime
import json
import os
from pathlib import Path
import random
import shutil
import subprocess
import sys
import time

from PIL import Image, ImageDraw


FRAME_MS = 8.0
GOLDEN_MS = 2.0
STEAM_MS = {"off": 0.0, "low": 0.5, "high": 1.0}
STONE_MS = {"off": 0.0, "medium": 0.25, "strong": 0.5}
WATER_MS = 0.5
FRAME_S = 0.05
CARD_S = 0.5
SHOT_S = 0.5
MEMORY_MIB = 3000
FEATURE_MIB = 200


def fake(name, run):
    """The value `FAKE_name` gives `run`: None without one, "" when it names the run alone."""
    named, _, value = os.environ.get(f"FAKE_{name}", "").partition(":")
    return value if named == run else None


class Game:
    """What one launch draws, by its settings and the keys pressed so far."""

    def __init__(self, settings, run):
        chosen = dict(line.split(" = ", 1) for line in settings.splitlines())
        self.run = run
        self.golden = chosen.get("game.gfx_home_look") == "on"
        self.steam = chosen.get("game.steam", "off")
        self.stone = chosen.get("game.gfx_city_stone", "strong")
        self.water = True

    def features(self):
        """What a frame pays for each feature that is on, by feature."""
        return {"steam": STEAM_MS[self.steam], "stone": STONE_MS[self.stone],
                "water": WATER_MS if self.water else 0.0}

    def feature_ms(self):
        return sum(self.features().values())

    def frame_ms(self):
        slower = float(fake("SLOWER_MS", self.run) or 0)
        return FRAME_MS + (GOLDEN_MS if self.golden else 0.0) + self.feature_ms() + slower

    def card_line(self, taken_s):
        clock = int(fake("MHZ", self.run) or 2000)
        memory = MEMORY_MIB + round(FEATURE_MIB * self.feature_ms())
        stamp = datetime.fromtimestamp(taken_s).strftime("%Y/%m/%d %H:%M:%S.%f")[:-3]
        return f"{stamp}, {clock}, 10501, {memory}\n"

    def launch_lines(self, size):
        window = os.environ.get("FAKE_WINDOW", size)
        lines = ["gt_playtest: Agent playtest quit shortcut: F12",
                 f"gt_settings: Display settings: file=settings.txt mode=windowed size={size} window={window}",
                 "aetherfall::home: Home view: live Home at tick 1 hash 0000000000000000",
                 f"aetherfall::home::art::look: Home golden light: {'On' if self.golden else 'Off'}"]
        lines.append(f"aetherfall::home::art::stone::setting: City stone: stored choice {self.stone}")
        if self.golden:
            lines += ["aetherfall::graphics: City look antialiasing: Taa",
                      "aetherfall::graphics: City look TAA pass drawn"]
        if self.steam != "off":
            lines.append(f"aetherfall::home::art::weather: Home steam: on quality={self.steam.title()} vents=4")
            if fake("NO_CARDS", self.run) is None:
                lines.append("aetherfall::home::art::steam: Home steam: hid 46 vent cards")
        return lines

    def press(self, key, frame):
        """The lines a key makes the game log."""
        if key == "KP_0":
            self.water = not self.water
            return [f"aetherfall::home::art::water: City water: {'Shown' if self.water else 'Hidden'} at frame {frame}"]
        if key == "KP_1":
            self.stone = {"off": "medium", "medium": "strong", "strong": "off"}[self.stone]
            return [f"aetherfall::home::art::stone: City stone: {self.stone} at frame {frame}",
                    f"aetherfall::home::art::stone: City stone: ready at frame {frame + 1}"]
        return []

    def picture(self, size):
        """A textured view of one camera: lighter under the golden light, and lighter again in one
        block for the features that are on."""
        moved = fake("CAMERA_OFF", self.run) is not None
        dots = random.Random(2 if moved else 1)
        light = 30 if self.golden else 0
        small = Image.new("L", (320, 180), 60 + light)
        draw = ImageDraw.Draw(small)
        for _ in range(600):
            left, top, level = dots.randrange(316), dots.randrange(176), dots.randrange(40, 140)
            draw.rectangle((left, top, left + dots.randrange(1, 4), top + dots.randrange(1, 4)), level + light)
        image = small.resize(size, Image.Resampling.NEAREST)
        width, height = size
        unseen = os.environ.get("FAKE_NOT_DRAWN")
        lift = round(16 * sum(ms for feature, ms in self.features().items() if feature != unseen))
        if lift:
            block = (width * 2 // 5, height // 5, width // 2, height // 2)
            image.paste(image.crop(block).point(lambda value: value + lift), block)
        return image


def step_seconds(step):
    """How long a step keeps the walk; a waitlog takes no made-up time."""
    name, *values = step.split(":")
    if name == "sleep":
        return float(values[0])
    if name == "key":
        return float(values[1])
    if name == "drag":
        return float(values[3]) + 2 * float((values[4:] or [0])[0])
    return SHOT_S if name == "shot" else 0.0


class Walk:
    """One launch: the steps played, and what they leave in the walk's folder."""

    def __init__(self, out, tag, size, game):
        self.out, self.tag, self.game = out, tag, game
        self.size = size
        self.start_s = time.time()
        self.now_s = 10.0  # the loading
        self.lines = game.launch_lines(size)
        self.frames, self.card = [], []

    def pass_until(self, end_s):
        while len(self.frames) * FRAME_S < end_s:
            index = len(self.frames)
            elapsed = index * FRAME_S
            self.frames.append(f"{index},{elapsed:.4f},{index},{self.game.frame_ms():.2f}")
        while len(self.card) * CARD_S < end_s:
            self.card.append(self.game.card_line(self.start_s + len(self.card) * CARD_S))

    def play(self, step):
        name, _, value = step.partition(":")
        self.pass_until(self.now_s)
        if name == "key":
            self.lines += self.game.press(value.split(":")[0], len(self.frames))
        self.now_s += step_seconds(step)
        if name == "shot":
            path = self.out / f"{self.tag}-{value}.png"
            width, height = map(int, self.size.split("x"))
            self.game.picture((width, height)).save(path, compress_level=1)
            os.utime(path, (self.start_s + self.now_s,) * 2)

    def write(self, traced):
        self.pass_until(self.now_s + CARD_S)
        (self.out / "game.log").write_text("".join(f"INFO {line}\n" for line in self.lines))
        (self.out / "card.csv").write_text("".join(self.card))
        if traced and fake("NO_TRACE", self.game.run) is None:
            trace = self.out / "frames.csv"
            trace.write_text("\n".join(["frame_index,elapsed_s,tick,gpu_ms", *self.frames]) + "\n")
            last_s = (len(self.frames) - 1) * FRAME_S
            os.utime(trace, (self.start_s + last_s,) * 2)


def main(arguments):
    split = arguments.index("--")
    options, game_options = arguments[:split], arguments[split + 1:]

    def value(flag):
        return options[options.index(flag) + 1]

    tag, size, steps = value("-t"), value("-S"), value("-i").split()
    out = Path(value("-c")) / "target/playtest" / f"walk-{tag}"
    settings = (out / "data/aetherfall/settings.txt").read_text()
    # "home-steam-gpu-off" is the run "gpu-off", "city-buildings.Ab12Cd" the run "buildings".
    run = tag.split("-", 2)[-1].split(".")[0]
    with open(os.environ["FAKE_RECORD"], "a") as record:
        record.write(json.dumps({"run": run, "options": options, "game": game_options,
                                 "settings": settings, "steps": steps}) + "\n")
    if fake("WALKER_FAILS", run) is not None:
        sys.exit("fake walker: the game did not start")
    walk = Walk(out, tag, size, Game(settings, run))
    for step in steps:
        walk.play(step)
    walk.write("-f" in options)


class Bench:
    """A checkout, a factory with this walker and a card that only says it is logged."""

    def __init__(self, root):
        self.root = Path(root)
        self.tree = self.root / "tree"
        self.samplers = self.root / "samplers"
        (self.root / "out").mkdir()
        self._executable(self.tree / "target/playtest/aetherfall", "#!/bin/sh\nexit 0\n")
        walker = self.root / "factory/integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        shutil.copy(__file__, walker)
        walker.chmod(0o755)
        self._executable(self.root / "bin/nvidia-smi",
                         '#!/bin/sh\necho $$ >>"$FAKE_SAMPLERS"\nexec sleep 60\n')

    @staticmethod
    def _executable(path, text):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        path.chmod(0o755)

    def run(self, script, **broken):
        """Runs a measurement that has the card to itself, from the checkout as the queue does;
        returns it and its launches."""
        record = self.root / "record.jsonl"
        record.unlink(missing_ok=True)
        self.samplers.unlink(missing_ok=True)
        env = {name: value for name, value in os.environ.items()
               if not name.startswith(("PWQ_", "FAKE_"))}
        env.update(PATH=f"{self.root / 'bin'}{os.pathsep}{env['PATH']}", PWQ_TREE=str(self.tree),
                   PWQ_OUT=str(self.root / "out"), PWQ_GPU_TARGET="90", PWQ_GPU_EXCLUSIVE="1",
                   DF_FACTORY=str(self.root / "factory"), FAKE_RECORD=str(record),
                   FAKE_SAMPLERS=str(self.samplers), **broken)
        result = subprocess.run(["bash", str(script)], cwd=self.tree, env=env, capture_output=True,
                                text=True, timeout=300, check=False)
        lines = record.read_text().splitlines() if record.exists() else []
        return result, [json.loads(line) for line in lines]

    def samplers_still_running(self):
        pids = map(int, self.samplers.read_text().split()) if self.samplers.exists() else []
        return [pid for pid in pids if Path(f"/proc/{pid}").exists()]


if __name__ == "__main__":
    main(sys.argv[1:])
