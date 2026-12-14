# Open issues

## The B030 off-screen ping walk rejects the tick-199 UTC timestamp

- **What and how it shows:** The volley barrier exits before sending the attack
  click because Python 3.10.9 raises `ValueError` for
  `datetime.fromisoformat('2026-12-14T07:19:04.449717Z')`.
- **Where:** The generated `xinput.py` in `tools/walk_firefight.sh`, run by
  `/home/bemcho/.cache/agentic-xlib-venv/bin/python`.
- **Found:** B030 verification on `b515bc7`, group 11, 2026-12-14.
  [/home/bemcho/.local/state/roadside-queue/4b5c226a47ba4c949f809f7f00e3b15e/run.log](/home/bemcho/.local/state/roadside-queue/4b5c226a47ba4c949f809f7f00e3b15e/run.log)
- **Suggested fix:** Normalize a trailing UTC `Z` to `+00:00` before parsing and
  regress the generated helper against Python 3.10's parser behavior offline.

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.
