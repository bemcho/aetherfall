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
