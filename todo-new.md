# Game work queue

Game features and bugs, by priority. Work top down within your line, skipping blocked items. Tooling defects, including the asset pipeline and build or playtest setup, go in `todo-issues.md`. Read this queue before starting game work, delete each item in the commit that finishes it and report relevant open items. Each gives the goal, files, proof, source and size (S, M or L).

**Three leads · 2026-12-15.** The bold tag on each row assigns the remaining scope. Start with the first eligible item assigned to you, skipping held files and missing inputs. Slots are ceilings subject to host admission. Count draining assignments once under their current lead. Agent 1 has retired. Do not refill its lane. Check its journal, worktrees and integration history before taking over a partial task. Keep existing claims and approvals intact until the handoff is confirmed with DF-orc-1.

| Lead | Slots | First independent work | Follow-through |
| --- | ---: | --- | --- |
| [agent2] | 4 | Delivered R113–R117, R125–R127 and R132, the event cards and Echo line of R123, the Home look fixes R-LOOK-4, 8, 14, 16 and 18, window minimize, hide and drag, the small-window fit of the event cards (`r-event-card-fit`) and the plain Home launch (`r-home-default`). R118, the first half of R119, R129 and the Braid rules R151 to R153 are in main. So are saves from earlier rules, the ground height (R-GROUND-2 is left) and the rules and staged evenings of the Hearth lighting (R120). Next: save and load, then R121. R-LOOK-10 waits for R131. Packsmith R035–R037: the owner approved the live run on 2026-12-17 (arXiv, Crossref, at most 15 dollars in AI checks); it is in work, then R040 → R104. | Home rules, saves, interactive Bench, research, digest and Braid. Own the R104 switch, Home fixtures and Packsmith R035–R040 and R148–R149. Keep signed inputs and spend records with one producer. |
| [agent3] | 4 | Reconcile the M013–M015 pilot with M012 framing. Resume U019 and the M005/U001 reference audit before U003. | Dressed Table M012–M021, Tally R146 and R161–R175, UI comparisons and all U boards. |
| [agent4] | 3 | Delivered B014 to B017. BT-07 in work. BT-02 waits for DF-orc-1's word. B030 still needs the M3 Task 13 hands-on playtest. | B through B116, M011 and the live battle adapters R012–R013, R059 and R065. |

**Claims before assignments.** The owner starts the leads. Each lead runs its own Dark Factory flow. Check the three active manifests, the retired lane and the old controller, live journals, receipts and linked worktrees before dispatch. Preserve each existing branch through delivery, including work staged or verified off main. Never restart a blocked job automatically. For a new scope record one brief, linked task branch and claim beside the tag and in the journal. Remove finished rows and satisfied dependencies together. When a lane runs low, split the next planned work using its source IDs, scope and proof.

**Handoff at local main `1f28fd3`.** R007, R009, R011 and R081–R085 have landed. R054–R058 and R067–R074 are also delivered. Keep R058’s live bot work in the deferred M12 scope. R060 reserves the shared Home scene, input, cards, text, views and driver until released. Keep R086’s simulation files separate.

- [agent3] reconciles M012, M017–M019, `m014-surface` and `m014-atlas` against the retired lane’s preview, shader and walk receipts. Preserve the startup readiness fix from `03fbfa3`, also integrated as `9a5cc37`. [agent2] checks `home-report-reason`. [agent4] checks `b030-f9walk`, `b034-footprint`, `b031-distinct`, `b035-regroup` and `b036-pool`. Reuse delivered slices and claim only remaining gaps.
- [agent3] checks `integration-agent3` for the placement, loader and pilot work before opening any gap. [agent4] checks `integration-agent4` and its staged claims for B118–B122, combat and soldier slices. The Rock City F4 reset failure is a shared walk issue. Reconcile the existing fix before repeating verification.
- Keep ordinary Rock City startup and F9. Home-only walks use deterministic reports. Only live adapters wait for battle interfaces. Keep real transition and person checks separate.

## Dependency map

Read each arrow as a prerequisite for **completion**. A plus joins all listed inputs. Within a group, split work only across disjoint files. Start independent preparation from landed contracts and skip gates awaiting a person, a live service or a reserved writer. Use the [design](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/specs/2026-12-09-aetherfall-design.md), [binding architecture](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-00-architecture.md) and each linked milestone plan for scope, interfaces and proof. Keep Home-only acceptance independent of every B milestone. [Home architecture §6](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-00-architecture.md) and M15 N6 govern pack timing. The Home-only scope here supersedes the older M8 startup prerequisite.

| Work | Order and parallel work |
| --- | --- |
| Battle | B023 + B028 + B029 → B030. |
| Soldiers | B030 → B031 → B032. Prepare loss and selection work separately. B031 → B036 also requires production scope review. B032 + B033 + B034 + B035 + B036 → B037. |
| Buildings | B037 → B038 → B039 + B040 → B041 → B042. Run B043 from B038. B042 + B043 → B044 → B045. B046–B048 use removal and footprint rules. B045 + B046 + B047 + B048 → B049. B049 + B050 + B051 + B052 → B053. |
| Links | B053 → B054 → B055 → B056 + B057 → B058. B058 + B059 → B060. B058 + B061 → B062. B060 + B062 → B063. B065 → B066. B063 + B064 + B066 + B067 → B068. |
| Ownership | B068 → B069 → B070 + B071. B071 → B072 → B073. B074 uses ownership and lift. B075 + B076 → B077. B079 → B080. B077 + B078 + B080 + B081 → B082. |
| Bots and interface | B082 → B083 through B096 in bot order. B097 + B098 + B099 + B100 → B101. Split M8 into B102 + B104 → B105 → B106, B103 measures, B107 → B108 → B109, B110 results and B111 sound. B113 + B114 + B115 → B116 → M011. Retain soldier checks B067/B081/B100. |
| Live adapters | B107 → R012 → R013. R012 + R062 → R059. R065 uses the soldier readout. [agent4] owns the live M12 remainder and coordinates the Home observer with [agent2]. |
| Grey Table | R014 and both live controls meet at R027. R023 + R024 → R025 + R026 → R027. R027 + R050 → R051. Keep the two writers off each other’s input and view files. |
| Tender and Say | R050 → R061. R060 + R061 + R062 + R051 → R066. Prepare R075 from landed saves. R076 → R078 + R079. R066 + R075 + R077 + R078 + R079 → R080. |
| Close Month | R086 → R087 → R088 alongside R077 + R078 → R089. R080 + R088 + R089 → R090. |
| Packsmith | R035 → R036 → R037 → R038. Prepare R039 separately, then check all eleven together. R038 + R039 → R040. R040 + R103 → R104. |
| Questions and news | R090 → R091 → R094 → R095 → R096 + R097. Sequence R098 and R099 in the shared CLI. R095 + R099 → R101 → R102. R096 + R097 + R098 + R102 → R103. R103 + R107 → R113. |
| Table art | M012 → M013 alongside private M014. Prepare loader fallback independently. M013 + M014 → M015. M015 + R023 → M016. Work on sky and light from agreed anchors beside city assembly. M017 + M018 → M019. M016 + M019 + R090 → M020 alongside the earlier Home walks. |
| Town | R121 (R119b and R120 are in main). The five scripted events open and are answered on their cards (R118). An open event holds the Home clock, so no event may open before the player has a card to answer it. R122 and the 3D props of R123 wait for the new Rock City. M020 + R121 + R122 + R123 → R124 → M021. |
| Month proof | R124 → R128 + R134. R130 is free. R128 → R131. R130 + R131 → R133. R133 + R134 → R135. |
| Braids | R104 + R135 → R147. Prepare R148 offline. R104 + R135 + R148 → R149. R147 + R149 → R150 → R154 → R155. R151 to R153 are in main. Prepare R156 alongside the rules. R154 + R156 → R157 → R158 + R159. R155 + R158 + R159 → R160. |
| Tallies | M030 + R146 on the corrected sheet. R146 + R160 → R161. Respect both gates for M21. Run R161 → R170 alongside R162 + R163 → R164 → R165 → R166 → R167. R164 → R168 and R166 → R169. R167 + R168 + R170 → R171 → R172 → R173. R169 + R172 → R174. R173 + R174 → R175. |
| UI | M005 and U001 share one font comparison. U003 and U004 share the first live mock capture. Split sibling boards within each U batch using agreed IDs. Live M022–M032 checks consume the matching screen or sheet evidence. Mock examples never wait for the live game. |

## Evidence and owner checks

Dated snapshots below describe their named revisions. Use the current assignments and live claims above for dispatch.

- Delivered local main `173c5f1` has the same tree as integration `882745e`. Build `288a5eac990d479ea4c2c8e0c8cf274a`, test `6b256df9dfd6456bbff467a2a63874dd`, gate `67da27be437a41ec8d06dabf38c669d6` and verify `27d0040838aa4dea9ea9b33d1b2b0dea` passed on `882745e`. Test and gate each passed all 559 app tests. Verify covered six Vigil cases, Settings resize and restart, skeleton, tide fall and its underside walk, standard firefight, the Rock City preview and small-window dialogs. Skeleton and tide-fall frame comparisons found zero mismatches across 51 and 38 hash rows. M006 and U002 remain complete. [/home/bemcho/.local/state/roadside-queue/27d0040838aa4dea9ea9b33d1b2b0dea/run.log](/home/bemcho/.local/state/roadside-queue/27d0040838aa4dea9ea9b33d1b2b0dea/run.log)
- **2026-12-13 Vigil evidence (B011/B117).** Verify passed the 12 m deck-ring cap check in all six cases. At 1,500 m and 720×400, the selected fallback measures 16 px short diameter and 2 px minimum axial stroke at 1×, and 32 px and 5 px at 2×, meeting both physical-pixel floors. In both selected captures the island labels are readable, separate and clear of the tide clock and squad marker.
  [/home/bemcho/.local/state/roadside-queue/000d930a44064f0e9a2664f34a04b4a1/out/target/playtest/walk-vigil-1500-720x400-1x/vigil-1500-720x400-1x-selected.png](/home/bemcho/.local/state/roadside-queue/000d930a44064f0e9a2664f34a04b4a1/out/target/playtest/walk-vigil-1500-720x400-1x/vigil-1500-720x400-1x-selected.png) · [/home/bemcho/.local/state/roadside-queue/000d930a44064f0e9a2664f34a04b4a1/out/target/playtest/walk-vigil-1500-720x400-2x/vigil-1500-720x400-2x-selected.png](/home/bemcho/.local/state/roadside-queue/000d930a44064f0e9a2664f34a04b4a1/out/target/playtest/walk-vigil-1500-720x400-2x/vigil-1500-720x400-2x-selected.png)
- **B012 complete.** Local `main` contains `task/b012-overhang` at `56532e3`. The deck ring's radius is bounded by the nearest shared edge with a detached section. At 1,500 m, `the_sink_ring_stops_at_its_detached_south_section` checks the 1 m radius at The Sink's surviving edge and the visible compact marker centered on the selected squad. DF `test` job `dabb90840d234f8595df32e925e5ab54` passed the unfiltered workspace suite on `aec0098`, whose tree matches the `64fb0ab` main merge. The quiet log reports aggregate results. [/home/bemcho/.local/state/roadside-queue/dabb90840d234f8595df32e925e5ab54/run.log](/home/bemcho/.local/state/roadside-queue/dabb90840d234f8595df32e925e5ab54/run.log)
- The standard M3 firefight walk passed with combat losses, both seats' orders and clean walk and fixture replays. On `98c91b5`, verify `6d2531cf8e444a1a8ac8365aea6b6cea` passed the 200 m and 1,500 m firefight capture groups. B030 still needs the evidence inventory, live off-screen ping proof and the M3 T13 visual and person checks. M3R still needs Shell runtime walks and capacity measurements. [/home/bemcho/.local/state/roadside-queue/6d2531cf8e444a1a8ac8365aea6b6cea/run.log](/home/bemcho/.local/state/roadside-queue/6d2531cf8e444a1a8ac8365aea6b6cea/run.log)
- The M15 checker, schema, licence checks and pack builder (R031–R034) are on main. R025’s HomeSim tests landed. The interactive Bench drops and R027 Long Count walk remain open.
- **Owner priority preview (2026-12-13).** `173c5f1` includes the grey-box Rock City Table from `task/rock-start` and the preview increments from `task/bench-preview`, `task/preview-sky` and `task/preview-walk`. The no-scenario walk toggled the off-by-default sky and cloud sea on and off with F6, opened and closed the Home overview with F7, and opened Science Bench with F8, advanced one day with F5 and closed it with F8. The preview uses an isolated in-memory `HomeSim` without a campaign save. The walk made two F9 round trips between the Table and the same paused battle and exited cleanly through Pause and Quit confirmation. F12 was logged as the agent-playtest shortcut at startup. Explicit battle starts still enter battle. B116 and full M9 battle-transition acceptance remain open and paused. The Home-only R014 and dressed Table walks remain open. [/home/bemcho/.local/state/roadside-queue/27d0040838aa4dea9ea9b33d1b2b0dea/out/target/playtest/walk-rock-preview](/home/bemcho/.local/state/roadside-queue/27d0040838aa4dea9ea9b33d1b2b0dea/out/target/playtest/walk-rock-preview)
- **B010 complete.** `README.md` documents ordinary Rock City startup with Cargo and the retained binary, the asset root, F5–F9, preview limits and persistence. It retains both battle examples. DF verify `012826da151442828a03736552f4281b` passed on `integration-agent1` at `08e0350`. The retained `skeleton` and `sink_flood_and_fall` examples both reached `Game ready`, showed bundled Inter Regular and IBM Plex Mono Medium with no fallback observed in the Match HUD, and exited cleanly via F12. [/home/bemcho/.local/state/roadside-queue/012826da151442828a03736552f4281b/run.log](/home/bemcho/.local/state/roadside-queue/012826da151442828a03736552f4281b/run.log) · [/home/bemcho/.local/state/roadside-queue/012826da151442828a03736552f4281b/out/target/playtest/walk-retained-skeleton.oj7T9V/game.log](/home/bemcho/.local/state/roadside-queue/012826da151442828a03736552f4281b/out/target/playtest/walk-retained-skeleton.oj7T9V/game.log) · [/home/bemcho/.local/state/roadside-queue/012826da151442828a03736552f4281b/out/target/playtest/walk-retained-sink-flood.qafVLq/game.log](/home/bemcho/.local/state/roadside-queue/012826da151442828a03736552f4281b/out/target/playtest/walk-retained-sink-flood.qafVLq/game.log)
- The handmade Table kit still needs hydrated asset and visual proof. The dressed Table sky, fog and parallax at both zooms, glow and motion still need live proof. The skeleton font audit found all four M005 roles with no fallback observed. Board 11 font proof for the final U001 render remains open. The queued resize and restart passed, and U019 still needs the owner desktop proof. U018's five layouts still need owner designs.
- **U025 complete.** On `54ec6a8`, DF test passed all 606 app tests, including `disabled_dialog_row_stays_dim_during_keyboard_and_pointer_navigation`. DF verify passed Pause, Settings, resolution confirmation and clean keyboard and mouse Quit exits at 720×400 and 1×. Automated screenshot checks found the light upper and dark lower bevels on both brass choices under keyboard focus and mouse hover. The ordinary startup walks repeated the settled button checks and both clean exits with Reduce Motion off. [/home/bemcho/.local/state/roadside-queue/f14348c7a0d0452a9bc402fd84497b27/run.log](/home/bemcho/.local/state/roadside-queue/f14348c7a0d0452a9bc402fd84497b27/run.log) · [/home/bemcho/.local/state/roadside-queue/1fde2d2620264e96a63abf35a60884b8/run.log](/home/bemcho/.local/state/roadside-queue/1fde2d2620264e96a63abf35a60884b8/run.log) · [/home/bemcho/.local/state/roadside-queue/1fde2d2620264e96a63abf35a60884b8/out/target/playtest](/home/bemcho/.local/state/roadside-queue/1fde2d2620264e96a63abf35a60884b8/out/target/playtest)
- **M3 T5–7 on `integration-agent1` at `ab90edf`.** Volley `5b2e751`, suppression `9d0a5b0` and orders `c3a901a` are ancestors of the verified revision. **B022 complete.** Source tests cover 20/40-tick setup, accumulator cap and carry, living-soldier and simultaneous volleys, capped Pylon damage, and next-tick combat losses and cell release. **B024 complete.** Source tests cover command refusals, Attack approach and target loss, attack-move halt and route resume, Hold firing, and the chase replan budget. **B023 partial.** Source tests cover gain by cover and weapon type, open-deck pinning, cap and recovery, and Pinned speed and fire rate. The high-cover meter and suppression-enabled duel assertions remain open.
  DF workspace test and gate passed unfiltered and reported aggregate results. DF verify reproduced all 90 `plateau_firefight` layout 3 hashes through tick 3,600, ending at `40898fa916661605`. [/home/bemcho/.local/state/roadside-queue/24c4062d0bb949af93ad2b3ed40e79a0/run.log](/home/bemcho/.local/state/roadside-queue/24c4062d0bb949af93ad2b3ed40e79a0/run.log) · [/home/bemcho/.local/state/roadside-queue/588c77a5c45f4f78bab96d295d7bd37b/run.log](/home/bemcho/.local/state/roadside-queue/588c77a5c45f4f78bab96d295d7bd37b/run.log) · [/home/bemcho/.local/state/roadside-queue/5233b96f039b45cf83dc296d9a4b1f6b/run.log](/home/bemcho/.local/state/roadside-queue/5233b96f039b45cf83dc296d9a4b1f6b/run.log)
