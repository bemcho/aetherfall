"""Keep the short city check isolated and exercise its rejection paths without a renderer."""
from pathlib import Path
import json
import os
import re
import shutil
import subprocess
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
SCRIPT = TOOLS / "walk_city_access.sh"
DOOR_TESTS = TOOLS.parent / "crates/aetherfall/src/home/on_foot/city_doors/tests.rs"


def entrances_of_the_city():
    """The number the game's own test expects of the registered city."""
    return re.search(r"const ENTRANCES: usize = (\d+);", DOOR_TESTS.read_text())[1]


class CityAccessSmoke(unittest.TestCase):
    def test_one_complete_group(self):
        verify = json.loads((TOOLS.parent / "pwq.json").read_text())["phases"]["verify"]
        command = 'bash "$PWQ_TREE/tools/walk_city_access.sh"'
        self.assertEqual(verify["run"].count(command), 1)
        index = verify["run"].index(command)
        self.assertIn([index, index], verify["walk_groups"])

    def walk(self, omit=""):
        with tempfile.TemporaryDirectory() as root:
            tree = Path(root) / "game"
            (tree / "tools").mkdir(parents=True)
            shutil.copyfile(TOOLS / "walk_flags.sh", tree / "tools/walk_flags.sh")
            save = tree / "data/home/saves/board_day8.ron"
            save.parent.mkdir(parents=True)
            save.write_text("original save")
            walk = Path(root) / "integrations/roadside/walk/walk.sh"
            walk.parent.mkdir(parents=True)
            walk.write_text(r"""#!/usr/bin/env bash
set -eu
out="$PWQ_TREE/target/playtest/walk-city-access"
[[ "$*" == *"down:w down:space"* && "$*" == *"up:space up:w"* ]]
[[ "$*" == *"--home-save $out/month.ron"* && "$*" != *"--still-people"* ]]
echo 'private save' > "$out/month.ron"
for step in home ground standing jump landing return; do
    [[ "$step" = "$OMIT" ]] || echo picture > "$out/city-access-$step.png"
done
cat > "$out/game.log" <<EOF
Game: aetherfall test, revision 0123456789012345678901234567890123456789, profile playtest, linux x86_64, walk-ragdoll on
City release $(basename "$(dirname "$AETHERFALL_CITY_DIR")"): loaded
Agent playtest quit shortcut: F12
Home ready
Home life: people 169 dogs 13 groups 52
City doors: $ENTRANCES paired entrances ready
The way under the city: the lift is in service
Walk figure: walk-trial://Tidewarden-Bevy.glb, ready
Walk figure: ClimbUp ready
Walk figure: active ragdoll ready
EOF
if [[ "$OMIT" == "doors" ]]; then sed -i '/City doors:/d' "$out/game.log"; fi
if [[ "$OMIT" == "fallback" ]]; then echo 'Walk on foot: only the square can be walked' >> "$out/game.log"; fi
""")
            walk.chmod(0o700)
            env = dict(os.environ, ENTRANCES=entrances_of_the_city(), HOME=root, PWQ_TREE=str(tree), DF_FACTORY=root, OMIT=omit)
            for key in ("AETHERFALL_CITY_WALK_DIR", "AETHERFALL_CITY_WALK_LAYOUT_DIR"):
                env.pop(key, None)
            result = subprocess.run(["bash", SCRIPT], env=env, text=True, capture_output=True)
            self.assertEqual(save.read_text(), "original save")
            return result

    def test_evidence_and_private_save(self):
        result = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_missing_evidence_and_fallback_are_failures(self):
        for problem in ("doors", "landing", "fallback"):
            with self.subTest(problem=problem):
                self.assertNotEqual(self.walk(problem).returncode, 0)


if __name__ == "__main__":
    unittest.main()
