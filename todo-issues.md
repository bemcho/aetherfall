# Open issues

## A city archive over 4 GiB was never unpacked on a real Mac or Windows PC

- **What and where:** The base archive of city R22 is 5.5 GB, so it is a ZIP64 file. `tools/install_city.sh` lists
  and unpacks it with the system's `unzip` (`unzip_file`), `tools/install_city.ps1` with .NET's `ZipFile`. Linux
  did it with the real archive. macOS brings an `unzip` of its own, and the Windows script was only run under
  PowerShell 7 on Linux with small archives. Whether both take a ZIP64 file is not known.
- **How it would show:** `cannot list the base archive` or `could not unpack the base city` after the whole download;
  on Windows an error of .NET, for the script has no words of its own for it.
- **Found:** 29/12/2026, by the review of the installer; written down 01/01/2027.
- **Suggested fix:** One installation of the published city on a Mac and one on Windows PowerShell 5.1. The quick
  first look on a Mac is `unzip -Z1 ARCHIVE > /dev/null; echo $?` on the joined archive. It only lists:
  0 is a good sign, not yet the proof. If it fails, offer the city as archives below 4 GiB.

## The release checker lets a level of the side stairs' railing hold another piece's shape

- **What and where:** `tools/check_city_full_release.py` compares a railing mesh with its name and distance only
  (`levelled_pieces`). All shapes of one level share one name, 44 of them in the city of 26/12/2026. The
  lone post of an end in a bay's place, a bay of another length or slope, or far geometry under a near name passes.
  Counts, places and sizes stay right, so nothing else tells. Roofs have such a check (`require_levels_alike`).
- **How it would show:** a piece of the railing jumps or changes its form when the eye comes near.
- **Found:** 26/12/2026, review of `task/side-rails-rule`, finding 1; not known in any sealed city.
- **Suggested fix:** Require that the levels of one railing piece have about the same box along the run, with a test
  that swaps two meshes of one level. Measure the spread in the sealed city first.

## A player who has only the previous city downloads the whole base again

A first installation of R25 keeps R25 alone, without R22. `install.sh` and
`install.ps1` (`install_from_base` in the first) then look only for the base
city, so the step to R26 downloads the R22 base (5.5 GB) and the R22 to R26
update (823 MB). A direct R25 to R26 package would be 180 MB
(measured with `tools/make_city_update.py`). Found 01/01/2027 while preparing
release `city-r26`. Suggested fix: when `tools/city_updates.txt` also lists a
row from an installed city to the target, use it before the base, in both
installers, with tests for a damaged previous city.

## The rock survey can report a new hole when a high landing crosses an existing sky ray

On 31/12/2026, the R25 entrance check classified ten detail rays and nine
distance rays beside the west belvedere as new views through the ground.
The R24 and R25 rays have identical eyes and directions. Neither version
hits a surface before the sky. All 475 lower-deck probes still hit the
same travertine. Paving at door 074 and the bronze above it changed the
highest surface in the depth grid, which moved the reported entry point.
Changing only those grid cells back reproduced the earlier result.

The scanner is at
`/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/torn-rock/src/depth.py`.
Keep the original flags. For a new deep group on a multilevel street, compare
the first drawn and solid contacts on the same rays in both cities. Test a
real removed slab and the unchanged deck below the belvedere as controls.
The captured geometry, ray positions and comparison are in
[/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/city-access-r25/ring-causes/final-5f1b531d/RESULT.md](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/city-access-r25/ring-causes/final-5f1b531d/RESULT.md).

## Compare all paths before accepting a pocket behind furniture

On 29/12/2026 the west pond bench change exposed a gap in
`/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/bench-tree-pair/ground-proof/causes.py`.
Its neighbour check can miss a cut through route when every neighbour was also lost.
A synthetic wall with its gap blocked grew a 3.7 m walk to 12.6 m with no warning.
The separate review of all pairs of 2,977 shared locations found no actual
disconnect in the current tiles. The largest detour there was 0.86 m.
Before using that checker on another city, incorporate the independent
pair check and the blocked-gap case from
`/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/bench-tree-pair/ground-proof-review.md`.
Flag any disconnected pair and report the largest detours explicitly.

## Rock survey can change a distant score after an unrelated mesh edit

On 29/12/2026, moving bench 09-B1-1 changed two rock scores even though the
camera rays and their first faces matched r18. Four intersections had a front
and a back at equal single-precision distance. The traversal order in
`/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/torn-rock/src/rays.c`
decides the result. See the controlled comparisons in
`/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/bench-river-mark/rock-comparison/`.
For a future scanner, compare tied hits at higher precision and define an
order independent of the tree. Recheck the sealed baseline and use a real
changed face as a negative control. Keep the original raw verdicts.

## Splitting a seating pad can delete upright faces on its boundary

On 29/12/2026 the west pond trial exposed missing stone courses after a
cut through an upright face. The shared helper is
`/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/r12/places-r15/grade_pads.py`.
Also, two simultaneous `Rays` instances in the local comparison can both
use the most recently built tree. The corrected trial in
`/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/bench-tree-pair/prep/`
keeps the faces, uses one tree at a time and rejects the broken output.
Before future grading, port the split correction and its negative control
to a new version of the shared helper. Give each ray index its own storage
or reject a stale instance. Preserve the programs pinned by previous seals.

## A signal before the first exit-trap command can interrupt installer cleanup

The 29/12/2026 review of `2b740439` found a smaller, earlier window in
`install.sh`. A signal injected before the first command in `finish` can still
skip lock, file and terminal cleanup. The case after status capture is fixed.
The reviewer reproduced the earlier window using copied shell functions in
Dash, Bash in POSIX mode and BusyBox sh. Frequency on real terminals is unknown.

Exercise normal, failed and interrupted exits before the first command. Check
whether masking repeated signals in `interrupted` and on deferred exits avoids
re-entry. Preserve the first code, keep other installers' locks untouched and
keep the single warning when an owned lock really cannot be removed.

## A wall-gap survey misses the owner's marked openings

On 29/12/2026 while checking the r18 garden survey, the private detector in
`/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/r12/gaps/`
found only one weak match in six r14 marks at the original camera. None
survived at the planned survey resolution. The proposed search windows also
miss the wall itself. See `b-1/marks-r14.txt` in that directory.

Before using a city-wide count, check foreground depth and material selection
in `openings.py`, compare both model tiers and correct the bounds in `survey.py`.
Verify all six marked exposures independently, the repaired edge on r18
and a second viewpoint withheld from calibration. Preserve the failed run.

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
  it prints (`pair scores` lines in `banner-evidence.txt`) and calibrate the 4K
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

## RC-09 switch follow-up for walks 41 and 59 and the R4 release references

Found on 2026-12-21 during the R4 switch at `56e3007`, independent review
`fefe610a` and native verification `484fed06`.

- **Walk 41.** In `tools/walk_rock_banners.sh` a single change between frames
  two and three gives four moving pairs out of six. That is also the exact
  passing margin on the resumed right fall in saved run `bL5VkE` and the
  R4 run `ydWYOn`. Add a one-step control to `tools/test_walk_rock_banners.py`
  and measure more motion phases before changing the vote. Check a camera
  shift over two rows, where the crop shortens to stay above Pause. Keep
  Pause and Reduce Motion still and check direction separately in video.
- **Release references.** `tools/city_layout_rc09.py` expects 225,806 measured
  cells for the original release. R4 has 225,527. Keep the old control and
  select the floor profile by release before using the refit tool on R4.
  The sealed R4 city README still lists the old heights and inventory, and
  `evidence/canal-check.log` records the old checker's rejection. Refresh the
  producer documentation and check log at the next seal. Preserve the pins
  on the reviewed release.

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
  `crates/aetherfall/src/home/art/water.rs` (`DESKTOP_DEVICE` and its comment).
- **Found:** 21/12/2026, integration gate `b1fe67c578e64ad79f16738a10a78407` (after the
  city-flow-harden-shader-test review).
- **Suggested fix:** Nothing to fix in the game today: it targets desktop only. Revisit when
  a Bevy upgrade fixes that line (then add a WebGL variant to the shader test, with the
  `AVAILABLE_STORAGE_BUFFER_BINDINGS__GE_3` flag absent) or if the game ever targets WebGL.
  Report the line upstream if no fix has landed by the next Bevy upgrade.
- **Owner:** Agent 2 (the revisit).

## Bevy 0.20.1: `MULTI_DRAW_INDIRECT_COUNT` is off to keep still pictures still

- **What:** With the feature, GPU threads race for each batch's place in the draw list
  (`atomicAdd`), so at equal depth another surface can win although nothing moved. The game
  disables it, which keeps empty draws in the list and makes wgpu validate every indirect draw.
  Instances within one draw still take their places by `atomicAdd`
  (`mesh_preprocess.wesl:364-377`), so a tie between two instances of one mesh can still flip.
- **Where:** `render_settings` in `crates/aetherfall/src/main.rs`;
  `bevy_pbr-0.20.1/src/render/build_indirect_params.wesl:98-118`.
- **Found:** 22/12/2026, walk 34, task `walk34-draw-order`.
- **Suggested fix:** Try the feature again after a Bevy upgrade. First repeat the probe of
  commit `c41e68d` (`draw_order_probe.rs`, 1,024 pairs of coplanar quads in different meshes,
  200 still frames): with the feature 199 of 199 later frames differed from the first, without
  it none (job `34e0949a`). Keep the feature on only if no pair changes. The paused
  `home-pause` view of walk 34 is a regression check, not a proof: it flips only in some runs.
- **Owner:** Agent 4.

## Bevy 0.20.1: the glTF loader nests queued loads on one stack

- **What:** The loader waits for a file's images in `IoTaskPool::scope`, and the waiting thread runs
  any other queued IO task on the same stack: the next glTF, and so on. With one or two IO threads
  the city overflowed the default 2 MiB and the game aborted while loading. The game now makes the
  IO pool itself, with a stack for every load it can queue (`IO_STACK_BYTES`).
- **Where:** `prepare_task_pools` in `crates/aetherfall/src/main.rs`;
  `bevy_gltf-0.20.1/src/loader/mod.rs:646`, `bevy_tasks-0.20.1/src/task_pool.rs:519`.
- **Keep in step:** `GLTF_LOADS_AT_ONCE` is counted by hand from city release `2c4e6706-r9`: 1,514
  loads (counted 25/12/2026). The margin covers four times as many. Count again when a release
  brings many more.
- **Open files:** every waiting load keeps its file open, at most 430 with `2c4e6706-r8b`
  (not measured with `2c4e6706-r9`, which has many more). macOS
  starts a program with a soft limit of 256, so the game raises it to 4,096 (`open_files` in
  `main.rs`).
- **Not covered:** on Linux `prepare_windows` (`bevy_render-0.20.1/src/view/window/mod.rs:298`) also
  waits in `IoTaskPool::scope` when the window's surface times out. The thread that prepares the
  window then runs queued loads on its own 2 MiB. Not seen yet; found by reading the code.
- **Not covered, memory:** a nested load holds its file's bytes about three times until it ends. For
  the 156 city files that can nest (843 MiB) that is up to about 2.5 GiB for a moment, 1.7 GiB of it
  the two extra copies. Calculated, not measured.
- **macOS:** an earlier version showed the new city on an Apple M5 Max (18 cores, macOS 27.2.1) on
  22/12/2026. Not proven there: this raise of the limit, and which gardens stood. With 256 open files the
  old build shows the old gardens on 8, 10 and all threads, and no city on 4 (Linux, 23/12/2026). Bevy
  gives out 128 file permits there (512 on Linux); a load past them waits 500 ms, then opens its file
  without one. Walk `tools/walk_few_threads.sh` runs on Linux only.
- **Found:** 23/12/2026, task `few-threads-crash`.
- **Suggested fix:** Drop the cure when Bevy's loader awaits its images instead of blocking, or its
  scope runs only its own tasks. Walk `tools/walk_few_threads.sh` must pass without the cure first.
- **Owner:** Agent 4.

## RC-11 routes: 18 bindings (10 distinct keys) and 11 walks still need floor data or geometry

