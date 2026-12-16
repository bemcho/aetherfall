# Open issues

## B031 fall traces can pass with idle solver work or displaced activations

- **Found** 2026-12-16 during M3R Task 1 offline preflight on synthetic fall traces.
- **Reproduction** In `tools/test_summarize_soldier_probe.py`, move one solver
  step onto an empty reset while keeping 3,575 steps, or move an activation
  onto the reset or one frame late while keeping five flags.
  `tools/summarize_soldier_probe.py` accepts these traces.
- **Suggested fix** Require zero steps on empty frames and pair each reset
  with exactly one activation on the immediately following occupied frame
  inside the measurement window.

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.
