# Aetherfall architecture

## Repository files

- `AGENTS.md` holds the canonical repository rules and points to the Aetherfall development skill.

## Crates

- `af_sim` owns the deterministic match state and its rules.
- `af_bot` will issue commands for the scripted opponent.
- `af_headless` replays command logs and re-records fixture hashes.
- `aetherfall` wires the simulation to the Bevy app, presentation and controls.

- `crates/af_sim/src/lib.rs` declares the simulation modules and re-exports shared types.
- `crates/af_sim/src/fixed.rs` defines fixed-point units, distances and grid step vectors.
- `crates/af_sim/src/ids.rs` defines simulation IDs, map coordinates and shared enums.
- `crates/af_sim/src/hash.rs` provides FNV-1a hashing and the trace layout version.
- `crates/af_sim/src/data.rs` loads and validates the RON data and hashes its source texts.
- `crates/af_sim/src/map.rs` derives island geometry and section IDs from the map data.
- `crates/af_sim/src/grid.rs` tracks cell geometry, walkability, resting squads and grid revisions.
- `crates/af_sim/src/squad.rs` defines squad places, orders and living-soldier counts.
- `crates/af_sim/src/command.rs` defines tick-stamped commands, actions and refusal reasons.
- `crates/af_sim/src/event.rs` defines the events a step emits.
- `crates/af_sim/src/movement.rs` steps squads along cell routes, handles arrival and replans after grid changes.
- `crates/af_sim/src/sim.rs` builds the starting state and runs the tick phases.
- `crates/af_sim/src/trace.rs` defines match setup, command logs and replay hashes.
- `crates/af_headless/src/main.rs` provides the `replay` and `rerecord` commands.

## Dependencies and assets

- The `gt_*` crates share the published template cue-hook revision `dddb004022f2519dfed2d9ef189d86287a6073c1`. Its Settings, dialog and notice hooks let the app install its theme. The app uses `gt_hud` for `NoticeStyle` now and registers `HudPlugin` in M4.
- The theme loads `SpaceGrotesk-SemiBold.ttf`, `Inter-Regular.ttf`, `Inter-Medium.ttf` and `IBMPlexMono-Medium.ttf` from `assets/fonts/`. Their accompanying licenses are `OFL-SpaceGrotesk.txt`, `OFL-Inter.txt` and `OFL-IBMPlexMono.txt`.

## The tick

The simulation runs at 20 Hz. Each step runs three phases in order.

1. Clear the previous step's events and apply commands stamped for the current tick.
2. Move squads in squad ID order.
3. Advance the clock.

Squads spend one tick of speed plus any carry toward the next cell centre.
The diagonal step vector uses 707 per mille on each axis. A squad snaps to the
centre if its step reaches it and carries the unused fraction of its budget
to the next tick. Arrival on a free cell marks the squad as resting, clears the
carry and sets its order to Idle. A new Move routes from the cell the squad is
entering. Stop lets it reach that cell's centre before it rests.

When the grid revision changes, movement rechecks the remaining route. Before
each step it checks the next cell and the adjacent cells needed for a diagonal.
An invalid route waits for a replan. Up to eight squads replan per tick in squad
ID order, from their current cell, returning to its centre before continuing
along the new route. A blocked or occupied goal resolves to the nearest free
cell. If no path exists, a squad rests on its current cell when free, or waits
unrested and retries every 20 ticks. A squad that arrives on an occupied cell
also requests a replan. If a squad's current cell becomes unwalkable, movement
displaces it to the nearest free cell and marks it for replanning, or retries
when no cell is free.

## Data files

- `data/balance.ron` defines match timing and starting resources.
- `data/units.ron` defines the eight unit types in unit ID order.
- `data/buildings.ron` holds the building definitions, currently an empty list.
- `data/maps/cinder_strait.ron` defines the seven islands in island ID order.
- `data/scenarios/skeleton.ron` places the starting Bulwark Squad on Stillhold.

## Determinism