- **What:** After the gardens round, 54 of the 72 bindings land (42 of 52 distinct keys). The
  other 18 bindings (10 distinct keys) and 11 of the 42 walks (2-7, 20, 34, 35, 40, 42) break
  on 7 first cells: five floor-data gaps (61684, 100206, 104166, 152363, 662356: paving at the
  street height that `heights.bin` misses) and two with no support (458377 for walk 34, 547555
  for walks 35 and 40). `geometry-fixes.json` lists 50 cells on the failing chains: 48
  floor-data gaps (46 `street-slopes-and-retaining-edges` Warm paving, 593717 Sandstone
  courses, 662356 `portico-and-approach` Lift | Paving), each with the cm to add, and the 2
  no-support cells; 0 no floor, 0 headroom. All 48 gaps equal 3d_assets' r3 floor changes
  (`release-2c4e6706-r3/evidence/rc11-cells.json` `changes`) to the cm, and 3d_assets
  regraded r3's geometry at both no-support cells (`regrade.log`).
- **Where:** `geometry-fixes.json` and `report.json` `bindings.first_breaks` in
  `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/city-routes-rc11-gardens-2c4e6706/`.
- **Found:** 21/12/2026, task `city-routes-rc11-r2`; updated by `city-routes-rc11-gardens`.
- **Fix:** Add the 48 gaps to the floor (r3's "final floor and pins"); Agent 4 runs the
  continuity survey on r3; then rerun `tools/rebuild_city_routes.py` on r3. This round stays
  on the 2c4e6706 inputs and never uses a gap as floor.
- **Owner:** 3d_assets (floor and geometry); Agent 4 (continuity on r3); Agent 2 reruns.

## RC-11 routes: RC-17 garden beds applied; limits of the bed exclusion

- **What:** `--garden-cells` takes 3d_assets' bed list
  (`/home/bemcho/.local/share/aetherfall/release-2c4e6706-r3/evidence/garden-cells.json`,
  sha256 `3f4ec795…`, 14 beds, 470 cells; r3's `heights.bin` is byte-identical to
  2c4e6706's, sha256 `ff129580…`). Garden cells are off the walkable floor, never missing
  floor, never patched. 9 links touched a bed: 8 retired (E15..22 S272), 1 rerouted
  (642735), 0 failing. Bindings 602460 and 665495 (walks 38 and 41) land on the railed ramp
  S274 E13..23, at least 0.94 m from the rails, off the pedestal 642724. The E23 S272 ramp
  stays withdrawn (`WITHDRAWN_RAMPS`). Limits: (1) exclusion is by cell centre: leaf node
  642735 (E23 S272), which no binding, approach or route uses, stands 0.06 m from bed
  east-north (x 22.94), so a 0.35 m capsule reaches 0.29 m over its rim. (2) 3d_assets' `via`
  passes 21 of 22 steps; E29 S272 to S271 fails because E29 S271 has no floor on 2c4e6706, so
  the chain turns at E24 S273 instead. (3) The railing is every `south-flights/Houses |
  Bronze` face; no other part's railing is measured.
- **Where:** `report.json` `gardens` and `south_flights` in
  `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/city-routes-rc11-gardens-2c4e6706/`;
  renders in its `renders/`.
- **Found:** 21/12/2026, task `city-routes-rc11-gardens` (replaces the withdrawn-ramp entry
  of `city-routes-rc11-r2`).
- **Fix:** Retire leaf nodes within a capsule radius of a bed, or add the rim cells to
  `exclude_keys`; rerun with one command and the new file (`--garden-cells FILE`).
- **Owner:** 3d_assets (bed list); Agent 2 (tool).

## RC-11 routes: the continuity tools compare steps in float

- **What:** `resolve_city_street_layers.legal` and `rebuild_city_streets.eligible`, `grade` and
  `blocked` test `|dY| <= 0.36 m` on float32-derived heights, so a 36 cm step (146 to 182 cm
  on `heights.bin`) reads 0.36000061 m and is refused for "rise" and never surveyed for
  support. Both south-flights incline heads (644664-644665 and 644705-644706) failed this
  way. `check_city_full_release.safe_step` is correct (whole cm). The route tool re-derives
  each such pair on the detail tier in whole cm and lists it in `support_overrides`: 832
  supported, 53 refused (support gap or grade span). Limits: the distance tier is not
  re-swept, and whole-cm rounding admits up to about 1 cm more rise than 0.1 mm would.
- **Where:** `tools/resolve_city_street_layers.py` `legal`; `tools/rebuild_city_streets.py`
  `eligible`, `grade`, `blocked`; `report.json` `support_overrides`.
- **Found:** 21/12/2026, task `city-routes-rc11-gardens` (replaces the incline-heads entry).
- **Fix:** Agent 4 compares steps in whole cm in the continuity tools; the overrides then
  become ordinary support and the list empties.
- **Owner:** Agent 4.

## RC-11 street tools: the stairs and approaches products are not pinned

- **What:** The stairs and approaches products are equal for every release, but no digest pins
  them. Each later stage accepts any folder that agrees with its own `SHA256SUMS` and parents.
- **Where:** `tools/rebuild_city_stairs.py`, `tools/rebuild_city_approaches.py` and the stages
  that read them.
- **Found:** 22/12/2026, independent review of task `city-streets-chain-agnostic`; left over by
  task `city-street-floor-decisions`.
- **Fix:** Pin the two reference digests, or record each tool's SHA-256 as the network stage does.
- **Owner:** Agent 4.

## RC-11 routes: the rebuild reads one garden bed list, not the R4c zone list

- **What:** The street survey takes several garden lists and both forms (`tools/city_gardens.py`).
  `tools/rebuild_city_routes.py` takes one `--garden-cells` file through `load_gardens`, which
  refuses the zone list of `release-2c4e6706-r4c/evidence/garden-cells.json` with a bare
  `KeyError: 'grid'`. With a release from R4c on, its 6,594 bed cells are only floorless to the
  routes rebuild, so it can list them as missing floor.
- **Where:** `tools/rebuild_city_routes.py` `main`, `floored_cells`, `geometry_fixes`;
  `tools/city_gardens.py` `garden_mask`.
- **Found:** 22/12/2026, task `city-street-floor-decisions`.
- **Fix:** Let the routes tool take `garden_mask` of every list for its excluded cells, keeping the
  bed list for `retire` and `via`; or have 3d_assets issue one bed list of all garden cells.
- **Owner:** Agent 2.

## RC-11 street survey: the lift passage needs a second floor layer before anyone can walk it

- **What:** `concourse-and-lower-passage/Lift | Paving` has 280 cells in two slabs: 58 at -25 cm
  (S 292 to S 301, running into the hill) and 222 at -69.8 m (S 308 to S 341). `heights.bin` holds one height per cell, so
  the survey takes the paving only where no `island/` face lies above it: 17 cells at the mouth,
  9 of them floor. Under the hill and under upper streets the passage has no floor, so no street
  or route goes into it.
- **Where:** `tools/rebuild_city_streets.py` `covered_passage`; the `heights.bin` format and
  every tool that reads it.
- **Found:** 22/12/2026, task `city-street-floor-decisions`.
- **Fix:** Give the floor a second layer (or a separate passage grid) with its own links to the
  mouth, then drop the rule that keeps the paving out under the island. Route 42 ("Concourse and
  lower passage") runs into the hill from S 296, where there is no floor: it must not start before.
- **Also:** 7 links between the mouth and the lift deck are refused, because the two pavings meet
  with a hairline of up to 0.02 mm. No cell is cut off. When the model is next edited there, let the
  slab overlap the deck by a millimetre. Do not loosen the tool.
- **Owner:** DF-orc-1, with 3d_assets for the floor.

## City street tools: a hand-edited network still passes

- **What:** A network edited by hand passes the layers tool when its tool digest is kept and its sums
  are redone; a continuity edited the same way passes the routes tool (for example an emptied covered
  list). Only stale bindings, candidate coverage and added cells are derived again.
- **Found:** 22/12/2026, review of `b69792b`; left open by task `city-protected-windows-r6`.
- **Fix:** Derive the network's links again in the layers tool (a second survey, about 3 minutes), or
  state that the output folders are trusted.
- **Owner:** Agent 4; the routes tool with Agent 2.

## City street tools: open points of the protected windows review

- **What:** Review of `89cd053`, 22/12/2026, passed with these left:
  1. A city that repaints paving and also drops those cells from its own `heights.bin` passes every
     tool. r6 does not: its floor is the reviewed `2f2b9d76`. Until fixed, compare that digest by hand.
  2. `tool_digest` covers `check_city_full_release.py` and `check_city_buildings.py`, so every new
     release pin makes finished networks and continuities "old" although the survey is the same.
  3. The routes tool accepts a continuity made by an older `resolve_city_street_layers.py`: the record
     holds only the network's digest.
  4. No test fails when only the first protected window is checked, when the calls of
     `require_survey_record` or of the floor check in the layers tool's `main` are removed, or when
     `covered_passage` takes the paving's lowest corner.
  5. A failed write of the `--floor-differences` file hides the refusal and its counts, and the option
     is ignored without `--city`.
  6. `resolve_city_street_layers.py:213` repeats `TIER_TOLERANCE` as `.05`; the `near_floor` docstring
     says "first such cell" and means any.
- **Found:** 22/12/2026, task `city-protected-windows-r6`; details in the review report of that task.
- **Fix:** Take the reviewed floor's digest as an input, move the release pins out of the modules the
  survey imports, record the layers tool's digest, add the tests, raise the refusal in any case.
- **Owner:** Agent 4.

## RC-11 routes: 838 floor mismatches are reconciled by a private floor patch, not built

- **What:** A paving face no higher than a safe step above `heights.bin` is a walkable top the
  sampled floor misses (lead decision 3f16dd36). 838 floored cells are floor mismatches; 28
  are link ends (the `west-stairs` Travertine and the `portico-and-approach/Lift | Paving`
  deck). Only paving tops are used (paving, travertine, limestone, sandstone, canal | floor,
  compass pavement, teal slate, grout); 144 non-paving tops (Bronze 83, Brass 12, canopies,
  planting) are listed as `needs_review` and never used as floor or cover. Heights compare
  in whole cm. 63 cells have real overhead cover, none on a link: 62 in the `weigh-house` (a
  Meridian Limestone ceiling 220 cm over the patched 57.60 m Limestone floor) and 159122
  (`upper-court` Travertine at 220 cm); each is listed with its cover rows and the surface it
  stands on.
- **Where:** `floor-patch.json` (private, 838 rows, `by_material`, `needs_review`) and
  `report.json` `floor_mismatches` and `headroom.covered` in
  `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/city-routes-rc11-gardens-2c4e6706/`.
- **Found:** 21/12/2026, task `city-routes-rc11-r2`; updated by `city-routes-rc11-gardens`.
- **Fix:** 3d_assets and the owner check the patch and the review rows against the release:
  either `heights.bin` takes the walkable tops in a new floor, or the tool keeps patching.
- **Owner:** 3d_assets with the owner; Agent 2 for the tool.

## RC-11 routes: headroom probes only cell centres (round 1 limitation 6)

- **What:** A cover is any face in (Y+0.02, Y+2.20] above a cell centre (`H` from
  `audit_city_bank_sections`). The lateral study used a 12 m, five-probe survey per pair. No
  body or shoulder sweep is made.
- **Where:** `tools/rebuild_city_routes.py` `probe`, `floored_cells`.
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
  fix text prints the floored neighbours as a Python dict. (The kept proof is now derived from
  the input and published trees, and `readback` re-derives the changed rows.)
- **Where:** `tools/rebuild_city_routes.py`, `fix_words`.
- **Found:** 21/12/2026, RC-11 round 1 review (NIT 3, NIT 4); still partly true after round 2.
- **Fix:** Rename, and format the neighbours as "north 6.96 m, east 7.12 m".
- **Owner:** Agent 2.

## RC-11 routes: 4 links outside the walkable region keep their legacy rows

- **What:** A link is regraded only when both ends lie in main_stair's walkable region. 4 links
  stay "off floor" with their legacy rows: 146081 and 146082 (E-191..-190 S-232), 150025
  (E-187 S-228) and 450732 (E95 S77). None is the first break of a binding. (The RC-17 row
  S272 E15-E23 is retired or rerouted by the gardens round.)
- **Where:** `report.json` `edges.failed["off floor"]` and `regrades`.
- **Found:** 21/12/2026, task `city-routes-rc11-r2` fix round 1; updated by
  `city-routes-rc11-gardens`.
- **Fix:** Check the four links against the release and retire or rejoin them.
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
  floorless site it takes the median floor within the radius. At 478319 (E102 S105, at the
  foot of a 10 m retaining wall between the 19.08 m side-stairs terrace and the 8.88 m island
  paving; the cell straddles the wall face) the cut removes the terrace and shows paving
  under it. The oblique view shows the wall, with paving running up to the post at its foot,
  so part of the cell may be walkable; no binding needs it now.
- **Where:** `render_city_route_site.py` `CUT`, `site_height`;
  `renders/spot-478319-top.png` in the r2 output folder.
- **Found:** 21/12/2026, task `city-routes-rc11-r2`.
- **Fix:** Add a side section view, or shade the top view by height so cut-away levels show.
- **Owner:** Agent 2.

## Home weather: the walk's picture bars are first guesses (FX-06)

- **Decided (owner, 22/12/2026):** Clouds is Off for new players, and their sky is today's sky.
  With Clouds Low or High the days are brighter: `DAY_SUN_SHARE` 2.0 and `DAY_AMBIENT_SHARE` 3.0,
  where the owner's study has 1.0 each.
- **As a fact:** only full night is as studied. The start card (tick 1) has a sun share of 0.112
  and an ambient share of 0.394 (0.095 and 0.361 at 1.0), F4's dawn 1.04 and 1.68 (0.54 and 0.68).
  The two shares multiply in the bank, whose ambient term is `(0.64 + 0.58 * sun) * ambient`
  (`home_weather.wesl`): in full sun it is 4.4 times the study's, not 3.
- **What:** The walk's picture bars are still the first guesses. Job
  26f79a8c9f684506b37190410900589d (`df4dbc0`) measured High against Off at 16.17
  (`WEATHER_SHOWS_MEAN_MIN` 0.5) and High against Low at 0.37 (`HIGH_LOW_MEAN_MIN` 0.2), both on
  the start card's cloud regions. The walk now compares the day pictures in their sky and cloud
  boxes, where nothing has been read.
- **Where:** `tools/walk_home_weather.sh`.
- **Found:** 21/12/2026, task `fx06-home-weather`.
- **`day-low` angle:** the game drops the drag motion that shares a frame with the button's press
  or release, so every drag of the walk holds 0.2 s at both ends. Without the holds two kept
  Clouds Off `day-low` pictures shared 0.19 of their city detail; no pair taken with them has been
  read yet, and a frame longer than 0.2 s can still cost a motion (0.46 degrees). The walk's 0.5
  bar cannot tell such a shift, or HDR, from clouds: `day-high`'s first drawn frame in its log is
  what shows the march drew. Since 22/12/2026 the walk also fails a `day-edge` or `plume` taken
  from another camera than `day-off`'s (`SAME_DAY_CAMERA_MIN` 0.4). No such pair of the game has
  been read: confirm the bar from the first walk's `city detail shared` lines.
- **Suggested fix:** Raise the bars from a run's printed differences.
- **Owner:** Agent 2.

## Home weather: split `weather.rs` (FX-06 follow-up)

- **What:** `crates/aetherfall/src/home/art/weather.rs` is about 2,770 lines and mixes three
  things: the main world (about 800 lines), the render world (about 680) and test-only code
  (about 1,250, of which the shader mirror is about 230).
- **Where:** `crates/aetherfall/src/home/art/weather.rs`.
- **Found:** 21/12/2026, task `fx06-home-weather`, review 2 (finding N-j). Not split in round 4:
  the new files lie outside the task's receipt.
- **Suggested fix:** Move the render world to `weather/render.rs`, the `#[cfg(test)]` shader
  mirror to `weather/mirror.rs` and the tests to `weather/tests.rs`, with no change in
  behaviour, under a widened scope.
- **Owner:** Agent 2.

## Home weather: known limits after review round 2 (FX-06)

- **N1, the whole frame is recoloured:** where live Home renders to `Hdr`, the tonemapping pass
  also tonemaps the untonemapped `SkyMaterial` (`table_clouds.wgsl`). In today's light only the
  weather brings `Hdr`, under SMAA and TAA alike, so Clouds Low or High, and F6, shift the sky's
  colours too, not only add clouds. With the golden light in Home on, the frame is `Hdr` already.
  This was the lead's option A. Show it to the owner in the before/after pictures; if rejected,
  composite before tonemapping in the LDR path instead.
- **N11, a blink on toggles:** each `Hdr` toggle (the Clouds row, F6, F3) re-specialises every
  mesh pipeline, which compiles asynchronously, so a few frames may draw nothing. The walk's
  1 s sleeps hide it. The pipelines stay in Bevy's `PipelineCache` after leaving Home.
- **N12, the GPU share includes HDR:** `gpu-off` has no `Hdr`, so the measured weather cost is
  the march plus the HDR target and its tonemapping pass. That is the real cost of option A under
  SMAA with the golden light off, which is what the plain runs store. Under TAA the picture has
  16 bits without the clouds too, so there they add no larger target. Under the golden
  light (`gpu-off-golden` has `Hdr` already) the cost is without both. `tools/speed/clouds.sh`
  reports costs, only with the card claimed for it. The claim does not keep another lane's job or
  another program off the card, so rerun a surprising number before you believe it.
- **N14, the study's sun:** Home has a sun (`PreviewSun`, high and white in live Home, gold at
  30 degrees in the Rock City look, 12 degrees at dawn). The weather keeps the study's low
  dusk sun (about 10 degrees, `SUN` in `home_weather.wesl`), because its colours and the
  sunset sky are tuned to it, so cloud light and Table light can disagree, and more with the golden
  light on, whose lights in live Home the weather does not follow either. Fix: read `PreviewSun`'s direction into the
  uniform and retune the colours against each Home look, with a look review.
- **Layer order from above:** the march composites the layers back to front as bank, mist,
  ring, shell. Seen from above the bank top, mist above the bank lies in front of the bank but
  is composited behind it. It is soft and thin there; check the opening pictures.
- **Distances are measured from the scene:** each layer's fades and colour ramps count from
  where the ray goes below its ceiling (bank 45 m, mist 285 m, ring 395 m), so the study's
  cameras keep the study's distances and colours exactly. At the opening the bank shows around
  the island and past the far edge. It is only 140-400 m past its entry there, so its aerial mix
  is 0 and its warm factor stays at the floor (0.055) except near the frame's top: expect
  slate-blue billows with little warm light, unlike the study's distant warm tops. That walk drew
  that, and the supervisor judged it from above as matching the study. The mist is
  marched but hidden: over the deck its window starts only 0-20 m before the surface, and over
  the void it lies behind the opaque bank. The ring shows faintly in the top corners (review 2,
  N-b). The `shader_mirror` tests check the reach for the opening, 2,400 m and the walkway,
  which is not the same as visibility.
- **Judge the colours in daylight:** `opening`, `opening-later`, `held-a` and `held-b` are taken at
  night light (the start card holds tick 1, daylight 164 per mille). Use the tour's `pan`, `orbit`,
  `orbit-back` and `low`, and rock's `original` and `low`. The warm tops show only on view rays
  less than about 20 degrees down, which is what the `low` pictures look along.
- **Region guard fades:** the bank, ring and shell fade over the last 10% of their clear centre
  instead of dropping, and the fade is logged once a visit. At the opening the shell is out and
  the ring is in; at 2,400 m both are out.
- **Orthographic cameras** get per-pixel ray origins, but the weather rides only the
  perspective Home camera (the depth prepass is the sky's), so that path is untested.
- **The `low` pictures** of tour and rock are kept from jobs `1aee40b5` and `a2d2799c`, taken before
  the tile filter. A march that draws nothing in `rock` would still pass the walk (its
  first-frame line is logged whatever is drawn, and the city alone passes the F4 and view
  limits), so open its pictures. The 0.5 bar between the day runs is still the stills' first
  guess (walk `d5c0d48` read 20.47 at the opening and 8.92 at the low view).
- **Owner:** Agent 2.

## Home weather: the clouds' cost with the tile filter is not known

- **What and how it shows:** Before the tile filter a walk read High at 1.21 and 1.48 ms over Off
  (walks `c84c0a9` and `d5c0d48`, 1280x720, no clock of the card, so neither is proven). The
  composite now loads about 12.5 texels a pixel with clouds (it loaded 8), about 20.5 with clouds
  and steam. Ultra marches at half the window since task `ultra-clouds-speed` and loads as many; a
  pixel that looks through clear air alone loads none. `tools/speed/clouds.sh` reports the cost at 2560x1440
  and judges none (owner, 22/12/2026); no speed is measured until the owner says so. The card's
  clock follows the load, so its lines may all end in `estimate`.
- **Where:** `gather` and `one_tile` in `assets/shaders/home_weather_upsample.wesl`; the
  `home-weather: cost` lines of `tools/speed/clouds.sh`.
- **Found:** 22/12/2026, task `fx06-clouds-smooth`.
- **Suggested fix:** Read a measurement first. If its lines are estimates for the clock, the lead fixes
  the card's clock for a quiet window (`nvidia-smi -lgc`, needs root). If the cost matters on the
  owner's list, cut loads before touching the filter (beside the clouds the steam's four depths
  repeat ones the clouds read).

## Home weather: Clouds Low marches at High's resolution while the steam is High

- **What and how it shows:** The pass takes the finer divisor of what the clouds and the steam
  ask for, and Workshop steam is High by default. So a player with Clouds Low marches the clouds
  at half resolution, not a quarter, with Low's step counts. `tools/speed/clouds.sh` times every
  run with the steam High, so its Low cost is this one; nothing times Low at a quarter.
- **Where:** `HomeWeather::downscale` in `crates/aetherfall/src/home/art/weather.rs`;
  `clouds_settings` in `tools/speed/clouds.sh`.
- **Found:** 22/12/2026, task `fx06-clouds-smooth`.
- **Suggested fix:** Read the measured Low lines. If they are too dear, either accept it as the
  owner's call or march the two at their own resolutions.

## Home weather: what the smooth-clouds walk and study do not prove

- **The woven-dots bar** (0.25) has read no smooth picture of the game, only the old clouds, Off
  and the study's offline pictures. It sees the march's own columns and rows only: the same jagged
  picture moved one pixel passes. The speckle number beside it is printed, not judged, and on
  `day-low` the sky's own detail reads as high as the old jagged clouds.
- **Ripples and stripes that may stay:** the study's level view of the bank, seen edge-on, keeps
  faint horizontal ripples after the filter that its converged march does not have
  (`level-1440-tile2.png` in the study's folder). On a surface seen at a low angle the depth
  weights also thin out the tile's outer rows: 5 degrees down on a flat one the outer rows' starts
  get 43 % at High and 35 % at Low (2560x1440), 35 % and 23 % at 1280x720 (review 1's arithmetic).
  Look for stripes in the `day-low` pictures.
- **The plume framing** of the walk's `plume` pictures is arithmetic; no picture was taken. In
  `day-off` and `day-high` it follows a turn back from the low view, which lands where the turn
  began only if no frame outlasts a drag's 0.2 s hold. The walk compares the plume pictures' camera
  with `day-off`'s, which does not show that `day-off`'s own framing is right.
- **A toggle beside the steam blinks:** the march has other pipelines when clouds and steam show
  together, and they compile in the background. Until both are ready the pass draws nothing, so
  there is no steam for those frames, then it returns. In live Home a toggle
  did this before too (`Hdr` changes the target's format); in Rock City it is new. The pipelines
  are cached, so it should happen once a session for each kind. Read from the code.
- **Where:** `tools/walk_home_weather.sh`; `SteamTexels` and `draw_home_weather` in
  `crates/aetherfall/src/home/art/weather.rs`.
- **Found:** 22/12/2026, task `fx06-clouds-smooth`.

## Walks: a right-drag turns 0.008 rad a walk pixel, not 0.004

- **What and how it shows:** The walk's display gives two device counts a pixel, at gt_camera's
  0.004 rad each (`tools/walk_home_steam.sh`; the steam vents projected into the weather walk's
  low view match its picture at 0.008 only). Comments and camera arithmetic in other walks take
  0.004, so their stated angles and eye places are wrong by half.
- **Where:** `tools/walk_city_visit.sh`, `tools/walk_home_new_city.sh`, `tools/walk_city_stone.sh`.
- **Found:** 22/12/2026, task `fx06-clouds-smooth`.
- **Suggested fix:** Check each against a kept picture and correct the arithmetic; the drags
  themselves stay, since their pictures were judged as taken.

## Home gardens (veg-01 stage 2): follow-ups before the default flips

- **Found** while building `home/art/gardens.rs` on 22/12/2026 (task `veg-01-home-gardens`,
  stage 2). The gardens are wired, Off by default, and nothing has run on a GPU yet.
- **GPU cost:** reported, not judged (owner, 22/12/2026). `tools/speed/gardens.sh` prints what Low
  and High cost over Off at 2560x1440 (gpu_ms and graphics memory, High also under the golden
  light). It runs only when the owner says so. Split the cost per pass with GPU-02. The Gardens
  default stays Off until the owner has decided from those numbers.
- **First GPU pictures must show:** live Home (not `--rock-city`) with the sky open and Gardens
  High, inside a crossfade band. Look for clear-colour holes, and for speckle on swaying plants:
  Bevy does not mark positions `@invariant`, so equal depth in the prepass and the main pass is
  not guaranteed. Also launch once without `AETHERFALL_CITY_DIR`.
- **The prepass dither runs for every plant** (review 2, N3): every range has a faded end, so
  Bevy sets the dither bit at any distance. Measure the prepass in the budget walk, and correct
  the "crossfading" wording in `wind.rs`.
- **Walker contact:** `wind.rs` keeps `contact_gain` at 0 and the bodies far away; feed the
  resident and dog positions and headings once the walker hold lifts.
- **Weak check:** `plants_are_decoration_without_picking_or_colliders...` in `gardens/tests.rs`
  reads component names, which Bevy fills only with its `debug` feature; without it the
  collider assertion holds trivially.
- **Fixed 720 px thresholds:** `gardens/tiers.rs` computes the distance ranges for a 720 px high
  view, so at 2160 px the detail switch is at 252 px and the cull at 12 px; rounding up to size
  classes also moves them to 59 to 84 px and 2.8 to 4 px, so High draws more detail triangles
  than the study's `budget.json` estimates. Fix: derive the ranges from the viewport height, or
  state the 720 px rule in the budget (measure first).
- **Copied test helpers:** `gardens/shader_check.rs` is the third copy of the naga harness,
  `gardens/tests.rs` copies `open_the_game_tab`, `screen_texts_around`, `collect_texts` and
  `has_text` from `weather.rs`, and `gardens/swap_tests.rs` `logged_by` repeats the one in
  `home/driver.rs`. Fix: one shared test module for each.
- **One-frame spawn:** `plant_the_gardens` spawns every plant in one frame, on the first planting
  and on every return from battle. A hitch is a speed figure: no walk traces frames for it, and
  `tools/speed/gardens.sh` traces no return from battle. Trace one there when the owner asks for
  speed, and spread the spawn over frames if it shows.
- **A minimised window may count quiet time** (22/12/2026, review 2) while it draws nothing
  (untested).
- **The speed suite leaves Ultra out** (22/12/2026): `tools/speed/gardens.sh` times Off, Low and
  High, not Ultra, the default. Add the run when the owner asks for speed.
- **`tools/speed/gardens.sh` has never met the game** (22/12/2026): run it on the owner's word. The
  gardens walk passed with the game in jobs 1873add2 and 9bf75b45 (23/12/2026, release r8b).
- **The gardens walk's waits:** its still pictures wait with the walker's `settle:` step, which times
  out if anything in them still moves under Reduce Motion. On a shared card a camera move may take
  longer to show than the 0.5 s between two captures of `settle:`, so a wait goes first (1 s, and
  2 s at 2560x1440). They held in both jobs. If a still shows the view from before a move, lengthen
  its wait.
- **Distance subtractions are not applied** (22/12/2026): `gardens/swap.rs` applies
  `subtractions.detail` at every quality.
- **Stone materials keep the replacements' maps after Gardens Off** (22/12/2026, stage 3):
  `home/art/stone.rs` caches one `StoneMaterial` per plain source and drops it only on the next
  change of the stone's look, so the replacement modules' textures stay loaded until then. City
  stone is on by default since `ea504935`, so this meets every player who switches Gardens off.
  Fix in `stone.rs`: drop a cached material when its source asset goes.
- **`digest_tests` in `city.rs` repeats `streaming_app`** (22/12/2026): move the test into
  `city/tests.rs`.
- **Owner:** Agent 2.

## The steam share a thin thing gets is only its way through the vents' bounds

- **Found** 22/12/2026 in FX-07, from the walk's pictures.
- **Where:** `steam_share` in `assets/shaders/home_weather.wesl`, which `steam_pick` in
  `assets/shaders/home_weather_upsample.wesl` reads for a pixel nearer than every marched texel.
- **What and how it shows:** A thing inside a vent's bound but in front of any visible steam still
  gets a faint share, and a thing deep inside a dense plume too little: the share goes by the way
  through the bound, not by the steam's opacity along it.
- **Fix:** Judge the walk's `plume` stills first; only if it shows, take the share from the
  opacity.

## The workshop steam takes no distance fog

- **Found** 22/12/2026 by the FX-07 review (finding 7).
- **Where:** `assets/shaders/home_weather.wesl`, the steam's march; the fog is in
  `crates/aetherfall/src/home/art/look.rs`.
- **Case:** the Rock City look fogs the city from 800 to 5,000 m. At 2,400 m the vats are about 38%
  fogged and their steam is not, so it stands out from them.
- **Fix:** fade the steam toward the haze colour by the same law as the look's fog.

## A third copy of the Off, Low, High Settings row

- **Found** 22/12/2026 by the FX-07 review (finding 9).
- **Where:** `crates/aetherfall/src/home/art/steam.rs` and the Clouds and Gardens rows.
- **Case:** each repeats the quality enum, the unknown-value error, the parser and the row builder,
  so a fix to one (say, to how an unknown stored value warns) misses the others.
- **Fix:** move the four into one shared module that each row names its key and texts to.

## Name chip lines: limits and test gaps

Found on 2026-12-22 by the review of `task/name-chip-rects` at `5f8898b`. The log lines
`Name chip: ...` come from `name_chip_lines` in `crates/aetherfall/src/widgets.rs`. Walk 48
meets none of these cases.

- **A moving chip leaves its old place as the newest line (N1).** Nothing is logged while a
  chip glides or the camera moves, so `atlog` right after a camera flight points at the place
  from before it. Until fixed, press L twice or sleep before `atlog`. Fix: log one line when a
  chip that was reported starts to move, without a position, so that `atlog` waits.
- **Names hidden another way keep their place (N2).** F1 hides the labels and a dialog can
  cover them, but no `hidden` line follows, so `atlog` can point at a name nobody sees. Fix:
  treat a hidden label root as lost, and name what is left in the doc comment.
- **The registration is untested (N5).** The unit tests run the system on its own. Without its
  `run_if(agent_playtest)` every test still passes and the lines appear in normal play. Fix: a
  test through the plugin's own `add`, with and without `--agent-playtest`.
- **The Python copy of the line format is not tied to Rust (N6).** `name_chip_line` in
  `tools/test_city_label_distribution.py` keeps passing if `widgets.rs` changes the format.
  Fix: assert that `widgets.rs` holds `Name chip: {name} at`.

## Render scale does not go back to 1x when graphics memory runs out

- **What and how it shows:** The saved 1.5x or 2x stays, with no Keep or Revert question, so the
  next start can fail the same way before the player reaches Settings. 2x at 2560x1440 adds about
  0.5 to 1.0 GiB of screen textures (1.3 GiB in all in live Home with Clouds High, calculated,
  not measured).
- **Where:** `crates/aetherfall/src/present.rs`. A fallback was tried in `96c9403c` and taken out
  in `2e45a02a`.
- **Found:** 22/12/2026, `gfx-05-render-scale`, reviews 1 to 3.
- **Suggested fix:** Its own slice (GFX slice 3). Do not restore `96c9403c` as it was: it
  swallowed an out-of-memory error raised while the city was still loading. The failed buffer
  stayed, `gt_stream` counted the part as loaded, and the game quit later on a wgpu validation
  error (review 3, finding 1). Pass the error on while the city is `Idle`, `Checking`, `Maps` or
  `Streaming`, and settle it in the fallback only when it is `Warming`, `Shown` or `Failed`, or
  there is no city. Test with `NewCity::awaiting()` at 2x.

## The Home camera is pressed against the Weigh House roof

- **What and how it shows:** At the Weigh House (east 15, focus from south -215 to -175, 40 m)
  the eye is so close to the roof that stone fills the picture, in city r5a and r6 alike. A 40 m
  orbit near roofs is also lifted in the middle of a sweep.
- **Where:** the eye keeps over the height map of `crates/aetherfall/src/home/cover_map.rs`;
  `roof_floor` (2 m over a roof box) holds it only until the map stands. Pictures:
  `cmp-weigh-house-from-south-*.jpg` in
  `aetherfall.worktrees/reports/r6-pictures/same-camera-1280`.
- **Found:** 22/12/2026, comparing city r5a and r6.
- **Suggested fix:** Take the same pictures with the map; delete this entry if stone no longer
  fills them.

## The weather pass grows with the render scale

- **What and how it shows:** The Home weather marches at a half or a quarter of the 3D picture,
  not of the window, so above 1x its march and composite cost about 2.25 times (1.5x) or 4 times
  (2x) as much. With High at 2x it marches one texel for each window pixel. Read from the code,
  not measured. The workshop steam uses the same pass and is High by default, and its 0.6 ms
  budget is set for 1x.
- **Where:** `low_res_size` and the `downscale` budgets in
  `crates/aetherfall/src/home/art/weather.rs`.
- **Found:** 22/12/2026, task `gfx-05-render-scale-r6`.
- **Suggested fix:** Measure `gpu_ms` in live Home at 1x and 2x first. If it is too dear, have
  the divisor follow the window: multiply it by the render scale and round up.

## Render scale 1.5x does not average the picture exactly

- **What and how it shows:** 2x is an exact average of four picture pixels. At 1.5x one linear
  sample weighs four picture pixels 9/16, 3/16, 3/16 and 1/16 where an area average would use
  4/9, 2/9, 2/9 and 1/9, so thin edges can still vary a little as the camera moves.
- **Where:** `new_image` and `shown_picture` in `crates/aetherfall/src/present.rs`.
- **Found:** 22/12/2026, `gfx-05-render-scale`.
- **Suggested fix:** Judge the `move-15x` video of `tools/walk_render_scale.sh`. Only if the
  crawl matters, draw the shown picture with a filter of its own.

## Render scale transitions and moving edges need closer checks

- **What and how it shows:** A wrong frame when the scale changes can pass between screenshots.
  The walk prints the colour difference between 1x and 2x without judging it. Its moves run
  only in live Home and are compared by eye since drags land differently on each run.
  A recording can start during the handoff from the loading cover to the city. In the 1.5x
  and 2x recordings of job `2cc5d463f77244e683485e85154fb0f0` on 27/12/2026, the camera
  audit saw the cover in the first frame and a partial transition in the second.
- **Where:** `tools/walk_render_scale.sh`, the move videos and Settings pictures.
- **Found:** 22/12/2026, `gfx-05-render-scale`, review 1.
- **Suggested fix:** Check the settled footage separately from the loading transition.
  Capture the scale change frame by frame and compare a repeatable camera move in both
  live Home and Rock City.

## The Render scale row is missing in battle-only launches

- **What and how it shows:** `--skip-menu` and scenario starts load no Home texts, so Settings
  has no Render scale row there, as it has no Clouds row. A saved scale still applies.
- **Where:** `register_scale_row` in `crates/aetherfall/src/present.rs`.
- **Found:** 22/12/2026, `gfx-05-render-scale`.
- **Suggested fix:** Take the row's texts from a file every launch loads, with the other rows.

## A refused replay ends the game without waiting for the driver

- **What and how it shows:** `refuse_to_start` ends with `std::process::exit(2)` after the city has loaded, so it
  skips the wait for running pipeline builds that `main` has since 22/12/2026. A build still inside the driver can
  then turn exit code 2 into 139. Read from the code, not seen. No save is at risk.
- **Where:** `crates/aetherfall/src/home/driver.rs`, `refuse_to_start`; only with `--home-replay` and a log whose pack
  is refused.
- **Found:** 22/12/2026, review of `finish-pipelines-at-quit`.
- **Suggested fix:** End it with `AppExit::from_code(2)`, so that it returns through `App::run`.

## TAA on the stairs

- **What and how it shows:** Two faults keep SMAA the default of "Antialiasing"; TAA stays a
  choice. Neither picture has been changed.
  - Flicker at 970 m, the held opening view: short dark bars appear, vanish and jump on the stair
    flights, where a step is about one pixel. Over 240 filmed frames at 2560x1440, 28.9 % of the
    pixels of the hall stairs, 10.5 % of the west side flights and 11.1 % of the east ones swung
    by over 20 levels under TAA, and 0.0, 0.3 and 0.2 % under SMAA. The great stair between the
    side flights does the same far less: 3.05 % of its box swung over 8 levels across the stills of
    job d5247f83, none under SMAA.
  - Too bright at 222 m: TAA swallows the thin dark risers of the main stair. Its stone was 3.69
    levels from SMAA's in job d5247f83, and against a truth picture TAA was 3.20 too bright, SMAA
    1.45. The side stairs, window bars and plants at 222 m also differ from SMAA's by up to 8
    levels (80 px tiles), but that is no fault of TAA's: pixel by pixel TAA is nearer the truth
    there than SMAA (`aetherfall.worktrees/reports/taa-memory/four-places-today.txt`).
- **Evidence:** `aetherfall.worktrees/reports/taa-todays-light`: `stairs-4s-normal-size.mp4`,
  `stairs-taa-each-second-normal-size.png`, `sheet-stairs-flicker.jpg`, `sheet-stone-truth.png`,
  `WALK-LIMITS.md`.
- **The walk meanwhile:** `tools/walk_taa.sh` tolerates these as its known stairs fault, under caps
  and only while TAA is not the default: four boxes (the three flights and the great stair), each
  capped over 8, 20 and 60 levels, the main stair's stone, and 12.5 levels a tile at 222 m.
  Outside the boxes the held view may swing 1.0 % of its pixels over 8 levels and 0.1 % over 20;
  d5247f83's stills read 0.494 % and 0.027 %. The 1.0 % was set after that job read 0.505 % with
  three boxes, against a limit of 0.5 % that came from films at 222 and 60 m. All four boxes and
  the 1.0 % are measured again before TAA may become the default.
- **Where:** `crates/aetherfall/src/graphics/antialiasing.rs`, `tools/walk_taa.sh`.
- **Found:** 22/12/2026, task `taa-todays-light`.
- **Suggested fix:**
  - Flicker: far stairs as smooth ramps (`aetherfall.worktrees/briefs/stairs-far-ramps.md`). The
    game never draws the city's far models today, so it needs that level change in code as well.
  - Too bright: cause open, agent3 looks into it
    (`aetherfall.worktrees/briefs/taa-thin-lines.md`). Sharpening does not cure it (+3.08 to
    +2.87).
  - When both are cured: measure all four boxes and the 1.0 % again, then make TAA the default,
    and the walk's known-fault part goes.

## TAA can trail the sky's islands and waterfalls

- **What and how it shows:** The sky cards take no prepass, so TAA reprojects them as if they were
  endlessly far. That is exact for the storm painting, which depends on the view direction only,
  but not for islands, waterfalls and cloud sheets, which shift by parallax when the camera moves:
  their edges can trail or soften then. Read from the code, not seen.
- **Where:** `SkyMaterial::enable_prepass` and `Parallax` in
  `crates/aetherfall/src/home/art/sky.rs`.
- **Found:** 22/12/2026, task `gfx-04-taa-r6`.
- **Suggested fix:** Judge the walk's videos at the sides of the picture. If it shows, give the
  opaque island cards a prepass; blended falls and sheets cannot write motion that way.

## TAA lags behind steam, weather clouds and canal ripples

- **What and how it shows:** Steam and weather clouds are composited into the picture before TAA
  and take the motion of whatever lies behind them; canal ripples move in the shader, and their
  motion vector is the camera's only. With a standing camera TAA gives a new frame as little as
  1.5% weight in 16 bits, which today's light now has too, against about 9% in 8 bits, held only by
  the clip to the neighbouring pixels, so soft billows and fine ripples should look calmer and a
  little late.
- **Seen:** 22/12/2026 in live Home at 1x, films of a build of a5af7795 with a standing camera
  (`aetherfall.worktrees/reports/taa-todays-light/motion/lag.txt`). Over a third of a second the
  canal's foam changed 95 % as much as under SMAA, open water 84 % and steam 88 %; the steam held
  29 % less fine detail. By eye a little softer, not late.
- **Where:** the pass order in `crates/aetherfall/src/home/art/weather.rs` (after `MainPass`,
  before `EarlyPostProcess`), `assets/shaders/city_flow.wesl`.
- **Found:** 22/12/2026, task `gfx-04-taa-r6`.
- **Suggested fix:** Judge the `steam` and `water-near` pictures and videos. No cheap fix: drawing
  the weather after TAA would leave it on the jittered depth with no TAA to steady it.

## TAA's mip bias does not follow the render scale

- **What and how it shows:** TAA sets a mip bias of -1. Above 1x textures are already chosen per
  picture pixel, so at 1.5x they are about 1.6 levels sharper than at 1x with SMAA, and at 2x two
  levels. Fine texture may shimmer or look grainy.
- **Where:** `MipBias::default` in `apply_the_difference`, `crates/aetherfall/src/graphics.rs`.
- **Found:** 22/12/2026, task `gfx-04-taa-r6`.
- **Suggested fix:** Compare `taa-1x` and `taa-15x` of `tools/walk_taa.sh`. If it shows, set the
  bias to -1 plus the base-2 logarithm of the render scale.

## Switching the antialiasing in Rock City or live Home may blank city and old trees for a moment

- **What and how it shows:** Every mesh needs another pipeline when TAA goes on or off. Bevy makes
  them in the background and skips a mesh until its own is ready, so on a cold shader cache the
  city may be missing behind the Settings dialog for a moment, in Rock City and in live Home. The
  gardens wait for their own pipelines (`gardens/warming.rs`) and show the old trees meanwhile; the
  old trees, the city, its stone and its water do not wait, so they may be missing too. F3 itself
  changes the pipelines in the same way (read from the code, not seen).
- **Seen:** 22/12/2026 in live Home, films at 30 pictures a second of a build of a5af7795
  (`aetherfall.worktrees/reports/taa-todays-light/motion`, `sheet-switch-ultra.jpg`). The first
  switch from SMAA to TAA left the whole picture, dialog included, black for about 0.07 s with
  Gardens High and 0.15 s with Ultra; the city came back in pieces and stood complete after about
  0.25 s and 0.5 s, and its colours settled over about 3 s more. Back to SMAA nothing went black;
  the old trees stood in for the gardens for about 0.5 s. How cold the shader cache was is unknown.
- **Where:** `apply_the_difference` in `crates/aetherfall/src/graphics.rs`; `show_the_root` in
  `crates/aetherfall/src/home/art/city.rs`.
- **Found:** 22/12/2026, review of `gfx-04-taa-r6`.
- **Suggested fix:** Switch the row by hand in Rock City with a cold shader cache first. If it
  shows, keep a cover up until the pipelines are quiet, as at the first picture.

## What the TAA walk and tests do not prove

- **What has run:** `tools/walk_taa.sh` once with the game, job d5247f83 (0973ab80, 22/12/2026).
  It failed. Live stone differed by 3.69 levels between SMAA and TAA (limit 1.00), the held opening
  view swung 0.574 % of its pixels (limit 0.500 %), and the orbit's still was taken 0.1 s before
  the drag's last steps showed: a turned picture, not a smear (14.63 and 45.00). The pan read 1.14
  and 4.03, over the old smear limits of 0.75 and 3.00. Sky, sand, water, sharpness and both moves
  themselves passed.
  Job d6d8645e (805760ab, 22/12/2026) passed, with four stills a move held to 2.0 and 7.0.
- **Changed since, not run with the game:** each still of a move, the settled pictures by tile, one
  colour in the moving run, a cap over 60 levels for the stairs, and wider caps over 8 and 20. All
  were tried on both jobs' kept stills and videos and on a fake game. The walk's header has the
  numbers and what the limits miss. "at-40" stands at 41 m since the camera comes as near as 5 m. The stone and
  the stairs' flicker are now the walk's known stairs fault, under caps ("TAA on the stairs"). The
  held view outside their boxes has limits of its own, which d5247f83's stills meet.
- **Still unproven:** whether four stills 0.5 s apart are enough on a slow or shared card. The walk
  draws far fewer frames a second than the owner's screen, so trails and history weights differ. It
  does not switch TAA on from the Settings row, pictures no scale of 2x, and cannot compare pixels
  between runs. The Antialiasing row's place and label are not seen at 1280x720 or 720x400 by this
  walk. The boxes for the sky's and the city's mean colour were placed on one kept picture. The new
  Rust tests of TAA's 16 bits a colour without `Hdr` and of the steam's reading of it have not run,
  nor been seen to fail; nor have the tests changed for the SMAA default.
- **Measured outside the walk:** a build of a5af7795, 22/12/2026,
  `aetherfall.worktrees/reports/taa-todays-light` (`colours/result-16bit*.txt`,
  `flicker/result-16bit.txt`). In 24 filmed frames of a still view 0.11 % of the pixels swung by
  more than 8 levels at 222 m and 0.10 % at 60 m. TAA against SMAA, the sky differed by 0.3 levels a
  channel at most at noon, dusk and night, a steam plume by 0.1 and a city box in the middle by 1.7.
- **Where:** `tools/walk_taa.sh`, the tests in `crates/aetherfall/src/present.rs`,
  `graphics.rs`, `home/art/weather.rs` and `home/art/gardens/tests.rs`;
  `graphics/antialiasing.rs`.
- **Found:** 22/12/2026, tasks `gfx-04-taa-r6` and `taa-todays-light`.
- **Suggested fix:** Run `check` and `test`, then run the walk. Judge `owner-*` first, and have
  the owner switch to TAA in Settings on their own screen. `graphics-tab` of the render scale walk
  shows the row.

## The gardens and clouds measurements have their own card arithmetic

- **What and how it shows:** `tools/speed/gardens.sh` and `tools/speed/clouds.sh` read the card log, check the
  clocks and convert to 2572 MHz by their own code. The other measurements share `tools/speed/card.py` and
  `tools/speed/cost.py`, so a fix to one can miss the others.
- **Where:** `tools/speed/gardens.sh`, from `NOMINAL_BOOST_MHZ` on; `tools/speed/clouds.sh`, `card_clock` and
  `unlike_clocks`.
- **Found:** 22/12/2026, task `walks-without-timing`.
- **Suggested fix:** Let both import `card.py` and `cost.py`, and take over there what theirs do better: every
  second of a span covered by a clock sample, and a failure for a GPU time that stands still.

## The film camera's warm-up has no time limit and logs nothing

- **What and how it shows:** A slow film looks like a dead one. No limit applies to the warm-up,
  and nothing is logged during it: every warm-up frame resets `since`, so `PICTURE_TIMEOUT` cannot
  fire. One run of the owner's cloud stills logged nothing of the film until it was stopped.
- **Where:** `Film::roll_to` in `crates/aetherfall/src/capture.rs`.
- **Evidence:** `aetherfall.worktrees/reports/clouds-before-after/hang-opening-dusk-new/log.txt`:
  `Home ready` comes 1.004 s after `New Rock City shown`, the next logged step about 1 s later, and
  no picture is in `film/`.
- **Likely, not shown:** the window was covered or on another workspace, and with vsync it then
  presents about one frame a second, so 300 warm-up frames take about 300 s. The film draws into an
  image, but the game still presents its window.
- **Found:** 22/12/2026, while taking the owner's cloud stills (`fx06-clouds-smooth`, review 3).
- **Suggested fix:** Log the start of the warm-up and its progress every few seconds, and give it a
  wall-clock limit. To prove the cause, cover the window of a run with a short warm-up, then repeat
  with `display.vsync = off`.

## Home weather: lines in the clouds at Low and High

- **What and how it shows:** In stills of `28a9d5ff` at 2560x1440 with Clouds High: fine horizontal
  lines in the bank at flat views (walkway, cliff). Clouds Ultra has a march of its own.
- **Where:** `aetherfall.worktrees/reports/clouds-before-after/edges.png` and `final/`.
- **Likely cause:** `cloud_bank` in `assets/shaders/home_weather.wesl` marches 40 steps from
  where each ray meets the bank's top, up to 1,500 m away: tens of metres a step at a flat view,
  where full density is opaque within a step and the noise has detail at 29 m. The first sample
  that hits decides the pixel, and the sample places follow the screen row. The composite's tile
  filter removes the 2x2 pattern only.
- **Found:** 22/12/2026, task `fx06-clouds-smooth`, by the controller in the owner's stills; the
  cause read from the shader, not tried.
- **Suggested fix:** Try more bank steps on one still to confirm, then shorten the steps where
  the density starts, or fade noise finer than a step as `steam_keep` does.
- **Owner:** Agent 2.

## Home has no islands far out

- **What and how it shows:** The ten shelves of rock and the four painted cards with their falls
  are hidden at every setting of the clouds. They are painted for one fair noon and look flat. The
  owner chose this on 22/12/2026; islands of real rock come later.
- **Where:** `OutlyingIslands` in `crates/aetherfall/src/home/art/weather/outlying.rs`. With
  `--agent-playtest`, numpad 6 brings the old ones back.
- **Found:** 22/12/2026, task `cloud-sea-stage-1`.
- **Suggested fix:** Model islands of the city's rock for the ten shelves (`SHELVES` in
  `archipelago.rs`) and the four cards, lit by the scene's sun and standing in the clouds. Then
  remove the painted ones, `LandMaterial`, `fragment_in_weather` and the key.
- **Owner:** Agent 2.

## A storm of Clouds Ultra does not dim the steam

- **What and how it shows:** In a full storm the city falls to about half its light, but the steam
  keeps full daylight (or moonlight) and stands out white. The metal of the engine halls keeps
  mirroring the fair sky. A storm comes only by numpad 3 with `--agent-playtest`, so no player
  sees it yet. Cure it before a storm reaches players.
- **Where:** `aetherfall.worktrees/reports/cloud-sea-stage-1/real/pictures/sky-noon-low-storm.png`;
  `steam_light` in `home/art/weather.rs` and `home/art/steam.rs`, `metal.rs`.
- **Found:** 22/12/2026, task `cloud-sea-stage-1`, review 3.
- **Suggested fix:** Put what the storm takes into the unused `steam_light.w` (0 while `SeaDrawn` is
  false: the storm's value stays set when Ultra is left) and multiply the finished steam colour by
  the rest. Dimming only the sun's share fails at night. Change
  `STEAM_POINT_COLOUR_SOURCE` with it.
- **Owner:** Agent 2.

## The thresholds of the speed suite are not measured

- **What and how it shows:** `SAME_CAMERA_MIN`, `SAME_CAMERA_ACROSS_LIGHTS_MIN` and `DRAWN_SHARE_MIN` are
  estimates. A good run may be refused, for example the steam's closest view, which can fill the screen. The suite
  has run only against stand-ins. Costs from before 22/12/2026 have no clock on record (gardens 1.21 and 0.39 ms,
  water 0.30 ms, steam 0.12 to 0.27 ms) and are not proven until repeated.
- **Where:** `tools/speed/cost.py`.
- **Found:** 22/12/2026, task `walks-without-timing`.
- **Suggested fix:** Check them at the first `pwq speed` that the owner asks for.

## The speed reports refuse live Home's antialiasing line in plain light

- **What and how it shows:** since `task/taa-todays-light` live Home in plain light logs
  `City look antialiasing: Smaa` or `Taa`. `check_log` still forbids that line, and `City look TAA
  pass drawn`, when the golden light is off, so every plain timed run of the buildings, steam and
  stone reports would end as a broken run.
- **Where:** `tools/speed/cost.py`, `check_log`; its callers `tools/speed/buildings.sh`, `steam.sh`
  and `stone.sh`. `speed_timed_settings plain` in `tools/speed/speed.sh` stores no `game.gfx_aa`,
  so such a run draws with the default, SMAA.
- **Found:** 22/12/2026, task `taa-todays-light` part B (`cost.py` was closed to it). Read from the
  code; no timed run was made.
- **Suggested fix:** in plain light require the line the run's Antialiasing row asks for and forbid
  the other, with `City look TAA pass drawn` under TAA alone. Say which row a plain timed run
  stores.

## The sky's depth prepass has nothing left to add

- **What and how it shows:** The camera plan gives Home's camera a depth prepass under both
  antialiasing choices and takes the sky's mark off it, so `sync_depth_prepass` adds a prepass
  only for it to be taken over. Dead weight, with its mark, its release system and `SkyMark` in
  the graphics owner. Read from the code.
- **Where:** `sync_depth_prepass`, `SkyDepthPrepass` and `release_depth_prepass` in
  `crates/aetherfall/src/home/art/sky.rs`; `SkyMark` in `crates/aetherfall/src/graphics.rs`.
- **Found:** 22/12/2026, review 1 of `taa-todays-light` (M6).
- **Suggested fix:** Check that no active Home `Camera3d` goes unplanned (one without `HomeScene`
  and `CityLook`), then remove them and the sky's tests of them.

## The stone shader is not checked with TAA's motion vectors in the main pass

- **What and how it shows:** Under TAA Home's camera has a motion vector prepass, so the main pass
  is built with `MOTION_VECTOR_PREPASS`. The stone's main pass is compiled without it, so a shader
  that breaks only with that definition would pass the tests.
- **Where:** `VIEWS` in the shader tests of `crates/aetherfall/src/home/art/stone.rs`.
- **Found:** 22/12/2026, review 1 of `taa-todays-light` (M4).
- **Suggested fix:** Compile `each_build` with and without the definition, as `MAIN_PASS_MOTION`
  does in `crates/aetherfall/src/home/art/water.rs`.

## One Apply of golden light off and clouds on writes `Hdr` twice

- **What and how it shows:** The plan takes `Hdr` off with the look in `Update`, and the weather
  puts it back in `PostUpdate`. No wrong frame is drawn, but the pipelines see a removal and an
  insert. Read from the code.
- **Where:** `apply_camera_plans` in `crates/aetherfall/src/graphics.rs`, `settle_hdr` in
  `crates/aetherfall/src/home/art/weather.rs`.
- **Found:** 22/12/2026, review 1 of `taa-todays-light` (M2).
- **Suggested fix:** Let the plan read the weather's wish for HDR, not only the mark that the
  weather sets later in the frame.

## The near cloud sheet can pass 1.0 in TAA's 16 bits

- **What and how it shows:** By day the near cloud sheet's rim gives up to 1.11 in red. An 8-bit
  picture cuts that before the blend, TAA's 16 bits only after it, so those rim pixels may be 1
  or 2 levels redder under TAA than under SMAA. Calculated from the shader, not seen. Home's other
  blended surfaces cannot pass 1.0 without `Hdr`.
- **Where:** `cloud_plane` in `assets/shaders/table_clouds.wgsl`, `SkyMaterial::specialize` in
  `crates/aetherfall/src/home/art/sky.rs`.
- **Found:** 22/12/2026, task `taa-todays-light`, repair 3 (the shader was closed to it).
- **Suggested fix:** Cut the cloud colour at 1.0 where the pipeline's key has
  `TONEMAP_IN_SHADER`, that is where the camera has no `Hdr`.

## A switch under TAA may miss the UI, or above 1x the whole picture, for a few frames

- **What and how it shows:** At 1x TAA draws the UI into the camera's 16 bits. Above 1x the
  presenter, without `Hdr`, draws it in 8 bits, so with other pipelines. The 3D picture is then an
  `ImageNode` of that presenter and waits for them too, so on a cold shader cache the first switch
  of the Render scale from 1x under TAA may miss the UI and the whole picture while they compile.
  Two other switches change the UI's format as well: SMAA to TAA or back at 1x, with the Settings
  dialog on screen, and the first F9 into battle. SMAA to TAA has been seen to do it (the entry on
  switching the antialiasing has the numbers); the others are read from the code, not seen.
- **Where:** `keep_the_presenter` in `crates/aetherfall/src/present.rs`.
- **Found:** 22/12/2026, task `taa-todays-light`, repair 3 and its review 2 (N1).
- **Suggested fix:** Switch these by hand under TAA with a cold shader cache first. If the Render
  scale blinks, let `keep_the_presenter` count `Has<TemporalAntiAliasing>` of the scene camera
  beside `Has<Hdr>`: the presenter does not tonemap, so no colour changes; about 30 MB more at
  2560x1440. That does not cover the other two switches.

## A TAA history reset is lost while TAA's own pipeline compiles

- **What and how it shows:** A reset lasts one frame. If TAA's pipeline for a picture tonemapped
  afterwards, or not, is still compiling then, Bevy's pass returns early and the reset does nothing.
  Clouds on or off under TAA in today's light changes that but not the format, so the old history is
  used again though its colours were encoded otherwise: on a cold shader cache the brightness may
  drift for a moment. Read from the code, not seen.
- **Where:** `reset_the_history_of_another_picture` in `crates/aetherfall/src/graphics.rs`;
  `extract_taa_settings` and the TAA pass in Bevy 0.20.1's `bevy_anti_alias`, `taa/mod.rs`.
- **Found:** 22/12/2026, review 2 of `taa-todays-light` (N4).
- **Suggested fix:** Switch the clouds by hand under TAA with a cold shader cache first. If it
  shows, keep the reset set until the pass has drawn.

## Replacement GLBs' uris are not checked

- **What and how it shows:** A replacement may name a file that is not there or not listed; the
  checker passes it, and by the code the game then refuses all the gardens.
- **Where:** `tools/check_garden_layout.py` (`check_uris` runs for species GLBs only).
- **Found:** 22/12/2026, review 1 of `task/gardens-hanging-wind`, which passed a release with
  `../../nowhere/leaf.ktx2`; older than that branch.
- **Suggested fix:** A replacement's uri must resolve to a listed file inside the bundle (the
  sealed bundle uses `../maps/...`, so the species rule does not fit).

## The game draws an unlisted detail or distance map unread

- **What and how it shows:** `read_release` checks only files listed in `SHA256SUMS`, so an image
  that a species GLB names in `species/detail/maps/` or `species/distance/maps/` is loaded even
  without a line. The checker refuses such a release. Read from the code, not reproduced.
- **Where:** `check_pins` in `crates/aetherfall/src/home/art/gardens/layout.rs`.
- **Found:** 22/12/2026, task `gardens-hanging-wind`.
- **Suggested fix:** Apply the unlisted-file rule of `check_close_maps` to those two folders when
  the release is read.

## Two species may name one map with different colour roles or samplers

- **What and how it shows:** The game holds one image per path, so by the code the first load
  decides how both see it, and nothing checks that they agree. Not reproduced.
- **Where:** `tools/check_garden_layout.py`, the species loading in
  `crates/aetherfall/src/home/art/gardens/planting.rs`.
- **Found:** 22/12/2026, review 1 of `task/gardens-hanging-wind`.
- **Suggested fix:** The checker refuses a map that two GLBs of one tier use with different
  colour spaces or samplers.

## A late close map is logged under its mesh's name

- **What and how it shows:** When the maps are late, the log's `file=` field still names the
  species mesh; only the text after it names `species/close/maps/`.
- **Where:** `crates/aetherfall/src/home/art/gardens.rs`.
- **Found:** 22/12/2026, task `gardens-hanging-wind` (the file was closed to it).
- **Suggested fix:** Log the folder as the file.

## After leaving Home at Ultra, a late close mesh can be blamed on the maps

- **What and how it shows:** Leaving Home has the maps read again but keeps the close meshes
  already asked for. If a species is still unasked, a time-out then names the maps for both, and a
  map that goes bad between visits takes no held mesh away. Only the log is wrong. Read only.
- **Where:** `CloseLoad::restart_the_wait` and `late_file` in
  `crates/aetherfall/src/home/art/gardens/swap.rs`.
- **Found:** 22/12/2026, review 2 of `gardens-hanging-wind` (N4).
- **Suggested fix:** Read the maps again only where no mesh is held from the last visit.

## On a slow disk some plants may keep their coarser leaves

- **What and how it shows:** The close meshes and maps of release r8b are 1.6 GB (r8: 120 MB), and
  `CLOSE_WAIT_LIMIT_S` still gives them 4 s. Here reading and hashing them takes 0.8 s. On a disk
  of 500 MB/s the reading alone takes about 3.2 s, and the kinds that come later keep their detail
  mesh until the game is started again, or until another Gardens choice and then Ultra is chosen
  (one more try). Not seen; a first start after a reboot is not measured.
- **Where:** `crates/aetherfall/src/home/art/gardens.rs`.
- **Found:** 23/12/2026, review 1 of `plants-r8b`.
- **Suggested fix:** Start the wait again whenever a close file comes in, instead of counting it once
  from when the other files are in.

## Small points for the next gardens branch (storm wind)

- **N1:** `contact_push` is not among the shader functions compared with the CPU mirror, which
  leaves the walkers' push out because `contact_gain` is 0. A push at gain 0 would pass the tests
  and move every plant. Add its text to the comparison (`gardens/wind.rs`).
- **N2:** `swaying_bounds` in `gardens/planting.rs` says "for a mesh that does not end below its
  root (the layout checker refuses one)", which reads as if every ivy were refused. Say "for a mesh
  that reaches up to its root".
- **N3:** "A bad close file" in `gardens.rs` has three gaps: an undeclared mesh is logged only if
  `SHA256SUMS` lists it, late maps also cost every species its close mesh, and sharing maps is
  optional.
- **N5:** a listed file named `species/close/maps` passes `tools/check_garden_layout.py`, and the
  game cannot open it as a folder.
- **Found:** 22/12/2026, review 2 of `gardens-hanging-wind`.

## The last row above the lower panel is too dark under TAA

- **What and how it shows:** In the opening view of live Home at 2560x1440, row 1181, the last one
  above the dark panel, reads 132 to 142 of 255 under TAA and changes from still to still; the row
  above it reads 152. SMAA reads 152 in both. It is one pixel high, beside a dark panel, so hardly
  seen. Likely TAA's sampling across the edge of the view's rectangle; not proven.
- **Evidence:** the four opening stills of job d5247f83 (`live-smaa` and `live-taa`).
- **Where:** the edge of the Home view above the lower panel; the code at fault is not found yet.
- **Found:** 22/12/2026, task `taa-todays-light`.
- **Suggested fix:** Find out whether the view ends there or the panel is drawn over it, then clamp
  TAA's samples to the view.

## The game answers no `--help` and opens on it

- **What and how it shows:** `aetherfall --help` starts the real game with the player's data: an
  unknown option is passed over.
- **Where:** `parse` in `crates/aetherfall/src/args.rs`.
- **Found:** 22/12/2026, film tool proof; checked in the code by task `city-r8-pin`.
- **Suggested fix:** Print the options and quit. Refuse an unknown option (the template's flags
  stay known) with one line and a failure code before a window opens.

## The shader watch and give-up helper is copied

- **What and how it shows:** The watch of a shader's pipelines lives in the water, the give-up in
  the stone, and the metal copies the stone's `load_state` and `not_loaded_yet`.
- **Where:** `ShaderWatch` in `home/art/water.rs`, `give_up_if_broken` and `ShaderState` in
  `home/art/stone.rs`, `ShaderFile` in `home/art/metal.rs` (under `crates/aetherfall/src/`).
- **Found:** 22/12/2026, task `city-r8-pin`.
- **Suggested fix:** Give the watch, the file's state and the give-up a module of their own.

## The gardens do not know the halls' metals

- **What and how it shows:** `note_replacements` waits for the surfaces of plain and stone
  materials, not of `MetalMaterial`. No garden replacement of R8 carries a hall's metal, so
  nothing shows today; one that did would not be waited for or weighed.
- **Where:** `Replacements` and `note_replacements` in
  `crates/aetherfall/src/home/art/gardens/swap.rs`.
- **Found:** 22/12/2026, task `city-r8-pin` (read only).
- **Suggested fix:** Note the metal surface there as the stone's is noted.

## No walk pictures the hall windows by day, dusk and night

- **What and how it shows:** No walk aims at the engine halls' windows at those hours or reads the
  `City hall windows:` log lines, so a window that stays dark or lit by day passes.
- **Where:** `tools/walk_home_*.sh`; `crates/aetherfall/src/home/art/hall_lights.rs`.
- **Found:** 22/12/2026, task `city-r8-pin`.
- **Suggested fix:** A walk that holds the three hours over one hall and compares the panes.

## The city release still carries the old vats' steam cards

- **What and how it shows:** R8 lists `rc-67-lower-workshop-plume` and
  `rc-73-upper-workshop-plume` (detail and distance) with cards at the old chimneys. The game
  hides them as they arrive, so they only cost loading.
- **Where:** `city/SHA256SUMS` of the release; `hide_vent_cards` in
  `crates/aetherfall/src/home/art/steam.rs`.
- **Found:** 22/12/2026, task `city-r8-pin`.
- **Suggested fix:** Drop both modules from the next release, then the card rule and the walk's
  card count.

## The steam walk's close views still aim at the old vats

- **What and how it shows:** The steep and closest views still aim where the south vats stood, and
  `tools/speed/test_steam.py` pins those positions, so `tools/speed/steam.sh` no longer fills the
  screen with plumes there.
- **Where:** `tools/walk_home_steam.sh`, `tools/speed/steam.sh`, `tools/speed/test_steam.py`.
- **Found:** 22/12/2026, task `city-r8-pin`.
- **Suggested fix:** Aim the two close views at the south chimneys in all three files.

## The rock walks' camera check needs a grey district block

- **What and how it shows:** `check_camera` reads two edges of The Skirts' grey block, so both walks
  press F2 first. When that district is built and its block goes, the check has nothing to read.
- **Where:** `tools/walk_rock_banners.sh` (also used by `tools/walk_rock_motion.sh`).
- **Found:** 22/12/2026, review of `city-blocks-hidden`.
- **Suggested fix:** Read two edges of something that stays, such as the Table's rim.

## A driver that refuses a finished pipeline quits the game

- **What and how it shows:** Bevy 0.20.1 marks a pipeline as failed only when the shader text or its
  module is refused. `create_render_pipeline` has no such check, so the driver's error goes to
  `recover_from_out_of_memory`, which quits. True of every shader of the game.
- **Where:** `recover_from_out_of_memory` in the template's `gt_stream`.
- **Found:** 22/12/2026, review 2 of `gardens-default`.
- **Suggested fix:** Check the pipeline's creation too, in the template or in Bevy, and treat it as
  failed.

## Small points of the 90 m workshop steam

- **Low draws a smoother column:** its 24 steps (`LOW_STEPS` in `home/art/steam.rs`) fade much of
  the puffs. Try 32 to 40.
- **High seen from above is not timed:** it marches 48 steps again. Run `tools/speed/steam.sh` on the
  steep and closest views when the owner asks for speed.
- **The walk's motion check has little room:** the least change was calculated as 2.7 at 222 m and
  3.4 at 338 m, against a bar of 1.5 in `tools/walk_home_steam.sh`. Check it on real pictures.
- **Found:** 22/12/2026, task `steam-90`.

## City lamps: the Covenant lamp does not follow its covenant, and other open points

- **Covenant lamp:** `rc-50-west-stair-lantern` is the Covenant lamp (`data/home/city_names.ron`),
  which by the design burns while a covenant runs, day and night. Before `city-lamps` it was lit
  always; now it follows the hour like every lantern, so by day it is dark during a covenant too.
  Fix: leave it out of the hour's rule and light it by the running covenant.
- **Still lit by day:** the lanterns of `great-stair`, `side-stairs`, `arcades` and `upper-court`
  share a material with windows of the same model. The new lantern models cure it. The house
  lanterns and the roof crowns of `infill` share theirs too; the crowns stay lit as windows.
- **Names:** the rule depends on six model file names. A new city release needs a noon picture of
  the lanterns, or a release check of these names.
- **Repeated code:** `home/art/glow/city_lamps.rs` and `hall_lights.rs` each keep the glow a model
  came with. Share one store.
- **Test gap:** no test for a model that leaves at night and returns.
- **Found:** 22/12/2026, task `city-lamps`, reviews of 82cf6a7f.

## F3 is for playtests only: what still needs it, and the preview's removal

Since `task/f3-esc-hints` (22/12/2026) F3 works only with `--agent-playtest`.

- **Later, remove the preview:** F3, `HomeMode::Preview`, `PREVIEW_TO_HOME`, the tests that press
  F3, `live_home_playtest_app` where only F3 needs it, and the F3 steps and checks of the walks
  and `tools/speed/`. Walks that compare the preview with live Home need another reading of the
  tick and the hash, or lose that part.
- **Found:** 22/12/2026, task `f3-esc-hints`.

## The walks' error pattern is copied in seven files

- **What and how it shows:** the pattern that finds an error in a game log is
  written out in seven places, so a repair reaches one copy. One copy had drifted
  and failed the waterfall walk falsely on 23/12/2026 (that copy was repaired in `44414c25`).
- **Where:** `tools/check_home_waterfall.py`, `tools/walk_city_stone.sh`,
  `tools/walk_home_new_city.sh`, `tools/walk_city_buildings.sh` and
  `tools/speed/cost.py` (its own list of faults differs a little), and as variants
  in `tools/walk_taa.sh` and `tools/walk_render_scale.sh`.
- **Found:** 23/12/2026, making the loading cover wait for the real waterfall.
- **Suggested fix:** one shared pattern, in a Python module under `tools/` that
  the walks' embedded checks import.

## Two games at once save over each other

- **What and how it shows:** nothing limits the game to one copy, so on every system two that
  are open together save over each other, and the last save wins. On Windows without `HOME`
  there is a rarer order: a game started from a folder without the old save stands on an empty
  Month, a second one started from the right folder moves the old save, and the first then saves
  over it. Found by reading.
- **Where:** `write_save_text` in `crates/af_home/src/save.rs`,
  `crates/aetherfall/src/home/save_folder.rs`.
- **Found:** 23/12/2026, reviews 2 and 3 of task `save-folder`. The README asks to close the
  earlier version first.
- **Suggested fix:** a lock on the save in use for the whole run; a second game says so
  and does not save.

## Golden light: plants, bushes and boulders throw no shadow

- **What and how it shows:** with Golden light on, near things have no shadow on lit ground;
  houses do. With today's light all are there. Seen at 2560x1440, render scale 2, in three
  places of the city.
- **Where and why:** `city_cascades` in `crates/aetherfall/src/home/preview_light.rs`. It gives
  that light two shadow maps, the first of them reaching 1,300 m, so one dot is wider than half
  a metre. Today's light has four, the first reaching 12 to 90 m (`todays_cascades`).
- **Found:** 23/12/2026, pictures for task `plant-shadow-casters`. There since 14/12/2026
  (`2e0b58ce`).
- **Suggested fix:** give Golden light today's near maps. It costs that light two more shadow
  maps: show the owner a pair first, after the speed work.

## Clouds Ultra: the far clouds still flicker a little while the camera turns

- **What and how it shows:** with a still camera they are calm (0.10). While the camera turns 4 degrees a second and closes
  in, what does not travel with the picture is 1.57 at noon, 1.36 at dusk and 1.65 at night (before the held start 1.86,
  1.59 and 1.95). The near fog has 0.80 to 0.93.
- **Where:** `sea_along` in `assets/shaders/home_cloud_sea.wesl`: far off a step is longer than the clouds' edges.
- **Found:** 23/12/2026, task `under-fog`, films of 60 pictures at 2560x1440, scale 1.5, TAA.
- **Suggested fix:** measure first how much is the step and how much TAA; the owner has seen the film of the fog.

## Clouds Ultra: a look at the clouds rarely takes a trace of cloud for clear air

- **What and how it shows:** `cloud_gap` says "clear" for up to about 60 m where a trace (about 0.0001 a metre, not to be
  seen) stands, up to once in 100,000 looks. Far rays no longer hide it under the fog's short steps, since `fog_gap` takes the
  longer of its two ways (task `cheaper-clouds`). `HopTest.test_a_look_vouches_for_the_air_in_every_direction` allows fewer
  than one in 20,000 and less than 50 m: it is green, also with ten other random draws, but a new draw or new cloud maps
  could turn it red without any new fault.
- **Where:** `cloud_gap` in `assets/shaders/home_cloud_sea.wesl`.
- **Found:** 23/12/2026, task `under-fog`, its first review's finding 6; counted again 24/12/2026.
- **Suggested fix:** mend `cloud_gap` when the test turns red or the clouds are baked anew. Never loosen the 50 m.

## Bevy 0.20.1 leaves the upper levels of its depth pyramid half unwritten from 4096 pixels on

- **What and how it shows:** the pyramid's side is the picture's rounded down to a power of two,
  and `downsample_depth_second` runs once, over 64x64 texels of level 5. From a picture 4096 wide
  or high (4095 gives 2048 and is whole) level 5 is 128 long or longer, so levels 6 and up are
  written only in their first 32x32, 16x16, ... texels. The rest stay 0, "nothing in front". At
  5120x2880 (pyramid 4096x2048, level 5 128x64) every box wider than about 40 pixels then counts
  as visible in the right half of the picture. The last level of a 4096 pyramid, level 12, is not
  written at all.
- **Where:** `bevy_core_pipeline/src/mip_generation/experimental/downsample_depth.wesl` and
  `depth.rs`; `get_occluder_depth` in `bevy_pbr/src/render/occlusion_culling.wesl` reads there.
- **Found:** 24/12/2026, task `finer-hiding-test`, at the owner's 5120x2880.
- **What we do instead:** `crates/aetherfall/src/graphics/hidden_tiles.wesl` stands in for Bevy's
  test and never reads above level 5 (`COARSEST_LEVEL`).
- **Suggested fix:** nothing is sent to Bevy without the owner. When Bevy mends it, look at the
  limit of 5 again: without it a large box could be read from fewer, coarser tiles.

## The RC-09 layout tool refuses to run since the second topic's labels

- **What and how it shows:** `tools/city_layout_rc09.py` pins the checksum of `data/home/table.ron`. The second topic
  added three labels to that file, so the tool refuses before it does anything. The gate does not run it, so nothing
  turns red.
- **Where:** `tools/city_layout_rc09.py`, the `template = release.read(...)` line (161).
- **Found:** 24/12/2026, task `second-topic`, its second review.
- **Suggested fix:** the tool is history (RC-09): remove it with its inputs, or leave it and say so at its top. A new
  pin alone would claim a run that nobody made.

## `pwq test` cannot be asked for the tests of chosen crates

- **What and how it shows:** `pwq test` always runs `cargo test --workspace`. `-p CRATE` after `--` does not narrow
  it, only a test name does, so a small run of two whole crates cannot be asked for.
- **Where:** `pwq.json`, phase `test`, and the Dark Factory queue driver that reads it.
- **Found:** 24/12/2026, task `second-topic`, job `c59753a9`.
- **Suggested fix:** let the driver take a list of crates and put `-p` in the place of `--workspace`.

## The tool tests' stand-in games look like a running game

- **What and how it shows:** about 30 of the `tools/test_walk_*.py` and `.sh` tests put a stand-in at
  `target/playtest/aetherfall`, so its process is called `aetherfall`. While they run, also inside the gate, the
  walker refuses the card ("unmanaged aetherfall is running") and a timing beside them does not start.
- **Where:** those tests, and `integrations/roadside/walk` in the Dark Factory repository, which looks for the name.
- **Found:** 24/12/2026, 19:31, agent4's timing of the play log beside agent2's `windows-city-pins`.
- **Suggested fix:** let the walker look at the program's path or size, or give the stand-ins another name.
- **Related interruption on 29/12/2026.** The river bench proof's local owner-play
  watcher also sees Rust test programs as the game. In the first three attempts to
  verify the runner, the debug executables in queue jobs `24930f88`, `52474c1c`
  and `1a6df9cd` stopped the proof despite no interactive game. The last case
  returned 75 where the fixture expected 1. See
  `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/bench-river-mark/rock-proof/runner-1.log.try3`.
  For `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/r12/tools/watch_owner.sh`,
  test the queue cgroup, executable path and job kind together. Keep real
  playtest and release binaries visible even when launched by a file descriptor.
  Until then reserve a window with no queue tests for the proof.
- **Opposite case on 29/12/2026 at 19:47.** During the owner's private R19 walk,
  PID 2771355 reported the name `4` while its executable resolved to
  `/home/bemcho/.local/state/roadside-queue/1c6bdbeb44d743e0abf7fc58d7ee12bf/out/target/playtest/aetherfall`.
  The lead's name-only preflight missed the game and headless job `e514dfcd` started.
  The team cancelled that job and confirmed the queue was idle. When updating
  the owner-play check, include a real file-descriptor launch in the tests.
  Inspect the executable path at admission as well as while the job runs.
  Require both the temporary fixture path and the matching queue job cgroup
  before skipping a stand-in.

## A shader that borrows from a file nobody registers makes the game wait for ever

- **What and how it shows:** Bevy keeps such a pipeline in its queue for the whole launch ("Shader import not yet
  available"), so `gt_gpu::PipelineBacklog` never empties. In a real start the city's cover stood until its own limit,
  the panes went back to plain glass, the new gardens were held back for the whole visit, and a capture stopped in
  "Loading". Only three warnings in the log say so; the screen shows nothing.
- **Where:** `PipelineBacklog` in the template's `gt_gpu`; `home/art/gardens/warming.rs`.
- **Found:** 24/12/2026, task `tall-windows` (`city_window.wesl` with `import aetherfall::city_metal`), agent3.
- **Suggested fix:** a waiting pipeline whose reason is a missing import counts as failed after some seconds, as
  `ShaderWatch` does for one material (template first), and Home says that a part of the city could not be drawn.

## A material is swapped by its name in four files

- **What:** noting arrivals, waiting for the shader's file, keeping the plain material, giving up and restoring stand
  four times, nearly line for line in the first two.
- **Where:** `home/art/metal.rs`, `home/art/windows.rs`, `home/art/pond_water.rs`, `home/art/stone.rs`.
- **Found:** 24/12/2026, review of the tall windows.
- **Suggested fix:** one shared type for a swap, given the name and a function that makes the new material, in a branch
  of its own, with pictures of all four looks before and after.

## The card's time jumps by about 1 ms for 150 to 300 frames

- **What and how it shows:** while nothing in the picture changes, `gpu_ms` of `--trace-frames` rises by about 1 ms,
  stays there for 150 to 300 frames and falls back. A comparison that meets such a jump shows a cost that is not there:
  +0.95 and +1.16 ms where undisturbed stretches show +0.05. Cause unknown.
- **Where:** `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/near-stone/mix-turn/runs/`, scale 2.0, one
  game alone on the card.
- **Found:** 24/12/2026, card turn for the stone's far grain, agent3.
- **Suggested fix:** log the card's clock rates and temperature beside the frames once. Until then look at the medians
  of 50 frames for jumps before a mean is believed.

## On the private test display a picture comes 45 to 55 ms late

- **What:** in walks and timings on the private display the time from picture to picture is 45 to 55 ms longer than the
  card's work (63 to 101 ms), alike at cheap and dear places. The display is the likely cause, not proven. Pictures a
  second measured there say nothing about play.
- **Found:** 24/12/2026, agent2. `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/unseen-work/close/SIX-GAMES-2026-12-24.md`.
- **Suggested fix:** compare once with a recorded game on the real screen (`--slow-spots`), then say it in the walks.

## Shadow decided within one texel on rock creases that turn from the sun

- **What and how it shows:** 9 pixels at focus -111.39, 314.65, yaw 355, pitch 12, 23.27 m, noon, are lit in the city cut
  into cells and shaded in the uncut one. The face turns from the sun (-0.41), its smoothed corners reach +0.26, so
  only the second shadow map (a texel of about 7 cm) keeps it dark. Not seen from 25 and 60 m.
- **Not the cause:** the hidden-things test, soft shadows, `caster_planes.rs`, the kept far maps, position rounding and
  the files. Why the cut city falls on the other side is not found.
- **Found:** 24/12/2026, agent2. `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/r8e/pairs/FLECK-parted.jpg`.
- **Suggested fix:** a normal offset by the face's own slope, or no smoothing over such creases.

## An island's name jumps 5 px when its squad is selected, in some starts only

- **What and how it shows:** battle, Vigil walk, 55 m, 720x400, 2x: the squad's chip moves 5 px down on selection; the
  name "Vigil 380 m" follows it in one game start and keeps its spot in another. The camera is not the cause.
- **Where:** `NamePlace::beside` and `NameShifts` in `crates/aetherfall/src/hud.rs`. A guess: frame timing decides
  whether the name still has its last spot.
- **Found:** 24/12/2026, agent3. `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/vigil-label-alarm/`.

## Save and font tests can exceed 10 s under load

- **What and how it shows:** `a_save_due_during_a_write_is_written_after_it` in
  `crates/aetherfall/src/home/driver.rs` failed with "the save writer is still busy" (`WRITER_LIMIT`).
  Its write goes through the one `IoTaskPool` that all tests of the program share, and to the disk.
- **Found** on 25/12/2026 while pinning city r9, once in 2,447 `home::` tests (test job
  `6b5d7651f6e449099fd20f2d64314d19`), with a computer short of memory and a slow disk beside it.
- **Repeated on 29/12/2026** while checking city r18 at `1bd9f16e`. Gate
  `a7f2c3e1055a4b9588c22f461eb4a0de` hit the same deadline in four save tests and
  in `finish_server_load` in `crates/aetherfall/src/widgets.rs` while waiting for
  Space Grotesk. All five passed together in 1.21 s in `febed6ad2c0d488b802dfaaab5e198ec`.
  The same revision passed all 5,989 Rust tests in `69d502f1c5244ec0bb40d72e612cfe5f`
  with much less disk pressure. Neither limit changed. Measure both the pool wait
  and the time spent reading or writing during a cold run before selecting a fix.
- **Not known:** whether the disk was slow or another test held the pool's threads.
- **Suggested fix:** Give the writer's tests a pool of their own or a write that needs no disk, and
  measure how long the write waits for a thread before raising the limit.

## The F3 preview shows black roofs and names without plates for some seconds

- **What and how it shows:** After the first F3 in live Home the Rock City preview is still half
  drawn: roofs are black and names have no plates. Live Home hides this under its loading cover;
  the preview has none.
- **Found** on 25/12/2026 by walk 57 (`tools/walk_city_visit.sh`), whose picture came 2 s after
  F3; it now waits 8 s. Seen with city r9 and with r8e1.
- **28/12/2026 camera buffer audit:** Walk 64 on R13, revision `94ba71b3`, job
  `1f7575f876f54624b15c712a18e2ca94`, captured black roofs with Home Look Off
  two seconds after F3. The live night view rendered normally on return.
  `tools/walk_home_look.sh` now allows the same eight seconds as walk 57.
  The preview itself still lacks a readiness signal.
- **Suggested fix:** None planned: it goes away with the F3 view.

## The box that counts as indoors also holds roof terrace under the open sky

- **What:** `Indoors` (`crates/aetherfall/src/home/on_foot/indoors.rs`) is a box up to y 124.92 from
  the city's root. North of the lobby about 190 m2 of level roof terrace round the round roof (y 91
  to 107) lies in it. A near eye there counts as indoors: the house's rooms drawn and the rock in
  them gone, and for somebody standing there no clouds and an eye held close.
- **Not reachable today:** no floor, covered stairs included, joins that terrace to the gate or to the
  city round it, with steps of 35 cm or of 70 cm, and a walk begins only at street level outside the
  box. From the gate's floor a near eye does not rise that high.
- **Found** on 28/12/2026 by the check of city r15's walk cells, and in the review of
  `task/hall-from-above`.
- **Suggested fix:** Before a stair or a roof garden opens up there, let the box end below the terrace
  or ask for the floor's height under the feet, with a test that stands somebody there.

## The walking check finds other floors when the same stone is cut into other triangles

Found on 29/12/2026 while two bakes of the same stone were compared: city r17, and r18, whose seams are cut
into smaller triangles. The room of a body no longer hangs on the cutting (`tools/walk_clearance.py`). The
floors still do, in `surfaces` of `tools/walk_water.py`, which `tools/check_walk_tiles.py` asks with `STEEPEST`.
Of 338,368 reached floors 13 stand in r17 only and 5 in r18 only. No named place was lost. Two causes:

- **The slope of one triangle.** Cut smaller and rounded to 1/128 unit, a triangle near 45 degrees crosses the
  limit: 16 of the 18, such as (383, 197) with 44.94 and 45.07 degrees. At (-412, 159) two sheets lie 2.5
  real cm over each other. The upper one slopes 45.8 degrees in r17 and 44.8 in r18, so the floor there moves up.
- **The edge of one triangle.** `surfaces` lets a column stand outside a triangle by 1e-4 of the triangle's own
  size, so a smaller one catches less. At (-447, -167) and (-34, 339) the column's middle lies 0.00004 units
  outside a flat triangle, beside a steep one: a floor in r17, none in r18.

A cure would measure the edge in units, and judge the slope over a foot's width. The game's own body judges the
slope by triangle too (`gt_collision`, `sweep.rs`), so a cure of the check alone would part it from the game.
Before that, count the floors within a degree of the limit.

## A garden test can count another test's log line

`a_city_with_no_gardens_is_only_logged_while_no_quality_is_stored` (`crates/aetherfall/src/home/art/gardens/tests.rs`) fails
now and then when all `home::` tests run together: 2 lines `gardens unavailable reason=missing` in place of 1.

- **Found** on 01/01/2027 in job `602b27f9` of `task/waiting-bench`, which touches no garden. It passed in the run before, `411734ae`.
- **Why:** `logged_by` listens on the test's thread. Bevy's worker pool is shared by all tests of the process, so that thread can run a
  system of another test's app while it waits. The second line names the folder `no test folder`, the other names the test's own.
  This is read from the log and the code, not reproduced.
- **Suggested fix:** count only the lines that name the test's own folder.
