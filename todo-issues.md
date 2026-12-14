# Open issues

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.

## `tools/walk_rock_preview.sh` can capture the start shot before the 3D board renders

- **What and how it shows:** `rock-preview-home-start.png` can show the UI on
  black. The F4-reset pixel check then fails at about 80% changed.
- **Where:** `tools/walk_rock_preview.sh`.
- **Found:** R069 integration verify `adaf5811`, 2026-12-14. A guarded retry
  passed.
- **Suggested fix:** agent1's readiness change `03fbfa3` ("qualify Rock City
  startup captures", task/m012-firstframe-sync) addresses this. It is not on
  main yet. Delete this entry when it lands.
