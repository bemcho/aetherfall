# Open issues

## B035 marker checker accepts unreadable badges

During branch recovery on 2026-12-16, the review of `1fa87fa` showed that
`tools/check_battle_marker_ink.py` accepts malformed strength pips, bisected
count strokes and counts washed out by a light overlay. The latter two
mutations passed on all 24 badges in the four Rock City frames. Check each
pip position, stroke continuity and contrast inside the count slot. Add
negative cases to `tools/test_check_battle_marker_ink.py` before relying on
this checker for acceptance.

## Table kit exports overlapping top faces on two Medium modules

- **Found** during the RC-05 Blender street study on 2026-12-16 at c062ca5.
  Shading breaks up on the landing and pier caps. In-game reproduction is pending.
- **Where** in `assets/models/table/build_kit.py`, `plaza_tile` puts both paving
  and limestone at 2 m. In `arcade` both ashlar and chalk end at 10 m.
  Import the Medium GLBs in Blender and compare horizontal faces by atlas tile.
  Both material pairs share their respective planes.
- **Suggested fix** recess the covered supporting faces in Medium, retaining
  the visible top heights and the Low silhouettes. Regenerate and audit both
  tiers, then check grazing angles and the tier switch in Home.

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.

## Rock City sky-off shot can miss the Table floor and lamps

- **What and how it shows:** On 2026-12-16 the `sky-off` shot of the Rock City
  walk had no Table floor and no lamps. Roads, buildings and labels were there.
  The check "F6 keeps Table with sky off" failed with 82.61% changed, where 2%
  is the limit. The shots before it (`home-light-original`) and after it
  (`sky-on`) show the floor and lamps.
- **Found** in `pwq verify` receipt `6e3b6a635c0f45e09710e182ab2418a1`, group 7,
  revision `4f2cf2883b12949eafffc844fdddda66287e3e6b`. The file is
  `out/target/playtest/walk-rock-preview/rock-preview-sky-off.png` in that job.
  The same shot is right in receipt `24876e527dc54827bf2c3052a329cd93`.
  Of 24 kept walks with this check, it is the only one that failed.
- **Where:** `tools/walk_rock_preview.sh:24` presses F6, waits for the log line
  `Home sky disabled`, sleeps 1 s and takes the shot. The log line says only
  that the sky was removed. It does not say that the floor was drawn.
- **Not known:** why the floor was missing, and for how long. The game log has
  no error. One guess, not tested: F6 also takes the depth prepass off the camera
  (`sync_depth_prepass` in `crates/aetherfall/src/home/art/sky.rs`), and the
  textured floor and lamps may wait for a new render pipeline on a busy host.
- **Suggested fix:** Before the shot, take test frames until `table_coverage` in
  `tools/check_rock_preview.py` finds the floor, for at most 10 s. If it never
  does, fail and keep the last frame. Log the wait, so a slow floor is still
  seen. Keep the 2% check.

## Island names are hard to read on a sunlit deck

- **What and how it shows:** In the battle HUD the white label "Vigil 380 m" is
  hard to read on its own sunlit deck. Its contrast there is about 2.2 to 1.
  "Torch 380 m", on a shaded deck in the same shot, reads better at about 3.9 to 1.
- **Found** at 300 m and 1280x720 in `pwq verify` receipt
  `0dc946b744194c0ba74d6167d3b925c7`, revision `7757aa3`, 2026-12-17. The file is
  `out/target/playtest/walk-vigil-300-1280x720-1x/vigil-300-1280x720-1x-unselected.png`
  in that job. DF-orc-1 asked for this entry (channel message 285758ce).
- **Where:** the `IslandLabel` world labels in `spawn_hud`,
  `crates/aetherfall/src/hud.rs:1018`. They are plain text with nothing behind it.
- **Suggested fix:** Give the name a dark outline, or put a chip behind it.
  Low priority. Owner lane: agent4.

## Calibrate the 4K left-fall check and the Reduced Home zero control on a live run, and decide whether walk_rock_banners.sh belongs in verify

