# Aetherfall architecture

## Repository files

- `AGENTS.md` holds the canonical repository rules and points to the Aetherfall development skill.

## Crates

- `af_sim` owns the deterministic match state and its rules.
- `af_home` owns the integer home simulation.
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
- `crates/af_sim/src/tide.rs` calculates the tide surface and the seal and flood thresholds.
- `crates/af_sim/src/body.rs` defines shared HP and pending damage pools.
- `crates/af_sim/src/fall.rs` owns the section lifecycle, structural damage routing and destruction handling.
- `crates/af_sim/src/economy.rs` defines `Player` and its Aether balance.
- `crates/af_sim/src/movement.rs` steps squads along cell routes, handles arrival and replans after grid changes.
- `crates/af_sim/src/sim.rs` builds the starting state and runs the tick phases.
- `crates/af_sim/src/trace.rs` defines match setup, command logs and replay hashes.
- `crates/af_sim/src/testkit.rs` provides shared rule-test setup behind the `testkit` feature.
- `crates/af_headless/src/main.rs` provides the `replay` and `rerecord` commands.

## Dependencies and assets

- The `gt_*` crates share the published template cue-hook revision `dddb004022f2519dfed2d9ef189d86287a6073c1`. Its Settings, dialog and notice hooks let the app install its theme. The app uses `gt_hud` for `NoticeStyle` now and registers `HudPlugin` in M4.
- The theme loads `SpaceGrotesk-SemiBold.ttf`, `Inter-Regular.ttf`, `Inter-Medium.ttf` and `IBMPlexMono-Medium.ttf` from `assets/fonts/`. Their accompanying licenses are `OFL-SpaceGrotesk.txt`, `OFL-Inter.txt` and `OFL-IBMPlexMono.txt`.

## The tick

The simulation runs at 20 Hz. Each step clears the previous events and runs
these phases in architecture order.

| Phase | Work |
|---|---|
| 1 | Apply queued destruction in `fall.rs`. |
| 2 | Apply commands stamped for the current tick. |
| 3 | Apply scenario hits in file order in `sim.rs`. |
| 4 | Update the tide's seal and flood effects in `sim.rs`. |
| 9 | Move squads in squad ID order. |
| 12 | Drain body damage pools and queue destruction in `sim.rs`. |
| 13 | Advance section falls in `fall.rs`. |
| 15 | Advance the clock. |

Only `fall.rs` writes section state during a step. Tide-driven removal goes
through `fall::remove_section`. Scenario hits use `fall::damageable` and
`fall::hit_target` for the shared structural damage path.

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

- `data/balance.ron` defines match timing, tide and fall rules, and starting resources.
- `data/units.ron` defines the eight unit types in unit ID order.
- `data/buildings.ron` holds the building definitions, including the Command Core.
- `data/maps/cinder_strait.ron` defines the seven islands and their sections and supports in island ID order.
- `data/scenarios/skeleton.ron` places the starting Bulwark Squad on Stillhold.
- `data/scenarios/sink_flood_and_fall.ron` places opposing squads on The Sink and stages structural hits, a fall, two refused falls and a flood.

## Determinism

A command log starts with `aetherfall-log 1 data=<16 hex digits>`. The second line
is the RON match setup, followed by one RON command per line in applied order.
Human input is stamped for the current tick plus one.

