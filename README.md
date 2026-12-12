# Aetherfall

Aetherfall is a real-time strategy game fought across floating islands. Its first playable build pits the Ironcrown against the Tidewardens on Cinder Strait.

Build dependency on Debian and Ubuntu: `libasound2-dev`.

## Run

Run the app with Cargo's default dev profile:

```sh
cargo run -p aetherfall -- --scenario data/scenarios/skeleton.ron
```

`cargo dev` enables Bevy dynamic linking and file watching. It optimizes app and
simulation code at level 3 with 16 codegen units while keeping dependency
optimization and the other dev settings. `cargo playtest` uses the release-based
playtest profile without LTO. Both aliases forward game arguments after `--`:

```sh
cargo dev -- --scenario data/scenarios/skeleton.ron
cargo playtest -- --scenario data/scenarios/skeleton.ron
```

From the repository root, build through the queue and wait for the job. Set
`JOB` to the ID returned by `build`.

```sh
PWQ=/home/bemcho/Projects/agentic/XPerimental/dark-factory/integrations/roadside/pwq
"$PWQ" build
```

```sh
"$PWQ" wait "$JOB"
"$PWQ" status "$JOB"
```

Set `OUT` to the job's `out` path from `status`. While no scripted walk is
running, launch the retained binary from the repository root. Both examples use
your normal settings file, so changes persist across launches.

```sh
BEVY_ASSET_ROOT="$PWD" "$OUT/target/playtest/aetherfall" --scenario data/scenarios/skeleton.ron
```

Run the staged tide and fall scenario with the same retained binary.

```sh
BEVY_ASSET_ROOT="$PWD" "$OUT/target/playtest/aetherfall" --skip-menu --scenario data/scenarios/sink_flood_and_fall.ron --speed 8
```

Omit `--speed 8` to watch at normal speed. Add `--fade-rock` to see the
supports through the island deck and rock.

On Linux, settings default to `$XDG_DATA_HOME/aetherfall/settings.txt`, or
`~/.local/share/aetherfall/settings.txt` when `XDG_DATA_HOME` is unset. To keep
an isolated settings file across runs, pass the same stable path to either
command, for example `--settings "$PWD/target/playtest/aetherfall-settings.txt"`.

For headless replay, set `LOG` to the path of a recorded `.log` file.

```sh
cargo run -p af_headless -- replay "$LOG" --hashes "${LOG%.log}.hashes"
```

Regenerate the golden fixtures after an intended rule or hash layout change.

```sh
cargo run -p af_headless -- rerecord --all
```

## Flags

| Flag | Effect |
|---|---|
| `--seat west\|east` | Choose the human seat. Defaults to `west`. |
| `--seed N` | Set the match seed. Defaults to 1. |
| `--scenario FILE` | Load a RON scenario. |
| `--data DIR` | Load data files from a directory in place of the embedded data. |
| `--script EVENTS` | Run semicolon-separated events of the form `<tick> cmd <seat> <Action RON>` or `<tick> look <x_m> <y_m> <distance_m>`. |
| `--record FILE` | Write a command log and a companion file with the same basename and a `.hashes` extension. |
| `--replay FILE` | Play a command log with live match input disabled. Incompatible with `--scenario`, `--seed` and script commands. |
| `--speed N` | Set the simulation speed multiplier from 1 to 64. Defaults to 1. |
| `--fade-rock` | Fade island decks and rock so their supports are visible. |
| `--skip-menu` | Accepted for later milestones. The current build starts in the match. |
| `--continue`, `--new` | Accepted for compatibility. |

| Template flag | Effect |
|---|---|
| `--agent-playtest` | Enable F12 to quit and force reduced motion. |
| `--trace-frames FILE` | Write one CSV row per match frame. |
| `--settings FILE` | Override the settings file path. |
| `--allow-slow-gpu` | Bypass the slow-GPU startup check. |
| `--target-fps N` | Set the GPU quality governor's frame-rate target. |
| `--gpu-quality N` | Pin a GPU quality level. |

## Keys

| Input | Action |
|---|---|
| Left click | Select a squad. |
| Right click | Move the selected squad. |
| Shift + right drag | Turn and tilt the camera. Tilt ranges from 5° above level to 35° down up close, and 35°–80° down at strategy distance. Hold either Shift when pressing the button. Release the button to free the cursor. This control cannot yet be rebound. |
| F | Focus and follow the selected squad. Pan to release. Rebind in Settings → Controls. |
| S | Stop the selected squad. |
| Arrow keys, screen edge, or middle-mouse drag | Pan the camera. Edge pan switches off within 25 m and throughout agent playtests. |
| Mouse wheel | Zoom from 5 to 1,500 m. The view lowers to eye level as you zoom in. |
| Escape | Pause or resume the match. The pause menu offers Resume, Settings and Quit. Escape returns from Settings or the quit question to the pause menu. |
| F12 | Quit under `--agent-playtest`. |

## Contributing

Follow [AGENTS.md](AGENTS.md) and load the `aetherfall-game-dev` skill at
`/home/bemcho/Projects/agentic/agentic-tooling/skills/aetherfall-game-dev/SKILL.md`.
The milestone plans are in `/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/`.

MIT licence, see [LICENSE](LICENSE).