- **B025 complete.** The M3 T8 `plateau_firefight` scenario and seven-command fixture passed the golden and independent combat tests on `54ec6a8`. The first combat loss was squad 7 at tick 272, and only squad 4 survived at tick 3,600. DF verify replayed all 90 layout 3 hashes through tick 3,600 repeatedly, ending at `40898fa916661605`. The queued release 20-a-side test on `7ae31c3` passed the 1,000 µs mean limit over 2,400 steps with a 6 µs mean, a 7,126 µs maximum and 26 squads lost. [/home/bemcho/.local/state/roadside-queue/f14348c7a0d0452a9bc402fd84497b27/run.log](/home/bemcho/.local/state/roadside-queue/f14348c7a0d0452a9bc402fd84497b27/run.log) · [/home/bemcho/.local/state/roadside-queue/1fde2d2620264e96a63abf35a60884b8/run.log](/home/bemcho/.local/state/roadside-queue/1fde2d2620264e96a63abf35a60884b8/run.log) · [/home/bemcho/.local/state/roadside-queue/79e67182343a482ca113ed8a6b5bbc6d/run.log](/home/bemcho/.local/state/roadside-queue/79e67182343a482ca113ed8a6b5bbc6d/run.log)
- **B026 and B027 complete on `integration-agent1` at `ab90edf`.** The app test suite includes M3 T9 seat-switch visibility, vision refresh and 3D deck fog, and T10 friendly box selection, on-screen same-type double-click, group recall and pruning. DF workspace test and gate ran unfiltered and each reported 631 app tests passed in aggregate.
  [/home/bemcho/.local/state/roadside-queue/24c4062d0bb949af93ad2b3ed40e79a0/run.log](/home/bemcho/.local/state/roadside-queue/24c4062d0bb949af93ad2b3ed40e79a0/run.log) · [/home/bemcho/.local/state/roadside-queue/588c77a5c45f4f78bab96d295d7bd37b/run.log](/home/bemcho/.local/state/roadside-queue/588c77a5c45f4f78bab96d295d7bd37b/run.log)
  DF verify’s standard firefight recorded two visible enemies (`seen=2`) at the first positive tick (3) and confirmed selection of four squads by box, clearing the selection and recalling four from group 1. B030 retains the T13 screenshot and hands-on checks.
  [/home/bemcho/.local/state/roadside-queue/5233b96f039b45cf83dc296d9a4b1f6b/run.log](/home/bemcho/.local/state/roadside-queue/5233b96f039b45cf83dc296d9a4b1f6b/run.log) · [/home/bemcho/.local/state/roadside-queue/5233b96f039b45cf83dc296d9a4b1f6b/out/target/playtest/walk-firefight](/home/bemcho/.local/state/roadside-queue/5233b96f039b45cf83dc296d9a4b1f6b/out/target/playtest/walk-firefight)
- **Owner style decision.** Use board 11 Elevation for the main game’s style and the research mockups for the research screens. The five main game layouts in U018 still need designs. [/home/bemcho/Downloads/aetherfall-mocks/11. Elevation and motion (proposal).png](</home/bemcho/Downloads/aetherfall-mocks/11. Elevation and motion (proposal).png>) · [/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/mockups/2026-12-11-research-screens/project/canvas.json](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/mockups/2026-12-11-research-screens/project/canvas.json)
- **Owner only.** Hand-run merged local main (select, orbit, pause, Settings, resume and tide fall), then push Aetherfall main when satisfied. The Tripo models are the owner's (2026-12-12), so there is no rights-clearance step; approve any Table art credit spend before generation. Handmade kit work can proceed at zero credits.

## Working in parallel

**Dark Factory lanes.** Use one flow per lead. Keep active jobs in their original flows. Count draining jobs against their current lead and shared host limits. Reconcile reservations before new admissions. The following names are targets for setup, not evidence that a lane is running.

| Lead | DF group | Integration branch | Linked checkout | Flow manifest |
| --- | --- | --- | --- | --- |
| [agent2] | `aetherfall-agent2` | `integration-agent2` | `$DF_WT/integration-agent2` | `$DF_WT/aetherfall-agent2-flow.json` |
| [agent3] | `aetherfall-agent3` | `integration-agent3` | `$DF_WT/integration-agent3` | `$DF_WT/aetherfall-agent3-flow.json` |
| [agent4] | `aetherfall-agent4` | `integration-agent4` | `$DF_WT/integration-agent4` | `$DF_WT/aetherfall-agent4-flow.json` |

**Capacity.** Allow up to 11 concurrent assignments across Agents 2, 3 and 4 (4/4/3). Coordinate each lane’s `cap` and `line_limits` before dispatch. Set each job’s `line` to its lead. Keep CPU, RAM, VRAM, GPU and scratch estimates in DF. Share the existing host budget across all three active lanes. The lanes have up to 10 logical CPUs, 22 GiB RAM, 4 GiB VRAM, 80% GPU and 36 GiB scratch, including work still draining. These estimates guide admission. Live usage can exceed them. DF-orc-1 manages the desktop and OS reserve with `df-budget`, checks headroom and active holds with `df-budget list` before allocating or renewing capacity, and releases holds as work drains.

**Checks and playtests.** Workers commit their assigned scope in their linked task checkout. Dark Factory handles routine branch checks, independent reviews, integration staging and verification, reporting, and escalation automatically. DF runs only `pwq check` (format and Clippy) on task branches. It runs `build`, `test`, `gate` and `verify` on clean, committed integration revisions, batching compatible changes. Workers leave queue submissions and verification to DF and use the checklist commands as evidence requirements. Each test arrow names the assertion to check in the integration test job. Add indicated regressions or walk coverage when missing. Use each external repo’s own checks. Keep snapshots, mutable Cargo target and build directories, and retained outputs isolated. Shared registry downloads and configured sccache are safe.

**Playtest admission.** Allow up to four concurrent grouped playtests in DF `verify` with `walk_slots` set to 4 and `gpu_target` at 90, subject to DF GPU and host admission. Cap concurrent managed builds at two total across all active check queues. Keep each scenario’s setup, dependent steps and assertions together in one `walk_groups` range. Independent groups use private displays, isolated XDG data and distinct output tags. Retain the walk evidence and golden hashes.

**Delivery to local main (owner decision, 2026-12-13).** Each lead delivers the exact revision of their own integration branch after its DF `build`, `test`, `gate` and `verify` pass. The leads serialize delivery, using one `git merge --no-ff <verified-lane-sha>` at a time from the checkout that owns local `main`. Record the lane SHA, its DF receipts and the resulting local merge SHA. Only the owner pushes.

**Sync with local main.** Sync each lane to the latest local `main` before staging more work. While a stage pins a lane tip, defer its sync and resume when the pin is released. If sync conflicts, block staging and delivery for the affected lane until resolved. In the serialized delivery slot, check again that the candidate contains the current local `main` tip. If `main` has advanced beyond the candidate, sync the lane and require fresh passing DF verification for the exact changed candidate before delivery.

**One writer per file.** DF-orc-1 coordinates shared file reservations across all lanes and the draining controller in the journal. The reserved writer prepares a small commit for the owning lane and edits only the owning line’s section. If two edits overlap, the second lead waits for the first change, reconciles both contracts with the first lead and lets DF verify the resulting revision. This covers `Cargo.toml`, `Cargo.lock`, crate manifests, `crates/aetherfall/src/{main,lib,app,args}.rs` (current wiring in lib), `arch-readme.md`, `pwq.json`, `README.md`, `AGENTS.md`, its import pointer `CLAUDE.md` and this queue. Keep the pointer intact. R uses the existing camera and app hooks for Home calls and home-only headless handlers, and M supplies theme and asset hooks. Coordinate battle hooks with [agent4]. U reserves mock startup and verify wiring, assembles `mock_ui/{mod,views}.rs` and agrees field and control IDs with R before a board lands. Hand the owning lead a patch for foreign call sites. Keep parallel work on disjoint rows, assets or tests and assemble shared modules through the reserved writer.

**Reading items.** Each linked heading gives the plan path for its T (task) numbers. Paths below use crate names for `crates/<crate>/src`, bare Rust files for `crates/aetherfall/src` and `home/` for its Home module. Board numbers refer to the [mock canvas](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/mockups/2026-12-11-research-screens/project/canvas.json). Serial items stay with one worker for the stated reason. Use the queue’s 2026-12-13 priority and row scopes for scheduling where linked plans still call for unfinished battle work. Honor the remaining plan prerequisites and serialize edits to the same file across all leads. A crate prefix followed by `tests/` refers to its integration tests. Bare Python files are in packsmith. Template crate paths start under its `crates/`. Keep direct Cargo build and target directories private to the checkout. Milestone closeouts include their docs and evidence. Keep existing regression coverage and use the Home-only checks below for non-battle closeouts. Track any unimplemented battle scenario, adapter or acceptance proof separately until its interfaces are ready.

# Line B: Battles

**[agent4]** Owns `af_sim`, `af_bot`, battle commands in `af_headless`, battle RON, scenarios and fixtures, battle camera, input, selection, sync, views, soldiers, flow, menus, results and battle sound. R supplies Home requests for the battle adapters. M supplies styles and the non-battle loop.

On Agent 4 startup, reconcile existing battle work with local main and DF receipts before admitting new work. Keep one visible work item active when eligible.

## High priority

### Selection follow-up · [known limits](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/select-fix-rereview3.md)

### [M3](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m3-squads-fire-sight.md)

- [ ] **[agent4]** **[task/b030-zoom]** (partial, firefight contact captures at 200 m and 1,500 m) **[task/b030-evidence]** (partial, offline visual inventory) **[task/b030-halt]** (partial, sustained halt regression in the sim) **[task/b030-live]** (partial, DF registration of the off-screen ping and B010 font walks) **B030 Accept deck combat.** `pwq.json`. `pwq verify` → firefight hashes. M3 T13. M. Serial, combined walk. Verify `fa0994d62d844d70a4005d3336089fc5` passed the firefight walk and replay checks. Retain the T13 screenshot and person checks for selection, orders, cover, fog, tracers, readouts, the off-screen attack ping and squads halting without jitter. Partial claim on `task/b030-proof` for offline tests of the walk adapter's handling of missing evidence, wrong input progression and replay errors, with acceptance thresholds unchanged.
  - **[task/b030-views]** (partial) queue independent `--contact-zoom 200` and `--contact-zoom 1500` verify groups with isolated tags and preserve the standard walk.
  - **[task/b030-index]** (partial) inventory contact and tracer captures at both zooms alongside the standard series. Keep historical runs readable and add a strict zoom check for new runs. Visual acceptance still requires inspection.
  - **[task/b030-ping]** (partial) add the opt-in `--offscreen-ping` variant to capture a real incoming-fire ping with the targeted squad offscreen. Queue registration and live validation remain open.
  - **[task/b030-contact-frame]** (partial) time the 200 m and 1,500 m contact captures after the tick 320 look reaches the camera. Keep the volley-timed tracer captures separate. Compare the retained contact shots in the integration walk.
  - **[task/b030-ping-pair]** (partial) inventory the optional `firefight-ping-contact.png` companion alongside the required off-screen ping still. Inspect both captures for visual acceptance.

### [M3R](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-12-unit-ragdoll-soldiers.md) · scaled Roadside port · after M3 combat, fog, goldens and walk

- [ ] **[agent4]** **[task/b031-wire]** (partial, soldier probe config and clock tests) **[task/b031-matrix]** (partial, offline capacity aggregation) **B031 Measure simultaneous falls before choosing capacity.** `soldiers/probe.rs`, `pwq.json`. `pwq verify` → --soldier-probe frame and solver percentiles. M3R T1. L. Serial, performance decides tier. Partial claim on `task/b031-protocol` for probe documentation.
- [ ] **[agent4]** **[task/b032-tier-fallback]** (partial, test-gated late tier fallback and surviving slot budget) **B032 Port scaled Roadside soldier assets and fallback.** `assets/models/shells/`, `soldiers/assets.rs`. `pwq test` → missing asset fallback and dimensions. M3R T2. L. The Tripo models are the owner's (2026-12-12): record provenance only. Partial claim on `task/b036-lossproof` for compiling and exercising the existing asset and fallback tests. Runtime asset and fallback evidence remains open.
- [ ] **[agent4]** **[task/b033-sample]** (partial, simulation step samples for casualty accounting) **B033 Transfer each loss once.** `soldiers/events.rs`, `sync.rs`. `pwq test` → multiple steps per frame. M3R T3. M. Partial claim on `task/b036-lossproof` for existing loss deduplication tests. Runtime transfer across simulation steps remains open.
- [ ] **[agent4]** **[task/b034-follow]** (partial, Hand follow camera) **B034 Keep one selectable Hand.** `pick.rs`, `readout.rs`. `pwq test` → follow and select five bodies as one. M3R T4. M.
- [ ] **[agent4]** **[task/b035-idle]** (partial, test-gated idle phase per slot) **[task/b035-marker-count]** (partial, visible living-soldier count on the existing marker) **B035 Animate five stable slots.** `soldiers/formation.rs`, `soldiers/lod.rs`. `pwq test` → budget and foot placement. M3R T5. L. Partial claim on `task/b036-lossproof` for existing formation and LOD tests. Runtime slot stability and foot placement remain open. Verify marker count readability in ordinary F9 and firefight.
- [ ] **[agent4]** **B035-FAR Show individual squad avatars at maximum zoom.** `soldiers/lod.rs`, marker presentation. [BT-07–08](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-16-3d-backlog.md) · M3R T5. M. Keep one silhouette per surviving slot in the zero-skinned tier. Use B030 contact shots at 200 and 1,500 m to verify count, faction, selection, fog, casualties and stable switches.
- [ ] **[agent4]** **B036 Port scaled Roadside ragdoll and retirement.** `soldiers/physics.rs`, `soldiers/surfaces.rs`. `pwq test` → finite edge contacts and cleanup. M3R T6. L. Partial claim on `task/b036-lossproof` for existing surface, retirement and burst tests. Live edge contacts and bounded cleanup still need Shell walk evidence in B037.
- [ ] **[agent4]** **[task/b037-fallback]** (partial, standalone fallback walk preparation) **B037 Accept the soldier port.** `pwq.json`, `data/scenarios/`. `pwq verify` → shell-close, shell-fight, shell-edge, shell-load and shell-fallback traces and replay parity. M3R T7. L. Serial, before M4.

## Medium priority

### The second topic's screens, what stays open (agent4, 24/12/2026)