- **What:** The waterfall motion score in `tools/walk_rock_banners.sh` (gain, ratio and
  row limits, `FROZEN_MAX_CHANGE`) is calibrated at 1280x720 only. At 720p the left fall
  is reported, not required: its streak change stays above its flank drift but is not
  separated from it, so `tools/walk_rock_motion.sh` (in `pwq.json` verify) does not
  enforce its motion and every run prints one `left waterfall moved/did not move by the
  score` line per animated phase. The 4K walk `tools/walk_rock_banners.sh` (scale 3) is
  the only place the left fall is required to move. It runs by hand and is not in
  `pwq.json` verify, so today nothing in verify requires the left fall to move.
- **Still unmeasured:** any 4K frame, the 4K Pause and Reduced control, and the 4K spread
  of either fall. No 4K run is retained. The first live 4K run must record the pair scores
  it prints (`consecutive pairs` lines in `banner-evidence.txt`) and calibrate the 4K
  limits from them, then decide whether the 4K walk joins `verify` or stays manual.
- **Where:** `tools/walk_rock_banners.sh` (limits and `UNSEPARATED_AT_720P`),
  `tools/walk_rock_motion.sh`, `tools/test_walk_rock_banners.py`,
  `tools/test_walk_rock_motion.py`.
- **Why:** Found on 2026-12-20 in city-retire-legacy-effects repair and calibrated on
  2026-12-21 in task `rock-waterfall-calibrate`. The 720p limits could be set from live
  frames; the 4K ones cannot be guessed.
- **Evidence runs:** the three retained 2 s runs `c35ad83e`, `a95ded4f` and `51815f43`
  (2026-12-14 runs show unchanged crops and are not used), and verify
  `e39c1a66f71c477c8be8bf99508f4b59` on `5d25c2c` (walk 41 passed, 1 s pairs, 1280x720).
  In e39c1a66 the right fall moves in all six pairs (streak 2.35-7.60 against flank
  0.20-0.36). The left fall has streak 2.35-5.59 against flank 1.35-2.18, with one
  pair per phase clearing all three limits. Pause and Reduced Home score 0.00 on both
  falls in every pair. No 4K run exists.
- **Owner of the 4K manual review:** Agent 2, until the lead reassigns it.
- **Suggested fix:** Run `tools/walk_rock_banners.sh` once in grouped verify at 4K, keep
  the output, record the pair scores here, set the 4K limits and the left-fall requirement
  from them, and either add the walk to `pwq.json` verify or note why it stays manual.

## City flow water: the flow material loads its shader for a city without water (step 2d N1)

- **What:** `MaterialPlugin::<FlowMaterial>` loads `shaders/city_flow.wesl` once at
  startup even for the installed 51e4bd78 city, which has no water. It reads no city
  file and draws nothing. Still open after step 2e.
- **Where:** `crates/aetherfall/src/home/art/water.rs:180` (`add_city_flow`).
- **Found:** 21/12/2026, step 2d review (`reports/city-flow-water-review1.md`, N1).
- **Suggested fix:** Accept it, or register the material only when the checked release
  declares water. Decide at the step-3 pin switch, when a release with water is active.
- **Owner:** Agent 2.

## City flow water: shimmer of the fine layers is unmeasured (step 2d N4)

- **What:** Step 2e fades every noise octave by its screen-space footprint and raises
  roughness and coat roughness as the chop and silk fade, so features under about a
  pixel should fade rather than sparkle. Nobody has looked at it moving. The roughness
  floors (`ROUGHNESS_UNRESOLVED` 0.30, `COAT_ROUGHNESS_UNRESOLVED` 0.25) are guesses.
- **Where:** `assets/shaders/city_flow.wesl:54-55` and `fn resolved` at line 89.
- **Found:** 21/12/2026, step 2d review (N4). Partly resolved in step 2e (the fade).
- **Suggested fix:** In the step-3 water walk, record a slow pan over the water at
  222 m and 40 m and score it with agentic-tooling `testing/shimmer-meter` against a
  control with the fade off. Tune the two floors from the frames.
- **Owner:** Agent 3 (step-3 switch).

## City flow water: duplicated test helpers (step 2d N6)

- **What:** `sha256_hex` is the third copy of the digest helper, and `flow_app`
  repeats most of `streaming_app`.
- **Where:** `crates/aetherfall/src/home/art/city/tests.rs:904` (`sha256_hex`),
  `:1003` (`flow_app`) beside `:248` (`streaming_app`).
