# Open issues

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.

## Firefight can miss group 1 storage before recall

- Found on 2026-12-13 during Agent 4 investigation of Agent 1 verification
  1a31998d72314f9fa6f77afc5e0e846e, group 9 at 200 m.
- In `tools/walk_firefight.sh`, the box selected four squads then cleared
  to zero. Recall timed out after 15 seconds. The frame trace shows an
  806 ms gap between frames 63 and 64 near the 300 ms Ctrl+1 sequence.
  Storage has no acknowledgement, so the trace cannot prove which input failed.
- Synchronize storage with the app before clearing. Preserve the required
  four, zero, four sequence, contact and ping timing, and replay checks.