Each hashes file starts with `layout 2` and records decimal ticks and their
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
- `crates/aetherfall/src/scene.rs` spawns one root per section with deck, rock and structural parts as children. It spawns the tide plane, island drop lines and lighting separately.
- `crates/aetherfall/src/sync.rs` captures fixed-step positions and interpolates squad views, section roots and tide height each frame. Enemy squads outside friendly squad and owned Pylon sight are hidden independently of zoom. A selection ring is a child of its squad's view, so it follows its section's lean and fall. It scales to keep a readable on-screen size and is capped at a fraction of the deck's shorter side, so on a small deck or beside a detached section it can fall below that size or overhang slightly (a known limit, accepted 2026-12-12). At close range a 32 px facing ring marks the capsule when the deck ring would exceed 96 px. A section's children follow its lean and fall and disappear with its root. Drop lines track the gap from each deck to the tide.
- `crates/aetherfall/src/input.rs` handles left-click and left-drag selection, aims the pointer at the decks, and queues Move and Stop orders. Both selection paths consider the human player's ground squads on the Deck layer. After four logical pixels of movement a press becomes a box drag. On release the box takes projected capsule centres inside the viewport and rectangle that are in front of the first live deck face along each centre's ray, or have no deck hit. Shift held at release adds the result to the selection, using keyboard and mouse events in arrival order. An empty box clears it. A press over a pickable UI node leaves selection alone. Focus loss, pause, Settings and leaving the match cancel an active selection gesture.
- `crates/aetherfall/src/select.rs` ranks click candidates and tests which projected centres lie within a box. For clicks the first live deck face blocks capsule vertices behind the pointer hit at every zoom. Direct hits inside a filled silhouette beat all allowances and rank by camera distance, then squad ID. At 25 m or closer, or when the ray misses every deck, all islands are eligible. Only the silhouette and its 10 logical pixel allowance count, with near misses ranked by camera distance, screen gap, then squad ID. Beyond 25 m with a deck hit, only that island is eligible. Near misses qualify within 3 m on the ground or 10 logical pixels of the silhouette and rank by ground distance, then squad ID.
- `crates/aetherfall/src/show.rs` fills the match's frame trace columns, including `tide_dm` in decimetres, and logs simulation events.
- `crates/aetherfall/src/camera.rs` starts the orbit facing north at 300 m and 60° pitch. Wheel zoom scales distance from 5 to 1,500 m. Pitch and Shift + right drag limits ease from 12° (−5° to 35°) at 5 m to 60° (35° to 80°) at 200 m. The eye clears the rendered deck by at least 0.6 m. F (Settings → Controls) follows the selected squad until pan, deselection or loss. Arrows and middle drag pan at every distance. Edge pan and map labels switch off within 25 m. Edge pan also pauses from left press through release and stays off during agent playtests. Either Shift at right press reserves the drag for the rig, which locks and hides the cursor until button release or primary-window focus loss. This gesture is fixed and cannot yet be rebound. Plain right press still orders a move.
- `crates/aetherfall/src/pick.rs` shares live section faces between camera clearance and pointer picking. It intersects rays in section-local coordinates and returns the nearest surviving top-face hit in island coordinates. The orbit focus uses the original island footprints.
- `crates/aetherfall/src/hud.rs` updates `TideClockText` and `NextPeakText` and projects `IslandLabel`, `FloodBadge` and `CountdownBadge` anchors after camera transforms propagate. Labels and badges hide outside the camera viewport.
- `crates/aetherfall/src/text.rs` formats the tide clock, altitude labels, and flood and countdown badges.
- `crates/aetherfall/src/ui_theme.rs` — one AC48 Brass and slate UiTheme, font roles, template style-resource startup, AC49 elevation, button, card and motion tokens; all game UI consumes it.
- `crates/aetherfall/src/ui_feedback.rs` provides AC49 feedback for `Interactive` controls. For a lifting control, put `Lift` and `Skin` on the fixed hit target and size a direct `LiftVisual` child to match it. Put the artwork and labels below that child and give those descendants `Pickable::IGNORE`. The child carries the skin and moves with `Tween` and `ReduceMotion`. The target carries the visible focus ring. Requests from `Cues` and the template's `WidgetMoved` share a 45 ms limiter and the `ui` volume channel.
- `crates/aetherfall/src/ambience.rs` fades one ambience player between the home bed and the 300 s Undertow battle track on the `ambience` channel. Active matches use Undertow; Menu, Pause, Settings and Results use the home bed. Loading is silent. The home and battle sources end at their masters' exact 18,432,000 and 14,400,000 stereo frames; the caps exclude trailing Vorbis padding yielded by the decoder.

## Tests and walks

- `crates/af_sim/tests/guards.rs` checks the three pure crates' source and dependency boundaries.
- `crates/af_sim/tests/golden.rs` checks the layout 2 fixtures `skeleton_walk` through tick 400 and `sink_flood_and_fall` through tick 5400. Its ignored timing test `the_mean_step_is_under_1_ms` times only `Sim::step` across the skeleton's 400 steps and checks the AC31 mean against 1 ms.
- `crates/af_headless/tests/replay.rs` runs the CLI against the `skeleton_walk` fixture and checks its output and exit codes.
- The queue's `check` phase runs formatting and Clippy. Its `verify` phase depends on a build of both binaries. The `skeleton` walk requires `Box selected 1 squads` after a left drag and checks click selection before and after a Shift + right drag, exactly two Move orders, Stop, reduced motion and zero refusals. Compare the `selected` and `rotated` shots to verify the turn. Check `zoom-close`, `close-panned`, `follow` after refocusing, and `zoom-out`. The log must show click selection after following at 5 m. The walk replays the recorded commands headlessly and checks the frame trace's hashes against the recording.
- The `tide-fall` walk checks the staged refusals, countdown, detach, payment, disappearance, flood and seal events. It checks for zero squad losses, joins at least ten frame hashes to the golden fixture and checks the 360 m tide peak. The slower `tide-fall-under` walk fades the rock to show the supports, lean and fall. It checks the countdown and disappearance events.
- The verification job retains evidence under `out/target/playtest/walk-*/`. Use the job's `out` path from `pwq status <ID>` to open its logs, frame traces and screenshots.

AC49 admits hover entries and visible keyboard focus moves once per 45 ms across all controls. An accepted press always cues and restarts the gap. Disabled controls and controls behind the top dialog or Settings are silent. Press eligibility uses the frame's starting modal state. The UI and master gains control playback, and a confirm cuts a playing tick. Walks force reduced motion and skip audio playback while still publishing admitted cues.

## Home