- **Found:** 21/12/2026, step 2d review (N6).
- **Suggested fix:** Share one digest helper with `files::fixtures`, and build
  `flow_app` on `streaming_app` with an optional asset source.
- **Owner:** Agent 2.

## City flow water: `WaterPin` may trip dead code in game builds (step 2d N7)

- **What:** The game only writes `water: None`, so the compiler may report `WaterPin`
  as never constructed outside tests. Not resolved in step 2e: no build or Clippy ran
  on the branch.
- **Where:** `crates/aetherfall/src/home/art/city.rs:61`.
- **Found:** 21/12/2026, step 2d review (N7).
- **Suggested fix:** Read the next `pwq check`. If it warns, add
  `#[allow(dead_code, reason = "...")]` (not `expect`, which fails once step 3 sets a
  pin), and remove it at the pin switch.
- **Owner:** Agent 2.

## home-ready-once: the cover count can be one query, and the red is the second assertion (NIT-1)

- **What:** The test counts covers by filtering `entities::<HomeCover>` for `Cover`. A
  single `With<(Cover, HomeCover)>` query says the same. The first assertion also passes
  on pre-fix code; the red comes from the `PictureReady` assertion, and the messages
  could say so.
- **Where:** `crates/aetherfall/src/scene/cover.rs:1263`
  (`a_home_return_under_the_city_rewarm_waits_for_the_cover`), lines 1286-1293.
- **Found:** 21/12/2026, home-ready-once review (NIT-1).
- **Suggested fix:** Use the one query and name the defect in the second message.
- **Owner:** Agent 2.

## home-ready-once: the `HomeCover` doc joins the component and the set (NIT-2)

- **What:** One sentence documents both the cover component and the system set.
- **Where:** `crates/aetherfall/src/scene/cover.rs:82-85`.
- **Found:** 21/12/2026, home-ready-once review (NIT-2).
- **Suggested fix:** One sentence for the component, one for the set's ordering role.
- **Owner:** Agent 2.

## home-ready-once: a Pause that keeps animating reports "never settled" (NIT-3)

- **What:** `settled_frame` reports `home-pause never settled`, not a Pause fault,
  when the Pause view keeps changing.
- **Where:** `tools/check_rock_preview.py:76-95` (`settled_frame`).
- **Found:** 21/12/2026, home-ready-once review (NIT-3).
- **Suggested fix:** Say in the message that the view kept changing, and name the
  shot's expected still state.
- **Owner:** Agent 2.

## home-ready-once: `percent_text` rounds 2.004 to "2.00%" against a 2% limit (NIT-4)

- **What:** A value just over a limit can print equal to it. It is not a zero-limit
  case.
- **Where:** `tools/check_rock_preview.py:69` (`percent_text`).
- **Found:** 21/12/2026, home-ready-once review (NIT-4).
- **Suggested fix:** Leave it, or print one more decimal when a value is within 0.01
  of its limit.
- **Owner:** Agent 2.

## home-ready-once: `burst_shots` is a second list of the compared shots (NIT-5)

- **What:** The walk's `burst_shots` and the checker's comparisons must name the same
  shots. A shot added only to the checker would be judged on a single frame.
- **Where:** `tools/walk_rock_preview.sh:31-33` (`burst_shots`) and the
  comparisons in `tools/check_rock_preview.py`.
- **Found:** 21/12/2026, home-ready-once review (NIT-5).
- **Suggested fix:** Have the checker fail on a compared shot without settle files,
  or keep one list both read.
- **Owner:** Agent 2.

## City flow water: check the static canal part against the flow sheets for z-fighting (step 3)

- **What:** The release keeps a static canal part beside `water/flow.glb`. Where their
  surfaces meet or overlap they may flicker.
- **Where:** the RC-09 v2 release's canal part and `water/flow.glb`, spawned by
  `crates/aetherfall/src/home/art/water.rs` (`spawn_flow`) under the city root.
- **Found:** 21/12/2026, step 2d review ("Before any pin switch", item 6).
- **Suggested fix:** Compare the canal part's top faces with the sheets in Blender
  (vertical gap per sample), then look at grazing angles in the step-3 walk. Lower the
  covered canal faces or drop them if they overlap.
- **Owner:** Agent 3 (step-3 switch).

## City flow water: a walk with the water in view (step 3)

