# Open issues

## Vigil ring check accepts a ground ring with gaps

Found on 2026-12-17 in the review of `2e04eb0` (BT-07).
`tools/check_vigil_ring.py` (`missing_deck_sectors`) tests the ground ring of
the three near views in 16 directions. It excuses the four at the top because
the capsule can cover them, and one sample is enough for each of the others. A
ring without its whole top quarter passes, and so does one with a quarter of
each direction left (64 samples at 200 m). Half rings, wrong widths and
flattened bright rings are refused. In `tools/test_vigil_ring.py` the cases for
too few samples, wrong colour, the hole and unrelated pixels use an incomplete
ring and match only `deck ring must`, so they could pass for a missing
direction instead. Fix: ask for a share of each direction's visible stroke that
fits the ring's size in pixels, excuse only what the capsule covers at the
outer radius too, and let each negative case name its own reason.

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

## Home question walk can mistake a missed Library close for a reopen failure

On 2026-12-16, R114 integration verification at `da2412f` failed only
group 21 in receipt `d0e8f7ef9cf54fae8e5b0539979da89c`. After following
the source link, `tools/walk_home_question.sh` clicks Close, waits half
a second and clicks the Library marker without checking for dismissal.
The retained `home-question-reload-library-closed.png` still shows the
Library covering the marker. The walk then times out waiting for another
open event. Group 21 passed in receipts `4a37818d` and `e5dff02c`.

Check focus and pointer readiness after following the link. Require bounded
evidence of dismissal before the marker click and report the failed step
with its capture. Keep the reopen assertion. Cover a delayed close and a
persistent failure with offline tests before running the queued walk.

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

## Quit can open Settings instead on slow frames

Found 2026-12-18 in review 7 of task/splash-screen. During the 2026-12-20
city-retire-legacy-effects repair, both Rock City walks now leave 0.5 s
between menu inputs. In `tools/walk_dialog_motion.sh`, `open_quit` still
sends Up and Return without a settling interval. A slow frame can process
both together and activate the wrong choice. Space successive menu inputs
by at least 0.5 s and check the confirmation sequence too.

## Verify the wide waterfall samples against current Rock City renders

During city-retire-legacy-effects repair on 2026-12-20, the retained
`rock-preview-vista-wide.png` in receipt `f030ceb87dea45e68833d29ea0bd9ff5`
showed the two waterfall strips and The Skirts at 1280×720. It provides
no timed active comparison or 4K calibration for the new shared checks in
`tools/walk_rock_banners.sh` and `tools/walk_rock_motion.sh`. A faint or
partly obscured streak could fail the contrast or motion thresholds.
Compare wide pairs at both settings and 4K active and paused crops during authorized
integration verification. Check the district edges, Pause coverage and
per-strip changes before adjusting thresholds or adding retained fixtures.
