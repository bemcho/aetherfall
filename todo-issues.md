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
