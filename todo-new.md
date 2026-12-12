# Game work queue

Game features and bugs, by priority. Work top down within your line, skipping blocked items. Tooling defects, including the asset pipeline and build or playtest setup, go in `todo-issues.md`. Read this queue before starting game work, delete each item in the commit that finishes it and report relevant open items. Each gives the goal, files, proof, source and size (S, M or L).

**Who takes what (2026-12-12).** Take up to five ready items in your line. The bold tags reserve lanes. Mark each claim `[agent-N]` here with its branch and in the Dark Factory journal with `df-note`. Check live runs and task worktrees before another batch. Give each subagent a brief, linked worktree and branch for one item. Hand it back to the lead for merge. Delete the item in its own finishing commit. Keep IDs stable and clear satisfied `needs:` references when deleting.

**Lanes.** [agent-1] B Battles · [agent-2] R R&D workbench · [agent-3] M Theme and assets · [agent-4] [U Elevated UI 1:1 with the mocks](#line-u-elevated-ui-11-with-the-mocks). Spare helpers [agent-5] and [agent-6] take tagged batches by agreement with the lead.

## Open now

- U can start U001 and U002 independently (finish U001 with M005 fonts) and request missing screen designs (U018). Reserve U003 with M001, M002 and M010.

- Fix B001–B006 on `camera-shift-rotate` (reviewed changes through b819a8c, current tip c99f451). Get a fresh review and gate the combined candidate today. The previous green walks predate the findings.
- Land pause-menu → select-fix → playtest-integration → corrected camera, preserving the existing merges. Then start M3. R can repair packsmith and verify the pure Home branch now. M can check the elevation PIN, fonts and audio now.
- **Owner only.** Hand-run merged local main (select, orbit, pause, Settings, resume and tide fall), then push Aetherfall main when satisfied. The Tripo models are the owner's (2026-12-12), so there is no rights-clearance step; approve any Table art credit spend before generation. Handmade kit work can proceed at zero credits.

## Working in parallel

**One machine.** Run `pwq` from the clean committed checkout using the executable in README. Batch at least five changes per gate where possible, otherwise append `--single REASON` with a concrete reason. Share one heavy build and one walk across all lines. Wait with `pwq wait "$JOB"` and record SHA, job and retained evidence. Add the indicated regression or walk when missing. Each test arrow names the assertion to inspect in the full test job. Walks run through `pwq verify`. For all lines, task branches run only `pwq check`. Batch finished branches on `integration` for `pwq build`, `pwq test`, `pwq gate`, `pwq verify` and a real playtest before local `--no-ff` delivery to main. Retain earlier walks and golden hashes. Use each external repo’s own checks.

**One writer per file.** The line lead reserves a shared file in the journal for a small integration commit, rebases on main before merging and edits only that line’s section. If two edits overlap, the second lead waits, rebases, reconciles both contracts with the first and reruns the gate. This covers `Cargo.toml`, `Cargo.lock`, crate manifests, `crates/aetherfall/src/{main,lib,app,args}.rs` (current wiring in lib), `arch-readme.md`, `pwq.json`, `README.md`, `AGENTS.md`, its import pointer `CLAUDE.md` and this queue. Keep the pointer intact. B integrates battle adapters and shared camera hooks, R integrates Home calls and home-only headless handlers, M integrates theme and asset hooks. U reserves mock startup and verify wiring, assembles `mock_ui/{mod,views}.rs` and agrees field and control IDs with R before a board lands. Hand the owning lead a patch for foreign call sites. Helpers own disjoint rows, assets or tests on their branches, with the lead assembling shared modules.

**Reading items.** Each linked heading gives the plan path for its T (task) numbers. Paths below use crate names for `crates/<crate>/src`, bare Rust files for `crates/aetherfall/src` and `home/` for its Home module. Board numbers refer to the [mock canvas](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/mockups/2026-12-11-research-screens/project/canvas.json). Serial items stay with one worker for the stated reason. Wait for plan prerequisites and serialize edits to the same file, including helper batches. A crate prefix followed by `tests/` refers to its integration tests. Bare Python files are in packsmith. Template crate paths start under its `crates/`. Keep direct Cargo build and target directories private to the checkout. Milestone closeouts include the plan’s docs, evidence and acceptance checks.

# Line B: Battles

**[agent-1]** Owns `af_sim`, `af_bot`, battle commands in `af_headless`, battle RON, scenarios and fixtures, app camera, input, selection, sync, views, soldiers, flow, menus, results and battle sound. R supplies Home requests. M supplies styles and the non-battle loop.

## High priority

### Review · [camera findings](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/launch-m2-strait-tide-falls-attempt1-111430-xu7ymhw8/result.md)

- [ ] **[agent-1]** **B001 Reject occluded picks at 5 m.** `input.rs`. `pwq test` → both capsule/deck depth orders. Camera review Important 1. M.
- [ ] **[agent-1]** **B002 Assign Shift and right press once in event order.** `camera.rs`, `input.rs`. `pwq test` → both same-frame orders and quick clicks. Camera review Important 2. M.
- [ ] **[agent-1]** **B003 Raycast live section faces for orders.** `camera.rs`, `input.rs`. `pwq test` → shallow lean hits and departed faces. Camera review Important 3. M.
- [ ] **[agent-1]** **B004 Exercise fog transitions at minimum zoom.** `sync.rs`. `pwq test` → five-tick entry/exit, Pylon and layer isolation. Camera review Nit 1. S.
- [ ] **[agent-1]** **B005 Extract camera setup and edge pan policy.** `camera.rs`. `pwq test` → orbit, pan and playtest gates unchanged. Camera review Nit 2. S.
- [ ] **[agent-1]** **B006 Describe close-range depth eligibility.** `arch-readme.md`. `pwq test` → both depth cases match the text. Camera review Nit 3. S. needs: B001.

### Playtest branches · [reports](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/)

- [ ] **[agent-1]** **B007 Integrate pause-menu 0d150c9 with the Settings limit tracked in Shared T1.** `pause.rs`. `pwq verify` → skeleton pause, focus and resume. Reports pause-menu-rereview2.md. S. Serial, first merge in the playtest stack.
- [ ] **[agent-1]** **B008 Integrate select-fix 256c1da and check ring limits.** `sync.rs`, `select.rs`. `pwq verify` → skeleton at 300 and 1,500 m plus 720×400 at 2×, check the 12 m Vigil cap. Reports select-fix5.md and select-fix-rereview3.md. M. Serial, shares input with pause.
- [ ] **[agent-1]** **B009 Land the reviewed stack through d46a0dd and fixed camera.** `input.rs`, `camera.rs`, `pwq.json`. `pwq verify` → skeleton feet and cap, Shift orbit, F follow and tide-fall replay. Reports camera-shift-rotate.md. M. Serial, preserve both merges and re-review B001–B006.
- [ ] **[agent-1]** **B010 Set BEVY_ASSET_ROOT="$PWD" in both retained binary examples.** `README.md`. `pwq build` then run both examples with fonts loaded. M2 T15 · [hand run](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/briefs/m2-select-bug.md). S.

### Selection follow-up · [known limits](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/select-fix-rereview3.md)

- [ ] **[agent-1]** **B011 Keep capped rings readable on small islands.** `sync.rs`. `pwq verify` → compare Vigil at 1,500 m at both scale factors with a compact fallback. Selection review Important 1. M.
- [ ] **[agent-1]** **B012 Bound overhang beside detached sections.** `sync.rs`. `pwq test` → The Sink's surviving edge supports the ring and retains the fallback. Selection review Important 2. M. Serial, shares B011 geometry.

### [Shared](/home/bemcho/Projects/agentic/superpowers-docs/rust-game-template/plans/2026-12-12-shared-pause-and-selection.md) · template first, then Aetherfall

- [ ] **[agent-1]** **B013 Fix opening-frame Down or Enter before next hover in shared Pause.** `gt_settings/src/plugin/pause.rs`. `pwq test` → mixed keyboard and mouse keep chronological focus. Shared T1. M. See pause-menu-rereview2.md.
- [ ] **[agent-1]** **B014 Extract unit click geometry and selection helpers.** `gt_select/src/`. `pwq test` → hit order and selection parity. Shared T2. M.
- [ ] **[agent-1]** **B015 Use both helpers in the RTS starter.** `starters/rts/src/`. `pwq verify` → starter Pause and selection. Shared T3. M.
- [ ] **[agent-1]** **B016 Publish the verified template revision and tag.** `rust-game-template/Cargo.lock`. `pwq gate` and `pwq verify` then compare remote tag and main SHA. Shared T4. S. Serial, consumers need one published PIN.
- [ ] **[agent-1]** **B017 Adopt one PIN, shared Pause and click selection.** `Cargo.toml`, `Cargo.lock`, `pause.rs`, `input.rs`, `select.rs`. `pwq verify` → skeleton Settings, orders and replay hashes. Shared T5. L. Serial, one PIN needs: B009, B016, M001.

### [M3](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m3-squads-fire-sight.md)

- [ ] **[agent-1]** **B018 Seed squad combat rules and test kit.** `af_sim/squad.rs`, `data/balance.ron`. `pwq test` → layout replay. M3 T1. L. Serial, fixture layout.
- [ ] **[agent-1]** **B019 Measure footprint cover.** `af_sim/grid.rs`. `pwq test` → outcrop boundaries. M3 T2. M.
- [ ] **[agent-1]** **B020 Sample seat vision.** `af_sim/vision.rs`. `pwq test` → five-tick sight. M3 T3. M.
- [ ] **[agent-1]** **B021 Choose targets and damage.** `af_sim/combat.rs`. `pwq test` → ties and armour. M3 T4. M.
- [ ] **[agent-1]** **B022 Resolve timed volleys.** `af_sim/combat.rs`. `pwq test` → set time, accumulator and losses. M3 T5. L.
- [ ] **[agent-1]** **B023 Apply suppression.** `af_sim/combat.rs`. `pwq test` → Pinned movement and recovery. M3 T6. M.
- [ ] **[agent-1]** **B024 Issue combat orders.** `af_sim/command.rs`. `pwq test` → attack-move halt and Hold. M3 T7. M.
- [ ] **[agent-5]** **B025 Record plateau_firefight.** `data/scenarios/plateau_firefight.ron`. `pwq test` → goldens and 20-a-side timings. M3 T8. M.
- [ ] **[agent-1]** **B026 Hide unseen squads and cells.** `fog.rs`, `sync.rs`. `pwq test` → seat switches reveal only visible units. M3 T9. M.
- [ ] **[agent-1]** **B027 Group box and double-click selections.** `select.rs`, `input.rs`. `pwq test` → control group recall. M3 T10. M.
- [ ] **[agent-1]** **B028 Route A, H and smart clicks.** `pick.rs`, `input.rs`. `pwq test` → tick + 1 orders. M3 T11. M.
- [ ] **[agent-1]** **B029 Show losses and incoming fire.** `readout.rs`, `hud.rs`. `pwq test` → bars, tracers and ping expiry. M3 T12. M.
- [ ] **[agent-1]** **B030 Accept deck combat.** `pwq.json`. `pwq verify` → firefight hashes. M3 T13. M. Serial, combined walk.

### [M3R](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-12-unit-ragdoll-soldiers.md) · revision in flight · reconcile task anchors before claiming, use the scaled Roadside port

- [ ] **[agent-1]** **B031 Measure simultaneous falls before choosing capacity.** `soldiers/probe.rs`, `pwq.json`. `pwq verify` → --soldier-probe frame and solver percentiles. M3R T1. L. Serial, performance decides tier.
- [ ] **[agent-1]** **B032 Port scaled Roadside soldier assets and fallback.** `assets/models/shells/`, `soldiers/assets.rs`. `pwq test` → missing asset fallback and dimensions. M3R T2. L. The Tripo models are the owner's (2026-12-12): record provenance only.
- [ ] **[agent-1]** **B033 Transfer each loss once.** `soldiers/events.rs`, `sync.rs`. `pwq test` → multiple steps per frame. M3R T3. M.
- [ ] **[agent-1]** **B034 Keep one selectable Hand.** `pick.rs`, `readout.rs`. `pwq test` → follow and select five bodies as one. M3R T4. M.
- [ ] **[agent-1]** **B035 Animate five stable slots.** `soldiers/formation.rs`, `soldiers/lod.rs`. `pwq test` → budget and foot placement. M3R T5. L.
- [ ] **[agent-1]** **B036 Port scaled Roadside ragdoll and retirement.** `soldiers/physics.rs`, `soldiers/surfaces.rs`. `pwq test` → finite edge contacts and cleanup. M3R T6. L.
- [ ] **[agent-1]** **B037 Accept the soldier port.** `pwq.json`, `data/scenarios/`. `pwq verify` → shell-close, shell-fight, shell-edge, shell-load and shell-fallback traces and replay parity. M3R T7. L. Serial, before M4.

## Medium priority

### [M4](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m4-economy-buildings-lift.md)

- [ ] **[agent-1]** **B038 Seed buildings and Command Cores.** `af_sim/build.rs`. `pwq test` → starting layout and goldens. M4 T1. L. Serial, layout.
- [ ] **[agent-1]** **B039 Compute lift and supply.** `af_sim/lift.rs`. `pwq test` → load limits. M4 T2. M.
- [ ] **[agent-1]** **B040 Guard placement.** `af_sim/build.rs`. `pwq test` → invalid footprints refused. M4 T3. M.
- [ ] **[agent-1]** **B041 Construct placed buildings.** `af_sim/build.rs`. `pwq test` → completion tick. M4 T4. M.
- [ ] **[agent-1]** **B042 Sell and clear footprints.** `af_sim/build.rs`. `pwq test` → walking squads stay valid. M4 T5. M.
- [ ] **[agent-1]** **B043 Pay Refinery income.** `af_sim/economy.rs`. `pwq test` → trickle and floods. M4 T6. M.
- [ ] **[agent-1]** **B044 Queue Barracks production.** `af_sim/economy.rs`. `pwq test` → blocked spawn and cost. M4 T7. M.
- [ ] **[agent-1]** **B045 Unlock Armory upgrades.** `af_sim/economy.rs`. `pwq test` → Tier 2 and reinforced Pylon. M4 T8. M.
- [ ] **[agent-1]** **B046 Target buildings.** `af_sim/combat.rs`. `pwq test` → structure damage. M4 T9. M.
- [ ] **[agent-1]** **B047 Remove swallowed buildings.** `af_sim/fall.rs`. `pwq test` → section loss cleanup. M4 T10. M.
- [ ] **[agent-1]** **B048 Resolve Walls and sight.** `af_sim/vision.rs`. `pwq test` → cover and blocked paths. M4 T11. M.
- [ ] **[agent-5]** **B049 Record west_opening.** `af_sim/tests/golden.rs`. `pwq test` → opening replay. M4 T12. M.
- [ ] **[agent-1]** **B050 Show building fog and economy.** `hud.rs`, `sync.rs`. `pwq test` → visible load and income. M4 T13. M.
- [ ] **[agent-1]** **B051 Preview builds and Sell.** `build_tool.rs`, `panels.rs`. `pwq test` → ghost validity and sale. M4 T14. M.
- [ ] **[agent-1]** **B052 Control production panels.** `panels.rs`. `pwq test` → Barracks and Armory actions. M4 T15. M.
- [ ] **[agent-1]** **B053 Accept the opening.** `pwq.json`. `pwq verify` → opening build and replay. M4 T16. M. Serial, milestone proof.

### [M5](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m5-links-underside.md)

- [ ] **[agent-1]** **B054 Seed link and grapple state.** `af_sim/links.rs`. `pwq test` → NotTargetable and layout replay. M5 T1. L. Serial, layout.
- [ ] **[agent-1]** **B055 Construct bridges.** `af_sim/links.rs`. `pwq test` → legal sockets and heads. M5 T2. M.
- [ ] **[agent-1]** **B056 Support span occupancy.** `af_sim/links/span.rs`. `pwq test` → entry and exit. M5 T3. M.
- [ ] **[agent-1]** **B057 Grapple between layers.** `af_sim/links/grapple.rs`. `pwq test` → transfer guards. M5 T4. M.
- [ ] **[agent-1]** **B058 Route link journeys.** `af_sim/nav.rs`. `pwq test` → deterministic paths. M5 T5. L.
- [ ] **[agent-1]** **B059 Cut or shoot heads.** `af_sim/links/cut.rs`. `pwq test` → Cut eligibility. M5 T6. M.
- [ ] **[agent-1]** **B060 Resolve bridge loss.** `af_sim/links/span.rs`. `pwq test` → falls and replan. M5 T7. M.
- [ ] **[agent-1]** **B061 Separate sight and fire by place.** `af_sim/{vision,combat}.rs`. `pwq test` → cross-layer exclusions. M5 T8. M.
- [ ] **[agent-1]** **B062 Target pillars and Gravity Cores.** `af_sim/combat.rs`. `pwq test` → fall fixture unchanged where required. M5 T9. M.
- [ ] **[agent-5]** **B063 Record plateau_raid.** `data/scenarios/plateau_raid.ron`. `pwq test` → replay and reference timing. M5 T10. M.
- [ ] **[agent-1]** **B064 Show links and Lip markers.** `scene.rs`, `sync.rs`. `pwq test` → socket alignment. M5 T11. M.
- [ ] **[agent-1]** **B065 Route B, C and G.** `link_orders.rs`, `input.rs`. `pwq test` → smart link orders. M5 T12. M.
- [ ] **[agent-1]** **B066 Toggle Underside.** `underside.rs`. `pwq test` → picking follows layer. M5 T13. M.
- [ ] **[agent-1]** **B067 Support soldiers on moving spans.** `soldiers/surfaces.rs`. `pwq test` → span removal drops bodies. M3R T8. M.
- [ ] **[agent-1]** **B068 Accept the raid.** `pwq.json`. `pwq verify` → raid replay and layer changes. M5 T14. M. Serial, milestone proof.

### [M6](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m6-ownership-capture-match-end.md)

- [ ] **[agent-1]** **B069 Derive island owners.** `af_sim/capture.rs`. `pwq test` → layout hashes and ownership. M6 T1. M. Serial, layout.
- [ ] **[agent-1]** **B070 Count owned neutral lift.** `af_sim/lift.rs`. `pwq test` → supply after capture. M6 T2. S.
- [ ] **[agent-1]** **B071 Time unowned captures.** `af_sim/capture.rs`. `pwq test` → interruption resets. M6 T3. M.
- [ ] **[agent-1]** **B072 Capture enemy Pylons.** `af_sim/capture.rs`. `pwq test` → zero HP, relight, restore and seal. M6 T4. L.
- [ ] **[agent-1]** **B073 Transfer owner effects.** `af_sim/economy.rs`. `pwq test` → queues, floods and sight. M6 T5. M.
- [ ] **[agent-1]** **B074 Detach after 20 seconds.** `af_sim/lift.rs`. `pwq test` → threshold tick. M6 T6. M.
- [ ] **[agent-1]** **B075 Resolve three match endings.** `af_sim/outcome.rs`. `pwq test` → standing and tie order. M6 T7. M.
- [ ] **[agent-1]** **B076 Track MatchStats.** `af_sim/outcome.rs`. `pwq test` → loss counters. M6 T8. M.
- [ ] **[agent-5]** **B077 Stage capture_and_overload.** `af_sim/tests/golden.rs`. `pwq test` → golden plus two scenarios. M6 T9. M.
- [ ] **[agent-1]** **B078 Expose capture state.** `sync.rs`, `hud.rs`. `pwq test` → colours, fog and countdown. M6 T10. M.
- [ ] **[agent-1]** **B079 Add Core alert and Surrender to Pause.** `menu.rs`, `hud.rs`. `pwq test` → confirmation and resume. M6 T11. M.
- [ ] **[agent-1]** **B080 Show results.** `menu.rs`, `text.rs`. `pwq test` → outcome and F12. M6 T12. M.
- [ ] **[agent-1]** **B081 Reconcile casualties with results.** `soldiers/events.rs`. `pwq test` → MatchStats parity. M3R T8. M.
- [ ] **[agent-1]** **B082 Accept match endings.** `pwq.json`. `pwq verify` → capture-end and capture-end-timeout. M6 T13. M. Serial, milestone proof.

## Low priority

### [M7](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m7-opponent-duels.md)

- [ ] **[agent-1]** **B083 Configure bot roles.** `data/balance.ron`, `af_bot/`. `pwq test` → interface smoke. M7 T1. M.
- [ ] **[agent-1]** **B084 Step bots through first build.** `af_bot/run.rs`. `pwq test` → queue step 1. M7 T2. M.
- [ ] **[agent-1]** **B085 Train first line squad.** `af_bot/queue.rs`. `pwq test` → step 2. M7 T3. S.
- [ ] **[agent-1]** **B086 Capture and hold next island.** `af_bot/orders.rs`. `pwq test` → bridge jobs. M7 T4. M.
- [ ] **[agent-1]** **B087 Schedule opening steps 4–6.** `af_bot/queue.rs`. `pwq test` → build order. M7 T5. M.
- [ ] **[agent-5]** **B088 Trace both openings.** `af_bot/tests/opening.rs`. `pwq test` → both seats repeat. M7 T6. M.
- [ ] **[agent-1]** **B089 Advance the lane.** `af_bot/orders.rs`. `pwq test` → Refinery and holder assignment. M7 T7. M.
- [ ] **[agent-1]** **B090 Build rear bridge.** `af_bot/orders.rs`. `pwq test` → expansion trace. M7 T8. M.
- [ ] **[agent-1]** **B091 Retreat from floods.** `af_bot/squads.rs`. `pwq test` → Sink timing. M7 T9. M.
- [ ] **[agent-1]** **B092 Launch 12-minute raid.** `af_bot/orders.rs`. `pwq test` → 12:00 orders. M7 T10. M.
- [ ] **[agent-1]** **B093 Launch assault.** `af_bot/orders.rs`. `pwq test` → 20:00 orders. M7 T11. M.
- [ ] **[agent-1]** **B094 Raid below Outer.** `af_bot/squads.rs`. `pwq test` → raider route. M7 T12. M.
- [ ] **[agent-1]** **B095 Answer Lip markers.** `af_bot/orders.rs`. `pwq test` → defender response. M7 T13. M.
- [ ] **[agent-1]** **B096 Record full bot matches.** `af_headless/matches.rs`. `pwq test` → both golden matches. M7 T14. L.
- [ ] **[agent-1]** **B097 Report batch measures.** `af_sim/measures.rs`, `data/playtest.ron`. `pwq test` → repeatable batch totals. M7 T15. M.
- [ ] **[agent-1]** **B098 Script duels.** `af_headless/duels.rs`. `pwq test` → duel verdicts. M7 T16. M.
- [ ] **[agent-1]** **B099 Enable --bot.** `driver.rs`, `args.rs`. `pwq test` → seat ownership. M7 T17. M.
- [ ] **[agent-1]** **B100 Exercise soldiers in bot replay.** `soldiers/formation.rs`. `pwq test` → recorded bot loss parity. M3R T8. M.
- [ ] **[agent-1]** **B101 Measure balance and timing.** `pwq.json`. `pwq verify` → bot-match plus batch and duel report. M7 T18. L. Serial, final measurements.

### [M8](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m8-interface-playtest.md) · needs: M001 for first commit

- [ ] **[agent-1]** **B102 Guard faction wording and colours.** `text.rs`, `convert.rs`. `pwq test` → wording tests. M8 T1. S.
- [ ] **[agent-1]** **B103 Summarize measured runs.** `af_headless/main.rs`, `af_headless/tests/summary.rs`. `pwq test` → summary totals. M8 T2. M.
- [ ] **[agent-1]** **B104 Lay out the battle strip.** `strip.rs`. `pwq test` → projection bounds. M8 T3. M.
- [ ] **[agent-1]** **B105 Draw the strip.** `strip_ui.rs`. `pwq test` → marker positions. M8 T4. M.
- [ ] **[agent-1]** **B106 Pan from strip pings.** `strip_ui.rs`. `pwq test` → click and ping expiry. M8 T5. M.
- [ ] **[agent-1]** **B107 Wire match lifecycle.** `flow.rs`. `pwq test` → seat, teardown, pause and F12. M8 T6. L. Serial, Home consumes flow.
- [ ] **[agent-1]** **B108 Pick a faction.** `screens.rs`, `menu.rs`. `pwq test` → both starts. M8 T7. M.
- [ ] **[agent-1]** **B109 Show Codex.** `screens.rs`, `menu.rs`. `pwq test` → return navigation. M8 T8. M.
- [ ] **[agent-1]** **B110 Save results measures.** `screens.rs`, `menu.rs`. `pwq test` → --measures rows. M8 T9. M.
- [ ] **[agent-1]** **B111 Mix battle cues.** `cues.rs`. `pwq test` → three alerts and band levels. M8 T10. M.
- [ ] **[agent-1]** **B112 Switch audio at battle boundaries.** `audio.rs`. `pwq test` → four battle loops, no bed in combat, one bed elsewhere including Pause and Results. M8 T11. M. needs: M009.
- [ ] **[agent-1]** **B113 Audit HUD requirement 104.** `hud.rs`, `data/scenarios/hud_audit.ron`. `pwq test` → all HUD states. M8 T12. M.
- [ ] **[agent-5]** **B114 Measure late match.** `show.rs`, `pwq.json`. `pwq verify` → perf frame and step thresholds. M8 T13. M.
- [ ] **[agent-5]** **B115 Package playtest instructions.** `playtest/`, `README.md`. `pwq verify` → full steps reproduce sheet. M8 T14. M.
- [ ] **[agent-1]** **B116 Accept first playable.** `pwq.json`. `pwq verify` → full, replay, sound and person checks. M8 T15. L. Serial, unlocks Home.

## Merge train

Reconcile the playtest stack with main once, preserving d46a0dd ancestry. Gate and verify skeleton and tide-fall before and after the local merge. Ring follow-ups can land with M3. Shared T1–4 can run in the template in parallel. Take T5 after the stack and published elevation support. Then M3 → M3R → M4 → M5 → M6 → M7 → M8, one gate and verify per milestone using the final walk above. Include M3R T8 in the M5, M6 and M7 gates. Do not downgrade a newer shared PIN.

# Line R: R&D workbench

**[agent-2]** Owns `af_home`, `af_cards`, `af_tally`, `af_news`, `af_packsmith`, home headless commands, `data/home/` except table_art.ron, card packs, tally and feed data, packsmith and `home/` except art and presentation modules. Owns actions, state, live projections into U’s plain view models, semantic scene roots and walk staging. B lands requested battle-side edits in reserved integration commits. R mounts U’s screens and binds drag, drop, Enter and save. M checks their live styling.

## High priority

### [M15](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m15-content-pipeline.md) · 5 Library · [packsmith review](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/launch-m15-workshop-attempt1-111430-79dgf4bd/result.md) · [workshop status](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/m15-workshop-a.md)

Tasks 8–9 already exist on packsmith `m15-workshop` (60de64e). These are release prerequisites in that repo. R001–R004 are serial because they share the refusal path. Keep scanner defects and workshop follow-ups in its own issue queue.

- [ ] **[agent-2]** **R001 Scan maximal runs once with a named predicate.** `draft.py`. `python3 -m unittest discover -s tests -v` → repeated prefixes, 19/20 boundary and year controls. M15 T9 B1/N2 · 5 Library. M.
- [ ] **[agent-2]** **R002 Check known values and shapes at every distinct URL decoding.** `draft.py`. `python3 -m unittest discover -s tests -v` → encoded refusals. M15 T9 I1 · 5 Library. M.
- [ ] **[agent-2]** **R003 Decode JSON surrogate pairs before persistence.** `draft.py`. `python3 -m unittest discover -s tests -v` → paired escape refusal leaves no secret. M15 T9 I2 · 5 Library. M.
- [ ] **[agent-2]** **R004 Document embedded-key exception and reconcile issue queue.** `README.md`, `todo-issues.md`. `python3 -m unittest discover -s tests -v` → prose and embedded controls. M15 T9 N1 · 5 Library. S.
- [ ] **[agent-2]** **R005 Deliver reviewed packsmith branch, merge and push its main.** `packsmith/`. `python3 -m unittest discover -s tests -v` → green suite and remote SHA matches local main. M15 T8–9 · 5 Library. S. Serial, re-review R001–R004 first.

### [M9](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m9-home-skeleton.md) · 1 Home HUD

- [ ] **[agent-2]** **R006 Verify existing T1–5 at f26e162 without rebuilding the features.** `af_home/`, `af_headless/homes.rs`. `pwq test` → home_clock_days and CLI replay. M9 branch verification · 1 Home HUD. S. m9-tasks-1-5.md, retain m9-home-skeleton.
- [ ] **[agent-2]** **R007 Enter Home from menu with flags, Escape and F12.** `home/mod.rs`, `args.rs`. `pwq test` → Home ready and exit. M9 T6 · 1 Home HUD. M. needs: B116, R006.
- [ ] **[agent-2]** **R008 Load Table layout and words.** `home/layout.rs`, `data/home/{table,text}.ron`. `pwq test` → invalid anchors refused. M9 T7 · 1 Home HUD. M.
- [ ] **[agent-2]** **R009 Drive Home at 4 Hz.** `home/driver.rs`, `home/input.rs`. `pwq test` → speed keys and save path. M9 T8 · 1 Home HUD. M.
- [ ] **[agent-2]** **R010 Supply Home CameraBounds to B.** `home/layout.rs`, `camera.rs`. `pwq test` → Table and battle clamps independent. M9 T9 · 1 Home HUD. M.
- [ ] **[agent-2]** **R011 Stage grey Table with clock and daylight.** `home/{scene,light,hud}.rs`. `pwq test` → day/night date changes. M9 T10 · 1 Home HUD. M.
- [ ] **[agent-2]** **R012 Start and return via MatchRequest.** `home/mod.rs`, `flow.rs`. `pwq test` → return restores Home. M9 T11 · 1 Home HUD. M. Serial, B adapter.
- [ ] **[agent-2]** **R013 Travel with F9.** `home/travel.rs`. `pwq test` → three-second fades. M9 T12 · 1 Home HUD. M.
- [ ] **[agent-2]** **R014 Deliver Home skeleton.** `pwq.json`. `pwq verify` → home-skeleton round trip. M9 T13 · 1 Home HUD. M. Serial, gate resumed branch.

### [M10](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m10-ledger-benches-shelf.md) · 1 Home HUD

- [ ] **[agent-2]** **R015 Seed af_cards tree and ledger layout.** `af_cards/`, `data/home/tree_pla.ron`. `pwq test` → tree load and goldens. M10 T1 · 1 Home HUD. L. Serial, layout.
- [ ] **[agent-6]** **R016 Add Salt-packed Seals.** `af_cards/pattern.rs`, `data/home/pattern_book.ron`. `pwq test` → T12 Kit VP. M10 T2 · 1 Home HUD. S.
- [ ] **[agent-2]** **R017 Credit dusk income.** `af_home/purse.rs`. `pwq test` → purse balances. M10 T3 · 1 Home HUD. M.
- [ ] **[agent-2]** **R018 Run both Bench jobs.** `af_home/jobs.rs`. `pwq test` → Long Count proof and nets credit. M10 T4 · 1 Home HUD. M.
- [ ] **[agent-2]** **R019 Stop and resume kite Trial.** `af_home/jobs.rs`. `pwq test` → Ready a use after proof. M10 T5 · 4 Trial. M.
- [ ] **[agent-2]** **R020 Grow Garden shelves.** `af_home/shelf.rs`. `pwq test` → two Plot limits. M10 T6 · 1 Home HUD. M.
- [ ] **[agent-6]** **R021 Record both Bench fixtures.** `af_home/tests/golden.rs`. `pwq test` → long_count_day10 and shelves_and_nets. M10 T7 · 1 Home HUD. M.
- [ ] **[agent-2]** **R022 Replay held Home actions.** `home/driver.rs`. `pwq test` → paused command hashes. M10 T8 · 1 Home HUD. M.
- [ ] **[agent-2]** **R023 Select places and stop with S.** `home/pick.rs`, `home/input.rs`. `pwq test` → hit and stop actions. M10 T9 · 1 Home HUD. M.
- [ ] **[agent-2]** **R024 Expose hall progress, kite and case.** `home/views.rs`. `pwq test` → Bench state transitions. M10 T10 · 1 Home HUD. M.
- [ ] **[agent-2]** **R025 Assign from tree wall.** `home/tree_wall.rs`. `pwq test` → hall and panel drops. M10 T11 · 2 Tree wall. L.
- [ ] **[agent-2]** **R026 Build shelves via B.** `home/input.rs`, `home/views.rs`. `pwq test` → invalid plot notice. M10 T12 · 1 Home HUD. M.
- [ ] **[agent-2]** **R027 Accept Long Count.** `pwq.json`. `pwq verify` → home-long-count. M10 T13 · 1 Home HUD. M. Serial, milestone proof.

### [M15](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m15-content-pipeline.md) · 5 Library · parallel after M10 T1 · T10–14 in packsmith

- [ ] **[agent-6]** **R028 Define cards and slice tags.** `af_cards/card.rs`, `af_cards/tags.rs`. `pwq test` → valid tags only. M15 T1 · 5 Library. M.
- [ ] **[agent-2]** **R029 Load fixture and empty packs.** `af_cards/pack.rs`, `packs/slice/`. `pwq test` → stamp and placeholder. M15 T2 · 5 Library. M.
- [ ] **[agent-2]** **R030 Price one-sentence rows.** `af_cards/price.rs`, `data/cards/bands.ron`. `pwq test` → check 27 bands. M15 T3 · 5 Library. M.
- [ ] **[agent-2]** **R031 Build checker and sync workshop tables.** `af_packsmith/main.rs`, `af_packsmith/tests/fixtures/tables/`. `pwq test` → check 1 and quoted TSV, then T8 table diff. M15 T4 · 5 Library. M.
- [ ] **[agent-6]** **R032 Enforce schema and fact checks.** `af_packsmith/checks.rs`. `pwq test` → 4–6 and 12–14 refusal rows. M15 T5 · 5 Library. M.
- [ ] **[agent-6]** **R033 Enforce licence and game checks.** `af_packsmith/checks.rs`. `pwq test` → one refusal per remaining check. M15 T6 · 5 Library. M.
- [ ] **[agent-2]** **R034 Build pack and credits.** `af_packsmith/build.rs`. `pwq test` → repeatable outputs. M15 T7 · 5 Library. M.
- [ ] **[agent-2]** **R035 Verify live sets and harvest shortlist.** `config.toml`, `shortlist.py`. `python3 -m unittest discover -s tests -v` plus T8 Step 5 live ListSets and `python3 measures.py shortlist candidates/pla.tsv` → twelve candidates. M15 T10 · 5 Library. M. needs: R005.
- [ ] **[agent-6]** **R036 Draft twelve permitted sources once.** `sources.py`, `draft.py`, `cards-src/`. `python3 -m unittest discover -s tests -v` → retry skips prior attempts and preserves approvals. M15 T11 · 5 Library. L.
- [ ] **[agent-2]** **R037 Run independent capped checks and retraction lookup.** `check.py`, `retraction.py`. `python3 -m unittest discover -s tests -v` → check receipts and retraction cases. M15 T12 · 5 Library. L. Serial, recorded cap.
- [ ] **[agent-2]** **R038 Select six after one rewrite at most.** `curate.py`. `python3 -m unittest discover -s tests -v` and `python3 measures.py checks reports/checks.tsv` → six signed, discards recorded. M15 T13 · 5 Library. M.
- [ ] **[agent-6]** **R039 Prepare five checked Primers.** `primers.py`, `cards-src/`. `python3 -m unittest discover -s tests -v` → five approvals with model records. M15 T14 · 5 Library. L.
- [ ] **[agent-2]** **R040 Ship measured eleven-card pack.** `packs/slice/`. `pwq test` → builtin_slice loads all cards and credits. M15 T15 · 5 Library. L. Serial, signed inputs only.

## Medium priority

### [M11](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m11-board-hud.md) · 1 Home HUD · T1 belongs to M

- [ ] **[agent-2]** **R041 Extend ledger and rules.** `af_home/ledger.rs`. `pwq test` → layout replay. M11 T2 · 1 Home HUD. M. Serial, layout.
- [ ] **[agent-2]** **R042 Apply clamped measures.** `af_home/measures.rs`. `pwq test` → cause lines, Trust, Accord and Hearth. M11 T3 · 1 Home HUD. M.
- [ ] **[agent-2]** **R043 Project 45 Docket days.** `af_home/docket.rs`. `pwq test` → both seams. M11 T4 · 1 Home HUD. M.
- [ ] **[agent-6]** **R044 Stage four board states.** `af_home/testkit.rs`, `data/home/saves/`. `pwq test` → walk log replay. M11 T5 · 1 Home HUD. M.
- [ ] **[agent-6]** **R045 Load HUD words and anchors.** `home/text.rs`, `data/home/text.ron`. `pwq test` → missing keys rejected. M11 T6 · 1 Home HUD. S.
- [ ] **[agent-2]** **R046 Provide one HUD model.** `home/hud_model.rs`. `pwq test` → staged snapshots. M11 T7 · 1 Home HUD. M.
- [ ] **[agent-2]** **R047 Bind purse and board.** `home/hud.rs`. `pwq test` → balances match model. M11 T8 · 1 Home HUD. M. needs: M011.
- [ ] **[agent-2]** **R048 Bind Docket and Covenant stack.** `home/hud.rs`. `pwq test` → projected days. M11 T9 · 1 Home HUD. M.
- [ ] **[agent-2]** **R049 Route selection and Tab alerts.** `home/hud.rs`. `pwq test` → Weigh House focus. M11 T10 · 1 Home HUD. M.
- [ ] **[agent-2]** **R050 Connect places and Watch Stair.** `home/scene.rs`, `home/watch.rs`. `pwq test` → V and nine names. M11 T11 · 1 Home HUD. M.
- [ ] **[agent-2]** **R051 Accept T4.** `pwq.json`. `pwq verify` → home-board. M11 T12 · 1 Home HUD. M. Serial, milestone proof.

### [M12](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m12-tender-call-match.md) · 3 Tender

- [ ] **[agent-2]** **R052 Add Tender ledger and commands.** `af_home/ledger.rs`. `pwq test` → layout replay. M12 T1 · 3 Tender. M. Serial, layout.
- [ ] **[agent-2]** **R053 Translate match reports.** `af_home/report.rs`. `pwq test` → home verdicts. M12 T2 · 3 Tender. M.
- [ ] **[agent-2]** **R054 Offer three Tender effects.** `af_home/tender.rs`. `pwq test` → slice_effect options. M12 T3 · 3 Tender. M.
- [ ] **[agent-2]** **R055 File Tender.** `af_home/tender.rs`. `pwq test` → Keepers, rival and peg. M12 T4 · 3 Tender. M.
- [ ] **[agent-2]** **R056 Gate Call and record outcome.** `af_home/weighing.rs`. `pwq test` → RecordWeighing once. M12 T5 · 3 Tender. M.
- [ ] **[agent-6]** **R057 Record tender_each_area.** `af_home/tests/golden.rs`. `pwq test` → area replays. M12 T6 · 3 Tender. M.
- [ ] **[agent-2]** **R058 Accept report or bots seed.** `af_headless/homes.rs`. `pwq test` → both CLI paths. M12 T7 · 3 Tender. M.
- [ ] **[agent-2]** **R059 Supply weighing request to B.** `flow.rs`. `pwq test` → T5 standard start. M12 T8 · 3 Tender. M.
- [ ] **[agent-2]** **R060 Wire Tender and case.** `home/cards.rs`. `pwq test` → file choice seals. M12 T9 · 3 Tender. M.
- [ ] **[agent-2]** **R061 Expose Fallow, flagships and Vault.** `home/scene.rs`. `pwq test` → rival line and cards. M12 T10 · 3 Tender. M.
- [ ] **[agent-2]** **R062 Trigger Call travel.** `home/script.rs`, `home/input.rs`. `pwq test` → Nadia, Cradle and Enter. M12 T11 · 3 Tender. M.
- [ ] **[agent-2]** **R063 Add Back to Table and extra lines via B.** `screens.rs`, `menu.rs`. `pwq test` → battle-only results unchanged. M12 T12 · 3 Tender. M. Serial, results adapter.
- [ ] **[agent-2]** **R064 Record return in Home.** `home/travel.rs`. `pwq test` → observer applies two lines once. M12 T13 · 3 Tender. M.
- [ ] **[agent-2]** **R065 Expose visor lights and avatar text via B.** `readout.rs`, `data/text.ron`. `pwq verify` → visor. M12 T14 · 3 Tender. M.
- [ ] **[agent-2]** **R066 Accept Weighing.** `pwq.json`. `pwq verify` → home-call round trip. M12 T15 · 3 Tender. L. Serial, milestone proof.

### [M13](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m13-say-covenant-save.md) · 6 Say

- [ ] **[agent-2]** **R067 Seed covenant ledger.** `af_home/ledger.rs`. `pwq test` → layout replay. M13 T1 · 6 Say. M. Serial, layout.
- [ ] **[agent-2]** **R068 Apply Season Tables.** `af_home/covenant.rs`. `pwq test` → use income. M13 T2 · 6 Say. M.
- [ ] **[agent-2]** **R069 Resolve hold and Dissent.** `af_home/weighing.rs`. `pwq test` → report matrix. M13 T3 · 6 Say. M.
- [ ] **[agent-2]** **R070 Move Trust at Say.** `af_home/covenant.rs`. `pwq test` → Trust deltas. M13 T4 · 6 Say. M.
- [ ] **[agent-2]** **R071 Order day 16 dawn.** `af_home/sim.rs`. `pwq test` → Say sequence. M13 T5 · 6 Say. M.
- [ ] **[agent-2]** **R072 Burn lamp rings.** `af_home/covenant.rs`. `pwq test` → one per dawn. M13 T6 · 6 Say. S.
- [ ] **[agent-2]** **R073 Persist Home.** `af_home/save.rs`. `pwq test` → save round trip. M13 T7 · 6 Say. M.
- [ ] **[agent-6]** **R074 Stage T6 matrix.** `af_home/tests/golden.rs`, `data/home/saves/`. `pwq test` → say_* replays. M13 T8 · 6 Say. M.
- [ ] **[agent-2]** **R075 Load --continue and save at checkpoints.** `home/save_slot.rs`. `pwq test` → reload preserves state. M13 T9 · 6 Say. M.
- [ ] **[agent-2]** **R076 Present Say decisions.** `home/cards.rs`, `home/covenant_scene.rs`. `pwq test` → Cantor and Tally text. M13 T10 · 6 Say. M.
- [ ] **[agent-2]** **R077 Enable day 16 Bench controls.** `home/input.rs`. `pwq test` → 3× speed. M13 T11 · 6 Say. M.
- [ ] **[agent-2]** **R078 Bind use props and notice.** `home/covenant_scene.rs`. `pwq test` → ribbon status. M13 T12 · 6 Say. M.
- [ ] **[agent-2]** **R079 Expose covenant read model.** `home/hud_model.rs`. `pwq test` → lamp, Wall and Docket agree. M13 T13 · 6 Say. M.
- [ ] **[agent-2]** **R080 Accept covenant.** `pwq.json`. `pwq verify` → home-say and reload. M13 T14 · 6 Say. M. Serial, milestone proof.

### [M14](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m14-free-use-close.md) · 7 Summary

- [ ] **[agent-2]** **R081 Add closed state.** `af_home/ledger.rs`. `pwq test` → closed save guards. M14 T1 · 7 Summary. M.
- [ ] **[agent-2]** **R082 Offer Ready a use.** `af_home/jobs.rs`. `pwq test` → day 16 boundary. M14 T2 · 2 Tree wall. M.
- [ ] **[agent-2]** **R083 Expire lamp.** `af_home/covenant.rs`. `pwq test` → day 31/46 Trust and prompt. M14 T3 · 7 Summary. M.
- [ ] **[agent-2]** **R084 Apply free-use choices.** `af_home/command.rs`. `pwq test` → T7 outcomes. M14 T4 · 7 Summary. M.
- [ ] **[agent-2]** **R085 Schedule Echo.** `af_home/covenant.rs`. `pwq test` → one day 35 alert. M14 T5 · 7 Summary. M.
- [ ] **[agent-2]** **R086 Close Month.** `af_home/sim.rs`. `pwq test` → day 46 transition. M14 T6 · 7 Summary. M.
- [ ] **[agent-2]** **R087 Compute summary and Aims.** `af_home/summary.rs`. `pwq test` → T13 oracle. M14 T7 · 7 Summary. M.
- [ ] **[agent-6]** **R088 Stage free_use_close.** `data/home/saves/`, `af_headless/homes.rs`. `pwq test` → day 46 summary replay. M14 T8 · 7 Summary. M.
- [ ] **[agent-2]** **R089 Wire Ready and free-use panel.** `home/cards.rs`, `home/scene.rs`. `pwq test` → props and extinguished lamp. M14 T9 · 7 Summary. M.
- [ ] **[agent-2]** **R090 Deliver close dialog and saved summary.** `home/cards.rs`, `home/driver.rs`. `pwq verify` → home-free-use and closed reload. M14 T10 · 7 Summary. L. Serial, final save transition.

### [M16](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m16-ask-a-question.md) · 4 Trial · test pack allowed while content is pending

- [ ] **[agent-2]** **R091 Pass pack through Home state.** `af_home/sim.rs`. `pwq test` → layout replay. M16 T1 · 4 Trial. L. Serial, needs: R031.
- [ ] **[agent-2]** **R092 Implement deterministic H.** `af_cards/hash.rs`. `pwq test` → hash vectors. M16 T2 · 4 Trial. S. May land early after M10.
- [ ] **[agent-2]** **R093 Draw leads from test pack.** `af_cards/draw.rs`. `pwq test` → seeded draws. M16 T3 · 4 Trial. M.
- [ ] **[agent-2]** **R094 Offer and fund a question.** `af_home/question.rs`. `pwq test` → cost and eligibility. M16 T4 · 2 Tree wall. M.
- [ ] **[agent-2]** **R095 Resolve Trial pick or default.** `af_home/question.rs`. `pwq test` → two leads and proof. M16 T5 · 4 Trial. M.
- [ ] **[agent-2]** **R096 Stamp saves.** `af_home/trace.rs`. `pwq test` → reload between Trial and pick. M16 T6 · 4 Trial. M.
- [ ] **[agent-2]** **R097 Score fourth Aim.** `af_home/summary.rs`. `pwq test` → V3 lines. M16 T7 · 7 Summary. M.
- [ ] **[agent-2]** **R098 Expose draws CLI.** `af_headless/homes.rs`. `pwq test` → repeated seed output. M16 T8 · 4 Trial. M.
- [ ] **[agent-2]** **R099 Pass --age-seed and --pack.** `args.rs`, `home/driver.rs`. `pwq test` → log pack matches load. M16 T9 · 4 Trial. M.
- [ ] **[agent-2]** **R100 Decide reading and open links.** `home/reading.rs`, `home/browser.rs`. `pwq test` → link policy. M16 T10 · 5 Library. M.
- [ ] **[agent-2]** **R101 Bind question tile and leads.** `home/tree_wall.rs`, `home/library.rs`. `pwq test` → kite and fiction labels. M16 T11 · 4 Trial. M.
- [ ] **[agent-2]** **R102 Wire Library panel and link.** `home/library.rs`. `pwq test` → board line and link activation. M16 T12 · 5 Library. M.
- [ ] **[agent-2]** **R103 Deliver question_weather.** `af_home/tests/question.rs`, `pwq.json`. `pwq verify` → home-question-fund and home-question-reload, compare hashes. M16 T13 · 4 Trial. L. Serial, shipped golden needs: R040.

### [M15](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m15-content-pipeline.md) · 5 Library

- [ ] **[agent-2]** **R104 Switch installed slice after M16.** `af_cards/draw.rs`, `pwq.json`. `pwq verify` → home-question-reload on shipped stamp. M15 T16 · 5 Library. M. Serial, needs: R103, R040.

### [M22](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m22-news-digest.md) · 2 Tree wall

- [ ] **[agent-2]** **R105 Guard pure news and load feeds.** `af_news/`, `data/news/feeds.ron`. `pwq test` → no network dependency. M22 T1 · 2 Tree wall. M.
- [ ] **[agent-6]** **R106 Tag European headlines.** `af_news/tags.rs`. `pwq test` → keyword fixtures. M22 T2 · 2 Tree wall. M.
- [ ] **[agent-2]** **R107 Parse RSS and Atom.** `af_news/parse.rs`. `pwq test` → dates, fixtures and live feed smoke. M22 T3 · 2 Tree wall. M.
- [ ] **[agent-2]** **R108 Choose credited headlines.** `af_news/select.rs`. `pwq test` → field diversity and limit. M22 T4 · 2 Tree wall. M.
- [ ] **[agent-2]** **R109 Merge and stage offline cache.** `af_news/cache.rs`. `pwq test` → offline fallback. M22 T5 · 2 Tree wall. M.
- [ ] **[agent-2]** **R110 Schedule fetch and view.** `home/news.rs`. `pwq test` → cache and retry timing. M22 T6 · 2 Tree wall. M.
- [ ] **[agent-2]** **R111 Persist World, Europe or Both.** `home/news.rs`. `pwq test` → Settings round trip preserves elevation and game rows. M22 T7 · 2 Tree wall. M. needs: M001.
- [ ] **[agent-2]** **R112 Wire news panel and background fetch.** `home/news_panel.rs`, `home/tree_wall.rs`. `pwq test` → first visit and toggle. M22 T8 · 2 Tree wall. M.
- [ ] **[agent-2]** **R113 Accept digest.** `pwq.json`. `pwq verify` → home-news and home-news-europe with credits. M22 T9 · 2 Tree wall. M. Serial, after M16 before M17.

### [M17](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m17-town-life-events.md) · 1 Home HUD

- [ ] **[agent-6]** **R114 Load five events and ledger fields.** `af_home/events.rs`. `pwq test` → event schema and layout. M17 T1 · 1 Home HUD. M.
- [ ] **[agent-2]** **R115 Resolve answers.** `af_home/events.rs`. `pwq test` → refusals and immediate effects. M17 T2 · 1 Home HUD. M.
- [ ] **[agent-2]** **R116 Return absent Benches.** `af_home/events.rs`. `pwq test` → away duration. M17 T3 · 1 Home HUD. M.
- [ ] **[agent-2]** **R117 Expire income effects.** `af_home/purse.rs`. `pwq test` → timed income. M17 T4 · 1 Home HUD. M.
- [ ] **[agent-2]** **R118 Open dawn events.** `af_home/sim.rs`. `pwq test` → prior scripts answer. M17 T5 · 1 Home HUD. M.
- [ ] **[agent-6]** **R119 Exercise Echo and every choice.** `af_home/tests/`. `pwq test` → events_every_choice replay. M17 T6 · 1 Home HUD. M.
- [ ] **[agent-2]** **R120 Stage Hearth lighting.** `af_home/measures.rs`, `data/home/saves/`. `pwq test` → night counts. M17 T7 · 1 Home HUD. M.
- [ ] **[agent-2]** **R121 Bind lit windows.** `home/town.rs`. `pwq test` → night and day changes. M17 T8 · 1 Home HUD. M.
- [ ] **[agent-2]** **R122 Route walkers.** `home/walkers.rs`. `pwq test` → 200 street and 24 hall walkers. M17 T9 · 1 Home HUD. M.
- [ ] **[agent-2]** **R123 Bind event cards and props.** `home/cards.rs`, `home/town.rs`. `pwq test` → Echo and choices. M17 T10 · 1 Home HUD. M.
- [ ] **[agent-2]** **R124 Accept town life.** `pwq.json`. `pwq verify` → home-night-50, home-night-60 and home-night-fever. M17 T11 · 1 Home HUD. L. Serial, population proof needs: M020.

### [M18](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m18-aims-story-sound.md) · 7 Summary

- [ ] **[agent-2]** **R125 Define Aim targets.** `af_home/summary.rs`. `pwq test` → start and end agree. M18 T1 · 7 Summary. M.
- [ ] **[agent-2]** **R126 Measure Month and covenant speed.** `af_home/playtest.rs`. `pwq test` → counter rows. M18 T2 · 7 Summary. M.
- [ ] **[agent-2]** **R127 Expose T14 verdict.** `af_headless/playtest.rs`. `pwq test` → home-summary and --measures. M18 T3 · 7 Summary. M.
- [ ] **[agent-2]** **R128 Run scripted Months.** `af_headless/tests/month.rs`. `pwq test` → six-run matrix and remedy. M18 T4 · 7 Summary. L.
- [ ] **[agent-6]** **R129 Author speaker and summary rows.** `data/home/text.ron`. `pwq test` → Tallis and speaker keys. M18 T5 · 7 Summary. M.
- [ ] **[agent-2]** **R130 Bind start and speaker cards.** `home/cards.rs`. `pwq test` → start dismissal. M18 T6 · 1 Home HUD. M.
- [ ] **[agent-2]** **R131 Wire summary actions and measures.** `home/cards.rs`, `home/driver.rs`. `pwq test` → both buttons and output. M18 T7 · 7 Summary. M.
- [ ] **[agent-2]** **R132 Trigger pulse and dawn bell on existing bed.** `home/sounds.rs`, `home/audio.rs`. `pwq test` → one bell per dawn, no duplicate loop. M18 T8 · 1 Home HUD. M. needs: M009.
- [ ] **[agent-2]** **R133 Prove start and both endings.** `pwq.json`. `pwq verify` → home-start, home-close-win and home-close-loss. M18 T9 · 7 Summary. M.
- [ ] **[agent-6]** **R134 Ship Month playtest pack.** `playtest/home-README.md`, `playtest/home-sheet.md`. `pwq test` → home_pack. M18 T10 · 7 Summary. M.
- [ ] **[agent-2]** **R135 Record human acceptance.** `playtest/home-sheet.md`. `pwq verify` → home-close-win and loss against signed checklist. M18 T11 · 7 Summary. M. Serial, person checks.

## Low priority

### [M19](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m19-cut0-contact-sheet.md) · 9 Token sheet · independent after hash

- [ ] **[agent-2]** **R136 Create guarded tally crate and tables.** `af_tally/`, `data/tally/`. `pwq test` → float guards and data load. M19 T1 · 9 Token sheet. M. needs: R015, R092.
- [ ] **[agent-2]** **R137 Derive species and serial.** `af_tally/seed.rs`. `pwq test` → repeatable marks. M19 T2 · 9 Token sheet. M.
- [ ] **[agent-2]** **R138 Rasterize octagon relief.** `af_tally/raster.rs`. `pwq test` → opening, closing and hash. M19 T3 · 9 Token sheet. M.
- [ ] **[agent-2]** **R139 Construct six outlines.** `af_tally/outline.rs`. `pwq test` → edge and blend cases. M19 T4 · 9 Token sheet. M.
- [ ] **[agent-6]** **R140 Engrave plinth and glyphs.** `af_tally/glyph.rs`, `data/tally/glyphs_v1.ron`. `pwq test` → steps and back text. M19 T5 · 9 Token sheet. M.
- [ ] **[agent-6]** **R141 Cut planetary, engineering and physics crowns.** `af_tally/crown.rs`. `pwq test` → count limits. M19 T6 · 9 Token sheet. M.
- [ ] **[agent-6]** **R142 Cut materials, computation and biology crowns.** `af_tally/crown.rs`. `pwq test` → remaining species limits. M19 T7 · 9 Token sheet. M.
- [ ] **[agent-2]** **R143 Join Braid halves.** `af_tally/height.rs`. `pwq test` → seams, key and parents. M19 T8 · 9 Token sheet. M.
- [ ] **[agent-2]** **R144 Render CPU previews.** `af_tally/render.rs`. `pwq test` → oblique and print rasters. M19 T9 · 9 Token sheet. L.
- [ ] **[agent-2]** **R145 Generate contact sheet and quiz.** `af_tally/sheet.rs`. `pwq test` → CLI, distances and golden hashes. M19 T10 · 9 Token sheet. L.
- [ ] **[agent-2]** **R146 Judge 64 px recognition.** `playtest/tally-sheet-results.md`. `cargo run -p af_tally --bin af-tally -- sheet` then apply blind stop rule. M19 T11 · 9 Token sheet. M. Serial, block M21 on failure.

### [M20](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m20-cut1-braid-bench.md) · 8 Braid bench

- [ ] **[agent-2]** **R147 Seed Braid types and ledger.** `af_cards/braid/mod.rs`, `af_home/ledger.rs`. `pwq test` → layout replay. M20 T1 · 8 Braid bench. L. Serial, needs: R104, R135.
- [ ] **[agent-6]** **R148 Harvest Engineering shortlist.** `tables/`, `harvest.py`. `python3 -m unittest discover -s tests -v` → Engineering tags and shortlist. M20 T2 · 8 Braid bench. M.
- [ ] **[agent-6]** **R149 Approve four Engineering cards.** `cards-src/`, `packs/slice/`. `pwq test` → pack version 0.2.0 and receipts. M20 T3 · 8 Braid bench. L.
- [ ] **[agent-2]** **R150 Load Braid tables.** `af_cards/braid/tables.rs`. `pwq test` → braid_v1.ron validation. M20 T4 · 8 Braid bench. M.
- [ ] **[agent-2]** **R151 Determine links.** `af_cards/braid/link.rs`. `pwq test` → parent combinations. M20 T5 · 8 Braid bench. M.
- [ ] **[agent-2]** **R152 Derive bond, tier and tags.** `af_cards/braid/mod.rs`. `pwq test` → key and area vectors. M20 T6 · 8 Braid bench. M.
- [ ] **[agent-2]** **R153 Generate uses and receipt.** `af_cards/braid/rows.rs`. `pwq test` → priced outputs. M20 T7 · 8 Braid bench. M.
- [ ] **[agent-2]** **R154 Name Braids and readings.** `af_cards/braid/name.rs`. `pwq test` → sentence and readings. M20 T8 · 8 Braid bench. M.
- [ ] **[agent-6]** **R155 Record Braid golden cases.** `af_cards/tests/braid_golden.rs`. `pwq test` → af-headless braids in band. M20 T9 · 8 Braid bench. M.
- [ ] **[agent-2]** **R156 Offer three questions.** `af_home/question.rs`. `pwq test` → Engineering option. M20 T10 · 2 Tree wall. M.
- [ ] **[agent-2]** **R157 Run Braid job.** `af_home/braid_job.rs`. `pwq test` → parent proof and completion. M20 T11 · 8 Braid bench. M.
- [ ] **[agent-2]** **R158 Bind bench and readings.** `home/bench.rs`. `pwq test` → preview and commit. M20 T12 · 8 Braid bench. M.
- [ ] **[agent-2]** **R159 Expose Library shelf and receipt.** `home/library.rs`. `pwq test` → sealed and Engineering lines. M20 T13 · 5 Library. M.
- [ ] **[agent-2]** **R160 Deliver proved PLA and ENG Braid.** `pwq.json`. `pwq verify` → home-braid-bench, home-braid-trial and home-braid-library receipt. M20 T14 · 8 Braid bench. L. Serial, milestone proof.

### [M21](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m21-cut2-tallies-stl.md) · 10 Tally inspect

- [ ] **[agent-2]** **R161 Persist tally keys and proved day.** `af_home/sim.rs`. `pwq test` → save round trip. M21 T1 · 10 Tally inspect. M. Serial, needs: R146, R160.
- [ ] **[agent-2]** **R162 Load mesh settings and stl_io.** `af_tally/data.rs`, `data/tally/step_a_v1.ron`. `pwq test` → invalid settings refused. M21 T2 · 10 Tally inspect. M.
- [ ] **[agent-6]** **R163 Add slice tag glyphs.** `data/tally/glyphs_v1.ron`. `pwq test` → all tags resolve. M21 T3 · 10 Tally inspect. M.
- [ ] **[agent-2]** **R164 Strike sized relief.** `af_tally/step_a.rs`. `pwq test` → drops and glyph placement. M21 T4 · 10 Tally inspect. M.
- [ ] **[agent-6]** **R165 Pin Cut 2 mesh cases.** `af_tally/tests/fixtures/meshes_v1.hashes`. `pwq test` → golden cases. M21 T5 · 10 Tally inspect. M.
- [ ] **[agent-2]** **R166 Build export mesh.** `af_tally/mesh.rs`. `pwq test` → closed base and chamfer. M21 T6a · 10 Tally inspect. L.
- [ ] **[agent-2]** **R167 Build screen mesh.** `af_tally/mesh.rs`. `pwq test` → normals, UVs and side band. M21 T6b · 10 Tally inspect. M.
- [ ] **[agent-2]** **R168 Bake normals and occlusion.** `af_tally/bake.rs`. `pwq test` → bake fixtures. M21 T7 · 10 Tally inspect. M.
- [ ] **[agent-2]** **R169 Write STL keepsakes.** `af_tally/stl.rs`. `pwq test` → six checks and check/cast CLI. M21 T8 · 10 Tally inspect. L.
- [ ] **[agent-2]** **R170 Persist profile keys and flags.** `home/profile.rs`, `args.rs`. `pwq test` → new save identity. M21 T9 · 10 Tally inspect. M.
- [ ] **[agent-2]** **R171 Build card and Braid tallies off thread.** `home/tally_cards.rs`. `pwq test` → subject and stale result handling. M21 T10 · 10 Tally inspect. M.
- [ ] **[agent-2]** **R172 Control inspect scene and materials.** `home/tally_view.rs`. `pwq test` → camera and material bindings. M21 T11a · 10 Tally inspect. M.
- [ ] **[agent-2]** **R173 Select Library shelf subjects.** `home/library.rs`. `pwq test` → selected row opens correct tally. M21 T11b · 5 Library. M.
- [ ] **[agent-2]** **R174 Connect Cast a keepsake.** `home/tally_view.rs`. `pwq test` → file name and failure notice. M21 T12 · 10 Tally inspect. M.
- [ ] **[agent-2]** **R175 Accept printed and on-screen tokens.** `playtest/tally-cut2.md`, `pwq.json`. `pwq verify` → home-tally with timings, reading and print records. M21 T13 · 10 Tally inspect. L. Serial, physical proof.

## Merge train

Packsmith ships independently after R005. Keep M9 T1–5 on its branch until M8 adapters land. Gate and verify each Home milestone with its closing walks in order M9 → M10 → M11 → M12 → M13 → M14 → M16 → M22 → M17 → M18 → M20 → M21. M15 T1–15 can land alongside M11–14, then T16 after M16. M19 can land after M10 and the standalone hash. Gate those branches too, retain prior walks and attach the pack or sheet proof. Pause M21 if the 64 px test fails.

# Line M: Mock implementation

**[agent-3]** Owns `ui_theme.rs`, `ui_feedback.rs`, `widgets.rs`, live style checks under proposed `home/visuals/`, `home/art/`, `data/home/table_art.ron`, fonts, icons, UI sounds, ambience, Table models and shaders. B owns soldier integration. R owns screen behaviour, layouts used for picking and semantic state. Send host hooks to the owning lead.

For each board, retain the named walk screenshot beside the matching [canvas source](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/mockups/2026-12-11-research-screens/project/canvas.json) at the same viewport. Compare type, spacing, focus, contrast and clipping, record differences and repeat at 1280×720. Use staged states for shots missing from a walk. M022–M032 check live integration and report theme or asset fixes. Proposed visual filenames below are for integration checks only. Reuse U004–U013 for layout and U014 for state samples. B and R keep their call sites.

## High priority

### [Elevation](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-template-ui-elevation.md) · 11 Elevation · apply hooks in Aetherfall · M8 global constraints

- [ ] **[agent-3]** **M001 Verify published elevation PIN at or after template main 112e8e2 and adopt one full SHA.** `Cargo.toml`, `Cargo.lock`. Compare remote main and PIN ancestry, then `pwq gate` with game rows intact. Elevation T4 · 11 Elevation. M. Serial, coordinate Shared T5 without downgrading.
- [ ] **[agent-3]** **M002 Apply Brass-and-slate UiTheme to Raised controls and focus outlines.** `ui_theme.rs`. `pwq verify` → skeleton Settings and dialog focus. Elevation T2 · 11 Elevation. M.
- [ ] **[agent-3]** **M003 Bind Motion and reduce-motion across dialogs and notices.** `ui_feedback.rs`, `ui_theme.rs`. `pwq test` → persisted switch removes travel. Elevation T3 · 11 Elevation. M.
- [ ] **[agent-3]** **M004 Route UI sounds through the existing cue limiter.** `ui_feedback.rs`. `pwq test` → one cue per move or activation. Elevation T1 · 11 Elevation. M.
- [ ] **[agent-5]** **M005 Match heading, body, medium and mono roles using installed fonts.** `assets/fonts/`, `ui_theme.rs`. `pwq verify` → skeleton glyphs and weights, no fallback. Elevation T2 fonts · 11 Elevation. M.
- [ ] **[agent-5]** **M006 Complete stroke icons and real/fiction pills.** `assets/`, `ui_theme.rs`. `pwq test` → word labels stay visible. Elevation T2 icons · 11 Elevation. M.
- [ ] **[agent-3]** **M007 Compare raised, pressed and reduced states with Elevation.dc.html.** `ui_feedback.rs`. `pwq verify` → skeleton Settings screenshot pairs, B keeps navigation. Elevation T3 board · 11 Elevation. M.

### [M8](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m8-interface-playtest.md) · 1 Home HUD · audio decision · reuse for M18 T8

- [ ] **[agent-5]** **M008 Package the [Ogg q9 loop](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/ambience/home-ambience-q9.ogg) with Bevy vorbis beside wav.** `assets/audio/`, `Cargo.toml`. `pwq test` → 48 kHz stereo decodes to exactly 18,432,000 frames. M8 T11 asset · 1 Home HUD. M. Owner audio decision 2026-12-12.
- [ ] **[agent-3]** **M009 Loop Piano Rain → Futurescapes on ambience outside battles.** `ambience.rs`. `pwq test` → one bed in menu, Settings, Pause, Home, research and Results, fade on battle transitions. M8 T11 bed · 1 Home HUD. M. B owns combat loops, needs: M008.

### [M11](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m11-board-hud.md) · 1 Home HUD

- [ ] **[agent-5]** **M010 Restyle nine shared widget primitives and anchors in one batch.** `widgets.rs`. `pwq test` → widget layout and offscreen anchor tests. M11 T1 · 1 Home HUD. L. Serial, one file.
- [ ] **[agent-3]** **M011 Move battle HUD call sites to widgets via B.** `hud.rs`, `panels.rs`, `strip_ui.rs`. `pwq verify` → full HUD before/after screenshots and baseline parity. M11 T1 HUD · 1 Home HUD. M. needs: B116, M010.

## Medium priority

### [M9A](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-12-home-table-art.md) · 1 Home HUD · M9 grey roots remain under R

- [ ] **[agent-3]** **M012 Frame the opening against the painting.** `home/art/`, `pwq.json`. `pwq verify` → home-skeleton and home-table-art projection baseline. M9A T1 · 1 Home HUD. M. needs: R014.
- [ ] **[agent-3]** **M013 Resolve app-only placements.** `home/art/layout.rs`, `data/home/table_art.ron`. `pwq test` → invalid roots rejected and hashes unchanged. M9A T2 · 1 Home HUD. M. needs: M012.
- [ ] **[agent-5]** **M014 Build stone and brass kit with medium and low LODs.** `assets/models/table/`. `pwq verify` → home-table-art asset and texture audit. M9A T3 kit · 1 Home HUD. L. Private kit first, no unapproved credits.
- [ ] **[agent-3]** **M015 Load hydrated kit safely.** `home/art/assets.rs`. `pwq test` → missing assets and LFS pointers fall back. M9A T3 loader · 1 Home HUD. M. needs: M013, M014.
- [ ] **[agent-3]** **M016 Assemble cliff, plaza, armillary and machinery.** `home/art/city.rs`, `data/home/table_art.ron`. `pwq verify` → home-table-art plus both Bench drops. M9A T4 · 1 Home HUD. L. needs: R027, M015.
- [ ] **[agent-5]** **M017 Paint distant islands and layer the cloud sea.** `home/art/sky.rs`, `assets/shaders/table_clouds.wgsl`. `pwq verify` → home-table-art parallax at both zooms. M9A T5 · 1 Home HUD. L.
- [ ] **[agent-3]** **M018 Light stone, glass and windows from R’s clock.** `home/art/glow.rs`. `pwq verify` → home-table-art dawn and night. M9A T6 · 1 Home HUD. M.
- [ ] **[agent-3]** **M019 Animate steam, banners and machinery.** `home/art/motion.rs`, `assets/shaders/table_banner.wgsl`. `pwq verify` → home-table-art pause and motion traces. M9A T7 · 1 Home HUD. M.
- [ ] **[agent-3]** **M020 Accept dressed Table against Main.dc.html and the-table.webp.** `home/art/mod.rs`, `pwq.json`. `pwq verify` → home-table-art and home-board, compare HUD and pick clearance. M9A T8 · 1 Home HUD. L. Serial, needs: R090.
- [ ] **[agent-3]** **M021 Verify the populated city.** `home/art/mod.rs`. `pwq verify` → home-night-fever, 224 walkers and lit window parity. M9A T8 population · 1 Home HUD. M. needs: R124.

### [M11](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m11-board-hud.md) · 1 Home HUD

- [ ] **[agent-3]** **M022 Match day 22 HUD, R supplies balances and Watch actions.** `home/visuals/main.rs`. `pwq verify` → home-board screenshot vs Main.dc.html. M11 T8–11 · 1 Home HUD. M. needs: R051.

### [M10](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m10-ledger-benches-shelf.md) · 2 Tree wall

- [ ] **[agent-5]** **M023 Match tree tiles and drop targets, R owns assignment.** `home/visuals/tree_wall.rs`. `pwq verify` → home-long-count screenshot vs TreeWall.dc.html. M10 T11 · 2 Tree wall. M. needs: R027.

### [M12](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m12-tender-call-match.md) · 3 Tender

- [ ] **[agent-5]** **M024 Match day 10 Vault card, R owns options and filing.** `home/visuals/tender_card.rs`. `pwq verify` → home-call screenshot vs TenderCard.dc.html. M12 T9–11 · 3 Tender. M. needs: R066.

### [M13](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m13-say-covenant-save.md) · 6 Say

- [ ] **[agent-5]** **M025 Match Cantor and covenant stack, R owns verdict and timer.** `home/visuals/say_card.rs`. `pwq verify` → home-say screenshot vs SayCard.dc.html. M13 T10–13 · 6 Say. M. needs: R080.

### [M16](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m16-ask-a-question.md) · 4 Trial

- [ ] **[agent-3]** **M026 Match lead pair and pills, R owns draw and pick.** `home/visuals/trial_leads.rs`. `pwq verify` → home-question-reload screenshot vs TrialLeads.dc.html. M16 T11 · 4 Trial. M. needs: R103.

### [M16](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m16-ask-a-question.md) · 5 Library

- [ ] **[agent-5]** **M027 Match real card and citation, R owns records and links.** `home/visuals/library.rs`. `pwq verify` → home-question-reload screenshot vs Library.dc.html. M16 T12 · 5 Library. M. needs: R103.

### [M22](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m22-news-digest.md) · 2 Tree wall

- [ ] **[agent-3]** **M028 Match digest and source switch, R owns feeds and persistence.** `home/visuals/tree_wall.rs`. `pwq verify` → home-news-europe screenshot vs TreeWall.dc.html. M22 T8 · 2 Tree wall. M. needs: R113.

## Low priority

### [M18](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m18-aims-story-sound.md) · 7 Summary

- [ ] **[agent-3]** **M029 Match day 46 outcomes, R owns scores and restart.** `home/visuals/summary_card.rs`. `pwq verify` → home-close-win and home-close-loss screenshot vs SummaryCard.dc.html. M18 T7 · 7 Summary. M. needs: R133.

### [M19](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m19-cut0-contact-sheet.md) · 9 Token sheet

- [ ] **[agent-3]** **M030 Compare sheet labels and spacing to TokenSheet.dc.html, R owns rasters and quiz.** `af_tally/sheet.rs` via R. `cargo run -p af_tally --bin af-tally -- sheet` then compare retained PNG screenshot to board 9. M19 T10 · 9 Token sheet. M. needs: R145.

### [M20](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m20-cut1-braid-bench.md) · 8 Braid bench

- [ ] **[agent-3]** **M031 Match sockets and receipt, R owns links and reads.** `home/visuals/braid_bench.rs`. `pwq verify` → home-braid-bench screenshot vs BraidBench.dc.html. M20 T12–13 · 8 Braid bench. M. needs: R160.

### [M21](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m21-cut2-tallies-stl.md) · 10 Tally inspect

- [ ] **[agent-3]** **M032 Match material, light and Cast controls, R owns geometry and export.** `home/visuals/tally_inspect.rs`. `pwq verify` → home-tally screenshot vs TallyInspect.dc.html. M21 T11a–12 · 10 Tally inspect. M. needs: R175.

## Merge train

Gate and verify each ready batch independently. Land elevation → theme and feedback → ambience before B’s M8 audio acceptance. Land widgets before R’s M11 bindings, then battle migration once M8 exists. Capture a home-table-art walk before and after each visible increment. Table work starts after M9, integrates after M14 before M17 and takes its population receipt with M17. Land board comparisons as R stages each screen. Each batch needs retained screenshot pairs and the named walks, with the CPU sheet comparison for board 9.

# Line U: Elevated UI 1:1 with the mocks

**[agent-4]** Owns `mock_ui/` including `views.rs`, example data, screen composition and visual proof. [R](#line-r-rd-workbench) supplies live data and actions. [M](#line-m-mock-implementation) owns the PIN, UiTheme, Raised, Motion, fonts, icons, ambience, Table art and all nine primitives in `widgets.rs`. [B](#line-b-battles) owns battle screens and navigation.

### [UI fidelity plan](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-12-ui-mock-fidelity.md) · U numbers match task numbers

Each board check below runs in `pwq verify` on integration. Require `UI PASS board=N state=default` and every listed variant, a retained diff, exact copy, numbers, CSS tokens and font roles, weights and sizes. Compare every panel, row and control at 1600×900. The plan defines the per-region pixel test and exact state names.

## High priority

- [ ] **[agent-4]** **U001 Render the eleven references.** Mock root `tools/render_boards.py`. `python3 tools/render_boards.py --all --check` → two identical sets, real paintings, fonts and tally PNGs. UI T1. L. needs: M005 for final render.
- [ ] **[agent-4]** **U002 Publish the reusable region comparator.** Agentic tooling `testing/ui-compare/`. `python3 -m unittest discover -s testing/ui-compare -v` → identity passes, shifted control fails with diff. UI T2. M.
- [ ] **[agent-4]** **U003 Add --mock-board N and the capture walk.** `args.rs`, `lib.rs`, `main.rs`, `mock_ui/{mod,views}.rs`, `tools/walk_mock_ui.py`, `pwq.json`. `pwq test` → mock_boot_without_match, `pwq verify` → mock-1 ready and F12 with U004. UI T3. L. needs: U001, U002, M001, M002, M010.
- [ ] **[agent-4]** **U004 Board 1 · Home HUD.** `mock_ui/main.rs`, `mock_ui/views.rs`. `pwq verify` → mock-1 vs Main.dc.html, day 22, Aether 483, +18 a day, both 6/10 rings (±1 px, ≤1% above 12/255 per region). UI T4 · see R046–R051, M022. L. needs: U003, M005, M006.
- [ ] **[agent-4]** **U005 Board 2 · Tree wall.** `mock_ui/tree_wall.rs`, `mock_ui/views.rs`. `pwq verify` → mock-2 vs TreeWall.dc.html, day 1, Aether 400, The Count held (±1 px, ≤1% above 12/255 per region). UI T5 · see R025, R112, M023, M028. L. needs: U003, M005, M006.
- [ ] **[agent-4]** **U006 Board 3 · Tender at the Vault.** `mock_ui/tender_card.rs`, `mock_ui/views.rs`. `pwq verify` → mock-3 vs TenderCard.dc.html, day 10 dusk, Aether 410, PLA-2c Long Count (±1 px, ≤1% above 12/255 per region). UI T6 · see R060, M024. M. needs: U003, M005, M006.
- [ ] **[agent-4]** **U015 Accept batch A · boards 1–3.** `tools/walk_mock_ui.py`, `target/playtest/walk-mock-*/`. `pwq verify` → boards 1–3 and variants all PASS, inspect diffs and playtest. UI T15. M. needs: U004, U005, U006.

## Medium priority

- [ ] **[agent-4]** **U007 Board 4 · Trial leads.** `mock_ui/trial_leads.rs`, `mock_ui/views.rs`. `pwq verify` → mock-4 vs TrialLeads.dc.html, day 20 dusk, Aether 465, Bench 1 day 5 of 10 (±1 px, ≤1% above 12/255 per region). UI T7 · see R101, M026. M. needs: U003, M005, M006.
- [ ] **[agent-4]** **U008 Board 5 · Library.** `mock_ui/library.rs`, `mock_ui/views.rs`. `pwq verify` → mock-5 vs Library.dc.html, A Shrinking Storm, 2018, The Astronomical Journal (±1 px, ≤1% above 12/255 per region). UI T8 · see R100, R102, M027. L. needs: U003, M005, M006.
- [ ] **[agent-4]** **U009 Board 6 · The Say.** `mock_ui/say_card.rs`, `mock_ui/views.rs`. `pwq verify` → mock-6 vs SayCard.dc.html, day 16 dawn, Aether 605, 1,050 to 450 (±1 px, ≤1% above 12/255 per region). UI T9 · see R076–R079, M025. M. needs: U003, M005, M006.
- [ ] **[agent-4]** **U010 Board 7 · Month summary.** `mock_ui/summary_card.rs`, `mock_ui/views.rs`. `pwq verify` → mock-7 vs SummaryCard.dc.html, day 46, Question asked, Aether 915 (±1 px, ≤1% above 12/255 per region). UI T10 · see R090, R131, M029. M. needs: U003, M005, M006.
- [ ] **[agent-4]** **U016 Accept batch B · boards 4–7.** `tools/walk_mock_ui.py`, `target/playtest/walk-mock-*/`. `pwq verify` → boards 1–7 and variants all PASS, inspect diffs and playtest. UI T16. M. needs: U015, U007, U008, U009, U010.

## Low priority

- [ ] **[agent-4]** **U011 Board 8 · Braid bench.** `mock_ui/braid_bench.rs`, `mock_ui/views.rs`. `pwq verify` → mock-8 vs BraidBench.dc.html, A Shrinking Storm and Twist Before Breaking in the sockets (±1 px, ≤1% above 12/255 per region). UI T11 · see R158–R159, M031. L. needs: U003, M005, M006.
- [ ] **[agent-4]** **U012 Board 9 · Token contact sheet.** `mock_ui/token_sheet.rs`, `mock_ui/views.rs`. `pwq verify` → mock-9 vs TokenSheet.dc.html, 6 fields × 3 tiers, Tier 3 at 128 px (±1 px, ≤1% above 12/255 per region). UI T12 · see R144–R146, M030. L. needs: U003, M005, M006.
- [ ] **[agent-4]** **U013 Board 10 · Tally inspect.** `mock_ui/tally_inspect.rs`, `mock_ui/views.rs`. `pwq verify` → mock-10 vs TallyInspect.dc.html, Forecast-Lightning, kind glyphs at 160° and 20° (±1 px, ≤1% above 12/255 per region). UI T13 · see R172–R174, M032. L. needs: U003, M005, M006.
- [ ] **[agent-4]** **U014 Board 11 · Elevation and motion.** `mock_ui/elevation.rs`, `mock_ui/views.rs`. `pwq verify` → mock-11 vs Elevation.dc.html, levels 0–3, selected card b, Not enough Aether disabled (±1 px, ≤1% above 12/255 per region). UI T14 · see B007, B017, B079, M003, M007. L. needs: U003, M005, M006, M003.
- [ ] **[agent-4]** **U017 Accept batch C · boards 8–11.** `tools/walk_mock_ui.py`, `target/playtest/walk-mock-*/`. `pwq verify` → boards 1–11 and variants all PASS, inspect diffs and playtest. UI T17. M. needs: U016, U011, U012, U013, U014.
- [ ] **[agent-4]** **U018 Request main menu, Settings, Pause, battle HUD and results mocks from the owner.** Record the request and response in the UI plan T18. Check `project/canvas.json` for five named designs or an explicit pending list. Use Elevation for style meanwhile. See B080, B107–B113, M007, M011. S.

## Merge train

U001 and U002 → U003 with M’s foundation → U004–U006 and U015 → U007–U010 and U016 → U011–U014 and U017. Submit each batch on integration with cumulative walks. U018 can run immediately and does not block the eleven boards. Hand accepted modules to R and state evidence to M and B. Keep their live walks separate.
