# Open issues

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.

## The falling shot of tide-fall-under fails DF verify with a 1.5 s capture timeout

- **What and how it shows:** DF verify `d3b07ad5ad8044b3930dd8383ef4dc7f` failed on
  `tide-fall-under-falling.png` after `lean` in `pwq.json`, with
  `WALK_CAPTURE_TIMEOUT=1.5`. The timeout alone cannot tell us whether the
  frame was late or the PNG took too long to write.
- **Found:** Aetherfall integration a337db72 on 12/12/2026.
- **Suggested fix:** Trigger capture from the detach event instead of a fixed
  delay. Record the frame timestamp separately from PNG completion and set
  independent deadlines for each. Keep the falling window enforced by
  `tools/check_tide_fall_shot.py` so a late frame still fails.
