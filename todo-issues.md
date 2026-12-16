# Open issues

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
