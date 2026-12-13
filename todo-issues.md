# Open issues

## Firefight zoom contact captures precede the camera change

On 13 December 2026 during Agent 4 B030 review of verify
51dccd892c2f42fa9903009b332d2753, both zoom contact shots showed the
same starting view at 00:14. In tools/walk_firefight.sh, the first ping
triggers contact before the tick 320 look. Only the later tracer pair
shows the requested distances. Gate zoom contact on a post-look event
and test the ordering in tools/test_walk_firefight.py.

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.
