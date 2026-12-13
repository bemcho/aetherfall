# Aetherfall

Aetherfall is a real-time strategy game fought across floating islands. Its first playable build pits the Ironcrown against the Tidewardens on Cinder Strait.

Build dependency on Debian and Ubuntu: `libasound2-dev`.

## Run

### Rock City preview

An ordinary launch opens the grey-box Rock City Table. From the repository root,
run the app with Cargo's default dev profile.

```sh
cargo run -p aetherfall
```

Cargo supplies the repository root as the default `BEVY_ASSET_ROOT` via
`.cargo/config.toml`.
`cargo dev` enables Bevy dynamic linking and file watching. It optimizes app and
simulation code at level 3 with 16 codegen units while keeping dependency
optimization and the other dev settings. `cargo playtest` uses the release-based
playtest profile without LTO. Both aliases also open Rock City when run without
game arguments and forward game arguments after `--`.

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
running, launch the retained binary from the repository root. Set
`BEVY_ASSET_ROOT` to that directory so Bevy can find fonts and shaders under
`assets/`.

```sh
BEVY_ASSET_ROOT="$PWD" "$OUT/target/playtest/aetherfall"
```

The Home overview and Science Bench show the live Home simulation, seeded to
day 2 for an ordinary Rock City launch. At 1x, Home runs at four ticks per
second and a day takes one minute. Closing the panels keeps the clock running.
F9 suspends Home during battle, and returning retains bench progress, restores
the original lighting and resets the sky to off. Restarting starts a fresh
session. Both previews run without a campaign save.
See [Preview keys](#preview-keys).

`--home-save` overrides the path reserved for the Home save. It defaults to
`$XDG_DATA_HOME/aetherfall/home/save.ron`, with `$HOME/.local/share` as the
default data directory.

### Battle scenarios

Pass the skeleton scenario to start directly in battle with a squad to select.

```sh
cargo run -p aetherfall -- --scenario data/scenarios/skeleton.ron
cargo dev -- --scenario data/scenarios/skeleton.ron
cargo playtest -- --scenario data/scenarios/skeleton.ron
```

For the same scenario with the retained binary, use the same `OUT` and asset root.

```sh
BEVY_ASSET_ROOT="$PWD" "$OUT/target/playtest/aetherfall" --scenario data/scenarios/skeleton.ron
```

Run the staged tide and fall scenario with the same retained binary.

```sh
BEVY_ASSET_ROOT="$PWD" "$OUT/target/playtest/aetherfall" --skip-menu --scenario data/scenarios/sink_flood_and_fall.ron --speed 8
```

Omit `--speed 8` to watch at normal speed. Add `--fade-rock` to see the
supports through the island deck and rock.

### Settings

Cargo and retained-binary launches share the same saved settings by default.
On Linux, the file is `$XDG_DATA_HOME/aetherfall/settings.txt` if `XDG_DATA_HOME`
is absolute, or `~/.local/share/aetherfall/settings.txt` otherwise. To keep an
isolated settings file across runs, pass the same stable path each time, for
example `--settings "$PWD/target/playtest/aetherfall-settings.txt"`. Put it after
`--` with Cargo or after the executable path with the retained binary.

### Headless replay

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
| `--scenario FILE` | Start directly in battle with a RON scenario. |
| `--data DIR` | Load data files from a directory in place of the embedded data. |
| `--script EVENTS` | Run semicolon-separated events of the form `<tick> cmd <seat> <Action RON>` or `<tick> look <x_m> <y_m> <distance_m>`. |
| `--record FILE` | Write a command log and a companion file with the same basename and a `.hashes` extension. |
| `--replay FILE` | Play a command log with live match input disabled. Incompatible with `--scenario`, `--seed` and script commands. |
| `--speed N` | Set the simulation speed multiplier from 1 to 64. Defaults to 1. |
| `--fade-rock` | Fade island decks and rock so their supports are visible. |
| `--skip-menu` | Start directly in battle, bypassing the Rock City preview. |
| `--continue`, `--new` | Accepted for compatibility. |

| Template flag | Effect |
|---|---|
| `--agent-playtest` | Force reduced motion and enable F12 to quit in battle. |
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
| H | Order the selected squad to hold position. |
| Arrow keys, screen edge, or middle-mouse drag | Pan the camera. In battle, edge pan switches off within 25 m and throughout agent playtests. |
| Mouse wheel | Zoom from 5 to 1,500 m. The view lowers to eye level as you zoom in. |
| Escape | Open or close Pause in Rock City or battle. The pause menu offers Resume, Settings and Quit. Escape returns from Settings or the quit question to the pause menu. |
| F12 | Quit from battle under `--agent-playtest`. |

### Preview keys

These shortcuts are available on an ordinary Rock City launch with Pause and
Settings closed, including under `--agent-playtest`.

| Input | Action |
|---|---|
| Space | Pause or resume the Home clock at its previous speed. |
| Minus | Set the Home clock to 1x. |
| Equal | Set the Home clock to 3x from day 16, or from the start with `--home-debug`. |
| Plain F4 | Cycle Dawn, Night and Original lighting in Rock City. Starts at Original. |
| F5 | Advance up to one day while either panel is open and the clock is running. Stops at a simulation hold or the end of the month. |
| F6 | Toggle the sky and cloud sea. Starts off. |
| F7 | Open or close the Home overview. |
| F8 | Open or close the Science Bench. |
| F9 | Open the Plateau Firefight over Bellwether. Press again to return to Rock City and suspend the battle. The next F9 resumes the same battle. |

Plateau Firefight starts with four squads per side. You control the Ironcrown
squads with the usual battle controls and fog of war. The Tidewardens use the
simulation's normal idle behaviour. Explicit battle launches retain their own
setup. For example, `--skip-menu` by itself opens an empty battle directly.

## Contributing

Follow [AGENTS.md](AGENTS.md) and load the `aetherfall-game-dev` skill at
`/home/bemcho/Projects/agentic/agentic-tooling/skills/aetherfall-game-dev/SKILL.md`.
The milestone plans are in `/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/`.

MIT licence, see [LICENSE](LICENSE).
