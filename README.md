# Aetherfall

![Rock City, a garden city of pale stone and bronze on a floating island, with two waterfalls falling into storm clouds](assets/art/splash/rock-city.png)

*Rock City, the reference artwork that the city in the game is modelled on.*

Aetherfall is a real-time strategy game fought across floating islands. It opens
on live Home, where you run the Tidewardens' Month at the Table. Its battle
preview pits the Ironcrown against the Tidewardens on Cinder Strait. The Rock
City preview shows the city with a Home overview and the Science Bench.

## Run from source

Use the Rust toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml).
Install [Git LFS](https://git-lfs.com) before you clone, because the large files
need it. On Debian and Ubuntu, also install `libasound2-dev` for audio. For a Mac
follow [macOS](#macos). Put [the city files](#the-city-files) in place once, then
launch the game from the repository root.

```sh
cargo run -p aetherfall
```

The game opens [live Home](#live-home): your saved Month, paused where you left
it, or a new Month at its start card. F3 in the game shows the
[Rock City preview](#rock-city-preview), and so does `--rock-city` at the start.
[Cargo's configuration](.cargo/config.toml)
sets the default asset root to the repository root. You can also launch with
`cargo dev` for dynamic linking and file watching or `cargo playtest` for the
optimized playtest profile. Pass game arguments after `--` with any of these
commands.

### The city files

The models of the city and its gardens are not in this repository. They come as
one archive, `aetherfall-city-r8.zip` (about 1 GB, 1.8 GB unpacked), which the
author shares separately. Unpack it into the game's data folder:

| System | Data folder |
|---|---|
| macOS | `~/Library/Application Support/aetherfall` |
| Linux | `$XDG_DATA_HOME/aetherfall`, or `~/.local/share/aetherfall` when unset |
| Windows | `%APPDATA%\aetherfall` |

The archive holds a single folder. Keep its name, so that you end up with:

```text
aetherfall/
  release-2c4e6706-r8/
    city/
    gardens/
```

On macOS, with the archive in Downloads:

```sh
mkdir -p "$HOME/Library/Application Support/aetherfall"
unzip ~/Downloads/aetherfall-city-r8.zip -d "$HOME/Library/Application Support/aetherfall"
```

On Linux:

```sh
mkdir -p "${XDG_DATA_HOME:-$HOME/.local/share}/aetherfall"
unzip ~/Downloads/aetherfall-city-r8.zip -d "${XDG_DATA_HOME:-$HOME/.local/share}/aetherfall"
```

The game checks the files at the start. "Rock City unavailable" means that they
are missing, incomplete or from another version of the game. Their licence is in
[LICENSE-ASSETS.md](LICENSE-ASSETS.md).

### macOS

The current version has not been tried on a Mac yet. Set it up once, in Terminal:

1. Install Apple's command-line tools, which bring the compiler and Git:

   ```sh
   xcode-select --install
   ```

2. Install [Homebrew](https://brew.sh), then Git LFS. The clouds, models and
   other large files need it; without it Git downloads only small placeholders.

   ```sh
   brew install git-lfs
   git lfs install
   ```

3. Install Rust. The version that the game needs is fetched by the first build.

   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   source "$HOME/.cargo/env"
   ```

4. Get the source:

   ```sh
   git clone https://github.com/bemcho/aetherfall.git
   cd aetherfall
   ```

5. Put the city in place, with `aetherfall-city-r8.zip` in Downloads:

   ```sh
   mkdir -p "$HOME/Library/Application Support/aetherfall"
   unzip ~/Downloads/aetherfall-city-r8.zip -d "$HOME/Library/Application Support/aetherfall"
   ```

6. Start the game from the `aetherfall` folder:

   ```sh
   cargo run --release -p aetherfall
   ```

The first build downloads and compiles the engine, so it takes much longer than
later ones. Your saves and settings are kept beside the city files, in
`~/Library/Application Support/aetherfall`.

To update later, run `git pull` in the `aetherfall` folder and start the game
again. A new version of the city comes as a new archive.

| Problem | What to do |
|---|---|
| "Rock City unavailable" | Check that `release-2c4e6706-r8` is directly inside the data folder, with `city` and `gardens` in it. |
| Missing clouds or models, or errors about reading them | Run `git lfs install`, then `git lfs pull` in the `aetherfall` folder. |
| The game runs slowly | Choose a lower preset under Settings, Graphics. The full city is made for a graphics card with 16 GB. |
| F1 to F12 change brightness or sound instead | Hold Fn, or turn on the standard function keys in the Mac's keyboard settings. |

### Rock City preview

Press F3 in live Home to see Rock City over your own Month, and F3 again to
return. Home's windows and cards are out of sight and its clock stands still
meanwhile, so the Month, its speed and its open windows are as you left them.

`--rock-city` starts the game on the preview instead, with a sample Month of its
own. It neither reads nor writes your save, and it cannot be combined with Home
flags, battle flags or `--mock-board`. Both ways in are temporary, for playtests.

```sh
cargo run -p aetherfall -- --rock-city
```

These keys work with Pause and Settings closed.

| Input | Action |
|---|---|
| F1 | Hide every Home window, or show them back as they were. Also works in live Home. |
| F2 | Show or hide the six district blocks and their names. They start hidden. |
| F3 | In a game that opened on live Home, show the Rock City preview or return to Home. Does nothing after `--rock-city`. |
| F4 without modifiers | Cycle Dawn, Night and Original lighting without advancing the clock. |
| F5 | Advance up to one day with the Home overview or Science Bench open. Stops when the simulation holds or the month ends. Does nothing in the F3 view. |
| Mouse wheel | Zoom from 5 to 2,400 m. Near walls and trees the Home eye climbs over them and comes down again. |
| Right drag over the scene | Orbit the city and tilt from 12° above the horizon to an almost overhead 86°. |
| F6 | Toggle the surrounding islands, sky and cloud sea. They start visible in every Home mode unless you use `--no-sky`. |
| F7 | Toggle the Home overview. |
| F8 | Toggle the Science Bench. |
| F9 | Enter Plateau Firefight over Bellwether. Press F9 in the battle to return to the view you left, then press it again to resume the same battle. |

The read-only Home and Science panels share one simulation. Closing
or switching panels keeps their progress for the current visit. Returning from
battle resets the panels and restores the original lighting and sky setting. The battle has its own in-memory session. The battle and
the `--rock-city` Month start fresh on restart.

[Plateau Firefight](data/scenarios/plateau_firefight.ron) starts with four squads
per side. You control the Ironcrown and can see enemies within friendly sight.
The Tidewardens follow the simulation's idle combat rules.

### Live Home

A launch without flags opens live Home play on the Table. `--home` means the
same, and `--new` and `--continue` need no `--home` beside them. `--home --new`
starts a new Month, with the day-1 start card holding the clock at tick 1. Add
`--home-debug` to unlock 3× from the start.

```sh
cargo run -p aetherfall -- --home --new --home-debug
```

`--home-script EVENTS` feeds Home actions at given home ticks, as
`;`-separated `<tick> <HomeAction>` entries, with player input left on. It cannot
be combined with `--home-replay`. This one starts Long Count on Bench 1:

```sh
cargo run -p aetherfall -- --home --new --home-script '1 Dismiss(StartCard);1 Assign(bench: 0, job: Research(discovery: "PLA-2c"))'
```

At Home, Enter presses the start card's Begin. At the Call on day 15, Enter
passes Nadia's box, and Enter again on the Sealing banner answers the Call: Home
runs to the Weighing gate and saves. The match that follows is not built yet, so
Home holds at the gate. Space pauses or resumes, Minus
sets 1× and Equal sets 3× (locked before day 16 without `--home-debug`). Arrows,
the screen edge and middle drag pan; the wheel zooms. Escape opens Pause.

| Input | Action at Home |
|---|---|
| Left click | Select a place such as a Bench hall. A click off every place clears the selection. While the Tender card's prompt is open, a click on the vault or the case opens the card. |
| Left drag | Box-select Bench halls. |
| S | Stop the selected Benches' projects. |
| Hold V | Look from the Watch Stair over the Fallow. Let go to return to the Table. |
| Left click on the tree-wall board | Open or close the tree wall. |
| Drag a tree-wall card | Drop it on a Bench hall on the Table, or on a hall target at the bottom of the panel, to assign it. |
| Right click on a tree-wall card | Assign it to the one selected Bench. |

Live Home saves to `$XDG_DATA_HOME/aetherfall/home/save.ron` (with
`XDG_DATA_HOME` unset, `~/.local/share/aetherfall/home/save.ron`), or to
`--home-save FILE`, at its save points and on quit. A plain launch, `--home` or
`--continue` loads that save, paused where it was saved. `--new` starts a new
Month without reading the file, and that Month is saved over it at its first
save point. A save that cannot be loaded is
renamed to `<name>.bad.ron` and a new Month begins. The log names each load and
write as `Home <tick>: loaded <path> hash <16 hex>` and
`Home <tick>: saved <path> hash <16 hex>`.

`--home-record FILE` records a new Month's Home commands with a companion
`.hashes` file. `--home-replay FILE` replays such a log without taking orders
and pauses at its last hashed tick:

```sh
cargo run -p aetherfall -- --home-replay crates/af_home/tests/fixtures/long_count_day10.log --speed 16
```

`af-headless` replays and runs Home logs without a window:

```sh
LOG=crates/af_home/tests/fixtures/home_clock_days.log
cargo run -p af_headless -- home-replay "$LOG" --hashes "${LOG%.log}.hashes"
cargo run -p af_headless -- home-run --log "$LOG" --until-day 5 --print hashes
cargo run -p af_headless -- home-run --log "$LOG" --until-day 5 --save-to target/home-day5.ron
```

`home-run --save-to FILE` writes a save of the Home where the run stopped and
prints `home-run: saved FILE hash <16 hex>`. `--home --continue --home-save FILE`
opens it in the game.

`af-headless home-rerecord --all` rewrites the Home fixtures' hashes after a
layout change, and the staged saves under `data/home/saves/` from their logs.

### Battle scenarios

Pass `--scenario` to start in battle. [Skeleton](data/scenarios/skeleton.ron)
starts with a Bulwark Squad on Stillhold. [Sink Flood and Fall](data/scenarios/sink_flood_and_fall.ron)
stages structural hits, a section fall and a flood.

```sh
cargo run -p aetherfall -- --scenario data/scenarios/skeleton.ron
cargo playtest -- --scenario data/scenarios/sink_flood_and_fall.ron --speed 8 --fade-rock
```

Omit `--speed 8` for normal speed. `--fade-rock` reveals the supports through
the island decks and rock. By itself, `--skip-menu` opens battle with no
starting squads.

### Settings

On Linux, the default settings file is `$XDG_DATA_HOME/aetherfall/settings.txt`
when `XDG_DATA_HOME` is absolute. Otherwise it is
`~/.local/share/aetherfall/settings.txt`. Pass the same `--settings FILE` each time to keep a separate file
across launches. This command keeps preview settings in the build directory.

```sh
cargo run -p aetherfall -- --settings "$PWD/target/aetherfall-preview-settings.txt"
```

Rest the pointer on a row, or choose one with the keys, and a box explains
the row and its current choice.

**Settings → Game → Sun shadows** is on by default. In live Home it lets
buildings, trees and lamps cast shadows in the sun, with a softer shade. Off
gives even light without shadows. It has no effect while Golden light in Home
(Graphics tab) is on, since that light has its own shadows, and it does not
change Rock City or battle. The file stores it as `game.gfx_sun_shadows`, and
the log says `Home sun shadows: On` or `Off`.

**Settings → Game → Gardens** draws trees, bushes and flowers in live Home and
Rock City: Off, Low, High or Ultra. Ultra is the default. A value your settings
file already holds wins, so a file that says `game.gardens = high` stays High.
Choose Ultra in Settings to change it. Ultra also draws the finest leaves and
flowers close up where the garden files beside the city hold those meshes, and
needs more graphics memory. Without them it draws as High. With no garden files
at all, the city shows its usual trees.

In Home and Rock City the size of the shadow maps follows the graphics preset:
4096 texels for Auto, High and Extended, 2048 for Balanced and Reduced, 1024
for Low. In battle it follows the GPU quality level as measured. A level pinned
with `--gpu-quality` counts everywhere.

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
| Escape | Open or close Pause at Home, in Rock City or in battle. The menu offers Resume, Settings and Quit. Escape returns from Settings or the quit prompt to Pause. |
| F12 | Quit from battle or Home with `--agent-playtest`. |

Use **Settings → Controls** to rebind keyboard actions such as Stop, Hold
position and Focus and follow. Shift + right drag is a fixed gesture.

## Launch flags

Finished features are enabled by default, including under `--agent-playtest`.
Saved settings still apply. Walks pin the features they need for stable pictures.
Reduce Motion suppresses distant lightning. Remove `AETHERFALL_SKY_FLASHES`
from the environment and drop the old `--show-frame-rate` flag before starting.

| Flag | Effect |
|---|---|
| `--home` | Open live Home, as a launch without flags does. |
| `--new` | Open live Home on a new Month. |
| `--continue` | Open live Home on the saved Month, as a launch without flags does. |
| `--rock-city` | Temporary. Open the Rock City preview on a sample Month, without reading or writing the Home save. |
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
| `--agent-playtest` | Enable F12 to quit, log playtest diagnostics and prevent news fetches and browser launches. |
| `--trace-frames FILE` | Write one CSV row per frame of the state the launch opens: the battle, or Home with `--home`. Without `--home` this flag starts directly in battle. |
| `--no-sky` | Start each Home visit without the sky. F6 still toggles it. |
| `--no-sky-flashes` | Disable distant lightning. |
| `--no-frame-rate` | Hide the frame rate counter. |
| `--reduce-motion` | Force Reduce Motion for this run. |
| `--no-edge-pan` | Disable camera panning at screen edges. |
| `--short-splash` | Dismiss the splash as soon as Home is ready. |
| `--no-sound` | Disable ambience and UI sound cues. |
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

## Tally contact sheet

From the repository root, run `cargo run -p af_tally --bin af-tally -- sheet`
to generate the offline Tally contact sheet in `target/tally-sheet`. Follow the
[judging protocol](playtest/tally-sheet.md) to review the sheet.

## Speed suite

The playtest walks take pictures and check behaviour. What a feature costs on the graphics card is
measured by the scripts in [tools/speed](tools/speed), which report figures and judge none of them.
They are part of no gate or playtest and run only when the owner asks, with the card to themselves:
`pwq speed` for all of them, or `pwq speed -- steam taa` for some.

## Further reading

See the [architecture guide](arch-readme.md) for the workspace layout, simulation rules and replay format.

The code of Aetherfall is released under the [MIT licence](LICENSE). The models,
textures, pictures, icons, music and sounds have their [own licence](LICENSE-ASSETS.md):
you may use them to play, build and work on this game; any other use needs permission.
