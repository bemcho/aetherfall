# Open issues

## Firefight inventory overlooks the second off-screen ping still

During B030 on 13 December 2026, runs 51dccd892c2f42fa9903009b332d2753
and b5332eb3ff1847dda1262e35afb365ee captured the blink off in the ping
still and on in firefight-ping-contact.png. tools/check_firefight_evidence.py
only lists the first shot. Inventory the companion too and direct reviewers
to compare both. Keep existing required capture checks intact.

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.
