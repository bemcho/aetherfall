# Open issues

PIN is interim (371c7fd3473749faa78df5ffbf8d9ee237177767); bump to the published style-hooks PIN before Task 11 (UiTheme)

- 2026-12-11, M1 Batch A review: `Cargo.lock` pins yanked `serde_core` 1.0.229 because the offline lockfile was seeded from the template lock. In Task 3's online resolve, run `cargo update -p serde_core`, refresh the pure-crate lock entries, and remove this entry in the same commit.
- 2026-12-11, Task 3 review: Task 14's cell lookup must treat the high deck edge as inside (pick.rs returns local == half at the edge); add a test with a hit at +half.