- **What:** The look of the water is unjudged: no walk can show it while `INSTALLED`
  has no water. Step 2e moved it to Bevy's PBR path and dropped the shader's own sun
  and daylight tint, trusting the scene's sun, environment light and fog. Whether the
  environment light makes night water too bright is unknown.
- **Where:** `assets/shaders/city_flow.wesl`, `crates/aetherfall/src/home/art/water.rs`.
- **Found:** 21/12/2026, step 2d review (item 7) and step 2e.
- **Suggested fix:** Once a release with water is installed, walk the water at 40 m,
  222 m and in an orbit, cycle F4 (Original, Dawn, Night, Original) and take Reduce
  Motion stills, and check that the city shows only after the flow is bound
  (`New Rock City shown` after the flow load, no grey sheets).
- **Owner:** Agent 3 (step-3 switch).

## City flow water: GPU budget of 1.0 ms at 1280x720 (step 3)

- **What:** The water's GPU cost is unmeasured. Step 2e computes each noise layer once
  with analytic gradients (about 96 hashes a pixel against about 384) and skips layers
  a pixel cannot show, but no frame has been timed.
- **Where:** `assets/shaders/city_flow.wesl` (`flow_layer`).
- **Found:** 21/12/2026, step 2d review (N3 and item 4).
- **Suggested fix:** In the step-3 walk, fill the view with water at 40 m at 1280x720
  and compare `gpu_ms` in `--trace-frames` with and without the sheets. Budget 1.0 ms.
- **Owner:** Agent 3 (step-3 switch).

## City flow water: an unresolved shader import would hold the warm-up to its 60 s cap (step 3)

- **What:** Bevy retries a pipeline whose shader import is missing
  (`ShaderImportNotYetAvailable`) every frame, so it stays in gt_gpu's backlog and the
  city waits until `WAIT_LIMIT_S` fails it as too slow instead of naming the shader. A
  shader that fails to compile leaves the backlog and the water draws nothing. The
  offline WESL test catches both before a build, but only for the shader defs it covers.
- **Where:** `crates/aetherfall/src/home/art/city.rs` (`warm_up`, `WAIT_LIMIT_S`) and
  `bevy_render` `pipeline_cache.rs` (retry in `process_pipeline`).
- **Found:** 21/12/2026, step 2d review ("Before any pin switch", item 2), step 2e.
- **Suggested fix:** Watch the first step-3 run for `has an unresolved import` or
  `failed to process shader` in the log. If it can happen in the field, read the flow
  pipeline's state from the render world and fail the city with the shader named.
- **Owner:** Agent 3 (step-3 switch).

## Bevy 0.20.1 upstream: the WebGL light-probe fallback fails to compile with an environment map

- **What:** In `bevy_pbr-0.20.1`, the `@if(!AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3)` variant
  of `light_probe_iterator_next` reads a bare `is_irradiance_volume` where its sibling at
  line 116 reads `(*iterator).is_irradiance_volume`. Any PBR shader that uses an
  environment map therefore fails to compile on a device without three storage buffers
  (WebGL2). It is upstream, not ours. For us the flow shader test (`shader_check`) validates
  only the desktop storage-buffer path (`DESKTOP_DEVICE`); the WebGL path is unvalidated.
- **Where:** `bevy_pbr-0.20.1/src/light_probe.wesl:213` (under
  `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`); our side
  `crates/aetherfall/src/home/art/water.rs:626-633` (`DESKTOP_DEVICE` and its comment).
- **Found:** 21/12/2026, integration gate `b1fe67c578e64ad79f16738a10a78407` (after the
  city-flow-harden-shader-test review).
- **Suggested fix:** Nothing to fix in the game today: it targets desktop only. Revisit when
  a Bevy upgrade fixes that line (then add a WebGL variant to the shader test, with the
  `AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3` flag absent) or if the game ever targets WebGL.
  Report the line upstream if no fix has landed by the next Bevy upgrade.
- **Owner:** Agent 2 (the revisit).

## City flow water: `FrameReadings` field `flow` is bound as `water` (city-flow-harden NIT-1)

- **What:** The destructuring binds the field `flow` as `water`, and the name `flow` is then
  reused for the `FlowProgress`. One name carries two meanings in one function.
- **Where:** `crates/aetherfall/src/home/art/city.rs:873-878` (the `FrameReadings`
  destructuring, `flow: water`) and `:913` (`let flow = city.flow_progress(&water)`).
