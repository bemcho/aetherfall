# Aetherfall

Aetherfall is a real-time strategy game fought across floating islands. Its battle
preview pits the Ironcrown against the Tidewardens on Cinder Strait. The Rock
City preview includes a Home overview and the Science Bench.

## Run from source

Use the Rust toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml).
On Debian and Ubuntu, install `libasound2-dev` for audio. Launch the game
from the repository root.

```sh
cargo run -p aetherfall
```

The game opens the Rock City Table. [Cargo's configuration](.cargo/config.toml)
sets the default asset root to the repository root. You can also launch with
`cargo dev` for dynamic linking and file watching or `cargo playtest` for the
optimized playtest profile. Pass game arguments after `--` with any of these
commands.

### Rock City preview

These keys work with Pause and Settings closed.

| Input | Action |
|---|---|
| F4 without modifiers | Cycle Dawn, Night and Original lighting without advancing the clock. |
| F5 | Advance up to one day with the Home overview or Science Bench open. Stops when the simulation holds or the month ends. |
| F6 | Toggle the sky and cloud sea. The sky starts off. |
| F7 | Toggle the Home overview. |
| F8 | Toggle the Science Bench. |
| F9 | Enter Plateau Firefight over Bellwether. Press F9 in the battle to return to Rock City, then press it again to resume the same battle. |

The read-only Home and Science panels share an in-memory simulation. Closing
or switching panels keeps their progress for the current visit. Returning from
battle resets the panels, restores the original lighting and turns the sky off.
The battle has its own in-memory session. Both previews start fresh on restart.

[Plateau Firefight](data/scenarios/plateau_firefight.ron) starts with four squads
per side. You control the Ironcrown and can see enemies within friendly sight.
The Tidewardens follow the simulation's idle combat rules.

### Battle scenarios

Pass `--scenario` to skip Rock City. [Skeleton](data/scenarios/skeleton.ron)
starts with a Bulwark Squad on Stillhold. [Sink Flood and Fall](data/scenarios/sink_flood_and_fall.ron)
stages structural hits, a section fall and a flood.

```sh
cargo run -p aetherfall -- --scenario data/scenarios/skeleton.ron
cargo playtest -- --scenario data/scenarios/sink_flood_and_fall.ron --speed 8 --fade-rock
```

Omit `--speed 8` for normal speed. `--fade-rock` reveals the supports through
the island decks and rock. By itself, `--skip-menu` opens battle with no
starting squads.

### Run a retained playtest build

If you use Dark Factory's `pwq`, submit `pwq build` from a clean, committed
integration checkout. Set `JOB` to the returned job ID, run
`pwq wait "$JOB"`, and read the `out` path from `pwq status "$JOB"`. Set
`OUT` to that path. From the repository root at the build's revision, run one
of the commands below. The explicit asset root lets the executable find
`assets/`.

```sh
BEVY_ASSET_ROOT="$PWD" "$OUT/target/playtest/aetherfall"
BEVY_ASSET_ROOT="$PWD" "$OUT/target/playtest/aetherfall" --scenario data/scenarios/skeleton.ron
BEVY_ASSET_ROOT="$PWD" "$OUT/target/playtest/aetherfall" \
  --scenario data/scenarios/sink_flood_and_fall.ron --speed 8 --fade-rock
```

### Settings

On Linux, the default settings file is `$XDG_DATA_HOME/aetherfall/settings.txt`
when `XDG_DATA_HOME` is absolute. Otherwise it is
`~/.local/share/aetherfall/settings.txt`. Cargo and retained-binary launches share
that file. Pass the same `--settings FILE` each time to keep a separate file
across launches. This command keeps preview settings in the build directory.

```sh
cargo run -p aetherfall -- --settings "$PWD/target/aetherfall-preview-settings.txt"
```

## Battle controls

| Input | Action |
|---|---|
| Left click or left drag | Select a squad or box-select several. Hold Shift when releasing a box to add its squads to the selection. |
| Double-click a squad | Select visible friendly squads of the same type on screen. |
| Right click | Move to a point on the deck or attack a visible enemy squad or enemy-held Pylon. |
| A, then left click | Attack-move to a point or attack a visible enemy squad or an enemy-held or neutral Pylon. |
| S / H | Stop the selection / hold position. |
| Ctrl + 1–9 / 1–9 | Store the selection in a control group / recall that group. |
| F | Toggle squad follow. Pan to release. |
| Arrows, screen edge, or middle drag | Pan the camera. Battle edge pan switches off within 25 m and during agent playtests. |
| Shift + right drag | Turn and tilt the camera. Hold either Shift when starting the drag and release the mouse button to free the cursor. |
| Mouse wheel | Zoom from 5 to 1,500 m. The view lowers as you zoom in. |
| Escape | Open or close Pause in Rock City or battle. The menu offers Resume, Settings and Quit. Escape returns from Settings or the quit prompt to Pause. |
| F12 | Quit from battle with `--agent-playtest`. |

Use **Settings → Controls** to rebind keyboard actions such as Stop, Hold
position and Focus and follow. Shift + right drag is a fixed gesture.

## Launch flags

| Flag | Effect |
|---|---|
| `--seat west` or `--seat east` | Choose the human seat. Defaults to west. |
| `--seed N` | Set the match seed. Defaults to 1. |
| `--scenario FILE` | Start directly in battle with a RON scenario. |
| `--data DIR` | Load battle data from a directory in place of the embedded data. |
| `--script EVENTS` | Schedule semicolon-separated events of the form `<tick> cmd <seat> <Action RON>` or `<tick> look <x_m> <y_m> <distance_m>`. |
| `--record FILE` | Write a command log and a companion file with the extension replaced by `.hashes`. |
| `--replay FILE` | Play a command log with live battle orders disabled. Use camera-only scripts with a replay. The log supplies the scenario, seed and commands. |
| `--speed N` | Set a simulation speed multiplier from 1 to 64. Defaults to 1. |
| `--fade-rock` | Fade the island decks and rock to reveal their supports. |
| `--skip-menu` | Start directly in battle. |
| `--agent-playtest` | Force reduced motion and enable F12 to quit in battle. |
| `--trace-frames FILE` | Write one CSV row per match frame. This flag starts directly in battle. |
| `--settings FILE` | Override the settings file path. |
| `--allow-slow-gpu` | Bypass the slow-GPU startup check. |
| `--target-fps N` | Set the GPU quality governor's frame-rate target. |
| `--gpu-quality N` | Pin a GPU quality level. |

## Headless replay

This command replays the checked-in [Skeleton recording](crates/af_sim/tests/fixtures/skeleton_walk.log)
and compares its state hashes with the [companion file](crates/af_sim/tests/fixtures/skeleton_walk.hashes).

```sh
LOG=crates/af_sim/tests/fixtures/skeleton_walk.log
cargo run -p af_headless -- replay "$LOG" --hashes "${LOG%.log}.hashes"
```

For a recording made with custom battle data, pass the same `--data DIR` to
the replay. See [Determinism](arch-readme.md#determinism) for fixture maintenance.

## Contributing

See the [architecture guide](arch-readme.md) for a source map and
[AGENTS.md](AGENTS.md) for the repository workflow.

Aetherfall is released under the [MIT licence](LICENSE).
