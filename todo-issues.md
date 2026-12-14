# Open issues

## The 3 degree section lean is too subtle at walk zoom

- **What and how it shows:** The 3 degree lean of a section that lost a pillar is
  not visible at walk zoom.
- **Where:** Vigil's south section in the `tide-fall-under-lean` shot.
- **Found:** M2 Task 15 visual review, 2026-12-12.
- **Suggested fix:** The spec fixes the lean at 3 degrees. Add a marker if the
  owner chooses one.

## `af-headless home-rerecord --all` cannot create a first `.hashes`

- **What and how it shows:** It skips a log that has no `.hashes`. It takes the
  end tick from the existing `.hashes`. A new fixture needs a hand-seeded
  two-line `.hashes`: `layout N` and one tick line.
- **Where:** `crates/af_headless/src/homes.rs`, home-rerecord.
- **Found:** R057, 2026-12-14.
- **Suggested fix:** Add `home-rerecord LOG --until TICK` for a new fixture.

## `home-rerecord` leaves stale `.log` `data=` headers

- **What and how it shows:** It rewrites only the `.hashes`. After a `data/home`
  change, the data hash in each `.log` header must be updated by hand.
- **Where:** `crates/af_headless/src/homes.rs`, home-rerecord.
- **Found:** R067 (fixtures: home layout v5), 2026-12-14.
- **Suggested fix:** Rewrite the header from the loaded data, or report it as
  stale.

## `af-headless home-replay` warns "recorded with other data" without the hashes

- **What and how it shows:** It does not print the logged and loaded data
  hashes. The R067 repair worker had to read the hash with gdb.
- **Where:** `crates/af_headless/src/homes.rs`, home-replay.
- **Found:** R067 repair, 2026-12-14.
- **Suggested fix:** Print both hashes, as the app's `--home-replay` does.

## `tools/walk_rock_preview.sh` can capture the start shot before the 3D board renders

- **What and how it shows:** `rock-preview-home-start.png` can show the UI on
  black. The F4-reset pixel check then fails at about 80% changed.
- **Where:** `tools/walk_rock_preview.sh`.
- **Found:** R069 integration verify `adaf5811`, 2026-12-14. A guarded retry
  passed.
- **Suggested fix:** agent1's readiness change `03fbfa3` ("qualify Rock City
  startup captures", task/m012-firstframe-sync) addresses this. It is not on
  main yet. Delete this entry when it lands.
