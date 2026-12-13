# Open issues

## Rock City rooftop motion walk samples a blank startup window

- **What and how it shows:** Group 14 captured three entirely black PNGs after
  Home and both surface atlases reported ready. The rooftop motion check then
  measured zero changed pixels in both plumes.
- **Where:** `tools/walk_rock_motion.sh` and queue job
  `1a31998d72314f9fa6f77afc5e0e846e`, retained walk `walk-rock-motion.YGWOYR`.
- **Found:** Agent 1's M012 group 14 repair, 2026-12-13.
- **Suggested fix:** Wait for bounded visual readiness on the private window
  before framing and taking the timed samples. Fail if the scene stays blank.

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.
