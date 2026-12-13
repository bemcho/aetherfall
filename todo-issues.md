# Open issues

## B037 Shell replay parity accepts reused evidence files

- **What and how it shows:** Using `plateau_firefight.hashes` as the reference
  and all three capture arguments at end tick 3600 exits 0 and reports matching
  hashes across three captures and 90 checkpoints.
- **Where:** `tools/check_soldier_replay.py`, also called by
  `tools/walk_shell_fight.sh compare`.
- **Found:** Agent 1 reproduced this offline during B037 (M3R Task 7), 2026-12-13.
- **Suggested fix:** Reject repeated file identities across the reference and
  captures, including aliases. Accept separate files with identical bytes.

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.
