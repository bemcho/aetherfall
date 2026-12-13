# Open issues

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.

## Firefight startup can accept a black capture after a queued present

- Found on 2026-12-13 in review of `91f9081` for B030. Group 6 of verify
  `4cf08dbe2eec466db44d209bfb240055` retained a solid black 1280×720 PNG.
- The presentation log in `crates/aetherfall/src/input.rs` confirms that
  Bevy queued a present. `tools/walk_firefight.sh` accepts a nonempty PNG
  before the first drag even when the frame has yet to reach the X11 window.
- Gate the startup shot and drag on the pixels captured from that window.

## Firefight ping can lose the tick-199 volley during attack-move arming

- Found on 2026-12-13 in offline review of `91f9081` for B030. With recall,
  tick-199 volley, then arm in the log, the live walk reader times out before
  the click.
- In `tools/walk_firefight.sh` the arm wait moves the shared read offset past
  the volley. Read the volley independently within the existing timing window
  while preserving the ordered input acknowledgements.