A command log starts with `aetherfall-log 1 data=<16 hex digits>`. The second line
is the RON match setup, followed by one RON command per line in applied order.
Human input is stamped for the current tick plus one.

Each hashes file starts with `layout 1` and records decimal ticks and their
16-digit hexadecimal state hashes. The state hash uses FNV-1a. With the built-in
rules, replay emits a line every 40 ticks and at the final tick if the run
advanced the simulation. The initial state has no hash line. The windowed app
rewrites the log and companion hashes file at each hash tick. Headless replay
checks the layout and reports the first differing tick. When the hashed layout
changes, bump the layout version and use `af-headless rerecord --all` to
regenerate the hashes from the existing logs in the layout commit.

## The app

- `crates/aetherfall/src/main.rs` launches the windowed app with the template's render and window startup settings.
- `crates/aetherfall/src/lib.rs` wires the app states, settings actions, playtest plugins and match startup.
- `crates/aetherfall/src/args.rs` reads the game flags and checks replay compatibility.
- `crates/aetherfall/src/script.rs` parses tick-stamped commands and camera looks.
- `crates/aetherfall/src/driver.rs` constructs and steps the match at 20 Hz. It stamps script and human commands, replays logs, emits simulation events and writes recordings with their hash lines.
- `crates/aetherfall/src/convert.rs` converts fixed-point lengths and positions to Bevy world coordinates and interpolates between tick positions.
- `crates/aetherfall/src/scene.rs` spawns the island slabs and the match lighting.
- `crates/aetherfall/src/sync.rs` captures squad positions at fixed steps and reconciles and interpolates their capsule views and attached selection rings each frame.
- `crates/aetherfall/src/input.rs` aims the pointer at the decks, tracks the human player's selection, and queues Move and Stop orders for the fixed-step driver.
- `crates/aetherfall/src/select.rs` picks the closest squad within reach on the hit deck, breaking ties by squad ID.
- `crates/aetherfall/src/show.rs` fills the match's frame trace columns and logs simulation events.
- `crates/aetherfall/src/camera.rs` configures the fixed match view, pan and zoom.
- `crates/aetherfall/src/pick.rs` projects island footprints in metres, finds deck hits and measures distances to the footprints.
- `crates/aetherfall/src/ui_theme.rs` — one AC48 Brass and slate UiTheme, font roles, template style-resource startup, AC49 elevation, button, card and motion tokens; all game UI consumes it.
- `crates/aetherfall/src/ui_feedback.rs` provides AC49 feedback for `Interactive` controls. For a lifting control, put `Lift` and `Skin` on the fixed hit target and size a direct `LiftVisual` child to match it. Put the artwork and labels below that child and give those descendants `Pickable::IGNORE`. The child carries the skin and moves with `Tween` and `ReduceMotion`. The target carries the visible focus ring. Requests from `Cues` and the template's `WidgetMoved` share a 45 ms limiter and the `ui` volume channel.

## Tests and walks

- `crates/af_sim/tests/guards.rs` checks the three pure crates' source and dependency boundaries.
- `crates/af_sim/tests/golden.rs` checks the `skeleton_walk` fixture through tick 400 and provides its recorder. Its ignored timing test `the_mean_step_is_under_1_ms` times only `Sim::step` across those 400 steps and checks the AC31 mean against 1 ms.
- `crates/af_headless/tests/replay.rs` runs the CLI against the fixture and checks its output and exit codes.
- The queue's `verify` phase builds both binaries and runs the `skeleton` walk. It checks selection, two Move orders, Stop, reduced motion and zero refusals. It replays the recorded commands headlessly and checks the frame trace's hashes against the recording. The job retains logs, hashes, frame CSV and screenshots under `out/target/playtest/walk-skeleton/`.

AC49 admits hover entries and visible keyboard focus moves once per 45 ms across all controls. An accepted press always cues and restarts the gap. Disabled controls and controls behind the top dialog or Settings are silent. Press eligibility uses the frame's starting modal state. The UI and master gains control playback, and a confirm cuts a playing tick. Walks force reduced motion and skip audio playback while still publishing admitted cues.