- **Found:** 21/12/2026, city-flow-harden review (`reports/city-flow-harden-review1.md`, NIT-1).
- **Suggested fix:** Give each name one meaning: bind the field as `flow_readings` (or rename
  the field) and call the progress `flow_progress`.
- **Owner:** Agent 2.

## City flow water: a `sheets_bound` that ignored the material would stay green (city-flow-harden NIT-2)

- **What:** The bound test cannot tell "bound" from "has meshes". The material swap takes
  one 100 ms frame, which is under the 0.4 s settle, so a `sheets_bound` that ignored the
  material would still pass.
- **Where:** `crates/aetherfall/src/home/art/city/tests.rs:1128`
  (`a_release_with_water_is_shown_only_once_its_flow_is_bound_and_its_shaders_are_quiet`,
  sheets spawned by `spawn_flow_sheets` at `:1108`) with
  `crates/aetherfall/src/home/art/water.rs:166` (`sheets_bound`; `progress` at `:142`).
- **Found:** 21/12/2026, city-flow-harden review (NIT-2).
- **Suggested fix:** Add a direct `FlowReadings::progress` test: a sheet with
  `StandardMaterial` gives `Loading`, a sheet with `FlowMaterial` gives `Bound`.
- **Owner:** Agent 2.

## City flow water: shader-test comment nits, `MULTISAMPLED` and the WebGL revisit (shader-test NIT-1, NIT-2)

- **What:** Two comment gaps in `shader_check`. (1) `MULTISAMPLED` in `PLAIN_VIEW` cannot
  make any test fail on this shader path; it is there to mirror the live pipeline, and the
  doc comment should say so. (2) The comment on `DESKTOP_DEVICE` says the WebGL path is
  unvalidated because of Bevy's bug but gives no condition for revisiting it.
- **Where:** `crates/aetherfall/src/home/art/water.rs:638-645` (`PLAIN_VIEW`, with
  `MULTISAMPLED` at `:644`) and `:626-633` (the Bevy-bug comment by `DESKTOP_DEVICE`).
- **Found:** 21/12/2026, city-flow-harden-shader-test review
  (`reports/city-flow-harden-shader-test-review1.md`, NIT-1 and NIT-2).
- **Suggested fix:** Add "`MULTISAMPLED` is here to mirror the live pipeline, not to catch a
  fault" to the `PLAIN_VIEW` doc, and "revisit when Bevy fixes `light_probe.wesl:213`
  (see the Bevy 0.20.1 entry in `todo-issues.md`)" to the `DESKTOP_DEVICE` comment.
- **Owner:** Agent 2.

## RC-11 routes: 27 bindings (19 distinct keys) and 18 walks still need geometry

- **What:** After the citywide rebuild, 45 of the 72 bindings land (33 of 52 distinct keys).
  The other 27 bindings (19 distinct keys) and 18 of the 42 walks (2-7, 20, 21, 30, 31, 34-36,
  38-42) break on 11 first cells: 101191 (no support, 2 distinct keys (6 bindings)), 644664
  (no support, 4 distinct keys (4 bindings)), 81255 (no support, 2 distinct keys
  (4 bindings)), 104166 (no floor, 1 distinct key (3 bindings)), 152363 (no floor), 547555
  (no support), 642724 (no floor), 194785, 205620, 458377 and 544053 (no support).
  Round 1's two big outside cells are no longer needed: the bindings at 150033, 16 distinct
  keys (19 bindings), and at 317809, 10 distinct keys (19 bindings), now rejoin round them.
  Of round 1's three inside spots, 478319 was retired (its binding rejoined); 642724 and
  644664 remain.
- **Where:** `geometry-fixes.json` in
  `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/city-routes-rc11-r2-2c4e6706/`
  lists 120 cells (67 no floor, 38 no support, 15 headroom), each with bindings, walks,
  nearby register ids and a fix in words. `report.json` `bindings.first_breaks`.
- **Found:** 21/12/2026, task `city-routes-rc11-r2` (replaces round 1 limitations 1 and 2).
- **Fix:** 3d_assets gives each listed cell walkable floor or a continuous surface across the
  pair, then rerun `tools/rebuild_city_routes.py` on the new release. The list holds every
  failing link on each chain, so fixing the first break alone may not land a binding.
