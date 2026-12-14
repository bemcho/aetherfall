# Open issues

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.

## Tide Fall can miss the minimum number of golden samples

On 2026-12-14, during Rock City and Home verification at `e1361a6`,
group 4 of job `db68b5bee1ab4feb8c21bc0e9fc2be32` reported
`hash rows 4 bad 0`. The 8× walk reached tick 6789. Only four of the 579
rendered frames in ticks 1–5400 landed on a 40-tick golden boundary.
All four matched, but `pwq.json` requires at least ten. Other walks ran
concurrently.

Compare the hashes at simulation boundaries even when the renderer skips
over those ticks. Keep the ten-sample minimum, reject any mismatch and
retain the frame trace for visual checks. Test with sparse frame times.
