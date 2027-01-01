# Aetherfall

![Rock City, a garden city of pale stone and bronze on a floating island, with two waterfalls falling into storm clouds](assets/art/splash/rock-city.png)

*Rock City, the reference artwork that the city in the game is modelled on.*

Aetherfall is a real-time strategy game fought across floating islands. It opens
on live Home, where you run the Tidewardens' Month at the Table. Its battle
preview pits the Ironcrown against the Tidewardens on Cinder Strait. The Rock
City preview shows the city with a Home overview and the Science Bench.

## Install and play

On macOS and Linux, run this command to download the game and its matching
city, build the game and choose whether to start it.

```sh
curl -fsSL https://raw.githubusercontent.com/bemcho/aetherfall/main/install.sh | sh
```

If you already have this checkout, run `sh install.sh` from its folder.
The script checks the city version required by that checkout and downloads
the matching files when they are published. For a preview build, use the
[matching city archive](#the-city-files) supplied with the build.

On Debian and Ubuntu, if the terminal says that `curl` is not found, run
`sudo apt-get install curl` first.

On a new Mac it takes two runs: the first ends when Apple's window for its
command-line tools opens. Run the command again when that window is done.

The script says what is missing and asks before it installs any tool.
**Updating from R22** reuses 1,619 existing files. The installer checks
every file in the new R27 folder. Keep R22 installed until the update
finishes. Allow 11 GB free for the update and the new city.

A fresh installation uses the R22 base archive plus the same update.
Allow 24 GB free while the city is assembled and verified. For a preview,
place the supplied update in Downloads before starting the installer.
Allow several GB more for the first build,
which can take a while. At the end the script
asks, one by one, whether to delete downloaded city archives, other city versions
and build leftovers. Enter means no. Saves and settings are never touched.

If anything stops, run it again: it goes on where it was. To update, run `git pull`
in the game's folder and then `sh install.sh`.

**To play again later**, start the game that is already built. Nothing is compiled or
downloaded. Options of the game can follow, for example `sh aether.sh --rock-city`.

| macOS and Linux | Windows PowerShell |
|---|---|
| `sh aether.sh` | `powershell -ExecutionPolicy Bypass -File aether.ps1` |

On Linux the installer also puts Aetherfall into the menu of applications, as
`~/.local/share/applications/aetherfall.desktop`, and a shortcut `aetherfall.desktop` on
the desktop. The taskbar takes the game's icon from the menu's file. Each installation
writes both files anew. Delete them to take the game out of the menu and off the desktop.
On Windows it puts a shortcut `Aetherfall` into the Start menu and on the desktop.

`--yes` installs missing tools without asking; the script still asks before it
deletes. `--into FOLDER` says where to put the game, for example
`curl -fsSL https://raw.githubusercontent.com/bemcho/aetherfall/main/install.sh | sh -s -- --into Games/aetherfall`.

### Building for this computer

The installers ask Rust to tune the release for this CPU. They use the
processor count and memory to choose parallel compiler jobs, with at least
two on a multicore machine. Large crates also split into eight code generation
units so that LLVM can work on them in parallel. Some compiler phases still
use one core. The game checks
RAM and the selected graphics device again at launch. Changing displays,
graphics settings or available memory does not require recompiling.

| What you want | macOS and Linux | Windows PowerShell |
|---|---|---|
| Tune for this computer | `sh install.sh` | `.\install.ps1` |
| Skip CPU tuning for another computer with the same OS and architecture | `sh install.sh --portable` | `.\install.ps1 -Portable` |

After moving a checkout to a different computer, **run the installer there
before starting the game**. A native executable can use instructions missing
on the other CPU. On a clean checkout, the installer checks the revision,
compiler, CPU and build options, and the executable itself before skipping a
build. A failed CPU probe falls back to a portable build.

Existing `RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS` or `CARGO_BUILD_RUSTFLAGS`
take precedence in both modes. Keep these unset for automatic CPU tuning.
Use `CARGO_BUILD_JOBS` to choose a job count. On a machine that runs out of
memory, try `CARGO_BUILD_JOBS=1 sh install.sh`. You can also override the
split with `CARGO_PROFILE_RELEASE_CODEGEN_UNITS`. The installers expect a host
build with Cargo's default target. Running Cargo by hand keeps its usual
settings.

### By hand

1. Install the tools.
   - Debian and Ubuntu:
     `sudo apt-get install git curl unzip build-essential pkg-config libasound2-dev libudev-dev libwayland-dev`
   - macOS: `xcode-select --install`
   - Windows: [Git](https://git-scm.com/download/win) and the
     [Visual Studio C++ build tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/),
     with "Desktop development with C++" ticked.
2. Install Rust from <https://rustup.rs>. The version in
   [rust-toolchain.toml](rust-toolchain.toml) is fetched by the first build.
   Then close the terminal and open a new one, so that it finds `cargo`.
3. Open a terminal in this checkout. If you got the public version with
   `git clone https://github.com/bemcho/aetherfall.git`, follow the README in that
   folder from here on.
4. Put [the city files](#the-city-files) in place.
5. Start the game: `cargo run --release -p aetherfall`.

The game opens [live Home](#live-home): your saved Month, paused where you left
it, or a new Month at its start card. `--rock-city` starts on the
[Rock City preview](#rock-city-preview) instead.
[Cargo's configuration](.cargo/config.toml) sets the default asset root to the
repository root. You can also launch with `cargo dev` for dynamic linking and file
watching or `cargo playtest` for the optimized playtest profile. Pass game
arguments after `--` with any of these commands.

### The city files

This checkout requires R27. It includes the city, gardens, greenhouse,
walking surfaces, Tidewarden field surveyor and character animations.
The city has 77 paired entrances, wider paths beside the great stair, working
playgrounds and a lift to the laboratory terrace. The railings of the stairs
beside the great stair stand one metre above the steps. Stepping stones lead to
the two lantern towers in the ponds, where a stair climbs to an open terrace.
The previous repairs at the west lodge, door 021 and west pond are included.

All game features are enabled by default. On desktop the surveyor uses the
active ragdoll and the city's movement set. No special launch flags or separate
character download are needed. To play as a different adult, set
`AETHERFALL_WALKER` to a resident code such as `f03` or `m02`, or choose
`m04` for the original walker. Unset it to return to the surveyor.

The one-line installer follows public main. To install this checkout
offline, use its matching `aetherfall-city-r22-to-r27.zip` update.
If R22 is already installed, put the update in Downloads and run
the installer from the checkout. The installer verifies the update
against `tools/city_updates.txt` before using it.

**For a fresh offline installation**, also get the three pieces of the
[complete R22 base](https://github.com/bemcho/aetherfall/releases/tag/city-r22).

Download `aetherfall-city-r22.zip.1`, `aetherfall-city-r22.zip.2` and
`aetherfall-city-r22.zip.3` into your Downloads folder. Join them in that order.
The release also includes `aetherfall-city-r22.sha256` for checking all three
pieces and the joined ZIP.

On macOS and Linux, run
`cat aetherfall-city-r22.zip.1 aetherfall-city-r22.zip.2 aetherfall-city-r22.zip.3 > aetherfall-city-r22.zip`.

In the Windows Command Prompt, run
`copy /b aetherfall-city-r22.zip.1+aetherfall-city-r22.zip.2+aetherfall-city-r22.zip.3 aetherfall-city-r22.zip`.

To install just the city, run one of these commands from this checkout.
If you have R22 installed, omit the base archive option and its path.

```sh
sh tools/install_city.sh "$HOME/Downloads/aetherfall-city-r22-to-r27.zip" --base-archive "$HOME/Downloads/aetherfall-city-r22.zip"
```

```powershell
powershell -ExecutionPolicy Bypass -File tools\install_city.ps1 -Archive "$HOME\Downloads\aetherfall-city-r22-to-r27.zip" -BaseArchive "$HOME\Downloads\aetherfall-city-r22.zip"
```

The installer creates `release-2c4e6706-r27` in the data folder below and
keeps any existing R22 installation intact. The update contains only
changed files. Extracting it by itself leaves an incomplete city.

| System | Data folder |
|---|---|
| macOS | `~/Library/Application Support/aetherfall` |
| Linux | `$XDG_DATA_HOME/aetherfall`, or `~/.local/share/aetherfall` when unset |
| Windows | `%APPDATA%\aetherfall` |

The game checks the files at the start. If “Rock City unavailable” appears,
read the explanation below it. A file check can fail if a file is missing,
damaged or from another release. If validation passed and the renderer could
not keep the city loaded, close other applications using graphics memory and
restart the game. The city licence is in [LICENSE-ASSETS.md](LICENSE-ASSETS.md).

### macOS

On Apple Silicon, use an arm64 terminal and the native Rust toolchain.
The installer skips CPU tuning when it detects Rosetta or an Intel toolchain
on Apple Silicon. Intel Macs can tune for their own CPU. A physical Mac
playtest is still needed.

| Problem | What to do |
|---|---|
| A city file is missing or damaged | Run `sh install.sh` again to check the installation. |
| The renderer could not keep the city loaded | Free graphics memory and restart. Keep Gardens on Auto. |
| The game runs slowly | Choose a lower GPU preset under Settings → Graphics, or lower Clouds under Settings → Game. A large memory budget alone cannot predict frame rate. |
| F1 to F12 change brightness or sound instead | Hold Fn, or turn on the standard function keys in the Mac's keyboard settings. |

### Remove everything

1. Delete the game's folder. It holds the source and the build. On Windows it can
   also hold saves of an earlier version that the game has not moved (see
   [Live Home](#live-home)).
2. Delete the data folder (table above). It holds the city, your settings and your
   saves. **This deletes them.** On macOS an earlier version used
   `~/.local/share/aetherfall`: delete that folder too, if you have it.
3. Delete `aetherfall-city-r22-to-r27.zip`, `aetherfall-city-r22.zip` and its three pieces from Downloads, if you put
   them there.
4. Only if nothing else uses Rust: `rustup self uninstall`. If Rust stays, remove
   the version the game used with `rustup toolchain uninstall 1.100.0`, unless
   something else needs it. What Cargo downloaded for the game stays in `~/.cargo`.
5. The system packages stay. Remove them with your package manager only if
   nothing else needs them.

### Rock City preview

`--rock-city` starts the game on the preview, with a sample Month of its own. It
neither reads nor writes your save, and it cannot be combined with Home flags,
battle flags or `--mock-board`. It is temporary, for playtests.

```sh
cargo run -p aetherfall -- --rock-city
```

These keys work with Pause and Settings closed.

| Input | Action |
|---|---|
| F1 | Hide every Home window, or show them back as they were. Also works in live Home. |
| F2 | Show or hide the six district blocks and their names. They start hidden. |
| F4 without modifiers | Cycle Dawn, Night and Original lighting without advancing the clock. |
| F5 | Advance up to one day with the Home overview or Science Bench open. Stops when the simulation holds or the month ends. |
| Mouse wheel | Zoom from 5 to 2,400 m. Near walls and trees the Home eye climbs over them and comes down again. |
| Right drag over the scene | Orbit the city and tilt from 12° above the horizon to an almost overhead 86°. |
| F6 | Toggle the sky and the cloud sea. They start visible in every Home mode unless you use `--no-sky`. |
| F7 | Toggle the Home overview. |
| F8 | Toggle the read-only Science Bench. |
| F9 | Enter Plateau Firefight over Bellwether. Press F9 in the battle to return to the view you left, then press it again to resume the same battle. |

In the `--rock-city` preview F7 and F8 are read-only and share one simulation. Closing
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
runs to the Weighing gate, saves and holds there for the battle. Space pauses or
plays, 0 sets normal speed, Minus 2× and Equal 3× (at Home locked before day 16
without `--home-debug`), at Home and in a battle. Arrows,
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
| M, or left click on the Docket's title | Open The Month: your purse at the end of each day so far against its Aim, one sign a day for what happened and what is to come, and under it the days, newest first, with what you chose and what it changed. Left and Right, or a click on a day, go to that day. M, Escape or its X closes it. |
| N, or left click on the **Next** line under the date | Go to the place where you can do what the line says. It gives no order. Settings, Game, Next step switches the line off. |
| F8 | Open or close the Science Bench: what each Bench does and what comes next, with buttons to stop it, to find it a job, to see the Trial's leads, to choose a seal and to read a finding. On foot the walker stops and the pointer is free while you see it. Close it, minimize it or hide it with F1 to walk on. |
| G, or **Walk** beside the date | Walk on foot through the city: click any clear street to start, right click to cancel. W, A, S and D walk, Shift held runs, Space jumps, C or Left Alt held crouches, Left Ctrl held crawls, 2, 3, Q and E roll ahead, back, left and right (hold for a long roll), hold Z to fall and release it to get up, the mouse turns, G leaves. The keys of the jump, the crouch (C), the crawl and the rolls are yours to change in Settings, Controls, On foot. |

**Climbing.** In Settings → Game, Climbing starts on Automatic. Hold Jump
or keep moving forward as you catch a ledge to pull yourself up. You can
also press Jump again during the catch. Press S to let go. In Manual,
release W at the catch and press it again to pull up. Press Jump while
hanging to push away.

**Doors and the south lift.** Walk up to a pair of house doors from either
side. Give the panels room to swing. At the south lift, wait for the car,
step inside and move clear of the doors. The trip takes about eight seconds.
Walk through the lower passage to the laboratory terrace. Step out before
boarding again for the return trip.

**Playgrounds.** Walk into a swing, step onto a seesaw or walk around the
edge of a roundabout to turn it. Children use the same equipment.

**Research.** Halfway through a research topic you can hold an Open or
Closed Trial. An Open Trial earns one Trust when the work is proved. If
there is no battle over that finding, accept the rival's proposed use for
100 Aether or choose your own and keep its effects without the payment.
A Closed Trial leaves Trust unchanged and keeps the 100 Aether for any
quiet use. Use the arrow keys to select a choice and Enter to confirm.

Walking needs the city's `walk` folder, which this version's city archive holds beside
`city`: `walk/cells` is the ground of the whole city, `walk/square.solid` only the square
by the Weigh House. The game takes the cells, and the square where they are missing or
belong to another city. It looks for each of the two in this order: the place that
`AETHERFALL_WALK_CELLS` (a folder) or `AETHERFALL_WALK_SOLID` (a file) names, then
beside the `city` folder that it uses, then in `walk` in the
[data folder](#the-city-files). With neither the game says so and stays as it is.
Starts with `--bot`, `--paused-start`, `--home-replay` or a battle flag have no walk.

The first walk prepares a smaller render mesh for the surveyor. Later launches
reuse its index and vertex order from `cache/surveyor.bin` in the data folder.
The game rebuilds this file if it is missing, damaged or out of date.

Live Home saves to `home/save.ron` in the [data folder](#the-city-files), with the
player's save slots in `home/save-slots` beside it, or to `--home-save FILE`, at
its save points and on quit. A plain launch, `--home` or
`--continue` loads that save, paused where it was saved. `--new` starts a new
Month and leaves the file alone until that Month's first save point, which saves
over it. A finished Month is never saved over: it is first kept as
`home/save-slots/finished-<number>-<state hash>.ron`. **Load** lists the finished
Months under the slots, opens one to show its summary, and only there the
player deletes one. The running Month is saved to the file before a finished one
is shown, also after `--new`, and **Back** opens it again. A save that cannot be loaded is
renamed to `<name>.bad.ron` and a new Month begins. The log names each load and
write as `Home <tick>: loaded <path> hash <16 hex>` and
`Home <tick>: saved <path> hash <16 hex>`.

Earlier versions saved in `~/.local/share/aetherfall/home` on macOS too, and on
Windows as `aetherfall-home-save.ron` in the folder the game was started from, or
in `.local\share\aetherfall\home` under `HOME` where that was set. The game moves
such a save and its slots to the data folder when it starts, and logs from where
to where. Close the earlier version first. On Windows, start the new version the
first time from the same folder as before. It writes over nothing: if the data
folder has a save already, the old one stays where it is and the log names it. If the move fails, the game goes on with the old files
and tries again at the next start.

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

A Weighing and an F9 try-out open paused. Play, a faster speed or the first order
starts time. Orders given in a later pause wait for play. A battle that the flags
themselves ask for runs from its first frame, unless `--paused-start` is given.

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
the row and its current choice. At Home and in the Pause menu a box also says
what a button, value or sign does, and the key bound to it. **Settings → Game →
Tooltips** turns these boxes off; the Settings screen keeps its own. The file
stores it as `game.tooltips`.

**Settings → Audio → Nature** adjusts Rock City’s wildlife and water in Home
and the city preview. Move closer to a tree, flower bed, pond or the canal
to hear its sounds. Birds and insects follow the hour and the weather. The
clock can stand still while they call. **Pause → Credits** lists the
recordists and licences. Select a row for its source and edits.
The [audio sources](assets/audio/SOURCES.md#nature-in-rock-city) include links
for all 20 recordings.

**Settings → Game → Sun shadows** offers Recorded, Live and Off. The 4 GB
preset starts with shadows off. Other presets start with Live, which draws
shadows of buildings, trees and lamps as the game runs. Recorded uses finer
shadows of plants and houses in parts of the city. Everywhere else it draws
shadows live. Off gives even light without shadows. The row has no effect
while Golden light in Home (on the same tab) is on, since that light has its own
shadows, and it does not change Rock City or battle. The file stores it as
`game.gfx_sun_shadows` = `recorded`, `on` (Live) or `off`, and the log says
`Home sun shadows: Recorded`, `On` or `Off`.

Recorded needs a recording of this city, made by `tools/sun_record`. Name its
folder in `AETHERFALL_SUN_RECORD_DIR`; without the variable nothing is read and
Recorded is as Live. At the start the game reads only its index,
`sun-record.json`. It reads the pictures, about 3 GB of graphics memory, while
Recorded is chosen in live Home with Golden light off and the full planting
(Gardens Ultra or 16 GB Auto), on a card that takes 16-bit pictures that large, uses clustered decals
(Macs do not) and has 1 GiB free beside them: about 4 GB in all. The log says
`Home: recorded shadows ready: N squares in S s`, or
`Home: recorded shadows unused: <why>` each time the reason changes. While
Recorded is chosen and not in use, its tooltip in Settings begins with the
reason, or with "Loading the recording." while the gardens are still being
planted and while the pictures are read.

**Settings → Game → Clouds** draws more clouds and mist around the city in live
Home and Rock City. Choose Off for the usual sky, Low, High or Ultra for a sea
of clouds with a sky of its own. The file stores it as `game.clouds`.

**Settings → Game → Clouds over the city** lets clouds pass over live Home on
four days in five: their shade drifts over the city with the wind, and by night
they dim the moon. On is the default. It needs Clouds on Ultra. Reduce Motion
keeps the shade in its place. The file stores it as `game.gfx_city_clouds`.

**Settings → Game → Gardens** draws trees, bushes and flowers in live Home and
Rock City. **Auto** follows the active GPU preset. The same trees, large plants,
rare species and garden beds stay in place as you move to lower presets.
Each larger preset keeps the plants from the smaller ones and adds more.
The percentages below count the 130,385 outdoor plants in R27.
How many you see depends on the camera.

**Low**, **High** and **Ultra** keep the full planting at any GPU preset.
Low uses simpler models. High adds detail and wind. Ultra also loads every
available close-up model, including the ground meshes. On smaller cards
that can exhaust graphics memory. **Off** leaves the city's usual trees.
Choose Auto again to restore the reduced planting. The file stores this
choice as `game.gardens`. A missing entry also means Auto.

**Settings → Game → Real waterfall** starts on from 8 GB. The canal falls over
the city's edge as a clear sheet that tears into foam and mist. Off
shows the simpler painted fall and uses less graphics power and memory. The row
is there only when the installed city holds the waterfall's maps
(`water/fall/`). Without them the city keeps its painted fall and the log says
why. The file stores it as `game.real_waterfall`.

The startup bar shows which step is running. It counts files as they pass
validation, textures as they load and city parts as they arrive. It also shows
when the game assembles the city, prepares water and shaders, validates gardens,
loads plant materials, plants the gardens and renders the first frame.
The bar measures work completed. A slow load can
wait at one step without timing out. A missing or unreadable file still gets
an error message. Below the bar, **Detected** shows the card's memory tier.
**Active** shows the preset for this launch after accounting for available
memory and any lower limit you chose. A busy 6 GB card can run the 4 GB
preset even on Auto. Shared or unknown memory uses the 4 GB tier.

In Settings → Graphics, **GPU preset** shows the active tier in parentheses.
Auto checks the driver's available graphics memory on each launch. Pick a
smaller tier to leave more room for other programs. Choose Apply and restart
to load the new textures. A higher saved tier never overrides a smaller
available budget. Your choices for Gardens, Clouds, shadows and the
waterfall still take priority. The installed files stay at full resolution.

On Macs, Auto uses the selected Metal device's recommended working set minus
what it has allocated. On a unified-memory Mac, Auto also limits graphics to
half the installed RAM and reserves 4 GiB of available RAM for other work.
The top preset requires at least **32 GiB of unified memory**, **18 GiB of
available RAM** and **14 GiB left in Metal's recommendation**. A 128 GB Mac
can therefore start at the top tier or step down when memory is busy.
On an Intel Mac with a discrete GPU, the GPU's own Metal budget applies.

With less than 8 GiB of available RAM the city loads shared textures eight
at a time. From 8 to under 16 GiB it loads 32 at a time. The rest can load
together on roomier machines. This changes peak loading demand while keeping
the texture quality selected below.

| GPU preset | Available memory on Auto | City / garden texture limit | Auto plants | Finest plant models | Clouds | Live sun | Real waterfall |
|---|---|---|---|---|---|---|---|
| 4 GB | Below 5 GiB, or no usable GPU budget | 512 / 512 | 15% · 19,557 | Detail on 55 species | Off | Off | Off |
| 6 GB | 5 to under 7 GiB | 1024 / 1024 | 20% · 26,077 | Detail plus 29 packed close-ups | Low | 1024 | Off |
| 8 GB | 7 to under 10 GiB | 2048 / 2048 | 50% · 65,192 | All packed plant close-ups | High | 2048 | On |
| 12 GB | 10 to under 14 GiB | 4096 / 2048 | 80% · 104,308 | All original plant close-ups | Ultra | 4096 | On |
| 16 GB | 14 GiB or more | Original | 100% · 130,385 | Full release including close-up beds | Ultra | 4096 | On |

The 4 GB preset also limits textures embedded in city models to 512 pixels
on their longest side when a suitable mip level exists. It packs normals,
tangents and eligible indices into smaller buffers while keeping the original
geometry, texture coordinates and vertex colours. On foot this preset uses
up to 1024 pixels for the character's textures and 512 for the Weigh House
rooms and gate. The hall's lighting probes retain their full resolution.
Greenhouse maps also use the 512-pixel limit on the 4 GB preset.

All five presets keep the 92 ground sheets. At 4–12 GB, Auto uses the fitted
earth surface at every distance. The distant earth model includes
extra plant shapes that would reappear when zooming out.
Packed models keep the original
vertex positions and texture coordinates. They use less space for directions,
colors and indices. Live sun sizes are in texels with Graphics set to Auto.
Turning on live shadows at 4 GB uses a 1024-texel map.

Texture limits apply to the longest edge in pixels. The game selects an
existing mip level before upload. It never stretches a smaller image.

Other graphics presets set the size of shadow maps in Home and Rock City to
4096 texels for High and Extended, 2048 for Balanced and Reduced, and 1024 for
Low. In battle it follows the measured GPU quality level. A level pinned with
`--gpu-quality` counts everywhere.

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
Reduce Motion suppresses distant lightning and the lightning in the fog. Remove `AETHERFALL_SKY_FLASHES`
from the environment and drop the old `--show-frame-rate` flag before starting.

| Flag | Effect |
|---|---|
| `--home` | Open live Home, as a launch without flags does. |
| `--new` | Open live Home on a new Month. |
| `--continue` | Open live Home on the saved Month, as a launch without flags does. |
| `--rock-city` | Temporary. Open the Rock City preview on a sample Month, without reading or writing the Home save. |
| `--walk-trial` | Not needed any more: walking on foot is always there in live Home. The flag is accepted and changes nothing. |
| `--seat west` or `--seat east` | Choose the human seat. Defaults to west. |
| `--bot` | Let the seat you do not play give its own orders. Cannot be combined with `--replay`. |
| `--seed N` | Set the match seed. Defaults to 1. |
| `--scenario FILE` | Start directly in battle with a RON scenario. |
| `--data DIR` | Load battle data from a directory in place of the embedded data. |
| `--script EVENTS` | Schedule semicolon-separated events of the form `<tick> cmd <seat> <Action RON>` or `<tick> look <x_m> <y_m> <distance_m>`. |
| `--record FILE` | Write a command log and a companion file with the extension replaced by `.hashes`. |
| `--replay FILE` | Play a command log with live battle orders disabled. Use camera-only scripts with a replay. The log supplies the scenario, seed and commands. |
| `--speed N` | Set a simulation speed multiplier from 1 to 64. Defaults to 1. |
| `--fade-rock` | Fade the island decks and rock to reveal their supports. |
| `--skip-menu` | Start directly in battle. |
| `--agent-playtest` | Enable F12 to quit and F3 to show the Rock City preview over live Home, log playtest diagnostics and prevent news fetches and browser launches. |
| `--paused-start` | Open a battle paused, also where it would run at once, as with `--agent-playtest` or `--scenario`. |
| `--trace-frames FILE` | Write one CSV row per frame of the state the launch opens: the battle, or Home with `--home`. Without `--home` this flag starts directly in battle. |
| `--slow-spots DIR` | Record where the City is slow into a new folder under DIR (absolute): every frame in `frames.csv`, and for each slow place a row in `spots.csv`, a picture and a shot file (`--rock-city --capture spot-01.ron --capture-out FOLDER` films it). The folder's `track.csv` has one row for each row of `frames.csv`: the frame's time, where the camera stood and where it looked. What a place costs shows a row or more after the camera came there. `elapsed_s` counts seconds spent at Home; `hour_after_dawn` is in hours, of the 24 of the City's day, from the start of its dawn. A picture that cannot be read ends the pictures, not the rows. |
| `--slow-spots-below FPS` | With `--slow-spots`: the last second, rolling with the frames, is slow under FPS, 5 to 240, default 25. A sudden fall under 60 % of the median of the last 10 s is recorded too, so a fall through the limit is a `drop` first and `below` 5 s later if it lasts. |
| `--no-sky` | Start each Home visit without the sky. F6 still toggles it. |
| `--no-sky-flashes` | Disable distant lightning and the lightning in the fog. |
| `--no-frame-rate` | Hide the frame rate counter. |
| `--reduce-motion` | Force Reduce Motion for this run. |
| `--no-edge-pan` | Disable camera panning at screen edges. |
| `--still-people` | For playtest pictures. Everybody in the city stands still where their walk begins. |
| `--short-splash` | Dismiss the splash as soon as Home is ready. |
| `--no-sound` | Disable ambience, nature and UI sound cues. |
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

### What takes time in a frame

The focused walker measurements also write `frame_cost.csv`. For a desktop
trace from a local Linux release build, run these commands from the checkout.
Walk through the slow area, then quit normally before processing the log.

```sh
run=$(mktemp -d)
NO_COLOR=1 RUST_LOG=warn,frame_cost=debug ./target/release/aetherfall --home --trace-frames "$run/frames.csv" >"$run/game.log" 2>&1
python3 tools/speed/frame_cost.py "$run" >"$run/frame_cost.csv"
echo "$run"
```

The two CSVs share `frame_index`. The stage measurements are elapsed time on
the CPU side, including any waits. `main_ms` measures the game update and
`handoff_ms` includes the wait for the previous render. `extract_ms` measures
world synchronization and extraction. `render_to_submit_ms` runs from the
end of extraction through the render graph's submission and finalization.
`start_to_submit_ms` covers that entire path from the start of the game update.
`tail_ms` includes the final readback submission, presentation and screenshot
collection. Rendering can overlap the next update, so the sum of those times
is not the frame interval. `gpu_ms` in the original trace is the latest
available GPU sample and can lag the CPU. A missing render sample leaves
blank timing cells. Runs without the debug filter keep the usual trace.

## Further reading

See the [architecture guide](arch-readme.md) for the workspace layout, simulation rules and replay format.

The code of Aetherfall is released under the [MIT licence](LICENSE). The models,
textures, pictures, icons, music and sounds have their [own licence](LICENSE-ASSETS.md):
you may use them to play, build and work on this game; any other use needs permission.
