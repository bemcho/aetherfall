# Aetherfall architecture

See the [player guide](README.md) for launch instructions and controls.

## Workspace

| Crate | Responsibility |
|---|---|
| [`aetherfall`](crates/aetherfall/src/lib.rs) | Bevy startup, input, rendering, UI, audio and playtest wiring. |
| [`af_sim`](crates/af_sim/src/lib.rs) | Deterministic battle state, rules, events and replays. |
| [`af_home`](crates/af_home/src/lib.rs) | Integer Home simulation, calendar, Ledger, jobs and replay. |
| [`af_bot`](crates/af_bot/src/lib.rs) | The scripted opponent: reads the battle as a player of its seat could and gives only a player's actions. Its settings are in `data/bot.ron`; `--bot` turns it on. |
| [`af_headless`](crates/af_headless/src/main.rs) | Battle replay and fixture regeneration, plus [Home log commands](crates/af_headless/src/homes.rs). |
| [`af_cards`](crates/af_cards/src/lib.rs) | Card data, pack loading, pricing, draws and research patterns. |
| [`af_packsmith`](crates/af_packsmith/src/main.rs) | The offline `packsmith` pack checker and builder. |
| [`af_tally`](crates/af_tally/src/lib.rs) | Offline Tally generation and rendering tools. |
| [`af_news`](crates/af_news/src/lib.rs) | Feed parsing, tagging, cache data and digest selection. The app handles network requests. |

The windowed app consumes the simulations through their public APIs.
`af_sim`, `af_home`, `af_cards`, `af_bot` and `af_headless` use integer state
and stay free of Bevy. The [workspace manifest](Cargo.toml) pins a shared
revision for the `gt_*` template crates that provide camera, Settings, HUD,
GPU and playtest support.

## Battle simulation

[`Sim::step`](crates/af_sim/src/sim.rs) is the state mutation boundary during
a match. The clock runs at 20 Hz. Positions use 0.1 mm units, with the other
fixed-point conversions in [`fixed.rs`](crates/af_sim/src/fixed.rs). Each step
clears the previous events and runs these operations in order.

1. Apply queued destruction.
2. Apply commands stamped for this tick.
3. Apply scenario hits in file order.
4. Update tide effects, including seals and floods.
5. Update visibility and choose combat targets.
6. Move squads in squad ID order.
7. Resolve volleys.
8. Drain body damage pools and queue destruction.
9. Advance section falls, then advance the clock.

[`fall.rs`](crates/af_sim/src/fall.rs) owns section destruction and the
structural damage path shared by scenario hits and combat.
[`movement.rs`](crates/af_sim/src/movement.rs) advances squads between cell
centres, checks diagonal clearance and revalidates routes when the grid
changes. It replans up to eight squads per tick in squad ID order.
[`vision.rs`](crates/af_sim/src/vision.rs) tracks each seat's sight from
friendly squads and owned Pylons.

Battle data is embedded by default. [`GameData`](crates/af_sim/src/data.rs)
validates this data and hashes the source text. The same file layout is used
for a `--data DIR` override.

| File | Contents |
|---|---|
| [`balance.ron`](data/balance.ron) | Match timing, input delay, hash cadence, tide and fall rules, and starting resources. |
| [`units.ron`](data/units.ron) and [`buildings.ron`](data/buildings.ron) | Unit and building definitions. |
| [`cinder_strait.ron`](data/maps/cinder_strait.ron) | The seven islands, their sections and supports. |
| [`data/scenarios/`](data/scenarios) | Match setups with starting squads and optional scripted hits and anchor ownership. |

### Determinism

A [battle command log](crates/af_sim/src/trace.rs) begins with
`aetherfall-log 1 data=<16 hex digits>`, followed by the RON match setup
and one RON command per line in nondecreasing tick order. The
[app driver](crates/aetherfall/src/driver.rs) stamps new orders one tick ahead
with the built-in rules. The replay applies each command on its recorded tick.

