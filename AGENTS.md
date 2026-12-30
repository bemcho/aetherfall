Load the `aetherfall-game-dev` skill first (/home/bemcho/Projects/agentic/agentic-tooling/skills/aetherfall-game-dev/SKILL.md).

# Aetherfall development

The owner's global rules apply. Superpowers documents live in `/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/`.

- Design spec: `/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/specs/2026-12-09-aetherfall-design.md`
- Binding architecture: `/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-00-architecture.md`
- Milestone plans: `/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/`

## Work queues

- Read `todo-new.md` before game work. Add game features and bugs there, work top down in your line, and report relevant open items.
- Read `todo-issues.md` before using or changing project tooling. Record defects in tools, the asset pipeline, builds and playtest setup there.
- Delete each item in the commit that finishes it.

## Simulation and app

- Pin Rust 1.100.0 and use edition 2024. Declare Bevy 0.20.1 once and use one revision for every `gt_*` dependency.
- **Build with every Aetherfall game feature enabled by default.** Keep Cargo defaults, queued playtests and both installers aligned. Include native `walk-ragdoll` with Avian in the on-foot presentation world. Keep physics out of simulation crates. Put developer-only tools such as dynamic linking and file watching in `cargo dev`. Keep unapproved experiments on their own branches.
- **Publish the version the owner approved.** Check the commit, enabled features, city, characters, presets and asset overrides against the playtest. Include all approved assets in a fresh install. Tell the owner about any difference before publishing. Verify the downloadable files and the installer, publish the city first, then the matching main when authorized.
- Keep `af_sim`, `af_bot`, `af_headless`, `af_cards` and `af_home` free of Bevy, floating-point types, hash collections and unsafe code.
- Tick at 20 Hz. Use 0.1 mm positions (`i64`), 0.1 mm/tick speeds (`i32`), thousandths for HP and suppression (`i64`), sixtieths for Aether (`i64`), whole LP (`i32`) and per-mille multipliers (`i32`). Divide toward zero and compare squared distances for range checks. Keep spec values in data files.
- Stamp human and bot commands at tick + 1. Only `Sim::step` changes the simulation. The app reads simulation state and writes transforms.
- Use the names, fields, signatures, pipeline order and tie-breaks in architecture section 3. Phase functions and crate-private helpers take the arguments they need in `(state, data, events, ...)` order. Rule tests use the shared testkit names in section 3.17 when that kit is available.
- Restrict Bevy usage to the app wiring. Build headless app tests with the same `add_*` functions as the plugin.
- Log `Game ready` on entry to `AppState::Match`. With `--agent-playtest`, log `Agent playtest quit shortcut: F12` and quit on F12. `--trace-frames <FILE>` writes one row per frame. Store settings under `$XDG_DATA_HOME`.
- Pan with arrows, the screen edge and middle drag. Leave W, A, S and D free of camera pan.
- Check the `gt_*` template crates before implementing anything: read `arch-readme.md` in `/home/bemcho/Projects/RustWorld/rust-game-template` and the crate at the pinned revision, and use what is there. Every plan names the `gt_*` parts it uses, or says why none fits. Put a general gap into the template first.
- Use supported APIs and give lint expectations a reason. Keep the implementation readable and scoped to the first build in chapter 12.

## Verification

- Work in a linked worktree on a task branch. Keep main local. Run `cargo test -p af_sim -p af_bot -p af_headless -p af_home -p af_cards -p af_tally -p af_news` in the task worktree. Pass test filters after `--`.
- Submit every Bevy or `aetherfall` check, lint, test, gate, build, hand run and walk through the queue workflow (architecture AC32). Keep at most one heavy build and one walk active. Submit from a clean, committed checkout and wait for each result.
- Queue phases are `check` (format and Clippy only: no test compilation, no build), `test` (test execution) and `gate` (format, Clippy, full tests, then `tools/run_tool_tests.sh`: every `tools/test_*.py` and `tools/test_*.sh`, six at a time unless `TOOL_TEST_JOBS` says otherwise, about two minutes; a failing tool test fails the gate and its output is printed after the run). Owner rule 2026-12-12: while developing a task branch run only `check` (Clippy); do not `cargo build` or run `test` on task branches. Finished task branches merge into the `integration` branch; when enough features are there, queue `build`, `test`, `gate` and `verify` on `integration` once and playtest it for real, then merge it into main. Read walk evidence in `verify` or in its kept job output.
- Keep every golden fixture green. A fixture is a `<name>.log` and `<name>.hashes` pair. Re-record through `af-headless rerecord --all` in a dedicated `fixtures: layout vN` commit when the hashed layout changes, or in a commit naming an intended rule change (architecture section 5.2). `--record FILE` writes the log to `FILE` and the hashes to the same path with its extension replaced by `hashes`.