- **Owner:** 3d_assets (geometry); Agent 2 reruns the tool.

## RC-11 routes: the E23 S272 ramp proposal duplicates the south-flights incline

- **What:** Link 642735 → 642734 (E23 S272 → E22 S272, a 2.31 m drop over 1 m) meets the
  round-2 ramp rule: the chain of bindings 602460 and 665495 (walks 38 and 41) needs it, no
  cardinal rejoin exists and neither end is a stair. The private proposal (7 steps, E23 to
  E16 S272) sits on the drop and climbs east, the right way. The renders show the railed
  `south-flights` side incline two cells south (S273-S274), which already climbs from the
  plaza to E23. The ramp's south edge abuts that incline's north railing, and it would cut
  the plaza row S272 with unguarded sides up to 2 m high. The same chain also breaks at
  642724-642727 (no floor) and 642736-642740 (no support), so the ramp alone lands nothing.
- **Where:** `ramp-642735.glb`, `ramp-642735-heights.json` and
  `renders/ramp-642735-{before,after}-{oblique,top}.png` in the r2 output folder above.
- **Found:** 21/12/2026, task `city-routes-rc11-r2` (replaces round 1 limitation 3).
- **Fix:** Do not build the ramp. Give the incline heads a supported join instead (next
  entry), and let the rejoin route the chain over the incline. If ramps are ever built, the
  owner sets a ramp rule (slope, width, guards); the tool only derives steps = ceil(rise /
  0.36 m) from the step rule.
- **Owner:** owner decision, then 3d_assets.

## RC-11 routes: the south-flights incline heads have no supported join

- **What:** Both side inclines of `south-flights` end at a 1.82 m crest with no supported
  cardinal join to the street slope beside them: E23 S274 (644705) to E24 S274 (644706, 1.46 m)
  in the east, and E-17 S274 (644665) to E-18 S274 (644664, 1.46 m) in the west. Both rises are
  0.36 m, within the step rule; Agent 4's continuity survey found no spanning surface. The
  western pair is the first break of 4 bindings (walks 30, 36, 39, 42). The render of 644664
  shows floored paving on both sides and no visible wall or lip at that scale.
- **Where:** continuity `street-tree.json` `neighbours`, the r2 `geometry-fixes.json` entry
  644664 and `renders/spot-644664-*.png`.
- **Found:** 21/12/2026, task `city-routes-rc11-r2`.
- **Fix:** Check the crest profile and railing ends against the resolver's support survey;
  either smooth the seam in the geometry or record why the survey refuses it.
- **Owner:** Agent 4 (continuity survey) with 3d_assets.

## RC-11 routes: citywide headroom fails 23 legacy cells on stairs and the lower passage

- **What:** Headroom is now checked on every link, not only rebuilt ones. 926 floored cells are
  covered citywide; 23 are ends of links: 146071, 146072, 146094, 150011, 150012, 150034
  (under `west-stairs` courses), 151033 (`street-slopes-and-retaining-edges`) and 16 cells
  E-57..-50 S284-291 under `portico-and-approach/Lift | Paving` over the concourse lower
  passage (route 42). Round 1 never probed them.
- **Where:** `report.json` `headroom.failed_cells` and `covers`.
- **Found:** 21/12/2026, task `city-routes-rc11-r2`.
- **Fix:** Decide whether the 2.20 m cover rule applies under stair flights and inside the
  lower passage; if it does, these are geometry fixes, else name the exception in the tool.
- **Owner:** owner decision; Agent 2 for the rule in the tool.

## RC-11 routes: headroom probes only cell centres (round 1 limitation 6)

- **What:** A cover is any face in (Y+0.02, Y+2.20] above a cell centre (`H` from
  `audit_city_bank_sections`). The lateral study used a 12 m, five-probe survey per pair. No
  body or shoulder sweep is made.
- **Where:** `tools/rebuild_city_routes.py` `headroom`, `floored_cells`.
- **Found:** 21/12/2026, RC-11 round 1 review (NIT 8); still true after round 2.
- **Fix:** Add midpoint and shoulder probes (±0.30 m) per link and the study's probe height.
- **Owner:** Agent 2.

## RC-11 routes: the landing tolerance comes from the archive (round 1 limitation 5)