A companion hashes file begins with the version in
[`hash.rs`](crates/af_sim/src/hash.rs), currently `layout 3`. Each subsequent
line contains a decimal tick and a 16-digit hexadecimal FNV-1a state hash.
The built-in cadence is 40 ticks. The windowed app publishes its recordings
on that cadence. Headless replay also emits a hash at its final tick if it
advanced the simulation. Both start emitting after the first step.

Use the [headless replay example](README.md#headless-replay) to compare a log
with its expected hashes. The CLI reports a layout mismatch or the first
differing tick. When the hashed state layout changes, bump the layout
version and regenerate the golden hashes from the existing logs. Keep the
version change and its refreshed fixtures in one commit.

## Windowed app

- [`main.rs`](crates/aetherfall/src/main.rs) initializes Bevy and the window.
  [`lib.rs`](crates/aetherfall/src/lib.rs) registers the app states, settings
  actions and plugins and chooses whether to start in Rock City or battle.
  [`args.rs`](crates/aetherfall/src/args.rs) and
  [`script.rs`](crates/aetherfall/src/script.rs) define launch flags and
  scripted events.
- [`input.rs`](crates/aetherfall/src/input.rs) handles selection and queues
  orders. [`select.rs`](crates/aetherfall/src/select.rs) ranks click candidates
  and tests box inclusion. [`pick.rs`](crates/aetherfall/src/pick.rs) supplies
  live deck geometry for picking and camera clearance.
- [`scene.rs`](crates/aetherfall/src/scene.rs) spawns the battle view.
  [`sync.rs`](crates/aetherfall/src/sync.rs) interpolates fixed-step positions
  and projects simulation visibility. Section roots carry their descendants
  through a lean or fall. [`camera.rs`](crates/aetherfall/src/camera.rs)
  handles orbit controls and squad follow.
- [`hud.rs`](crates/aetherfall/src/hud.rs) updates the battle HUD and projects
  world labels. [`show.rs`](crates/aetherfall/src/show.rs) logs battle events
  and supplies columns for the match frame trace.
- [`ui_theme.rs`](crates/aetherfall/src/ui_theme.rs) installs the Brass and
  slate theme for the app and template widgets.
  [`ui_feedback.rs`](crates/aetherfall/src/ui_feedback.rs) handles motion,
  focus and interaction cues. [`ambience.rs`](crates/aetherfall/src/ambience.rs)
  switches between the Home ambience and the Undertow battle track.
  See the [bundled font sources and licences](assets/fonts/SOURCES.md).

## Home, research and news

[HomeSim](crates/af_home/src/sim.rs) runs on a
[4 Hz clock](crates/af_home/src/time.rs) and stores its state in the
[Ledger](crates/af_home/src/ledger.rs). It can apply allowed commands at a
held tick without advancing the clock. Home rules and table layout live under
[`data/home/`](data/home).

The Weighing has its [report and verdict types](crates/af_home/src/weighing.rs),
and the module interprets a report into its result name, earned Notes and
result lines.
Tender filing and the Call go in the [Tender module](crates/af_home/src/tender.rs).
The app's [trip to the Weighing](crates/aetherfall/src/home/travel.rs) opens a
fresh Bellwether battle once the gate save is written, lays the result card over
the ended battle and records the report when Home is back.

The [Home driver](crates/aetherfall/src/home/driver.rs) advances the shared
`HomeGame` at 4 Hz at normal speed and suspends the clock during battle. Both
Rock City panels read that game, and F5 advances it by up to one day. The
[speed controls](crates/aetherfall/src/home/input.rs) bind Space to pause or
resume, Minus to 1× and Equal to 3× once unlocked. The driver resolves the
[save path](crates/af_home/src/save.rs) from `--home-save`, defaulting to
`aetherfall/home/save.ron` under the user's data directory.
`--home-record FILE` records Home commands, including actions applied at a
held tick, and `--home-replay FILE` replays them and pauses at the last hashed
tick when a companion `.hashes` file is present.
The driver logs each step's events as `Home <tick>: <event Debug>`, where
`<tick>` is the tick the step ran. At every hashed tick it logs
`Home <tick> hash <hex>`, and a replay logs `Home replay done <tick>` when it
pauses at its last hashed tick.

M10 adds the Ledger, Bench jobs and the Garden shelf. In `af_cards`,
[`use_row.rs`](crates/af_cards/src/use_row.rs) holds the use rows,
[`tree.rs`](crates/af_cards/src/tree.rs) the Planetary tree rows and
[`pattern.rs`](crates/af_cards/src/pattern.rs) the Pattern rows. In `af_home`,
[`purse.rs`](crates/af_home/src/purse.rs) banks the daily income,
[`jobs.rs`](crates/af_home/src/jobs.rs) offers, credits and completes Bench
jobs and holds the kite Trial, [`shelf.rs`](crates/af_home/src/shelf.rs)
places and builds Garden shelves, and
[`pattern_book.rs`](crates/af_home/src/pattern_book.rs) checks a Kit's VP.
[`testkit.rs`](crates/af_home/src/testkit.rs) holds the shared drive helpers
behind the `testkit` feature. `HomeSim::step` runs dawn in this order: the
Echo, the fixed jobs (Mending nets), the Trial check, shelves that are due,
the Tender keepers and rival, the Weighing call, the Say, the Burn and the
Month's close. At dusk it banks the income, credits Bench jobs and then
completes them. The hashed layout is
[`HOME_LAYOUT_VERSION`](crates/af_home/src/trace.rs) 10. The ledger records each Trial choice and any rival bid on a later finding. An unanswered Trial closes at the next dawn, proof or Weighing.
In the app, [`pick.rs`](crates/aetherfall/src/home/pick.rs) picks places on
the Table, selects them and stops selected Benches,
[`views.rs`](crates/aetherfall/src/home/views.rs) draws the hall rings and
labels, and [`tree_wall.rs`](crates/aetherfall/src/home/tree_wall.rs) shows the
tree wall's cards and assigns them by drop or by secondary click.

Use the integration build's `af-headless` from its checkout to maintain Home fixtures.
`home-replay LOG --hashes FILE` verifies a fixture and prints both data hashes if
its log was recorded with different data.
`home-rerecord LOG --until TICK` creates or replaces the companion `.hashes`.
Choose a positive, reachable tick at the loaded data's hash cadence.
`home-rerecord --all` keeps the final hash tick of each existing pair and also
regenerates staged saves. Rerecording refreshes a stale `data=` header after
writing the generated output and preserves the log's other bytes.

In the app, [`script.rs`](crates/aetherfall/src/home/script.rs) reads `--home-script` and feeds each action to the `HomeGame` outbox when the Home clock stands at its tick; an entry whose tick has passed is logged and dropped.

M13 adds the Say, the covenant and the save.
- [`covenant.rs`](crates/af_home/src/covenant.rs) reads the Say at the dawn after the Weighing, applies the built uses' effects, burns one lamp ring at each dawn from day 17 (`RingBurned { left }`) and puts the lamp out.
- [`save.rs`](crates/af_home/src/save.rs) holds the one save file's RON text, its atomic write and read, and the default path `$XDG_DATA_HOME/aetherfall/home/save.ron`.
- The app's [`save_slot.rs`](crates/aetherfall/src/home/save_slot.rs) opens Home from that save (a new Month, the saved Month paused, a new Month after a closed save, logged `Home: the saved Month was closed; a new Month begins`, or a new Month beside a bad save renamed to `<name>.bad.ron`) and writes the `Home <tick>: loaded|saved <path> hash <16 hex>` lines; the [driver](crates/aetherfall/src/home/driver.rs) writes the save at its save points (each dawn after day 1, the Weighing gate and the Month's close) and on quit.
- The app's [`covenant_scene.rs`](crates/aetherfall/src/home/covenant_scene.rs) puts the use props, their ribbons, the notice board and the Tally Wall line on the Table.
- [`homes.rs`](crates/af_headless/src/homes.rs) adds `home-run --save-to FILE`, which saves the Home where the run stopped, and the staged saves of `home-rerecord --all`: each `<name>.log` under [`data/home/saves/`](data/home/saves) is stepped to the tick in its `<name>.stage.ron`, or else to its first blocked tick, and written as `<name>.ron`. A stage file may also set the Hearth (`Stage(until_tick: N, hearth: Some(H))`).
- The staged saves include `say_people_win.ron` (the Say waiting on day 16, tick 3601), `gate_planet.ron`, `call_planet.ron`, `board_day8.ron`, `free_use_d46.ron`, `night_hearth50.ron` and `night_hearth60.ron` (the evening of day 20, 25 and 32 lit window boxes) and `events_fever_eve.ron` (one tick before the Fever card of day 24).