- [ ] **[agent4]** **Look at the new words in place.** S. Two names can stand over one place (Weighed Salt and Season
  Tables over Bench 1's hall, Salt-packed Seals over the Watch Stair), and the Tender card's footer is longer and
  stands below the fold at 1280x720. No picture of the walk shows either. A picture of both → nothing is cut and the
  owner approves the draft texts in `data/home/text.ron`.

### Stair edge flips from run to run (agent2, 23/12/2026)

- [ ] **[agent2]** In repeated captures of the same pass, pixels at one stair edge differ: up to 226 pixels in a picture,
  52 of 80 pictures between three runs with the same settings. Not caused by Skip hidden things: the difference is
  there without it. Cause not proven; one guess is the draw order of two touching surfaces. Films:
  `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/occlusion/films/stairs-pass-*`.

### The lamps' light on the stone, what stays open (agent2, 25/12/2026)

- [ ] **[agent2]** **Known limit: the lamps' light has no shadow.** `assets/shaders/lamp_light.wesl`. M. It also reaches the far side of a thin wall: seen at night in the court at (-82, 67.5), on the inner face of the left pier. The 76 wall lamps beside the doors pass walls in the same way. A cure needs shadows for the lamps, measured on the card first.
- [ ] **[agent2]** **Four lamps a cell are exactly enough.** `home/art/lamp_light/map.rs` (`LAMPS_PER_CELL`). S. In every new city copy look for the warning "City lamps: more reach" in the log.
- [ ] **[agent2]** **The On/Off row repeats the one of the stone grain**, `home/art/lamp_light/setting.rs` and `home/art/stone/grain.rs`. S. Review of 25/12/2026, finding 5.

### Slow spots recorder, what stays open (agent4, 23/12/2026)

- [ ] **[agent4]** **Prove `--slow-spots` in a real run.** `slow_spots.rs`. S. Never played. `pwq` playtest of an integration build → a slow place leaves `spot-01.png` of the window; TraceLab's `load_frames` reads `frames.csv`; `--rock-city --capture spot-01.ron` films the same place; Pause, Settings and a window without focus record nothing. Not seen either: whether 3 s of settling and the drop share of 60 % give too many or too few spots in play, and what the screenshot costs.

### Deep stone joints, what stays open (agent4, 23/12/2026)

- [ ] **[agent4]** **Give the stairs a stone family of their own (reference 9).** The city release's maps, `STONE_FAMILIES` in `home/art/stone.rs`, `JointSheet` in `home/art/stone/joints.rs`. M. Until then the stairs wear the shared families, with their joints: those of a floor, laid smaller. needs: maps of the new family with a relief. `pwq verify` → a stair close to the camera shows the joints of reference 9.
- [ ] **[agent4]** **Look at the joints close by again when the colour maps' far levels are repainted.** `slab_colour` in `assets/shaders/joint_depth.wesl` reads levels 3 and 6 of the colour maps at 5 m, and `reports/stone-from-afar/bake.py` repaints those levels. S. Measured on its trial maps: the stone in a joint gets 8 to 16 % darker against the slab, and the shallow edges lose their grain. needs: the repainted maps. `pwq verify` → floor and wall at 5 m beside today's pictures.
- [ ] **[agent4]** **Test that the gardens do not weigh a map's relief.** `note_shared_map` in `home/art/gardens/swap.rs`: no test's city has a relief, so removing the line fails none. S. `pwq test` → a city with a relief weighs what it weighs without.
- [ ] **[agent4]** **Finish the proof of the joints drawn only near the camera.** `home/art/stone/near.rs`, `home/art/stone/samples.rs`. S. Pictures and card time are proven (`reports/near-joints-proof/RESULT.md`). Open: the joints close by are still right after F3 and after a Settings Apply in the running game, no stone sample shows, and what measuring the cells costs the processor while the camera moves. `pwq verify` and a playtest of an integration build → pictures after both, and the processor's time in a moving film.
- [ ] **[agent4]** **Draw the stone's fine grain only near the camera, by the same rule.** `home/art/stone/near.rs`, `home/art/stone/grain.rs`. M. `Band` and the cells know nothing of joints. Read first from which distance `near_stone.wesl` draws no grain. Cells are made only for the families with a `JointSheet`, and the grain lies on more stone than that. `pwq verify` → a film in and out with no change of the picture, and card time far off.

### Clouds over the city (agent3, 24/12/2026)

- [ ] **[agent3]** **Clouds over the city without Clouds Ultra.** The row is grey at Off, Low and High: only Ultra's sea of clouds has a wind that the shade can follow. `home/art/weather/cloud_shade.rs`. S. Wanted: the same days and shade at Low and High, with a wind of their own. needs: the owner's word that they want it there.
- [ ] **[agent3]** **On macOS the clouds shade nothing, and nothing says so.** `home/art/weather/cloud_shade.rs`. S. Bevy 0.20.1 leaves a sun's pattern out where binding arrays are unusable (`clustered_decals_are_usable` in its `decal/clustered.rs`), but the row stays lit and the moon still dims. From reading, not from a run. Wanted: the row grey there, with its reason.
- [ ] **[agent3]** **Two small steps of the city's clouds.** `home/art/weather/{sea,cloud_shade}.rs`. S. The upper cloud opens a little (0.35 to 0.26) as a storm begins on a clouded day, which only the playtest key does today; and coming back from F3 on a clouded night can show the moon at its full light for one frame. From reading, not from a run.

### The sphere's planets (agent3, 25/12/2026)

- [ ] **[agent3]** **Look at the turning sun, planets and rolling wheels in a film before they ship.** `data/home/turning.ron`. S. The whole city must look calm: the ivory planet's moon goes round in 9 s and the sun in 25. Too restless: make those times longer, they are data. `task/planets-turn` belongs with the city copy that holds the planets; with an older city the game warns of the rows that city lacks. See: a film of 60 s from 30 m, 130 m and 400 m.

### Fine stone grain (agent3, 24/12/2026)

- [ ] **[agent3]** **One shared type for the On/Off rows of the Game tab.** `home/art/stone/{joints,grain}.rs` and about seven more repeat the enum, its stored words, the unknown value's warning, the row and its condition almost word for word. M. Found by the review of `stone-grain`.

### Player movement and city defects after R21

- [ ] **[Home] Keep the near arm clear when walking out of a pull beside a post.** Owner deferred this on 31/12/2026. A quick tap of W clears the post. With W held through touchdown the hand overlaps it by up to 32.4 cm when the posture switches back to walking. Reproduce with `holding_forward_through_contact_beside_a_post_and_bevel` on diagnostic branch `trial/sill-contact-measure` at `21680f79`. Preserve the 35 mm bound, both fitted skins at 20, 60 and 144 Hz and immediate steering.

- [ ] **[Home] Complete doorway walk-through coverage.** R25 opens all 75 pairs of house doors, with five scheduled resident visits. Check the remaining approaches from the street, then the return through an occupied opening. Include the two Compass entrances, Weigh House and the lab trip. Use items 64 and 65 in [/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/PLAYTEST-PRE.md](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/PLAYTEST-PRE.md).

- [ ] **[City] Check the existing rock backface on the north side of RC69.** Near east −410.6, local height 1.8, south 71.2, the historical camera scan reports 3.7 m² in R25 and 2.6 m² in R24. Compare the same camera at street height with both model tiers and preserve the repaired apron and public route. Flagged in the independent R25 review on 31/12/2026.

- [ ] **[DF-orc-1] Review the remaining ridges after R21.** R21 repairs five paving and rock sites and fits four soil returns into the bank. Check the west dome ledge under the dogrose, the distant slot at east 268.09, south −240.3, the remaining high wall north of the vault and the next group of houses. Keep supporting slopes and the held east house intact. Compare both models, roots, camera views and all walking links. The R21 evidence is in [/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/earth-repair-r21](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/earth-repair-r21).

- [ ] **[3d_assets] Check the narrow edge outside the right stair rail.** The added backing closes the gap to door 021. About 40 cm of its upright end can be seen through the bars, and an older joint 1.7 cm wide remains below it. Check the two views in [the independent review](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/earth-repair-r22/review-backing/RESULT.md) against playtest 54. Keep the walkable width of the landing and the footpath around the base.

- [ ] **[DF-orc-1] Rail climb: rare cases without a test.** No affected city rail is known. Cover starting a second climb during the 0.12 s landing fade, a newly closed gate while waiting for a bystander and the system that defers tile swaps. See [/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/rails-animation-confirm.md](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/rails-animation-confirm.md).

- [ ] **[agent4] A long drop is refused near a house with rooms.** `home/on_foot/ground/climb.rs` (`may`) asks whether any room lies within a sphere around the whole way down, so a deep drop beside the Weigh House counts as inside it. Test the swept box of the way instead. S. Found by the review of `task/climb-railing`, 30/12/2026.
- [ ] **[agent4] Space does not lead over the side stairs' railing from standing at a few places.** Near east −36.5, south 190.5 the swing past the landing meets stone, so **Space** from standing is an ordinary jump; a run gets over. The template's `stone.over` (`gt_collision`, `sweep/over.rs`) finds no way at all beside a flight, most likely because it wants floor under the body's middle while the round foot rests on the edge of the next tread; the hands then take the rail instead. Judge that in the template first. `HELD_BACK` in `rough/side_flights.rs` names all fifteen railings with such places. Before the change the order of the tries decided at east −36.5: with the railings tried from last to first the walker got over from standing too (jobs `31b9f9ff` and `879ab272`, 31/12/2026), so look also for what one try leaves behind for the next. S. Found by the review of `task/side-rails-one-metre`, 31/12/2026, reworded by `task/vault-low-obstacle`, 01/01/2027.
- [ ] **[agent4] A shut way can still hold a climber in two older movements.** The pull **up out of a hang**, once begun, and the fitted vault after it has lifted the body (from `LIFTED_AT` on, or earlier where the way back is shut too) wait in their pose for as long as a gate or a moving box stays in the way, and no key helps. The movement over a low obstacle without a hang is free of it: there stone ends the climb at once, people and gates after `crowd_wait_s`. Likely mend: the same end in `Climb::advance` for both, a fall from where the body is, with a rule for where that fall may begin above the obstacle. Not seen in the game, and the survey of the city asks only the standing stone, so it cannot show it. S. Main has the same. Read from the code by `task/vault-low-obstacle`, 01/01/2027.

- [ ] **[agent4] The forecourt wall's front stands in the way at the foot of two side flights.** City part `side-stairs`, east −32.95 to −31.35 and its mirror at east 35.35 to 36.95, south 205. It juts 0.38 real m past the line of the railing, so whoever walks down close to the railing stops until they step aside. Bevel the front in a later city. The same stone stands in R25. S. Found by agent5's walk through R26, 31/12/2026.

- [ ] **[Home] Put each boot on its step, on every stair.** The body rises evenly as on a ramp while the legs keep the swing of level ground, so boots sink into the steps. Measured on the grey winding stair for the lantern towers (steps of 16.5 cm, 37 degrees): more than 5 cm deep in 9 % of the pictures on the way up and 28 % on the way down, at worst 15 and 17 cm. Bend the leg so that the sole meets the tread, for the player and, where it is seen, for residents. M to L. Numbers in section 7 of `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/lantern-towers/way-up/PAPER-STAIR.md`, test `tower_stair.rs` on `trial/tower-stair-camera`. The towers do not wait for it.

- [ ] **[agent4] Crawling on steps.** The contact check on `5dd5ba9c` still reports 9.44 cm of slip at a stop and 14 cm of boot penetration on rising. Preserve the 2 cm limit and the same 123 stair edges. A further repair needs the owner's decision.
- [ ] **[agent5, 3d_assets] Pale stone at the east house.** The 29/12/2026 whole-city check of the frozen H043-pale pair against r18 lost 24 standing positions and 85 links and gained two positions and 13 links. All 15 destinations and the 48-step northern route stayed open. The table minimum also differs by 7.58 cm. Keep the selected shape unchanged and outside the release until the access loss and the table discrepancy are resolved. Exclude the wider and green trials. See `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/torn-sheets/h043-r18-reach/REPORT-9bc55ffc.md`.

### From the new city and its pictures (24/12/2026)

- [ ] **[agent4, agent2]** **The greenhouse row on the grey box plot.** Settled by the owner on 24/12/2026: level 1 is reference 14 (40 x 20 x 8.8 m), level 2 is 49.7 x 32 m, two houses in one row with a heated passage, the tool house moved behind it (plan: `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/garden-shelf/two-levels/PLAN-ROW.png`). Replaces `PROP_GREY` in `home/views.rs`. L. needs: the Tripo pieces, each only after its picture is liked. `pwq verify` → the plot by day and by night, built and unbuilt.
- [ ] **[owner, desktop] Separate R13 garden vegetation from distance earth.** The 4 GB preview at East Exchange on `c11abfe7` showed blue and green faceted shapes where plants had been thinned. The 46 `bed-earth-*` distance models contain 77,886 repeated 11-vertex patches. Trace them to the source before removing any. Keep all real supporting soil, paving, moss and plant positions. Compare all tiers and recheck the sealed release. Reduced Auto uses the fitted detail earth in the meantime. See the 29 December desktop ground packet in the worktree reports.
- [ ] **[agent2]** **Seams where two surfaces meet.** City files and maybe the stone and moss shaders. L. The owner, 24/12/2026: "see those textures how meet". Single paving triangles in the rock, straight borders between sand and grey rock, moss that ends at mesh edges, garden soil like a cut-out carpet. Order with places: `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/seams-24-12/ORDER.md`. needs: agent5's count and the owner's yes to the sample.
- [ ] **[agent2]** **Check the 16 border marks in a live city.** `tools/walk_city_stone.sh` counts 313 marked primitives in R22, up from 312 in R21. The real-island regression passed on 29/12/2026 in queue job `882c4068`. The owner still needs to compare 313 with the game's “City border: meshes with the border material” line on a city whose register names `island-seams.glb`.
- [ ] **[agent5, agent4]** **Check the great gate and the tall shrub for black specks.** On 29/12/2026 the r17 release check found 3,327 out-of-range samples across three mip levels of `walk/house/gate-maps/front-great-gate-normal.ktx2`. Both tall shrub normal maps have earlier out-of-range samples. All three are unchanged from r16. Repair the affected samples in a separate city patch, preserve colour and placement, and check every mip level. The owner can compare the gate and shrub at close range. No visible fault has been confirmed in the game.
- [ ] **[agent3]** **The pilaster caps at the corners of the 25 barrel roof houses do not meet.** City files. S. 1.2 m under the roof's foot each of the two pilasters at a corner has its own short brass ledge, and between them stays a ragged notch. All four corners of all 30 roofs in `2c4e6706-r8e1`. One cap round each corner, in the step that brings the new roofs. Pictures: `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/close-up/barrel-roof/calm/corner.jpg`.
- [ ] **[agent3]** **The canal's shore foam is smooth milk at Render scale 1 and fine lace at 2**, under SMAA and TAA alike (118 m, 2560x1440). `fine_foam_share` in `assets/shaders/city_flow_prepass.wesl` fades the fine foam out as a pixel grows from 2 to 6 cm of water. S. Belongs to the clear canal water. Pictures: `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/taa-new-stone/`.
- [ ] **[agent3]** **TAA at Render scale 2 against a truth at 4x, at the orbit view.** S. It read 4.63 levels and 2.6 % darker than the truth at 2x, and stone may shift by at most 2 %; that truth is too coarse to tell. `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/taa-new-stone/READING.md`.

- [ ] **[agent4]** **A lighter near form of the great stair.** City file `flight-steps`. M. Its near model is 136 MiB, the largest of the city; the checker gives it 144 MiB of its own. Packing without loss saves only 3 MiB. needs: done before a 4 GB card is served.
- [ ] **[agent5]** **The city release named and counted in one place.** Tools, walks and tests. S. Each new release changes its folder name and its number of parts in some twenty files. The tools should read both from `home/art/city.rs` and the register.

### Black water after a Clouds switch (agent3, 23/12/2026)

- [ ] **[agent3]** **The water is black for about a third of a second after Clouds is changed in Settings.** S. Shown in Home at 222 m, Gardens Ultra, TAA, by turning Clouds from High to Off: 8 to 11 frames of a 30 a second film. It is older than `garden-samples-rest`: the build before it shows it too, with an empty and with a filled shader store. Likely the water's pipeline for the camera's new look is still compiling when the gardens and the city are already drawn (`home/art/gardens/warming.rs` waits for the plants alone); not proven. Films and the counting script: `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/garden-samples/`. Wanted: the old water stays until the new one can be drawn.

### Home loading cover

- [ ] **[agent4]** **B126 Set Home's loading cover limit from measured start times.** `scene/cover.rs`. The limit is 20 s since 23/12/2026, because the cover also waits for the real waterfall: in 10 starts with empty shader caches it stood 8.1 to 10.8 s after `New Rock City shown` (8.08, 8.55, 9.26, 9.41, 9.46, 9.69, 10.03, 10.08, 10.21, 10.83 s), above the old 10 s estimate. Before the new city, the longest start seen hit an older limit at 4.2 s, and all 120 cold starts on `cce4af73` took 0.7 to 1.2 s. Still open: 20 s rests on those 10 starts alone. Measure time to a complete picture in the new Rock City, on slower machines too, then set the limit. Count `Home loading cover expired` warnings before every merge. The new city's cover wait has its own limit, `WAIT_LIMIT_S` of 60 s in `home/art/city.rs`, after which the city fails and the old city shows. It is an estimate until the same measurement sets it. S.
- [ ] **[agent4]** **Count the wait for the close garden plants from the last file that arrived.** `home/art/gardens.rs` (`CLOSE_WAIT_LIMIT_S`), `home/art/gardens/swap.rs`. S. The wait counts from its start, so on 4 threads beside a compile 59 plant models "did not load in time" while files were still arriving. `pwq test` → a slow but steady load keeps every close mesh; a load that stops still gives up.
  - On 29/12/2026, R13 East Exchange, 4 GB Auto → explicit Ultra on an RTX 2060, job `50700884ffa94088b2d28af3af2d745d` lost 109 of 212 close models to the playtest deadline despite restoring all placements. The same binary fitted 212 on the isolated repeat `6256adceaa6a4ffcb472679f02b48aa0`. Keep the timed and untimed cases distinct.
- [ ] **Ultra gardens can still exhaust 6 GB on a cold launch.** Reopened 28/12/2026, R13, RTX 2060, Auto 6 GB, 1280×720, saved Ultra. On `aa1e327d`, `pwq` job `ef9c23ef9a4a4fa1bdc0da5591ed570f` hit Out of Memory resizing mesh slab 14 (vertices) before any camera grid read or close-file timeout. Recovery dropped 203 city parts, then 194. The same binary in `96d24115f6154a16aa17e05ec110f572` opened with 35 close meshes late. The 212-species Off → Ultra, stored Ultra and return to High checks had passed on the preceding garden build, with as little as 11 MiB free in device samples. Keep the reduced 6 GB Auto planting and the memory warning for manual Ultra. Verify repeated cold starts as well as a live change, a camera tour and return to High without losing the city. Investigate overlapping transfers and the actual available budget before committing a full swap. Keep this separate from the optional close-file timer.
  - The single GLB read and compact close buffers saved 393 MiB of payload. They do not guarantee sufficient headroom. Earlier 64 and 129 MiB global mesh limits were withdrawn after regressions (`268a56df95a44e6bb3fced764f273fa6`, `72299f05ed394d06a8da8c14fb80cc22`). See the 28 December garden species audit in the worktree reports.
- [ ] **A slow load leaves every near plant coarse until the game restarts.** `home/art/gardens/swap.rs`. M. The log says `garden close mesh unavailable … did not load in time` and all near plants stay coarse until the game restarts.

### [M4](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m4-economy-buildings-lift.md)

- [ ] **[agent4]** **B038 Seed buildings and Command Cores.** `af_sim/build.rs`. `pwq test` → starting layout and goldens. M4 T1. L. Serial, layout.
- [ ] **[agent4]** **B039 Compute lift and supply.** `af_sim/lift.rs`. `pwq test` → load limits. M4 T2. M.
- [ ] **[agent4]** **B040 Guard placement.** `af_sim/build.rs`. `pwq test` → invalid footprints refused. M4 T3. M.
- [ ] **[agent4]** **B041 Construct placed buildings.** `af_sim/build.rs`. `pwq test` → completion tick. M4 T4. M.
- [ ] **[agent4]** **B042 Sell and clear footprints.** `af_sim/build.rs`. `pwq test` → walking squads stay valid. M4 T5. M.
- [ ] **[agent4]** **B043 Pay Refinery income.** `af_sim/economy.rs`. `pwq test` → trickle and floods. M4 T6. M.
- [ ] **[agent4]** **B044 Queue Barracks production.** `af_sim/economy.rs`. `pwq test` → blocked spawn and cost. M4 T7. M.
- [ ] **[agent4]** **B045 Unlock Armory upgrades.** `af_sim/economy.rs`. `pwq test` → Tier 2 and reinforced Pylon. M4 T8. M.
- [ ] **[agent4]** **B046 Target buildings.** `af_sim/combat.rs`. `pwq test` → structure damage. M4 T9. M.
- [ ] **[agent4]** **B047 Remove swallowed buildings.** `af_sim/fall.rs`. `pwq test` → section loss cleanup. M4 T10. M.
- [ ] **[agent4]** **B048 Resolve Walls and sight.** `af_sim/vision.rs`. `pwq test` → cover and blocked paths. M4 T11. M.
- [ ] **[agent4]** **B049 Record west_opening.** `af_sim/tests/golden.rs`. `pwq test` → opening replay. M4 T12. M.
- [ ] **[agent4]** **B050 Show building fog and economy.** `hud.rs`, `sync.rs`. `pwq test` → visible load and income. M4 T13. M.
- [ ] **[agent4]** **B051 Preview builds and Sell.** `build_tool.rs`, `panels.rs`. `pwq test` → ghost validity and sale. M4 T14. M.
- [ ] **[agent4]** **B052 Control production panels.** `panels.rs`. `pwq test` → Barracks and Armory actions. M4 T15. M.
- [ ] **[agent4]** **B053 Accept the opening.** `pwq.json`. `pwq verify` → opening build and replay. M4 T16. M. Serial, milestone proof.

### [M5](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m5-links-underside.md)

- [ ] **[agent4]** **B054 Seed link and grapple state.** `af_sim/links.rs`. `pwq test` → NotTargetable and layout replay. M5 T1. L. Serial, layout.
- [ ] **[agent4]** **B055 Construct bridges.** `af_sim/links.rs`. `pwq test` → legal sockets and heads. M5 T2. M.
- [ ] **[agent4]** **B056 Support span occupancy.** `af_sim/links/span.rs`. `pwq test` → entry and exit. M5 T3. M.
- [ ] **[agent4]** **B057 Grapple between layers.** `af_sim/links/grapple.rs`. `pwq test` → transfer guards. M5 T4. M.
- [ ] **[agent4]** **B058 Route link journeys.** `af_sim/nav.rs`. `pwq test` → deterministic paths. M5 T5. L.
- [ ] **[agent4]** **B059 Cut or shoot heads.** `af_sim/links/cut.rs`. `pwq test` → Cut eligibility. M5 T6. M.
- [ ] **[agent4]** **B060 Resolve bridge loss.** `af_sim/links/span.rs`. `pwq test` → falls and replan. M5 T7. M.
- [ ] **[agent4]** **B061 Separate sight and fire by place.** `af_sim/{vision,combat}.rs`. `pwq test` → cross-layer exclusions. M5 T8. M.
- [ ] **[agent4]** **B062 Target pillars and Gravity Cores.** `af_sim/combat.rs`. `pwq test` → fall fixture unchanged where required. M5 T9. M.
- [ ] **[agent4]** **B063 Record plateau_raid.** `data/scenarios/plateau_raid.ron`. `pwq test` → replay and reference timing. M5 T10. M.
- [ ] **[agent4]** **B064 Show links and Lip markers.** `scene.rs`, `sync.rs`. `pwq test` → socket alignment. M5 T11. M.
- [ ] **[agent4]** **B065 Route B, C and G.** `link_orders.rs`, `input.rs`. `pwq test` → smart link orders. M5 T12. M.
- [ ] **[agent4]** **B066 Toggle Underside.** `underside.rs`. `pwq test` → picking follows layer. M5 T13. M.
- [ ] **[agent4]** **B067 Support soldiers on moving spans.** `soldiers/surfaces.rs`. `pwq test` → span removal drops bodies. M3R T8. M.
- [ ] **[agent4]** **B068 Accept the raid.** `pwq.json`. `pwq verify` → raid replay and layer changes. M5 T14. M. Serial, milestone proof.

### [M6](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m6-ownership-capture-match-end.md)

- [ ] **[agent4]** **B069 Derive island owners.** `af_sim/capture.rs`. `pwq test` → layout hashes and ownership. M6 T1. M. Serial, layout.
- [ ] **[agent4]** **B070 Count owned neutral lift.** `af_sim/lift.rs`. `pwq test` → supply after capture. M6 T2. S.
- [ ] **[agent4]** **B071 Time unowned captures.** `af_sim/capture.rs`. `pwq test` → interruption resets. M6 T3. M.
- [ ] **[agent4]** **B072 Capture enemy Pylons.** `af_sim/capture.rs`. `pwq test` → zero HP, relight, restore and seal. M6 T4. L.
- [ ] **[agent4]** **B073 Transfer owner effects.** `af_sim/economy.rs`. `pwq test` → queues, floods and sight. M6 T5. M.
- [ ] **[agent4]** **B074 Detach after 20 seconds.** `af_sim/lift.rs`. `pwq test` → threshold tick. M6 T6. M.
- [ ] **[agent4]** **B075 Resolve three match endings.** `af_sim/outcome.rs`. `pwq test` → standing and tie order. M6 T7. M. Use the shared `EndReason` contract from R052.
- [ ] **[agent4]** **B076 Track MatchStats.** `af_sim/outcome.rs`. `pwq test` → loss counters. M6 T8. M.
- [ ] **[agent4]** **B077 Stage capture_and_overload.** `af_sim/tests/golden.rs`. `pwq test` → golden plus two scenarios. M6 T9. M.
- [ ] **[agent4]** **B078 Expose capture state.** `sync.rs`, `hud.rs`. `pwq test` → colours, fog and countdown. M6 T10. M.
- [ ] **[agent4]** **B079 Add Core alert and Surrender to Pause.** `menu.rs`, `hud.rs`. `pwq test` → confirmation and resume. M6 T11. M.
- [ ] **[agent4]** **B080 Show results.** `menu.rs`, `text.rs`. `pwq test` → outcome and F12. M6 T12. M.
- [ ] **[agent4]** **B081 Reconcile casualties with results.** `soldiers/events.rs`. `pwq test` → MatchStats parity. M3R T8. M.
- [ ] **[agent4]** **B082 Accept match endings.** `pwq.json`. `pwq verify` → capture-end and capture-end-timeout. M6 T13. M. Serial, milestone proof.

## Low priority

- [ ] **[Home] Add tooltips to the read-only panels and city names.** S. Check F7, the F8 preview and the city names in `home/preview.rs` and `home/art/city/names.rs`. The live Science Bench has button help.

### Rock City names and light, follow-ups (agent4, 2026-12-18)

- [ ] **[agent4]** **A lighter near form for the bars and posts of the stairs' railing.** `side-rails.glb` in both tiers, levels in `home/art/lanterns.rs`. M. The near form shows within 8 real metres and has 3,961 to 9,195 triangles a bay and 3,000 a post. R26 draws at most 203,000 triangles more than R25 at once, 2 to 3 % of the city in the picture (reckoned, not measured: `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/side-rails-one-metre/drawn.txt`). The railing shares its distances with the lanterns and the steps, so change the form, not the distance. Needs new city files.
- [ ] **[agent3]** **After a walk on foot the city's name labels stand in other places than before it.** `home/on_foot.rs` (`leave`), the label fan in `widgets.rs`. S. Enter the walk with the Walk button, leave it with G: the camera is back at the same view, the names are not. Seen in the game on 28/12/2026 (`/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/walk-default/played-28-12/walk.png`). Wanted: the same view has the same places.
- [ ] **[agent3] Crouching or crawling diagonally beside a drop.** The upright walker now falls when the body fits. Low postures can still stop instead of following the edge. Recheck against the real stone before changing these postures.

- [ ] **[agent3]** **Hidden district names still take room in the label fan.** `widgets.rs` (where the fan's labels are gathered), `home/districts.rs`. S. The six district blocks start hidden and their names with them, but the fan still places those names, so a visible chip can stand further from its building than it must (in the opening view two hidden ones have a place: The Roots and The Stillworks). Wanted: a hidden district name takes no room, and pressing F2 gives it one without the other names jumping. Then `walk_city_visit.sh` and `walk_home_new_city.sh` expect fewer (`--expect-shown`). Found in `city-blocks-hidden`, 22/12/2026.
- [ ] **[agent4]** **The cloud sea and sky cards take no fog.** `table_clouds.wgsl`. S. The shader never applies fog, so the sunset haze of the city light step (`task/city-look-light`) stops at the city's edge and the sea behind it stays clear. Wanted: a distance haze in `FOG_COLOUR`, the same colour and reach as the city's. Source: the report of fix round 1 of `city-look-light`. `pwq verify` → a Rock City picture where the far clouds take the haze.
- [ ] **[agent4]** **L can collide with a rebound action in Settings.** `lib.rs` (`Action` bindings), `home/art/city/names.rs`. S. The place names toggle on `KeyCode::KeyL`, which `gt_settings` lists as a bindable key. A player who rebinds another action to L gets that action and the names toggle together; F2 and F3 are not bindable that way. Found in the review of `city-names` (finding 9, `reports/city-names-review.md`). Wanted: reserve L for the Rock City names (Settings refuses it), or let Settings warn when a key is bound to L. `lib.rs` is a reserved file, so this is its own task.
- [ ] **[agent4]** **Low priority: the F7/F8 panel covers the lower lines of the Rock City key hint.** `home/mod.rs` (`TO_BATTLE`, `PREVIEW_TO_HOME`), `home/preview.rs` (panel: left 16, top 48). S. Both hints have four lines, so with the Home overview or the Science Bench open the panel (z 2, over the hint's z 1) hides line 2 in part and lines 3 and 4 wholly (`L Names` is on line 1 since fix round 3, above the panel's top of 48, and stays readable). The hint reads while no panel is open. Wanted: keep the hint readable beside an open panel (the right edge or the bottom of the view), or move the panel below it. Found in the review of `city-names-2` (nit 5), made worse by the four-line hints of fix round 2. `pwq verify` → a Rock City picture with F7 open.

### Key hints, follow-up (agent4, 22/12/2026)

- [ ] The hints of Home, Rock City and the battle say `Esc Menu`, but "Pause menu" can be put on another key in
  Settings. Then the hint names a key that no longer opens the menu. Show the bound key.
  Found in the review of `task/f3-esc-hints`.

### People step aside and sit on benches, follow-up (agent2, 28/12/2026)

- [ ] **[agent5]** **Two abreast hurry round the corner at a slanted bench** (`Track` in
  `crates/aetherfall/src/home/life/track.rs`). The ways to a bench meet the lane at a slant. At such a corner of about
  113 degrees the outer of two walks 5.9 city units (2 real metres) more than the party's clock counts, on the last
  stretch and without more time for it: 1.54 times the pace on one trip and 1.34 on another on the test map of two courts. A trip over
  a narrow way gives all of them the time of the longest way (`SingleFile::keep_to_the_pace`). To see it: Home, the benches of the square, follow two who come from the lane side by side. To measure it:
  drop `life.takes_a_narrow_way` from `nobody_hurries_on_a_trip_over_a_narrow_way`. A mend changes trips in every area
  with benches. S. Found with `task/resident-routes-connected`, 31/12/2026.
- [ ] **[agent5]** **Benches to wait on outside the square, for the next city.** R27 has five new benches that the game
  refuses, in the court before the Cradle, the far west yard, the west field (two) and the north-west corner: a resident
  would stand in the way of others there. They stay as furniture. Move them in the next city to places that the game's own rule
  (`Taken::take_bench` in `crates/aetherfall/src/home/crowd/city/berths.rs`) accepts, then mark them `to_wait_on` in
  `data/home/benches.ron`. Found with that rule on R27 (middle east, south in city units; the way a seated person looks):
  the west field (-384, 93) and (-384, 111), looking south; the far west yard (-393, -133), looking west, which
  leaves 3 of 5 places to wait; the north-west corner (-403, -204), looking east; the north-east terrace west of its
  narrow passage (323, -280), looking east, where most of the long waits stand that the bench on the other side cannot serve.
  The court has none: all 32 places asked there are in the way of others. A bench can cost its area places to
  wait beside it, and other furniture can take its room, so search again once the next city's furniture stands.
  `the_installed_city_has_a_way_to_every_shipped_bench` fails on a city with a refused bench. M. Found with `task/waiting-bench`, 01/01/2027.
- [ ] **[agent2]** **Families on the benches.** A party with a child or a dog passes every bench. A grown person could sit
  while the child stands or plays beside them. The children's clips are in their files (`BenchUp` to `BenchDown`), and
  nothing plays them yet. M.
- [ ] **[agent2]** **The man in the robe sits too** (`m05`, `never_sits` in `data/home/residents.ron`). His trousers come
  through the robe as he sits, so he has no clips for a bench. Mend the skin, make the clips, take the flag away. S.
- [ ] **[agent2]** **A jump goes through people** (`home/on_foot/people.rs`; needs `task/walk-jump`). `Jump::fly` asks
  `SolidMesh::step_in_air` itself, and `Footing` has no step through the air, so people do not count until the feet are
  down. Give `Footing` that step and let `AmongPeople` shorten its level part. Feet above a head already count as free, and
  whoever comes down in somebody can go every way that leads off. Test: a jump onto somebody ends beside them. M.
- [ ] **[agent2]** **People make room for the middle of a lying player only** (`player_on` in `home/walkers.rs`,
  `home/walkers/gives_way.rs`). They walk over the head and the legs. Two at both sides, less than 1.3 m apart, then hold
  the body until the player lets go of Left Ctrl, and with somebody on the legs the key for one side can lead slowly to
  the other (`Prone::common_step` in `gt_collision` never asks for the wanted way). By calculation, not seen in the game.
  Give `Player` the body's length and let people keep off all of it. Test: nobody who walks comes over a lying player. S.
- [ ] **[agent2]** **A neighbour can still step into the player when somebody else crowds them first**
  (`home/walkers/gives_way.rs`, `decide`). A walks at 0 and B at 1.0 m, people stand at (0, 3.3) and (-0.8, 3.3), the
  player at (1.7, 3.3): A's own choice already comes 0.15 m too near to B, so B is worse off than before and may be
  moved 0.33 m toward the player, 0.23 m into their body. By calculation, not seen in the game. It follows from
  "strangers before the player"; decide whether it is wanted. S.

### Time buttons, follow-up (23/12/2026)

- [ ] **[Home] The hint of the 3x button names the wrong condition** (found by home-manual's review, 31/12/2026). It says "3x works from day 16", but only a Say unlocks 3x (`unlock_fast` in `crates/af_home/src/covenant.rs`). In a Month without a finding proved before the Call there is no Say, and 3x never comes. Say "3x works after the Say". Places: `clock.fast_locked` in `data/home/text.ron`, `time.locked` in `data/home/tooltips.ron`, the log line and tests in `crates/aetherfall/src/home/time_buttons.rs`, `tooltips/tests.rs`. The rule itself stays. Small, no hurry.
- [ ] `clock.fast_locked` in `data/home/text.ron` is not listed in `HUD_LINES` (`home/text.rs`), so a
  text catalogue without it, or with a wrong placeholder for `{day}`, is not refused at load. S.

### Bench panel and walk tests, follow-up (agent4, 23/12/2026)

- [ ] **[agent4]** One shared list of the settings lines a walk is expected to write, instead of a copy in
  each of seventeen `tools/test_walk_*.py`. A new default setting now changes them all. S.

### Battle clock, follow-up (agent4, 23/12/2026)

- [ ] **[agent4]** In the opening pause of an F9 try-out, enemies in sight are hidden and cannot be targeted. Sight is
  filled only inside a step (`af_sim/src/vision.rs`), and the player's mortar team sees 90 m while two enemy squads
  stand 84 and 86 m away. A Weighing is not affected: the nearest enemy there is out of sight. Fill sight when a
  match is set up; mind the hashes of tick 0. Found in review 1 of `task/battle-clock`. S.

### Pointer defects found in reviews (agent4, 2026-12-17)

- [ ] **[agent4]** **A click where a destroyed enemy Pylon stood moves nobody.** `pick.rs`, `af_sim/src/command.rs`. S.
  Found by reading in `task/battle-refused-order` (23/12/2026). The island's `holder` stays after its Pylon is
  destroyed, so a right click or an attack-move click there becomes an attack, refused as `UnknownId`, and nothing is
  said. Take it as a move to the ground.
- [ ] **[agent4]** A battle click aims at the pointer’s final position in the frame. A button click can be lost when motion, press and release share a frame because release uses the previous frame’s hover map. Found by reading the code, only in frames long enough for a whole click (about 9 fps). Fix the slow frames. See `task/press-place` for why holding input back fails. Measured: 0 of 20 clicks on Minimize arrived when motion, press and release fell into one frame, on main `f3e11809` (`pwq verify` 806efe33) and with the new window dragging (5bd2ee80). By the code it concerns every button that acts on a click (windows, cards, notices, Pause, Settings), and only when the pointer reaches the button in that same frame. A pointer already resting on the button is not affected.
- [ ] **[agent4]** **Two left-button gestures in one frame around Home windows.** S. Found in review of `0d3133c`, unseen in play. (1) A motionless header click followed by motion onto the Table can trigger any Home click, as on main, including selecting a hall, placing a shelf with the tool armed or going to the Weighing with the call banner shown. (2) A window drag loses a following Table click only if the whole click fits in the release frame. (3) Releasing and pressing the same header again frees the camera for that frame.
- [ ] **[agent4]** **Low priority: at the closest zoom the selection ring leaves the ground too early.** `sync.rs` (`place_ring`, `close_ring`). S. As soon as the ground ring would be wider than 96 px, a 32 px ring facing the camera takes its place on the capsule, also while the feet are still in the picture. Older than BT-07, seen by DF-orc-1 in the march pictures of verify `05339b9d` (`squad-march-step7.png`). On 2026-12-17, DF-orc-1 decided to leave the orange capsule unchanged. The ground ring is 6.6 m wide. At 1280×720 it would be about 230 px wide at 25 m and 720 px wide at 8 m. The line would be 30 to 100 px thick and run into the labels. The real soldiers (B035) have a ring that fits their feet. Check it with B035 and delete this entry then.

### [Shared](/home/bemcho/Projects/agentic/superpowers-docs/rust-game-template/plans/2026-12-12-shared-pause-and-selection.md) · template first, then Aetherfall

- [ ] **[agent4]** **B124 Light a row when Down reaches the greyed Settings row in Pause.** The Down key stops on the greyed Settings row and no row is lit until the next key. It shows only with Pause on another key than Escape and the Home news panel open. Found in hand playtest `7199be9a`, picture `b017-news-pause-down`. Cause and suggested fix: [/home/bemcho/Projects/RustWorld/rust-game-template/todo-issues.md](/home/bemcho/Projects/RustWorld/rust-game-template/todo-issues.md), “gt_settings: the cursor stops on a disabled dialog row and no row is lit”. The fix belongs to the template and reaches Aetherfall with the next template pin. `pwq verify` → Pause on P over the news panel, then Down: one row is lit. S.

### Battle view defects found in reviews (agent4, 2026-12-17)

- [ ] **[agent4]** **A neighbour's label can cover the last arc of a selection ring at the window's edge.** `hud.rs` (`SelectionRings`, the compact marker's room in `project_overlays` and in the world label placement), `sync.rs` (`compact_ring_position`). S. When the centre of a selected squad shown as figures lies less than 8 logical px outside the window, its bright 16 px ring still shows an arc of at most 8 px, and labels keep no room for it. Found by reading in the review of `2e04eb0` (BT-07), not seen in the game. Reproduce: 720 × 400, selected squad's centre at (360, 402), a second squad at (360, 380); its label may cover the arc from y 394 down. Wanted: both label paths keep clear of the visible part of the bright ring, whether or not its squad has a label.

### [M7](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m7-opponent-duels.md)

- [ ] **[agent4]** **B083 Configure bot roles.** `data/balance.ron`, `af_bot/`. `pwq test` → interface smoke. M7 T1. M.
- [ ] **[agent4]** **B084 Step bots through first build.** `af_bot/run.rs`. `pwq test` → queue step 1. M7 T2. M.
- [ ] **[agent4]** **B085 Train first line squad.** `af_bot/queue.rs`. `pwq test` → step 2. M7 T3. S.
- [ ] **[agent4]** **B086 Capture and hold next island.** `af_bot/orders.rs`. `pwq test` → bridge jobs. M7 T4. M.
- [ ] **[agent4]** **B087 Schedule opening steps 4–6.** `af_bot/queue.rs`. `pwq test` → build order. M7 T5. M.
- [ ] **[agent4]** **B088 Trace both openings.** `af_bot/tests/opening.rs`. `pwq test` → both seats repeat. M7 T6. M.
- [ ] **[agent4]** **B089 Advance the lane.** `af_bot/orders.rs`. `pwq test` → Refinery and holder assignment. M7 T7. M.
- [ ] **[agent4]** **B090 Build rear bridge.** `af_bot/orders.rs`. `pwq test` → expansion trace. M7 T8. M.
- [ ] **[agent4]** **B091 Retreat from floods.** `af_bot/squads.rs`. `pwq test` → Sink timing. M7 T9. M.
- [ ] **[agent4]** **B092 Launch 12-minute raid.** `af_bot/orders.rs`. `pwq test` → 12:00 orders. M7 T10. M.
- [ ] **[agent4]** **B093 Launch assault.** `af_bot/orders.rs`. `pwq test` → 20:00 orders. M7 T11. M.
- [ ] **[agent4]** **B094 Raid below Outer.** `af_bot/squads.rs`. `pwq test` → raider route. M7 T12. M.
- [ ] **[agent4]** **B095 Answer Lip markers.** `af_bot/orders.rs`. `pwq test` → defender response. M7 T13. M.
- [ ] **[agent4]** **B096 Record full bot matches.** `af_headless/matches.rs`. `pwq test` → both golden matches. M7 T14. L.
- [ ] **[agent4]** **B097 Report batch measures.** `af_sim/measures.rs`, `data/playtest.ron`. `pwq test` → repeatable batch totals. M7 T15. M.
- [ ] **[agent4]** **B098 Script duels.** `af_headless/duels.rs`. `pwq test` → duel verdicts. M7 T16. M.
- [ ] **[agent4]** **B099 Enable --bot.** `driver.rs`, `args.rs`. `pwq test` → seat ownership. M7 T17. M.
- [ ] **[agent4]** **B100 Exercise soldiers in bot replay.** `soldiers/formation.rs`. `pwq test` → recorded bot loss parity. M3R T8. M.
- [ ] **[agent4]** **B101 Measure balance and timing.** `pwq.json`. `pwq verify` → bot-match plus batch and duel report. M7 T18. L. Serial, final measurements.
- [ ] **[agent4]** **A mortar on a 60 m spire may find no place to go.** `af_bot/src/orders.rs` (`firing_spot`). S. Let the fallback choose among all walkable cells, not among the search points alone. `pwq test` → a mortar there gets an order.
- [ ] **[agent4]** **A mortar between two standing enemies may swing to and fro.** `af_bot/src/orders.rs`. S. Give no order when its place already reaches any seen enemy. `pwq test` → it stays put.
- [ ] **[agent4]** **The app's warning about the opponent would repeat if a deck were ever split.** `crates/aetherfall/src/driver.rs` (`Opponent::orders`). S. Warn once a battle.

### [M8](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m8-interface-playtest.md)

- [ ] **[agent4]** **B102 Guard faction wording and colours.** `text.rs`, `convert.rs`. `pwq test` → wording tests. M8 T1. S.
- [ ] **[agent4]** **B103 Summarize measured runs.** `af_headless/main.rs`, `af_headless/tests/summary.rs`. `pwq test` → summary totals. M8 T2. M.
- [ ] **[agent4]** **B104 Lay out the battle strip.** `strip.rs`. `pwq test` → projection bounds. M8 T3. M.
- [ ] **[agent4]** **B105 Draw the strip.** `strip_ui.rs`. `pwq test` → marker positions. M8 T4. M.
- [ ] **[agent4]** **B106 Pan from strip pings.** `strip_ui.rs`. `pwq test` → click and ping expiry. M8 T5. M.
- [ ] **[agent4]** **B107 Wire match lifecycle.** `flow.rs`. `pwq test` → seat, teardown, pause and F12. M8 T6. L. Serial, supplies the deferred Home–battle adapters.
- [ ] **[agent4]** **B108 Pick a faction.** `screens.rs`, `menu.rs`. `pwq test` → both starts. M8 T7. M.
- [ ] **[agent4]** **B109 Show Codex.** `screens.rs`, `menu.rs`. `pwq test` → return navigation. M8 T8. M.
- [ ] **[agent4]** **B110 Save results measures.** `screens.rs`, `menu.rs`. `pwq test` → --measures rows. M8 T9. M.
- [ ] **[agent4]** **B111 Mix battle cues.** `cues.rs`. `pwq test` → three alerts and band levels. M8 T10. M.
- [ ] **[agent4]** **B113 Audit HUD requirement 104.** `hud.rs`, `data/scenarios/hud_audit.ron`. `pwq test` → all HUD states. M8 T12. M.
- [ ] **[agent4]** **B123 Keep squads readable under their strength labels at far zoom.** `hud.rs`. With 40 squads on Bellwether at 1,500 m and 1080p the labels cover almost the whole deck and each other, so neither the squads nor many of the labels can be read. Same with today’s shapes and the new figures. Suggested fix: merge or shrink labels that overlap at far zoom. Evidence: run `f63c6530` on `75eb8a3`, pictures `load-capsule-fight` and `load-figures-fight`, and the middle row of [/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/reviews/2026-12-17-owner-looks/squads-choice.jpg](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/reviews/2026-12-17-owner-looks/squads-choice.jpg). `pwq verify` → the same 40-squad view with squads and labels readable. M.
- [ ] **[agent4]** **B114 Measure late match.** `show.rs`, `pwq.json`. `pwq verify` → perf frame and step thresholds. M8 T13. M.
- [ ] **[agent4]** **B115 Package playtest instructions.** `playtest/`, `README.md`. `pwq verify` → full steps reproduce sheet. M8 T14. M.
- [ ] **[agent4]** **B116 Accept first playable.** `pwq.json`. `pwq verify` → full, replay, sound and person checks. M8 T15. L. Serial, battle acceptance only.

## Merge train

Wave 1 delivered Pause (`0d150c9`), click and box selection, the playtest stack through `d46a0dd`, the corrected camera and gesture ordering. The skeleton walk exercised Pause, Settings focus and resume, deck feet and cap, Shift orbit and F follow. M3 T1–4 landed with battle fixture layout 3. Use B030 to close M3 with the firefight evidence and remaining T13 checks. Ring follow-ups can land with M3. The shared Pause fix is covered by 11 focused tests. The shared Pause and click selection are delivered, and Aetherfall pins template `00aa7ab6`. Then M3 → M3R → M4 → M5 → M6 → M7 → M8, one gate and verify per milestone using its closing walk. Include M3R T8 in the M5, M6 and M7 gates.

# Line R: R&D workbench

**[agent2]** owns Home state, actions, `af_home`, card rules, news, Home replay, staged saves, semantic roots and live screen bindings. [agent2] owns Packsmith and pack production. [agent3] owns `af_tally`, Tally data and Cut 2, including its Home integration. [agent4] owns the live battle adapters. Reserve one writer for Home registration, hash changes, shared CLI files and the Library when these scopes meet. Route changes to another lead’s files through that lead.

## High priority

### [Home and research after R21](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-24-research-and-home-next.md)

As of 30 December, pre `73e7391a` has the two research topics, the Quiet Say, the interactive Science Bench and the choice of exact or formatted symbols for an abstract. F8 shows both jobs and can open the tree wall, assignments, Trial, Tender and Library. Assign checks both picks and the purse again. F3 and the standalone city keep their read-only panels. The [owner checklist](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/PLAYTEST-PRE.md) covers these changes in steps 49–51. The game still ships with no real research cards.

- [ ] **[Home] H1 Find a suitable starter paper.** M. Keep the existing Tier 2 rule and the checks in R035–R040. The free [simulated lightning draft](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/h1-lightning/reading.html) passed the local checker and 13 quotation checks, but came out Tier 4. It has no independent approval. Review the gap between shortlist screening and the draft's prerequisites before asking for another production run. The December 30 permission covered one free draft only.
- [ ] **[Home] H8 part 2: a later Month weighs again.** L. ON HOLD until the owner has played the HTML model (Playbook). A later Month already keeps findings, proved cards and built uses and draws its own events (`task/next-month-remembers`, 31/12/2026). Still open: a finding of an earlier Month can go to the Weighing again, the last use without a battle, and greenhouses that stay. The order is `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/briefs/next-month-remembers-part2.md`.
- [ ] **[Home] "Nothing on the wall is ever taken down" is untrue from Month 2 on.** S. The Cantor says it after each Weighing (`cantor.weighed` and `cantor.unweighed` in `data/home/text.ron`), but the next Month begins without the line cut on the Tally Wall: `HomeSim::new` (`crates/af_home/src/sim.rs`) starts `tally_line` empty, and `CarriedOver` holds no line. Carry the lines of the earlier Months to the wall, or change the sentence. Found by the second review of `task/next-month-remembers`, 31/12/2026.
- [ ] **[Home] An undamaged closed save can be set aside as one that "could not be read".** S. Not possible with the shipped rules. The case: a Month closes under rules with six events, then an update brings valid rules with at most five events a Month, where only those six events fit the last window. `check_enough_events` counts with the new rules' own most and accepts them. `check_events_are_left` (`crates/af_home/src/schedule.rs`) then refuses the save, `open_home` (`crates/aetherfall/src/home/save_slot.rs`) renames it to `save.bad.ron`, and a new home begins without its findings, uses and cards. The screen says "Your save could not be read", which is untrue: it was read, and no event was left to draw. Open the next Month all the same, or say what is true. Test: close a Month with six answered events, call `open_home` under such rules and expect Month 2. Remark 1 of the third review of `task/next-month-remembers`, 31/12/2026.
- [ ] **[Home] New research topics for Month 3 and later.** L. The game has two topics with six uses in all. A Month carries what the last one proved, so once both topics are proved no Weighing comes again, and the start card can only offer nets, a Garden shelf and a science question. The design has Race Soundings and Tide Leaning next. Give each its uses, its Tender areas, its research cost and its place in the city, and check that a third and a fourth Month in a row have a topic to research.

The citywide residents and animal tasks are under M17. Building visits are under R-LIFE, the greenhouse row and upgrade under the new city work, and the Braid bench and keepsakes under M20 and M21.

### [M15](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m15-content-pipeline.md) · 5 Library · [packsmith review](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/launch-m15-workshop-attempt1-111430-79dgf4bd/result.md) · [workshop status](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/m15-workshop-a.md)

Packsmith T8–9 and the R001–R004 fixes landed at `e56e823`. Packsmith main `5d5a1e0` includes the R035–R037 offline implementation, retry and approval protection, and mixed-encoding and split-field checks. Run `python3 preflight.py --config "$HOME/.config/packsmith/config.toml"` from the workshop, then pass the same profile to each script. Keep the profile and ledger private. OpenAI may process licensed material. Keep the reviewer independent of the drafter. Respect the shared $15 budget, including any external jobs, with $5 maximum per paid attempt. Ask the owner at exhaustion. The installed CLIs passed isolated tests with synthetic responses. Verify live runtime receipts and session isolation before production. Ambiguous embedded keys and other workshop follow-ups remain in Packsmith's issue queue. [/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/packsmith-fixes2.md](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/packsmith-fixes2.md) · [/home/bemcho/Projects/RustWorld/packsmith/todo-issues.md](/home/bemcho/Projects/RustWorld/packsmith/todo-issues.md)


### [M9](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m9-home-skeleton.md) · 1 Home HUD

- [ ] **[agent4]** **R012 Start and return via MatchRequest.** `home/mod.rs`, `flow.rs`. `pwq test` → return restores Home. M9 T11 · 1 Home HUD. M. Serial, B adapter. Use the B107 lifecycle and preserve the Home request contract.
- [ ] **[agent4]** **R013 Wire the live F9 round trip.** `home/travel.rs`. `pwq test` → three-second fades through Match and Results, with Home held during travel and the same Table restored on return. M9 T12 · 1 Home HUD. M. Mount the fade overlay and travel guards on live Home and Match. Pure fade timing landed in `d954668`; the F9 preview and its proof reached main in `656ea41` and `46d33ce`. Further F9 battle handover and fade work requires the live transition. Retain the existing preview and its receipts.

### [M15](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m15-content-pipeline.md) · 5 Library · T1–3 landed · T10–14 in Packsmith

- [ ] **[agent2]** **R035 Harvest the shortlist.** `config.toml`, `shortlist.py`. `python3 -m unittest discover -s tests -v` and `python3 measures.py shortlist candidates/pla.tsv` → twelve candidates. Both live sets were confirmed on 2026-12-14 in [/home/bemcho/Projects/RustWorld/packsmith/reports/harvest.txt](/home/bemcho/Projects/RustWorld/packsmith/reports/harvest.txt). M15 T10 · 5 Library. M.
- [ ] **[agent2]** **R036 Draft twelve permitted sources once.** `sources.py`, `draft.py`, `cards-src/`. `python3 -m unittest discover -s tests -v` → retry skips prior attempts and preserves approvals. M15 T11 · 5 Library. L.
- [ ] **[agent2]** **R037 Run independent capped checks and retraction lookup.** `check.py`, `retraction.py`. `python3 -m unittest discover -s tests -v` → check receipts and retraction cases. M15 T12 · 5 Library. L. Serial, recorded cap.
- [ ] **[agent2]** **R038 Select six after one rewrite at most.** `curate.py`. `python3 -m unittest discover -s tests -v` and `python3 measures.py checks reports/checks.tsv` → six signed, discards recorded. M15 T13 · 5 Library. M.
- [ ] **[agent2]** **R039 Prepare five checked Primers.** `primers.py`, `cards-src/`. `python3 -m unittest discover -s tests -v` → five approvals with model records. M15 T14 · 5 Library. L.
- [ ] **[agent2]** **R040 Ship measured eleven-card pack.** `packs/slice/`. `pwq test` → builtin_slice loads all cards and credits. M15 T15 · 5 Library. L. Serial, signed inputs only.

## Medium priority

### [M12](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m12-tender-call-match.md) · 3 Tender

- [ ] **[agent4]** **R059 Supply weighing request to B.** `flow.rs`. `pwq test` → T5 standard start. M12 T8 · 3 Tender. M. Coordinate Home call sites with [agent2].
- [ ] **[agent4]** **The way into and out of the Weighing has no fade, and the gate reads day 16.** `home/travel.rs`, `home/hud.rs` (`clock_text`). S. The scene cuts from Home to the battle and back. While the result is awaited the date reads "day 16, Dawn", and the Docket agrees; the plan of M12 T13 wanted "day 15, Night". Ask the owner whether the fade is wanted, and keep or drop the date rule. Say on the result card when the result could not be saved. Source: review 2 of `a3-there-and-back`, 23/12/2026.
- [ ] **[agent4]** **R065 Expose visor lights and avatar text via B.** `readout.rs`, `data/text.ron`. `pwq verify` → visor. M12 T14 · 3 Tender. M. Coordinate Home call sites with [agent2].

**M12 deferred battle scope.** Retain R053's `af_home/report.rs` work (`AnchorTally` and `report_from_match` on a real finished `Sim`), R058's `home-run --bots SEED` with a real bot Weighing, R059's standard East start and menu-start hash comparison, R065's visor work, and R066's full live `home-call` walk through surrender and return. Keep the real end-to-end proofs open, including the two result lines, exactly-once recording at day 16, live app log versus headless replay hashes, and the bot proof through tick 3,840. Test and staged Home reports are explicit fixtures. Never substitute fixture outcomes for a real battle or a live report, including on ordinary startup, at the Call or when continuing a real save.

### [M13](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m13-say-covenant-save.md) · 6 Say

Use deterministic Home reports from R053–R058 for the Say matrix, staged saves, replay and reload. The gate save and hold remain part of Home. Reloading it must preserve `AwaitResult`. The live “Go to the Cradle” restart, match quit/reload/return proof and any replay proof sourced from a real battle are deferred with M12 battle scope.

### [M14](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m14-free-use-close.md) · 7 Summary

### [M15](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m15-content-pipeline.md) · 5 Library

- [ ] **[agent2]** **R104 Switch installed slice after M16.** `af_cards/draw.rs`, `pwq.json`. `pwq verify` → home-question-reload on shipped stamp. M15 T16 · 5 Library. M. Serial, needs: R103, R040. Enable shipped checks, switch to `builtin_slice()`, re-record affected logs and staged saves and remove the test-pack walk override.

### [M22](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m22-news-digest.md) · 2 Tree wall

### [M17](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m17-town-life-events.md) · 1 Home HUD

- [ ] **[Home] Check the outer steps and turns with both dogs.** The gait follows the slope along the route. At the side of the great stair, a turning dog's paw can still sit about 11 cm above its step. The downhill end of the collision shape can stop the player around 15 cm early near the ground. Check [playtest 56](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/PLAYTEST-PRE.md) before tuning either. Keep all existing contacts on flat paving and the central stair. See [measurements](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/animal-movement/SLOPES.md).
- [ ] **[Home] Connect neighbouring NPC routes and reach the gardens and quays.** L. The first extension puts 141 residents in 17 areas. The 11 new areas have short routes within each area. Find a safe way to connect neighbouring streets. The paths around gazebos 05, 06 and 10, the canal quay, promenade, both ponds, playground and great stair still need safe places to wait or a through route. The roof garden at east 53, south −202, height 64.7 has no walkable link to the square. The garden beside the great stair has no reachable stopping place. At the far east, no two waiting places form a usable trip. Keep the existing routes, check the installed city's ground, furniture and plants, and test the narrow paths with two-way traffic and people giving way. Replay at least ten minutes and verify that no party is trapped. See [the measured limits](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/npc-citywide/RESULT.md) and [the original street survey](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/people-places/WHOLE-CITY-PEOPLE.md).
  Check all areas after any count change. An extra resident in a narrow lane can leave a party with nowhere to wait. Keep the separate performance comparison of 0, 280 and 560 extra residents with shadows and two short films for the owner. At most 80 residents and dogs use detailed figures today.

- [ ] **[agent2]** **R119b Pin the Echo events.** `af_home` tests. `pwq test` → each event answers the choices made before it. M17 T6 · 1 Home HUD. S. The replay of every choice is in main `7d6f4ce1`.
- [ ] **[agent2]** **R-GROUND-2 People and the call banner stand on the ground height.** `home/walkers.rs` (street people and hall crews still use the flat deck), `home/ground.rs` (say whether a point lies on a street, so that nobody is drawn off the streets), `home/cards.rs` (the call banner's door), `home/art/layout.rs` (anchors of the table art). `pwq test` → a raised street carries its people, banner and art. S. Before the new city's streets come in.
- [ ] **[agent2]** **R-PEOPLE-X4 People four times taller, and the opening glide to them.** `home/walkers.rs`, `camera.rs`, `data/home/table.ron`. S-M. Owner 2026-12-18 14:03, after the scale numbers (a person 1.7 m, doors 10 to 14 m, a drawn storey about 13 to 17 m): "ok lets make people taller x4". Adults spread over 1.7 to 3.0 m (owner 14:05 "also various heights - 1.7 to 3m current scale"), children in ratio; one `people_scale` in data multiplies adults, children, dogs and hall crews, and their speed and stride; the city keeps its size. Owner 14:01 "a - start normal and then zoom in": the game opens at the 970 m overview, then glides by itself to about 200 m over Compass Plaza at Dawn; any input cancels, Reduce Motion skips, on in every start; walks that need the old opening frames pass `--no-opening-glide` (owner rule 14:47). Brief `briefs/home-opening-glide.md`.
- [ ] **[agent2]** **R-PEOPLE-COST Measure the animated people's cost again when the city lands.** `home/walkers.rs`. `pwq speed -- frames` (`tools/speed/frames.sh`), only on the owner's word → frame and GPU time with the 200 street people and 24 hall crews against cones. Owner 2026-12-18 08:39: "drop measurment" now, measure when the city lands. S.
- [ ] **[agent2]** **R-FIRST-HIT Switch city step 5's pick to gt_select::first_hit at the next template PIN bump.** `home/pick.rs` `solid_under`. S. The template gains `gt_select::first_hit` and `gt_select::ray_enters_box` (template branch task/gt-select-first-hit, commit 2703299f; run gt-select-first-hit). At the next gt_* PIN bump, which Agent 3's news Task 5 plans, `solid_under` and `slabs_without_nan` become one call to `first_hit`, and the game's NaN guard goes away. Done when the game has no ray-box code of its own.
- [ ] **[agent2]** **R121 Bind lit windows.** `home/town.rs`. `pwq test` → night and day changes. M17 T8 · 1 Home HUD. M.
- [ ] **[agent2]** **R122 Route walkers.** `home/walkers.rs`. `pwq test` → 200 street and 24 hall walkers. M17 T9 · 1 Home HUD. M. Use Home layout and the specified faction colours. Compare against shared faction data already present and defer any check requiring unfinished M8 text or match wiring.
- [ ] **[agent2]** **R123 Bind event cards and props.** `home/event_cards.rs`, `home/town.rs`. `pwq test` → Echo and choices. M17 T10 · 1 Home HUD. M. The first half, the event cards and the Echo line in `home/event_cards.rs`, ran first as `r123-event-cards` and landed in `a95c11e`. The second half, the props in `home/town.rs`, waits for the new Rock City.
- [ ] **[agent2]** **R124 Accept town life.** `pwq.json`. `pwq verify` → home-night-50, home-night-60 and home-night-fever. M17 T11 · 1 Home HUD. L. Serial, population proof needs: M020.
- [ ] **[agent2]** **R-LIFE Give Rock City households destinations.** `home/crowd.rs`, `home/walkers.rs`. [LIFE-04, LIFE-06](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-16-3d-backlog.md) · M17. L. Start from R122 with stand-ins. Walk, greet, play and visit buildings together. Test household and dog continuity, 224 resident slots, phases, pause and away crews. Film entering, waiting inside and leaving both buildings after M-DOORS.

### Save and load games (owner, 2026-12-17) · [plan](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/briefs/save-load-design.md)

- [ ] **[agent2]** **R-SAVE-1 Save, load and delete a Month in the running game.** On `gt_save` slots and the `gt_settings` `Dialog`: two rows in Pause, a Save and a Load window, six slots and the autosave. `home/saved_games.rs`, `home/driver.rs`, `home/mod.rs`, `pause.rs`. `pwq test` and pictures for the owner. M. needs: R-SAVE-0.
- [ ] **[agent2]** **R-SAVE-2 Playtest save and load with real clicks.** `tools/walk_home_saves.sh`, `pwq.json`. `pwq verify` → save, change, load, delete and reload at 720x400, 1280x720 and 3200x1800. S. needs: R-SAVE-1.

### [M18](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m18-aims-story-sound.md) · 7 Summary

- [ ] **[agent2]** **R128 Run scripted Months with deterministic Home report fixtures.** `af_headless/tests/month.rs`. `pwq test` → six-run matrix and remedy. M18 T4 · 7 Summary. L.
- [ ] **[agent2]** **R130 Bind start and speaker cards.** `home/cards.rs`. `pwq test` → start dismissal. M18 T6 · 1 Home HUD. M.
- [ ] **[agent2]** **R131 Wire summary actions and measures.** `home/cards.rs`, `home/driver.rs`. `pwq test` → both buttons and output. M18 T7 · 7 Summary. M.
- [ ] **[agent2]** **R133 Prove start and both endings.** `pwq.json`. `pwq verify` → home-start and both Home endings via fixture-backed home-close-win and home-close-loss. M18 T9 · 7 Summary. M. Listen for the sound bed to continue through Home and research under the dawn pulse and bell.
- [ ] **[agent2]** **R134 Ship Month playtest pack.** `playtest/home-README.md`, `playtest/home-sheet.md`. `pwq test` → home_pack. M18 T10 · 7 Summary. M. Ship the Home instructions, fixture walks and measurement workflow. Keep the full live Month instructions and playtest obligations tracked as deferred battle scope.
- [ ] **[agent2]** **R135 Record Home human acceptance.** `playtest/home-sheet.md`. `pwq verify` → home-close-win and loss against signed checklist. M18 T11 · 7 Summary. M. Serial, person checks. Review Home cards, named speakers, both summary states, controls and Home sound. Record fixture coverage as such and keep the live verdicts open. This Home review is the R147 prerequisite.

**M18 deferred battle scope.** Once live match returns work, collect real full-Month playtests and measures including five new testers for T9 and the learning test, T10 coverage from real Months, and the human T11 and T14 verdicts. Retain the planned full-Month listening at 1× and 3×, both battle crossfades, battle bed isolation and live return, and any replay transition proof that requires real battle. Fixture walks can prove Home behavior and the measures format only.

## Low priority

### Garden beds planted in portions, what stays open (agent4, 28/12/2026)

Found by the two reviews of `task/bed-in-portions`; not seen in the game.

- [ ] **[agent4]** **The whole new garden is shown in one picture.** `home/art/gardens/swap.rs:1079`, `:1192`. M. The player may
  see one short stop when it appears after a change of the Gardens row or when the fine plants arrive. Wanted, only if so:
  hand over cell by cell, which gives up "the whole garden at once" and so needs the owner's word. Waits for: the owner's
  playtest of the steps for garden beds in portions.
- [ ] **[agent4]** **A changed camera look, for example antialiasing, hides the old garden until the new one is planted.**
  `home/art/gardens/warming.rs:419`. S. In the seconds of a takeover the player sees the city without gardens. Wanted: the
  outgoing bed shows again once the pipelines are warm. Waits for: the owner's playtest of the same steps.
- [ ] **[agent4]** **Birds on garden plants fall silent while a new bed is planted.** `home/nature/mod.rs:190`. S. Wanted: keep
  the old perches until the new bed shows. Waits for: the second item, which needs the same signal.
- [ ] **[agent4]** **The recorded sun counts the plants of a bed that is being removed.** `home/art/sun_record.rs:287`. S. After
  a refusal of the gardens the recorded shadows may start to load and be dropped again; the player sees nothing. Wanted:
  count only the plants of a standing bed. Waits for: the next change in that file.

### Plain green ground in gardens and lawns, close up (agent2, 23/12/2026)

- [ ] **[agent2]** **The ground under the garden plants is one plain green with a hard edge, no blade and no soil; close up it looks drawn.** Seen in the flower bed beside the Weigh House at 20 m and in the two beds beside the great stairs at 40 m. Give it real turf and soil (from the Roadside set, in the city archive, no LFS), after the speed work.

### Home look defects found in walks and reviews (agent2, 2026-12-15)

- [ ] **[agent2]** **R-LOOK-10 Plain summary shows comma text and no title.** `home/cards.rs`. The measures read as “Hearth, 55, 57” where MOCK SummaryCard shows a three-row table, and the card has no title. M18 (R131) replaces the card; check it then. home-free-use shots, verify f7f2fefc, main 80b00b7.
- [ ] **Choose a richer view for the garden walk's East Exchange stop.** `tools/walk_home_gardens.sh`. S. Since the near cypress ends at 35 m, one near plant (bed-994) is left to judge there.
- [ ] **The first-card walk does not check the card that waits for dawn.** `tools/walk_home_news.sh`. S. `check_tree_wall_shots` could prove half of it.
- [ ] **See whether banners and pond should share one small helper for their moving clock.** `home/art/banners.rs`, `home/art/pond_water.rs`. S. For their moving cloth and water clock; look whether it is worth it.
- [ ] **[agent3]** **R-LOOK-18 Unfanned Table labels sit under HUD rows.** `widgets.rs` `place_plain_labels`. The shelf, hall-job, Vault card and prop labels keep the old rule: they avoid only `WorldAnchorExclusion`, not `KeepLabelsOff`, so in live Home the "Garden shelf" chip stands about 12 px under the "Science news from the web: On" row (`NewsSlot`). Expected: they keep off the HUD like the fanned city names, or join the fan. Seen in walk 58 `labels-opening`, verify 473c0eeb, `integration-label-fan` 75f30c9; the same at base 4410246, where the row had no exclusion at all. Found in the city-label-fan playtest, 2026-12-21.
- [ ] **[agent2]** **The film camera says when the screen shows nothing.** `capture.rs`. S. With the screen asleep and vsync on, frames come at about one a second and `--capture` waits for minutes. Wanted: it says “the screen shows nothing” and ends. Proven 22/12/2026: `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/clouds-before-after/covered-133957/result.txt`. See also “The film camera's warm-up has no time limit and logs nothing” in `todo-issues.md`. `pwq test` → frames a second apart end the film with that message.

- [ ] **[agent2]** **Film a hanging ivy in the wind on the sheltered east rim.** Once new ivy hangs there: the wind that blows into the rock is proven by tests only. Script `/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/ultra-stills/wind.sh`.

### [M19](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m19-cut0-contact-sheet.md) · 9 Token sheet · independent after hash

- [ ] **[agent3]** **R146 Judge 64 px recognition.** `playtest/tally-sheet.md`, `playtest/tally-sheet-results.md`. The code half landed in `3333268`. The owner and two others judge blind under the protocol and complete the results record. If the owner misreads any cell's kind or misses the repeated casting, change the token before M21 unless the owner records a reason to override. M19 T11 · 9 Token sheet. M. Serial, block M21 on failure.

### [M20](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m20-cut1-braid-bench.md) · 8 Braid bench

- [ ] **[agent2]** **R147 Seed Braid types and ledger.** `af_cards/braid/mod.rs`, `af_home/ledger.rs`. `pwq test` → layout replay. M20 T1 · 8 Braid bench. L. Serial, needs: R104, R135.
- [ ] **[agent2]** **R148 Harvest Engineering shortlist.** `tables/`, `harvest.py`. `python3 -m unittest discover -s tests -v` → Engineering tags and shortlist. M20 T2 · 8 Braid bench. M.
- [ ] **[agent2]** **R149 Approve four Engineering cards.** `cards-src/`, `packs/slice/`. `pwq test` → pack version 0.2.0 and receipts. M20 T3 · 8 Braid bench. L.
- [ ] **[agent2]** **R150 Load Braid tables.** `af_cards/braid/tables.rs`. `pwq test` → braid_v1.ron validation. M20 T4 · 8 Braid bench. M.
- [ ] **[agent2]** **R154 Name Braids and readings.** `af_cards/braid/name.rs`. `pwq test` → sentence and readings. M20 T8 · 8 Braid bench. M.
- [ ] **[agent2]** **R155 Record Braid golden cases.** `af_cards/tests/braid_golden.rs`. `pwq test` → af-headless braids in band. M20 T9 · 8 Braid bench. M.
- [ ] **[agent2]** **R156 Offer three questions.** `af_home/question.rs`. `pwq test` → Engineering option. M20 T10 · 2 Tree wall. M.
- [ ] **[agent2]** **R157 Run Braid job.** `af_home/braid_job.rs`. `pwq test` → parent proof and completion. M20 T11 · 8 Braid bench. M.
- [ ] **[agent2]** **R158 Bind bench and readings.** `home/bench.rs`. `pwq test` → preview and commit. M20 T12 · 8 Braid bench. M.
- [ ] **[agent2]** **R159 Expose Library shelf and receipt.** `home/library.rs`. `pwq test` → sealed and Engineering lines. M20 T13 · 5 Library. M.
- [ ] **[agent2]** **R160 Deliver proved PLA and ENG Braid.** `pwq.json`. `pwq verify` → home-braid-bench, home-braid-trial and home-braid-library receipt. M20 T14 · 8 Braid bench. L. Serial, milestone proof.

### [M21](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m21-cut2-tallies-stl.md) · 10 Tally inspect

- [ ] **[agent3]** **R161 Persist tally keys and proved day.** `af_home/sim.rs`. `pwq test` → save round trip. M21 T1 · 10 Tally inspect. M. Serial, needs: R146, R160.
- [ ] **[agent3]** **R162 Load mesh settings and stl_io.** `af_tally/data.rs`, `data/tally/step_a_v1.ron`. `pwq test` → invalid settings refused. M21 T2 · 10 Tally inspect. M.
- [ ] **[agent3]** **R163 Add slice tag glyphs.** `data/tally/glyphs_v1.ron`. `pwq test` → all tags resolve. M21 T3 · 10 Tally inspect. M.
- [ ] **[agent3]** **R164 Strike sized relief.** `af_tally/step_a.rs`. `pwq test` → drops and glyph placement. M21 T4 · 10 Tally inspect. M.
- [ ] **[agent3]** **R165 Pin Cut 2 mesh cases.** `af_tally/tests/fixtures/meshes_v1.hashes`. `pwq test` → golden cases. M21 T5 · 10 Tally inspect. M.
- [ ] **[agent3]** **R166 Build export mesh.** `af_tally/mesh.rs`. `pwq test` → closed base and chamfer. M21 T6a · 10 Tally inspect. L.
- [ ] **[agent3]** **R167 Build screen mesh.** `af_tally/mesh.rs`. `pwq test` → normals, UVs and side band. M21 T6b · 10 Tally inspect. M.
- [ ] **[agent3]** **R168 Bake normals and occlusion.** `af_tally/bake.rs`. `pwq test` → bake fixtures. M21 T7 · 10 Tally inspect. M.
- [ ] **[agent3]** **R169 Write STL keepsakes.** `af_tally/stl.rs`. `pwq test` → six checks and check/cast CLI. M21 T8 · 10 Tally inspect. L.
- [ ] **[agent3]** **R170 Persist profile keys and flags.** `home/profile.rs`, `args.rs`. `pwq test` → new save identity. M21 T9 · 10 Tally inspect. M.
- [ ] **[agent3]** **R171 Build card and Braid tallies off thread.** `home/tally_cards.rs`. `pwq test` → subject and stale result handling. M21 T10 · 10 Tally inspect. M.
- [ ] **[agent3]** **R172 Control inspect scene and materials.** `home/tally_view.rs`. `pwq test` → camera and material bindings. M21 T11a · 10 Tally inspect. M.
- [ ] **[agent3]** **R173 Select Library shelf subjects.** `home/library.rs`. `pwq test` → selected row opens correct tally. M21 T11b · 5 Library. M.
- [ ] **[agent3]** **R174 Connect Cast a keepsake.** `home/tally_view.rs`. `pwq test` → file name and failure notice. M21 T12 · 10 Tally inspect. M.
- [ ] **[agent3]** **R175 Accept printed and on-screen tokens.** `playtest/tally-cut2.md`, `pwq.json`. `pwq verify` → home-tally with timings, reading and print records. M21 T13 · 10 Tally inspect. L. Serial, physical proof.

## Merge train

Use Home-only closing walks in order M9 → M10 → M11 → M12 → M13 → M14 → M16 → M22 → M17 → M18. Retain the `m9-home-skeleton` branch, previous walks and deterministic report evidence. M15 content and M19 geometry can advance independently on landed card and hash interfaces. Use the header’s pack for replay, including M18 fixtures and close walks on the test pack until R104. Serialize R104 with any layout or staged-save rewrite. M20 waits for the shipped switch and Home review. Pause M21 if the 64 px test fails. Each tagged lead verifies and delivers their own scope.

# Line M: Mock implementation

**[agent3]** owns widgets, fonts, icons, UI sounds, ambience and visual comparisons. [agent2] owns Home behaviour, picking and semantic state. [agent3] owns Table framing, kit, placements, loading, dressed layers and acceptance. [agent3] alone assembles art registration and placement data. [agent4] owns battle HUD migration and soldiers.

Prioritize visible Rock City increments from ordinary startup and live styling for Home and the interactive Science Bench. Use the current art, scene and widget hooks. Keep the actual Home targets and final comparisons as dependencies where the named proof needs them.

For each board, retain the named walk screenshot beside the matching [canvas source](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/mockups/2026-12-11-research-screens/project/canvas.json) at the same viewport. Compare type, spacing, focus, contrast and clipping, record differences and repeat at 1280×720. Use staged states for shots missing from a walk. M022–M032 check live integration and report theme or asset fixes. Proposed visual filenames below are for integration checks only. Reuse U004–U013 for layout and U014 for state samples. B and R keep their call sites.

## High priority

### [Elevation](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-template-ui-elevation.md) · 11 Elevation · apply hooks in Aetherfall · existing style and motion constraints

- [ ] **[agent3]** **[task/m005-audit]** (partial, skeleton shaped-font evidence) **M005 Match heading, body, medium and mono roles using installed fonts.** `assets/fonts/`, `ui_theme.rs`. `pwq verify` → four roles displayed with correct glyphs and weights and no fallback using the existing UI from ordinary startup. Retain the skeleton proof already collected. Compare the final reference fonts during U001's Board 11 render. Elevation T2 fonts · 11 Elevation. M. Claimed on `task/m005-fonts`, pending proof.
### [M11](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m11-board-hud.md) · 1 Home HUD

- [ ] **[agent4]** **M011 Move battle HUD call sites to widgets via B.** `hud.rs`, `panels.rs`, `strip_ui.rs`. `pwq verify` → full HUD before/after screenshots and baseline parity. M11 T1 HUD · 1 Home HUD. M. needs: B116. R047 uses the widgets already present.

## Medium priority

### [M9A](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-12-home-table-art.md) · 1 Home HUD · M9 grey roots remain under R

- [ ] **[agent3]** **M012 Frame the opening against the painting.** `home/art/`, `pwq.json`. `pwq verify` → ordinary Rock City startup and home-table-art projection baseline. Start from the available grey Table. Retain the Home skeleton comparison as its scene becomes available. M9A T1 · 1 Home HUD. M.
- [ ] **[agent3]** **M013 Resolve app-only placements.** `home/art/layout.rs`, `data/home/table_art.ron`. `pwq test` → invalid roots rejected and hashes unchanged. M9A T2 · 1 Home HUD. M. needs: M012.
- [ ] **[agent3]** **[task/m014-budget]** (partial, offline Table kit triangle budget audit) **[task/m014-kit]** **M014 Build stone and brass kit with medium and low LODs.** `assets/models/table/`. `pwq verify` → home-table-art asset and texture audit. M9A T3 kit · 1 Home HUD. L. Private kit first, no unapproved credits. Handmade kit source landed in `d607a7c`. Partial claim on `task/m014-audit` for offline module and LOD coverage, GLB references, shared KTX2 texture presence and detection of unhydrated LFS pointers. The hydrated pilot and complete kit still need load, texture and LOD review in the app.
- [ ] **[agent3]** **M015 Load hydrated kit safely.** `home/art/assets.rs`. `pwq test` → missing assets and LFS pointers fall back. M9A T3 loader · 1 Home HUD. M. needs: M013, M014 for hydrated acceptance. Exercise missing assets and pointer fallback separately.
- [ ] **[agent3]** **M016 Assemble cliff, plaza, armillary and machinery.** `home/art/city.rs`, `data/home/table_art.ron`. `pwq verify` → home-table-art and pick parity on grey and dressed roots. M9A T4 · 1 Home HUD. L. needs: R023, M015. Keep R027's live Bench drop and plot checks for final dressed Table parity in M020.
- [ ] **[agent3]** **[task/preview-sky]** (partial, F6 toggle for ordinary Rock City launch delivered in `173c5f1`) **M017 Paint distant islands and layer the cloud sea.** `home/art/sky.rs`, `assets/shaders/table_clouds.wgsl`. `pwq verify` → home-table-art parallax at both zooms. M9A T5 · 1 Home HUD. L. Sky and shader source landed in `b7793ab`. Partial claim on `task/m017-skyproof` for wiring tests of camera cleanup, F9 re-entry without duplicate layers and Reduce Motion. Dressed Table activation waits on art dependencies. The dressed Table sky, fog and parallax still need visual proof. Use ordinary startup and Home entry/exit for new sky evidence. Further F9 transition proof is deferred.
- [ ] **[agent3]** **[task/m018-preview]** (partial, optional F4 Dawn/Night/Original light sample in ordinary Rock City) **[task/m018-walk]** (partial, F4 markers and captures in the ordinary startup walk, including the F9 round trip) **M018 Light stone, glass and windows from R’s clock.** `home/art/glow.rs`. `pwq verify` → home-table-art dawn and night. M9A T6 · 1 Home HUD. M. Partial claim on `task/m019-proof` for test wiring from candidate `a1419e1`. Live lighting on the dressed Table at dawn and night remains open. Further restoration of the battle baseline is deferred.
- [ ] **[agent3]** **M019 Animate steam, banners and machinery.** `home/art/motion.rs`, `assets/shaders/table_banner.wgsl`. `pwq verify` → home-table-art pause and motion traces. M9A T7 · 1 Home HUD. M. Partial claim on `task/m019-proof` for motion test wiring and the banner shader from candidate `a1419e1`. Keep Rock City preview behavior. Live pause, Reduce Motion and rendered banner, steam and machinery evidence remain open. Keep the Match particle-isolation proof deferred with battle transitions.
- [ ] **[agent3]** **M020 Accept dressed Table against Main.dc.html and the-table.webp.** `home/art/mod.rs`, `pwq.json`. `pwq verify` → home-table-art and home-board, compare HUD and pick clearance. M9A T8 · 1 Home HUD. L. Serial, needs: R027, R051, R090, M016, M017, M018, M019. Use Home-only interactions, art on/off parity and Home replay. Keep the battle transition, restoration and transition performance checks open for resumed battle work.
- [ ] **[agent3]** **M021 Verify the populated city.** `home/art/mod.rs`. `pwq verify` → home-night-fever, 224 walkers and lit window parity. M9A T8 population · 1 Home HUD. M. needs: R124.
- [ ] **[agent3]** **M-PEOPLE Model, rig and animate adults, children and dogs.** Private studies, then shared Home actor assets and renderer. [LIFE-01–03, LIFE-07](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-16-3d-backlog.md) · M9A. L. Verify exported rigs, idle, walk, play, greetings, steps, ground contact and distance tiers. Bind to R-LIFE activities once available.
- [ ] **[agent3]** **M-DOORS Open the Weigh House and a Bench hall to pedestrians.** `home/art/city.rs`, Table modules. [LIFE-05](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-16-3d-backlog.md) · M9A. M. Supply approach, sill and inside anchors to R-LIFE. Check the recessed openings, clearance, occlusion and picks at both detail levels.
- [ ] **[agent3]** **M-MINIATURE Give the populated city a tilt-shift look.** Home camera and effects. [LIFE-08–09](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-16-3d-backlog.md) · M9A. L. Prototype focus independently. Compare on/off, startup and live street life at dawn, Commons and evening, 200–2,400 m, sharp UI and frame budget. Final proof needs M021, M-PEOPLE and the R-LIFE visits.

### [M11](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m11-board-hud.md) · 1 Home HUD

- [ ] **[agent3]** **M022 Match day 22 HUD, R supplies balances and Watch actions.** `home/visuals/main.rs`. `pwq verify` → home-board screenshot vs Main.dc.html. M11 T8–11 · 1 Home HUD. M. needs: R051.

### [M10](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m10-ledger-benches-shelf.md) · 2 Tree wall

- [ ] **[agent3]** **M023 Match tree tiles and drop targets, R owns assignment.** `home/visuals/tree_wall.rs`. `pwq verify` → home-long-count screenshot vs TreeWall.dc.html. M10 T11 · 2 Tree wall. M. needs: R027.

### [M16](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m16-ask-a-question.md) · 4 Trial

- [ ] **[agent3]** **M026 Match lead pair and pills, R owns draw and pick.** `home/visuals/trial_leads.rs`. `pwq verify` → home-question-reload screenshot vs TrialLeads.dc.html. M16 T11 · 4 Trial. M. needs: R103.

### [M16](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m16-ask-a-question.md) · 5 Library

- [ ] **[agent3]** **M027 Match real card and citation, R owns records and links.** `home/visuals/library.rs`. `pwq verify` → home-question-reload screenshot vs Library.dc.html. M16 T12 · 5 Library. M. needs: R103.

### [M22](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m22-news-digest.md) · 2 Tree wall

- [ ] **[agent3]** **M028 Match digest and source switch, R owns feeds and persistence.** `home/visuals/tree_wall.rs`. `pwq verify` → home-news-europe screenshot vs TreeWall.dc.html. M22 T8 · 2 Tree wall. M. needs: R113.

## Low priority

### [M18](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m18-aims-story-sound.md) · 7 Summary

- [ ] **[agent3]** **M029 Match day 46 outcomes, R owns scores and restart.** `home/visuals/summary_card.rs`. `pwq verify` → home-close-win and home-close-loss screenshot vs SummaryCard.dc.html. M18 T7 · 7 Summary. M. needs: R133.

### Sun shadows, follow-ups (agent3, 2026-12-22)

- [ ] **[agent3]** **Read what the sun shadows cost in memory.** S. By the sum, not measured, at 4096 texels (Auto, High, Extended): On takes 256 MiB and Off 64 MiB, because Bevy keeps one layer with shadows off, so On against Off is 192 MiB more. Off itself grows from 16 MiB (2048 texels before) to 64 MiB, and Rock City and golden light from 32 to 128 MiB. `pwq verify` → live Home at 2560x1440, the `graphics memory` log line with the row On against Off, within the 14 GB line. No speed measurement until the owner asks for one.

### Settings look moves into the template (agent3, 2026-12-17)

- [ ] **[agent3]** **Move the whole-row height, the sign for more, the centred rows and the fixed top edge of Settings into `gt_settings`.** Then take the new template revision and delete `ui_theme/whole_rows.rs`. S. needs: the owner's yes to the look of `ui-settings-spacing`, and that branch in main.

### Home at 720x400 after mock 11 gap batch B (agent3, 2026-12-18) · next: batch B2, the compact-mode rule

Found by review 4 of `task/ui-gap-batch-b` `54e6a21f` (/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/launch-ui-gap-batch-b-attempt1-144407-gj9auv0b/result.md). All four are 720x400 only; 1280x720 was found clean. DF-orc-1 decided (2a5b8f20) to deliver batch B for 1280x720 and fix these in batch B2: below 560 logical px of height one large Home window at a time, the HUD rows under it hidden, notices drawn over it, the News row below the purse strip, and compact tests that assert a usable body.

- [ ] **[agent3]** **Tender and Bench bodies collapse with a two-row tray and the hint.** `home/hud.rs` 1508–1524, `home/cards.rs` 1773–1843. S. The bottom reservation leaves Tender 182 px, less than its fixed header, footer and insets need, so its scrolling body gets 0 px and the seals cannot be reached; Bench keeps about 22 px. Steps: 720x400, day with two tray rows and the hint, open Tender. Done when the body keeps at least 44 px and its actions are reachable.
- [ ] **[agent3]** **A refusal notice takes the tree wall below its 160 px viewport.** `home/hud.rs` 1398–1418, `home/tree_wall.rs` 523–548. S. A refusal adds about 37 px to the bottom reservation, leaving about 146 px, and the last row cannot be reached until the notice goes. Done when the viewport stays at least 160 px with a notice shown.
- [ ] **[agent3]** **The News row covers the compact purse controls.** `home/news_panel.rs` 575–627, `home/hud.rs` 537–545. S. The News button and switch (x 126–594, y 53–97) overlap the purse strip (x 248–348, y 26–70) and take its clicks; closing the tree wall brings the overlap back. Done when no HUD control rect intersects another at 720x400.
- [ ] **[agent3]** **Compact combined tests accept an unusable body.** `home/ui_toggle/windows.rs` 1547–1593. S. `check_footer` checks the frame and footer but not the visible body, so the Tender collapse passes. Done when every compact combination asserts a visible body of at least 44 px and reachable actions.
- [ ] **[agent3]** **Low priority: one rule for "this window has a title".** `home/ui_toggle/windows.rs` 253–290 and 558–560. S. Since fix 6 (`fb00c14`) `give_new_windows_their_buttons` skips a header with no `Text` using its own query, which repeats `WindowTitles::title_of`; if the two drift, a window can keep Hide with no tray chip to bring it back. Its doc comment does not name the skip, and the choice is made once on `Added<WindowHeader>`, so a title that arrived a frame later would leave the window without buttons for good (no window does that today). Done when the system asks `WindowTitles` and the comment says so. Review 5, /home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/launch-ui-gap-batch-b-attempt1-162738-a2pu3oqd/review.md, findings 1 and 2.
- [ ] **[agent3]** **Low priority: the empty-window gap check is one-sided.** `widgets.rs` 1387–1400, `content_end`. S. It asserts the header row is at least 44 px but not at most, so a too-large title margin widens the visible gap between the title and the buttons and still passes. Done when a single-line title row is asserted at exactly 44 px. Review 5 finding 3.

### Shared window placement · no owner lane yet

- [ ] **[agent3]** **Low priority: smallest window size 720x400.** Window setup of the app. S. The game has no smallest window size, and in a lower window the lower part of a Settings page is cut off. Wanted: the window cannot be made smaller than 720x400. First look whether `gt_settings` should own it. Decided by DF-orc-1 on 2026-12-17 in place of scrolling for such windows.
- [ ] **[agent3]** **Low priority: one place that knows the template's Settings rows.** `ui_theme/template_surfaces.rs`. S. `fit_rows`, `control_spacing` and two more functions each read the nodes of `gt_settings` by their position, so a third control in a key row would silently count as a value row. Wanted: one helper that recognises a row, or better, height and centring move into `gt_settings`. Optional finding of the review of `e7b0d975`.
- [ ] **[agent3]** **Low priority: the arrow and the soft edge for more text below go into the template.** `ui_theme/whole_rows.rs`. S. Settings, the tree wall and the Library show the same small arrow while something lies below. `bottom_fade`, `show_fade`, `cut_ink_at_fade` and `more_below` name nothing of Aetherfall but two theme colours, so `rust-game-template` can hold them for every game. Done when the game takes them from the template and all three windows look the same as before.
- [ ] **[agent3]** **Low priority: scroll Home windows with the keyboard.** Home UI. S. Long Home windows can only be scrolled with the wheel. Wanted: handle Page Up, Page Down, Home and End in one shared place for the topmost window, including cards, the tree wall, the Library and news.
- [ ] **[agent3]** **Low priority: no half letters at the upper edge of a scrolled window.** `ui_theme/whole_rows.rs`. S. `cut_ink_at_fade` keeps the last line above the lower edge whole. At the upper edge a line scrolls out under the header, so its lowest pixels can stay in view. Seen at 720x400 over "Press a tag" at the end of the tree wall (pictures 0d920795). Scrolling works and nothing is lost. Done when no partly hidden line shows ink at the upper edge.
- [ ] **[no lane yet]** **M036 Keep a moved or minimised Home window whole on the first frame after a resize.** `keep_moved_windows_in_place` (`widgets.rs` 496–540 at `d402a437`) keeps the header on the screen with the sizes of the previous frame’s layout. When the game window gets smaller and the header wraps onto a second line, it uses the old header height, so the header can stand up to about 9 px below the screen for one frame. The next frame corrects it. Found from the code by the review of `ui-news-window` `d402a437` (2026-12-17), not seen in a run. Steps: minimise the news window at 1280×720, then resize straight to 720×400. Cure: place after the layout, or a second layout pass, for all windows. `pwq test` → `add_widgets` installed and a minimised window. S.

### [M19](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m19-cut0-contact-sheet.md) · 9 Token sheet

- [ ] **[agent3]** **M030 Compare sheet labels and spacing to TokenSheet.dc.html, R owns rasters and quiz.** `af_tally/sheet.rs`. Generate the sheet from the queued integration binary and compare the retained PNG to board 9. M19 T10 · 9 Token sheet. M.

### [M20](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m20-cut1-braid-bench.md) · 8 Braid bench

- [ ] **[agent3]** **M031 Match sockets and receipt, R owns links and reads.** `home/visuals/braid_bench.rs`. `pwq verify` → home-braid-bench screenshot vs BraidBench.dc.html. M20 T12–13 · 8 Braid bench. M. needs: R160.

### [M21](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-11-home-slice-m21-cut2-tallies-stl.md) · 10 Tally inspect

- [ ] **[agent3]** **M032 Match material, light and Cast controls, R owns geometry and export.** `home/visuals/tally_inspect.rs`. `pwq verify` → home-tally screenshot vs TallyInspect.dc.html. M21 T11a–12 · 10 Tally inspect. M. needs: R175.

## Merge train

Wave 1 adopted the published elevation PIN `112e8e25204a1786341deaf32278cd8e63552b0f` and landed theme hooks, feedback, ambience and widgets. Gate and verify each remaining ready batch independently. Use the existing widgets in R’s M11 bindings. Leave battle HUD migration to [agent4]. Capture a home-table-art walk before and after each visible increment. Start scene work from ordinary Rock City now, integrate against Home M14 before M17 and take the population receipt with M17. Land board comparisons as R stages each screen. Each batch needs retained screenshot pairs and the named walks, with the CPU sheet comparison for board 9. [/home/bemcho/Projects/agentic/superpowers-docs/rust-game-template/reviews/2026-12-12-template-ui-elevation-factory/PUBLISHED.md](/home/bemcho/Projects/agentic/superpowers-docs/rust-game-template/reviews/2026-12-12-template-ui-elevation-factory/PUBLISHED.md)

In the normal hand run, compare Apply and Back at rest, hover and hold against boards 11 and 1. Check 120 ms control motion, 180 ms dialog rise and 240 ms notice slide. Apply Reduce Motion, reopen Settings and restart to check persistence and instant end states. Listen for one entry tick, suppressed rapid repeats and one confirm. [/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/elevation.md](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/elevation.md)

- [ ] **Nature sounds** · Listen in live Home and Rock City at dawn, noon and night, by the canal, a pond and the falls. Check the Nature slider, pause fade, credits and return from battle. The owner judges the mix after integration.

Retain listening evidence for the 300 s `undertow-bass.ogg` battle loop and the random crossfades between the five home loops (`long-orbit-1.ogg` to `-4.ogg` and `piano-rain.ogg`), independent Ambience and master gain, Settings continuity, rapid resume, Results and Menu, and `--no-sound`. Repeat continuity through Home and research with R132 using ordinary startup and Home. Further battle loop, Results return and crossfade evidence are deferred. [/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/ambience.md](/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/ambience.md)

# Line U: Elevated UI 1:1 with the mocks

**[agent3]** Owns `mock_ui/` including `views.rs`, example data, screen composition and visual proof. [R](#line-r-rd-workbench) supplies live data and actions. [M](#line-m-mock-implementation) owns the PIN, UiTheme, Raised, Motion, fonts, icons, ambience, Table art and all nine primitives in `widgets.rs`. [B](#line-b-battles) owns battle screens and navigation.

### [UI fidelity plan](/home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-12-ui-mock-fidelity.md) · U numbers match task numbers

Each board check below runs in `pwq verify` on integration. Require `UI PASS board=N state=default` and every listed variant, a retained diff, exact copy, numbers, CSS tokens and font roles, weights and sizes. Compare every panel, row and control at 1600×900. The plan defines the per-region pixel test and exact state names.

## High priority

- [ ] **[agent3]** **[task/u019-settings]** (partial, isolated Settings capture after ordinary Cargo startup before display edits) **U019 Reproduce and inspect the Settings resolution resize and restart.** `tools/verify_resize.sh`, `pwq.json`. From ordinary startup, `pwq verify` changes Windowed 1280×720 to 1920×1080 through Settings keyboard controls, applies and keeps it, resumes, then cold launches again with the saved settings. Retain resize and restart screenshots; assert the saved mode and size plus client-window PNG dimensions for both walks. Inspect for inset content. DF verify `a4881a3e` on X11 and isolated KWin walk `dc3e6228` restored 1920×1080; no inset was seen in the X11 screenshots. After plain Cargo startup, the user reports Settings shows 1280×720 again although the saved file is 1920×1080, with inset content after Apply. Visible resolution text, inset inspection and confirmation on the real user desktop remain open. M8 Settings and navigation · [M8 plan](</home/bemcho/Projects/agentic/superpowers-docs/aetherfall/plans/2026-12-10-first-playable-m8-interface-playtest.md>). S.
- [ ] **[agent3]** **[task/u001-render]** **U001 Render the eleven references.** Mock root `tools/render_boards.py`. `python3 tools/render_boards.py --all --check` → two identical sets, real paintings, fonts and tally PNGs. UI T1. L. needs: M005 for final render.
- [ ] **[agent3]** **U003 Add --mock-board N and the capture walk.** `args.rs`, `lib.rs`, `main.rs`, `mock_ui/{mod,views}.rs`, `tools/walk_mock_ui.py`, `pwq.json`. Reuse boot `117a17f`, asset settling `d7ff4ff` and variant capture `0a2a7b1`. `pwq test` → mock_boot_without_match, `pwq verify` → mock-1 ready and F12 with U004. UI T3. L. needs: U001.
- [ ] **[agent3]** **U004 Board 1 · Home HUD.** `mock_ui/main.rs`, `mock_ui/views.rs`. `pwq verify` → mock-1 vs Main.dc.html, day 22, Aether 483, +18 a day, both 6/10 rings (±1 px, ≤1% above 12/255 per region). UI T4 · see R046–R051, M022. L. needs: U003, M005.
- [ ] **[agent3]** **U005 Board 2 · Tree wall.** `mock_ui/tree_wall.rs`, `mock_ui/views.rs`. `pwq verify` → mock-2 vs TreeWall.dc.html, day 1, Aether 400, The Count held (±1 px, ≤1% above 12/255 per region). UI T5 · see R025, R112, M023, M028. L. needs: U003, M005.
- [ ] **[agent3]** **U006 Board 3 · Tender at the Vault.** `mock_ui/tender_card.rs`, `mock_ui/views.rs`. `pwq verify` → mock-3 vs TenderCard.dc.html, day 10 dusk, Aether 410, PLA-2c Long Count (±1 px, ≤1% above 12/255 per region). UI T6 · see R060, M024. M. needs: U003, M005.
- [ ] **[agent3]** **U015 Accept batch A · boards 1–3.** `tools/walk_mock_ui.py`, `target/playtest/walk-mock-*/`. `pwq verify` → boards 1–3 and variants all PASS, inspect diffs and playtest. UI T15. M. needs: U004, U005, U006.

## Medium priority

- [ ] **[agent3]** **U007 Board 4 · Trial leads.** `mock_ui/trial_leads.rs`, `mock_ui/views.rs`. `pwq verify` → mock-4 vs TrialLeads.dc.html, day 20 dusk, Aether 465, Bench 1 day 5 of 10 (±1 px, ≤1% above 12/255 per region). UI T7 · see R101, M026. M. needs: U003, M005.
- [ ] **[agent3]** **U008 Board 5 · Library.** `mock_ui/library.rs`, `mock_ui/views.rs`. `pwq verify` → mock-5 vs Library.dc.html, A Shrinking Storm, 2018, The Astronomical Journal (±1 px, ≤1% above 12/255 per region). UI T8 · see R100, R102, M027. L. needs: U003, M005.
- [ ] **[agent3]** **U009 Board 6 · The Say.** `mock_ui/say_card.rs`, `mock_ui/views.rs`. `pwq verify` → mock-6 vs SayCard.dc.html, day 16 dawn, Aether 605, 1,050 to 450 (±1 px, ≤1% above 12/255 per region). UI T9 · see R076–R079, M025. M. needs: U003, M005.
- [ ] **[agent3]** **U010 Board 7 · Month summary.** `mock_ui/summary_card.rs`, `mock_ui/views.rs`. `pwq verify` → mock-7 vs SummaryCard.dc.html, day 46, Question asked, Aether 915 (±1 px, ≤1% above 12/255 per region). UI T10 · see R090, R131, M029. M. needs: U003, M005.
- [ ] **[agent3]** **U016 Accept batch B · boards 4–7.** `tools/walk_mock_ui.py`, `target/playtest/walk-mock-*/`. `pwq verify` → boards 1–7 and variants all PASS, inspect diffs and playtest. UI T16. M. needs: U015, U007, U008, U009, U010.

## Low priority

- [ ] **[agent3]** **U011 Board 8 · Braid bench.** `mock_ui/braid_bench.rs`, `mock_ui/views.rs`. `pwq verify` → mock-8 vs BraidBench.dc.html, A Shrinking Storm and Twist Before Breaking in the sockets (±1 px, ≤1% above 12/255 per region). UI T11 · see R158–R159, M031. L. needs: U003, M005.
- [ ] **[agent3]** **U012 Board 9 · Token contact sheet.** `mock_ui/token_sheet.rs`, `mock_ui/views.rs`. `pwq verify` → mock-9 vs TokenSheet.dc.html, 6 fields × 3 tiers, Tier 3 at 128 px (±1 px, ≤1% above 12/255 per region). UI T12 · see R144–R146, M030. L. needs: U003, M005.
- [ ] **[agent3]** **U013 Board 10 · Tally inspect.** `mock_ui/tally_inspect.rs`, `mock_ui/views.rs`. `pwq verify` → mock-10 vs TallyInspect.dc.html, Forecast-Lightning, kind glyphs at 160° and 20° (±1 px, ≤1% above 12/255 per region). UI T13 · see R172–R174, M032. L. needs: U003, M005.
- [ ] **[agent3]** **U014 Board 11 · Elevation and motion.** `mock_ui/elevation.rs`, `mock_ui/views.rs`. `pwq verify` → mock-11 vs Elevation.dc.html, levels 0–3, selected card b, Not enough Aether disabled (±1 px, ≤1% above 12/255 per region). UI T14 · see the shared Pause tests (11 pass) and the M hand-run checks. B079 is the battle-side reference for resumed work. L. needs: U003, M005.
- [ ] **[agent3]** **U017 Accept batch C · boards 8–11.** `tools/walk_mock_ui.py`, `target/playtest/walk-mock-*/`. `pwq verify` → boards 1–11 and variants all PASS, inspect diffs and playtest. UI T17. M. needs: U016, U011, U012, U013, U014.
- [ ] **[agent3]** **[task/u018-layouts]** **U018 Request main menu, Settings, Pause, battle HUD and results mocks from the owner.** Board 11 Elevation is the approved style reference. All five layouts remain pending. Record the request and response in the UI plan T18 and check `project/canvas.json` for five named designs or an explicit pending list. Keep the layout request open. Battle HUD and Results implementation and live comparisons are tracked with B080, B107–B113 and M011. S.

## Merge train

Render Board 11 for the M005 comparison during U001. Finalize the reference set after checking fonts. Use U003’s boot interface for U004 and verify their first capture together. Then finish U004–U006 and U015 → U007–U010 and U016 → U011–U014 and U017. DF verifies each batch on `integration-agent3` with cumulative walks and keeps independent scenarios in distinct walk groups. Continue the owner layout request in U018 alongside the eleven boards. Hand accepted modules to R and state evidence to M. Retain the same evidence for B when battle interfaces are ready.