- **What:** `LAND = 2250` (0.225 m) is the legacy survey's centre tolerance from the archive's
  `check-city.py`, not a repo constant. A 0.02 m tolerance would fail many more links.
- **Where:** `tools/rebuild_city_routes.py` `LAND`.
- **Found:** 21/12/2026, RC-11 round 1.
- **Fix:** Name one floor tolerance in a shared tool module, with the owner's value.
- **Owner:** owner decision; Agent 2.

## RC-11 routes: walks are checked by endpoints and chains only (round 1 limitation 7)

- **What:** `walk_report` checks that each walk's bindings land and reach main_stair. It never
  casts the 1,731 path points onto the floor; round 1's reviewer measured 111 points with no
  floor or more than 0.225 m off it under `cell_of`'s round-half-to-even.
- **Where:** `tools/rebuild_city_routes.py` `walk_report`, `rebuilt_routes`.
- **Found:** 21/12/2026, RC-11 round 1 review (NIT 1); still true after round 2.
- **Fix:** Cast every path point onto the floor with an explicit rule for cell-boundary points.
- **Owner:** Agent 2.

## RC-11 routes: Agent 4's screened chain is 8-connected (round 1 limitation 8)

- **What:** 45 of the 137 pairs of the continuity `screened_ids` are diagonal steps, so only 92
  walk under the cardinal rule; 21 of the pairs are links of the rebuilt network.
  `regression_passed` and `screened_walk_passed` were not re-run.
- **Where:** `report.json` `screened.failed_pairs`.
- **Found:** 21/12/2026, RC-11 round 1; counts from round 2.
- **Fix:** Agent 4 decides whether the screened chain must be cardinal and whether the route
  network must contain it.
- **Owner:** Agent 4.

## RC-11 routes: `publish_named` repeats `publish` (round 1 limitation 10)

- **What:** `rebuild_city_streets.publish_named` repeats most of `publish`, because only
  additive edits were allowed there.
- **Where:** `tools/rebuild_city_streets.py` `publish`, `publish_named`.
- **Found:** 21/12/2026, RC-11 round 1 review (NIT 6).
- **Fix:** Make `publish` call `publish_named(fd, files, FILES)` in a receipt that allows it.
- **Owner:** Agent 2.

## RC-11 routes: Clean Code leftovers in the route tool (round 1 limitation 12)

- **What:** Single-letter names (`k`, `c`, `v`, `w`) remain in the rule code, and the geometry
  fix text prints the floored neighbours as a Python dict. `kept_proof` hashes rows that are
  copied by construction; the readback is the real check.
- **Where:** `tools/rebuild_city_routes.py`, `fix_words`, `kept_proof`.
- **Found:** 21/12/2026, RC-11 round 1 review (NIT 3, NIT 4); still partly true after round 2.
- **Fix:** Rename, format the neighbours as "north 6.96 m, east 7.12 m", and drop or relabel
  the kept proof.
- **Owner:** Agent 2.

## RC-11 routes: main_stair is regraded by 0.75 m

- **What:** The legacy tree's root 522545 sits at 33.00 m, 0.75 m below its 2c4e6706 floor
  of 33.75 m, so its links failed "off floor" and the rebuild moved it onto the floor. Every
  chain now starts from the moved root.
- **Where:** `report.json` `main_stair` (before and after rows).
- **Found:** 21/12/2026, task `city-routes-rc11-r2`.
- **Fix:** Confirm the main stair's floor height on the release, then accept the move.
- **Owner:** 3d_assets.

## RC-11 site renders: the top view's 3 m cut can show ground under a terrace

- **What:** `tools/render_city_route_site.py` cuts the top view 3 m above the site height. At a
  floorless site it takes the median floor within the radius. At 478319 (E102 S105, the top of
  a 10 m retaining wall between the 19.08 m side-stairs terrace and the 8.88 m island paving)
  the cut removes the terrace and shows paving under it, so the top view looks walkable. The
  oblique view shows the wall.
- **Where:** `render_city_route_site.py` `CUT`, `site_height`;
  `renders/spot-478319-top.png` in the r2 output folder.
- **Found:** 21/12/2026, task `city-routes-rc11-r2`.
- **Fix:** Add a side section view, or shade the top view by height so cut-away levels show.
- **Owner:** Agent 2.