- `crates/af_home/src/lib.rs` declares the home modules.
- `crates/af_home/src/time.rs` maps home ticks to days and phases.
- `crates/af_home/src/ids.rs` defines home identifiers and faction pairs.
- `crates/af_home/src/rate.rs` converts fixed steps into home ticks.
- `crates/af_home/src/save.rs` resolves the default Home save path from the user's data directory.
- `crates/af_home/src/data.rs` validates and hashes `data/home/home.ron` and computes calendar dates.
- `crates/af_home/src/ledger.rs` holds the hashed home state.
- `crates/af_home/src/command.rs` defines home actions, prompts, refusals and events.
- `crates/af_home/src/sim.rs` applies commands and advances the home clock.
- `crates/af_home/src/trace.rs` serializes and replays home logs and emits versioned hashes.
- `crates/af_home/tests/golden.rs` records and verifies the home clock fixture, events and final state.
- `crates/af_headless/src/homes.rs` runs, verifies and re-records home logs.
- `crates/af_headless/tests/home.rs` exercises the three home commands through the binary.
- `crates/aetherfall/src/home/driver.rs` loads the Home rules, table and text once at plugin build and names a broken file in its error. It runs the 4 Hz Home clock, stamps commands and logs events and hashes. The scene and panels read the same `HomeLook`.
- `crates/aetherfall/src/home/input.rs` handles Home's bindable Space, Minus and Equal speed controls.
- `crates/aetherfall/src/home/preview.rs` seeds ordinary Rock City on first entry and shows the live `HomeGame`. F5 advances that game by up to one day. F9 suspends Home while battle is active.
- `crates/aetherfall/src/home/hud_alerts.rs` draws the Home HUD's selection panel and alerts bar (M11 T10): the Bench panel with its bench-days bar, "Stop (S)" and "Fly to hall", the Weigh House board with its fixed numbers, measures, faction cards and twelve discoveries, the place panels, and the alert buttons that `HomeAlerts` (Tab) cycles and a click takes and flies from. The panel is rebuilt when the kind of selection changes and the bar when the alert list does; every line it writes is one filtered query per marker.

## Tally

- `crates/af_tally/src/lib.rs` declares the offline Tally generator's modules and holds `GENERATOR_VERSION`.
- `crates/af_tally/src/data.rs` loads and validates the Step A rules and the drawn glyphs.
- `data/tally/step_a_v1.ron` holds every Step A number with its addendum line, architect's call or owner call.
- `data/tally/glyphs_v1.ron` holds the stroke data of the letters, kind and area glyphs and seam keys.

## News

- `crates/af_news/src/lib.rs` declares the news digest's pure modules and re-exports the feed types. The crate has no Bevy, network, float, hash collection or unsafe code, and `af_home` and `af_headless` do not depend on it.
- `crates/af_news/src/feeds.rs` loads and validates `data/news/feeds.ron`: the feeds, the World, Europe and Both source sets, the credits, the keyword phrases and the digest numbers.
- `crates/af_news/src/tags.rs` gives a Horizon, CORDIS or JRC headline one of the fields its feed may give, from whole-word keyword phrases in data: an excluded phrase (staff, an event, a tender) or no match leaves the item out, and an equal match goes to the earlier field.
- `crates/af_news/src/select.rs` chooses the digest's rows from cached items: plain-text headlines from the last 14 days, one of each duplicate headline or link, each field's preferred source first, then the newest remaining items to eight rows, two a field at most, and whether that is a quiet week.
- `crates/af_news/src/cache.rs` keeps the cache on disk: each feed's items, its last attempt and last fetch, the merge after a fetch with the 30-day cutoff, and the digest a source set shows offline or on a clock behind the fetch.
- `crates/af_news/tests/walk_fixtures.rs` checks the `home-news` walk's digest without the app: the eight staged feed files give eight rows over six fields, and each field's first pick is Phys.org.
- `crates/aetherfall/src/home/news.rs` is the digest's app side: the cache path beside the save, the 24-hour fetch rule, the injected fetch loop with its one `ureq` call, and the plain-text view. Its startup system registers the two themed Settings game rows: `game.source_set` (World by default, Europe or Both) and `game.news_from_web` (on unless the player turns it off). No test and no agent playtest fetches.
- `crates/aetherfall/src/home/news_panel.rs` mounts the digest on the tree wall with a "News from the fields" button and mirrored switch (`tree_wall::NewsSlot`). The scrollable panel shows the grey pill, field chips, headlines, dates and footer credits on the first visit. `home::add_preview` registers the digest as app state. `browser::follow_link` opens a row's link during ordinary play. Esc closes an open digest. With the digest closed, Esc opens Pause at Home. Settings is available from the Pause menu.
- `crates/aetherfall/src/home/news_fetch.rs` is the digest's one background fetch: its own `std::thread`, the stop switch that a set change, the switch going off or a quit raises, and the result the panel polls each frame. Its `FetchRequests` count is what an app test reads, because a test app starts no thread and never reaches the network.
- `data/news/feeds.ron` holds every feed with its link hosts and credit line, the four permission-gated feeds in no set, the keyword phrases and exclusions, and each digest number with its spec line. It is in no hash.
