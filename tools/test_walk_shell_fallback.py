import os
from pathlib import Path
import subprocess
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
SCRIPT = TOOLS / "walk_shell_fallback.sh"
SCENARIO = TOOLS.parent / "data/scenarios/shell_edge.ron"
MODELS = ("high", "medium")
GLB = b"glTF\x02\x00\x00\x00\x0c\x00\x00\x00"
SHOTS = ("start", "selected-fallback", "moved", "before-loss", "fall-loss", "after-loss", "fog")

STUB = r'''#!/usr/bin/env python3
import hashlib
import os
from pathlib import Path
import re
import sys

walker, game = (sys.argv[1:sys.argv.index("--")], sys.argv[sys.argv.index("--") + 1:])

def option(args, name):
    return args[args.index(name) + 1]

source = Path(os.environ["STUB_SOURCE"])
fixture = Path(option(walker, "-c"))
tag = option(walker, "-t")
fault = tag.removeprefix("shell-fallback-")
out = fixture / "target/playtest" / ("walk-" + tag)
assert fixture.resolve() == Path(os.environ["PWQ_TREE"])
assert fixture.parent == source / "target/playtest" / ("walk-" + tag)
assert fixture.name.startswith(".fixture.")
assert Path(os.environ["BEVY_ASSET_ROOT"]) == fixture
assert os.environ["ROADSIDE_WALK_OUT"] == ""
for setting in ("data", "config", "state", "cache"):
    assert Path(os.environ[f"XDG_{setting.upper()}_HOME"]) == fixture / "xdg" / setting
if os.environ.get("PWQ_GPU_TARGET") == "90":
    assert Path(os.environ["PWQ_OUT"]).is_dir()
assert option(walker, "-r") == "Game ready" and "-f" in walker
assert option(walker, "-S") == "1280x720"
assert option(game, "--seat") == "west" and option(game, "--seed") == "1"
assert option(game, "--soldiers") == "full"
assert option(game, "--script") == "0 look -28 201 40; 900 look -74 271 40; 1250 look -74 141 40"
assert option(game, "--scenario") == "data/scenarios/shell_fallback.ron"
assert Path(option(game, "--record")) == out / "fallback.log"

# Model the real walker's cwd and Bevy root. Deliberately write to staged
# copies to detect any shared inode, including the hard-linked source asset.
os.chdir(fixture)
assets = Path(os.environ["BEVY_ASSET_ROOT"]) / "assets"
scenario = Path(option(game, "--scenario"))
original = (source / "data/scenarios/shell_edge.ron").read_bytes()
assert scenario.read_bytes() == original.replace(b"col: 0, row: 40", b"col: 0, row: 5")
Path("data/scenarios/shell_edge.ron").write_bytes(b"stub wrote local scenario copy")
assets.joinpath("untouched").write_bytes(b"stub wrote local asset copy")
binary = Path(option(walker, "-b"))
assert os.access(binary, os.X_OK)
assert binary.read_bytes() == (source / binary).read_bytes()
binary.write_bytes(b"stub wrote local binary copy")
warnings = []
for tier in ("medium", "high"):
    relative = Path("models/shells") / (tier + ".glb")
    model = assets / relative
    contents = (source / "assets" / relative).read_bytes()
    if fault == "missing":
        assert not model.exists()
        cause = 'NotFound("' + str(relative) + '")'
    else:
        assert fault == "pointer"
        digest = hashlib.sha256(contents).hexdigest()
        assert model.read_text() == (
            f"version https://git-lfs.github.com/spec/v1\noid sha256:{digest}\nsize {len(contents)}\n"
        )
        cause = 'InvalidGltf("pointer text")'
    warnings.append(f" WARN aetherfall::soldiers::assets: Shell asset {relative} failed: File({cause})")

steps = option(walker, "-i").split()
gates = [step for step in steps[:steps.index("drag:1:0:0:0.2")] if step.startswith("waitlog:")]
assert len(gates) == 2
for gate, warning in zip(gates, warnings):
    pattern, timeout = gate.removeprefix("waitlog:").rsplit(":", 1)
    assert int(timeout) > 0 and re.search(pattern, warning)
assert (steps.index("drag:1:0:0:0.2") < steps.index("shot:selected-fallback")
        < steps.index("drag:3:0:0:0.2") < steps.index("shot:moved")
        < steps.index("shot:fall-loss") < steps.index("shot:fog"))

out.mkdir()
variant = os.environ.get("STUB_VARIANT", "")
if variant == "duplicate":
    warnings.append(warnings[0])
elif variant == "missing-warning":
    warnings.pop()
elif variant == "unsupported-warning":
    warnings[0] = warnings[0].replace("File(", "Layout(")
loss = "INFO aetherfall: Sim 1200: SquadLost { squad: SquadId(2), seat: West, cause: Fall }"
log = [
    "INFO aetherfall: Game ready",
    "INFO aetherfall: Agent playtest quit shortcut: F12",
    *warnings,
    "INFO aetherfall: Selected 1 squads",
    "INFO aetherfall: Following squad 1 at 8.0 m",
    "INFO aetherfall: Ordered 1 squads to The Sink 25,35",
    "INFO aetherfall: Sim 900: CountdownStarted { section: SectionId(13), by: Some(West) }",
    "INFO aetherfall: Sim 1199: SectionDetached { section: SectionId(13) }",
    loss.replace("Id(2)", "Id(1)") if variant == "wrong-loss" else loss,
    "INFO aetherfall: Sim 1377: SectionGone { section: SectionId(13) }",
]
(out / "game.log").write_text("\n".join(log) + "\n")
if variant == "walker-exit":
    sys.exit(7)

move = "(tick:150,seat:West,action:Move(squads:[1],to:(island:6,layer:Deck,cell:(col:25,row:35)),attack:false))"
if variant == "wrong-move":
    move = move.replace("col:25", "col:8")
(out / "fallback.log").write_text(f"aetherfall-log 1 data=aabb\n(seed:1,scenario:())\n{move}\n")
(out / "fallback.hashes").write_text("stub hashes\n")
(out / "frames.csv").write_text(
    "frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms,squads,tide_dm,seen\n"
    "0,0.05,1,aa,0.10,,3,1200,0\n"
    "1,30.00,600,bb,0.10,,3,1200,0\n"
    f"2,60.00,1200,cc,0.10,,2,1200,{int(variant == 'enemy-visible')}\n"
    + ("" if variant == "short-trace" else "3,70.00,1400,dd,0.10,,2,1200,0\n")
)
for step in steps:
    if step.startswith("shot:") and not (variant == "no-capsule-shot" and step == "shot:selected-fallback"):
        (out / f"{tag}-{step[5:]}.png").write_bytes(b"stub screenshot")
'''


class ShellFallbackTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="shell-fallback-")
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.source = self.root / "built snapshot"
        self.models = self.source / "assets/models/shells"
        self.models.mkdir(parents=True)
        for tier in MODELS:
            (self.models / f"{tier}.glb").write_bytes(GLB)
        self.scenario = self.source / "data/scenarios/shell_edge.ron"
        self.scenario.parent.mkdir(parents=True)
        self.scenario.write_bytes(SCENARIO.read_bytes())
        self.binary = self.source / "target/playtest/aetherfall"
        self.binary.parent.mkdir(parents=True)
        self.binary.write_text("Not a runnable game\n")
        self.binary.chmod(0o755)
        self.shared_file = self.root / "shared-file"
        self.shared_file.write_bytes(b"hard-linked external asset")
        (self.source / "assets/untouched").hardlink_to(self.shared_file)
        self.walker = self.root / "factory/integrations/roadside/walk/walk.sh"
        self.walker.parent.mkdir(parents=True)
        self.walker.write_text(STUB)
        self.walker.chmod(0o755)
        self.env = os.environ.copy()
        self.env.update(
            DF_FACTORY=str(self.root / "factory"),
            PWQ_TREE=str(self.source),
            STUB_SOURCE=str(self.source),
            PWQ_GPU_TARGET="",
            PWQ_OUT="",
            ROADSIDE_WALK_OUT=str(self.root / "unrelated-walk"),
            BEVY_ASSET_ROOT=str(self.root / "shared-assets"),
            XDG_DATA_HOME=str(self.root / "shared-data"),
        )

    def output(self, fault):
        return self.binary.parent / f"walk-shell-fallback-{fault}"

    def source_snapshot(self):
        files = [self.shared_file, self.binary, self.scenario, self.source / "assets/untouched"]
        files.extend(self.models / f"{tier}.glb" for tier in MODELS)
        return {path: (path.read_bytes(), path.stat().st_ino, path.stat().st_mtime_ns) for path in files}

    def invoke(self, *args, **env):
        return subprocess.run(
            ["sh", SCRIPT, *args],
            cwd=self.root,
            env=self.env | env,
            capture_output=True,
            text=True,
            timeout=10,
        )

    def test_missing_and_pointer_keep_evidence_and_leave_sources_unchanged(self):
        original = self.source_snapshot()
        queue_out = self.root / "queue job"
        queue_out.mkdir()
        for fault, gpu in (("missing", ""), ("pointer", "90")):
            with self.subTest(fault=fault):
                result = self.invoke("shots", fault, PWQ_GPU_TARGET=gpu, PWQ_OUT=str(queue_out))
                self.assertEqual(result.returncode, 0, result.stderr)
                out = self.output(fault)
                self.assertIn(f"fault={fault}\n", (out / "fixture.txt").read_text())
                evidence = out / "evidence"
                self.assertEqual(
                    {file.name for file in evidence.iterdir()},
                    {"game.log", "fallback.log", "fallback.hashes", "frames.csv"}
                    | {f"shell-fallback-{fault}-{shot}.png" for shot in SHOTS},
                )
                self.assertFalse(list(out.glob(".fixture.*")))
                self.assertEqual(self.source_snapshot(), original)
        self.assertEqual(list(queue_out.iterdir()), [])
        self.assertFalse((self.root / "unrelated-walk").exists())
        self.assertFalse((self.root / "shared-data").exists())

    def test_incomplete_or_wrong_evidence_fails_and_cleans_up(self):
        variants = {
            "duplicate": "one file warning per tier",
            "missing-warning": "one file warning per tier",
            "unsupported-warning": "one file warning per tier",
            "wrong-loss": "staged West #2 fall",
            "wrong-move": "one West #1 Move",
            "short-trace": "expected frames through section removal",
            "enemy-visible": "zero visible enemies",
            "no-capsule-shot": "selected-fallback.png",
            "walker-exit": "walker exited 7",
        }
        original = self.source_snapshot()
        for variant, message in variants.items():
            with self.subTest(variant=variant):
                result = self.invoke("shots", "missing", STUB_VARIANT=variant)
                self.assertEqual(result.returncode, 7 if variant == "walker-exit" else 1, result.stderr)
                self.assertIn(message, result.stderr)
                out = self.output("missing")
                self.assertTrue((out / "evidence/game.log").is_file())
                self.assertFalse(list(out.glob(".fixture.*")))
                self.assertEqual(self.source_snapshot(), original)
                # Preserve each failed take while allowing the next fresh run.
                out.rename(self.root / variant)

    def test_rejects_unhydrated_or_missing_source_model(self):
        model = self.models / "high.glb"
        pointer = b"version https://git-lfs.github.com/spec/v1\n"
        model.write_bytes(pointer)
        result = self.invoke("shots", "pointer")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("source GLB needs hydration", result.stderr)
        self.assertEqual(model.read_bytes(), pointer)
        self.assertFalse(self.output("pointer").exists())
        model.unlink()
        result = self.invoke("shots", "missing")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("missing or empty assets/models/shells/high.glb", result.stderr)
        self.assertFalse(self.output("missing").exists())

    def test_rejects_source_symlink_and_existing_evidence(self):
        link = self.source / "assets/linked"
        link.symlink_to(self.shared_file)
        result = self.invoke("shots", "missing")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("symlink or special file", result.stderr)
        self.assertFalse(self.output("missing").exists())
        link.unlink()
        out = self.output("missing")
        out.mkdir()
        kept = out / "previous.log"
        kept.write_bytes(b"kept")
        result = self.invoke("shots", "missing")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("cannot create fresh evidence directory", result.stderr)
        self.assertEqual(kept.read_bytes(), b"kept")
        self.assertEqual(list(out.iterdir()), [kept])

    def test_rejects_unsupported_scenario_and_cleans_up_before_walk(self):
        contents = b"(squads: [])\n"
        self.scenario.write_bytes(contents)
        result = self.invoke("shots", "missing")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("unsupported shell_edge scenario", result.stderr)
        self.assertEqual(self.scenario.read_bytes(), contents)
        self.assertEqual(list(self.output("missing").iterdir()), [])

    def test_usage_and_invalid_parallel_configuration_fail_before_staging(self):
        self.assertEqual(self.invoke("--help").returncode, 0)
        self.assertEqual(self.invoke("shots", "invalid").returncode, 2)
        result = self.invoke("shots", "missing", PWQ_GPU_TARGET="90")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("absolute PWQ_OUT", result.stderr)
        self.assertFalse(self.output("missing").exists())


if __name__ == "__main__":
    unittest.main()