M14 adds the free use and the Month's close. At the dawn of day 46 the app's [close dialog](crates/aetherfall/src/home/cards.rs) shows the free-use rows over "Close the Month". The close queues the closed save and logs `Home summary: <line>` for each line of [`summary_lines`](crates/af_home/src/summary.rs). The plain summary's "Start a new Month" writes the save, keeps the finished Month for the Load window and enters Home again on a new Month (`ChosenMonth::AfterTheClose`). Nothing draws `AppState::Menu` yet, so no button leads there.

[Rock City](crates/aetherfall/src/home/mod.rs) mounts the
[Home and Science Bench previews](crates/aetherfall/src/home/preview.rs)
and the [news panel](crates/aetherfall/src/home/news_panel.rs).
Home logs `Home ready` on entry and takes the home flags (`--home`, `--new`,
`--continue`, `--home-save`, `--home-debug`). Esc opens Pause at Home, with
Settings in the Pause menu, and F12 quits only under `--agent-playtest`.
The full Home HUD is currently compiled only for tests. Its modules cover the [purse and board](crates/aetherfall/src/home/hud.rs)
and for [selection panels and alerts](crates/aetherfall/src/home/hud_alerts.rs).

Card tags and pricing data live under [`data/cards/`](data/cards), and the
source pack for the slice lives under [`packs/slice/`](packs/slice).
The Tally generator loads its geometry rules and glyph strokes from
[`data/tally/`](data/tally).

[`feeds.ron`](data/news/feeds.ron) defines the feeds, source sets, credits and
digest rules. [`af_news`](crates/af_news/src/lib.rs) picks up to eight recent,
deduplicated headlines, with up to two per field.
The [app's news adapter](crates/aetherfall/src/home/news.rs) owns settings,
fetch timing and the cache path. A [background worker](crates/aetherfall/src/home/news_fetch.rs)
performs requests. Agent playtests and tests use local data and skip live
fetches.

## Checks and playtests

The golden tests compare logs and state hashes for
[battle](crates/af_sim/tests/golden.rs) and [Home](crates/af_home/tests/golden.rs).
The [headless CLI tests](crates/af_headless/tests) cover replay, hash verification
and exit codes. The [boundary guards](crates/af_sim/tests/guards.rs) check
source and dependency restrictions for the simulations and offline tools.
The [Tally deliverable tests](crates/af_tally/tests/deliverable.rs) check the contact-sheet CLI and pinned raster hashes. The [judging protocol](playtest/tally-sheet.md) and [results record](playtest/tally-sheet-results.md) cover the owner's Cut 0 review.

The [Home skeleton walk](tools/walk_home_skeleton.sh) launches live Home with
`--home --new --home-debug` from ordinary startup. It shoots the start card,
the Table, pan, zoom, night, day 2, pause and resume. It requires the
`Home <tick> hash` lines the window logs to match an `af-headless home-run` of
the same setup and its one Begin command. It also replays `home_clock_days`
through `af-headless home-replay`. The Home-Match round trip is not part of
this walk.
The [Long Count walk](tools/walk_home_long_count.sh) replays
`long_count_day10.log` at `--speed 16` and waits for the replay to finish at tick 2400. It shoots `tender_open`, closes the Tender with Escape and shoots `day10_dusk`.
[`check_home_long_count.py`](tools/check_home_long_count.py) then requires the
Trial at tick 960, both `ProjectDone` lines at tick 2340 and none other,
`Home replay done 2400`, and a tick-2400 hash equal to the fixture's.
The [board walk](tools/walk_home_board.sh) replays the staged save `board_day8.log` at `--speed 8`, shoots `hud_day8`, `tab_alert`, `watch_stair` and `back_on_table`, records the Aether window dragged, minimized, hidden and restored, and requires the `ShelfBuilt` event and alert lines and both Watch Stair lines.
The [Say walk](tools/walk_home_say.sh) loads a copy of the staged save `say_people_win.ron` with `--home --continue --home-save` at `--speed 4`, shoots `say-card` and `bench-panel`, toggles F1 for `ui-hidden` and `ui-shown`, sets 3×, waits for `RingBurned { left: 29 }` at tick 3840 and `{ left: 28 }` at tick 4080, and shoots `lamp-and-board`. Its second run, `home-say-reload`, loads the same copy and requires the tick and hash of the first run's quit save, and its own quit save to match them.
The [free-use walk](tools/walk_home_free_use.sh) first loads a copy of `say_people_win.ron` in its run `home-free-use-ready`, clicks "Pay for the repair" on the Proof Hall's card of day 19 and "Send the courier to the Bower" on the Fever's card of day 24, readies a use on each Bench between the two, and requires both `EventAnswered` lines and both `ProjectDone` lines. Its second run, `home-free-use`, loads a copy of `free_use_d46.ron` with `--home --continue --home-save`, shoots `close_open`, builds Season Board at (640, 256) and then Fallow Trim at (640, 318) as the close dialog recentres, shoots `board_free` and `trim_paid`, presses "Close the Month" at (640, 395) and shoots `summary`. It requires both button `UseBuilt` lines, `MonthClosed`, the save and the summary lines `aether 845`, `aim hearth 57 of 58 missed`, `aim guard 61 of 60 met` and `aim purse 845 of 300 met`. Its third run, `home-free-use-reload`, continues from the closed save and requires the closed line, then day 1.
The [event walk](tools/walk_home_event.sh) loads a copy of `say_people_win.ron` at `--speed 4` twice, at 1280x720 and at 720x400, and plays at 3× to the Proof Hall's card at the dawn of day 19. It requires the same state hash at tick 4321 when the card opens and over 5 s later, opens and closes the pause menu with Escape, shoots `card`, `escape`, `card-after-escape` and `answered`, and clicks "Pay for the repair" in the first run and "Let the job take the loss" in the second. It requires the `EventAnswered` line and no later tick before it.
The [Call walk](tools/walk_home_call.sh) starts a new Month with `--home --new --home-debug --home-script` at `--speed 16`, files Planet on the Tender card at tick 2341, passes Nadia's box and the Sealing banner with Return, shoots `proved`, `nadia`, `banner` and `gate`, and requires both `TenderFiled` lines, one `Called`, the gate prompt and the gate save at tick 3600, and no `Game ready`. It then applies an explicit Home report to the `tender_each_area_planet` fixture with `af-headless home-run --report`, as deterministic fixture evidence; the live match round trip is not part of this walk.
The [Rock City walk](tools/walk_rock_preview.sh) exercises lighting, sky,
the Home panels and the return from battle. The [firefight walk](tools/walk_firefight.sh)
checks squad selection and orders in Plateau Firefight.
