# M3R simultaneous fall measurement protocol

B031 measures the scaled Roadside rig in Aetherfall before choosing the active
fall capacity, mesh tiers or solver settings. This document contains the test
conditions and pass criteria. Measured results belong in the retained job output.

## Commands and integration status

The protocol branch contains this document. The config and clock are standalone
Rust pieces. The summary and walk are standalone tools in their respective B031
worktrees. The probe feature, app flag and `pwq` selector in `2509a5f` are reference
wiring awaiting integration. Dark Factory owns the integrated build, checks and
live runs. The measurement gate follows the M3 combat, fog, golden fixtures and
walk baseline.

In a checkout containing the summary tool, summarize one existing trial offline
with `python3 tools/summarize_soldier_probe.py OUT_DIR`. Its fixture suite runs
with `python3 -m unittest discover -s tools -p 'test_summarize_soldier_probe.py'`.
In the walk tool's checkout, `bash tools/walk_soldier_probe.sh --help` displays
the arguments without starting a trial. A real walk needs `PWQ_TREE` pointing to
the committed snapshot, its probe-enabled playtest binary and summary script,
and the existing Dark Factory Roadside walker. `DF_FACTORY` can point at the
Dark Factory checkout.

Once the probe-enabled build and verify selector are wired and retained on
integration, the planned queue command has this form. This example covers the
three flat idle fixtures only. Wait for the job and inspect its retained output.

```bash
"$PWQ" -C "$INTEGRATION_TREE" verify --single 'M3R stock and scaled idle fixtures' -- \
  --soldier-probe native "$DISPLAY" "$DERIVATIVE_DIR" "$STOCK_DIR" 3 \
  fall,stock,fixture,1,flat,idle fall,high,fixture,1,flat,idle fall,medium,fixture,1,flat,idle
```

Use absolute queue-readable directories. The private B032 exports are
`probe-80000.glb` and `probe-6000.glb`. The stock fixture uses the hydrated
Roadside `soldier_rigged.glb`. Check queue disk and cached dependencies before
the first probe build. The plan requires an explicit app-only exception for the
native Avian trial before building. In agent playtest mode the planned app
accepts `--soldier-probe TRIAL`. Its config reads the absolute
`AETHERFALL_SOLDIER_PROBE_ASSETS` source and `AETHERFALL_SOLDIER_PROBE_TRACE` CSV
path. The walk sets both for each trial.

## Trial matrix

Each argument is `mode,tier,view,count,surface,hit`.

| Field | Values |
| --- | --- |
| Mode | `capsule`, `animated`, `fall` |
| Tier | `stock`, `high`, `medium` |
| View | `fixture`, `close`, `wide` |
| Count | `1`, `5`, `10`, `20`, `40` |
| Surface | `flat`, `lean`, `moving`, `rim`, `seam`, `disappearing` |
| Hit | `idle`, `stride`, `front`, `rear`, `offcentre` |

1. Establish the Roadside stock reference, then compare the Aetherfall stock
   fixture and both 1.65 m derivatives using identical idle, mid-stride, front,
   rear and off-centre cases. Each fixture uses one rig. `stock` is fixture-only.
   Check all 19 bone names, 12 parts and 11 joints, angular limits, dimensions,
   and mass and principal inertia ratios within 1% of the scaling predictions.
   Check the first pose within 1 cm. Compare trajectories and contact and rest
   timings at equal height-relative drops. Review timing deviations over 15%
   after square-root-of-scale normalization against video.
2. Check the 3° lean, moving deck, seam pile, unsupported rim and disappearing
   support. Record joint gap, penetration, spin, drift and sleep/wake. Reject gaps
   or sustained penetration above 1% of rig height, tunnelling, jitter after
   settling, airborne rest or failure to reach supported rest on flat ground
   within 5 s. Review the separate get-up control and confirm zero rises on loss.
   Sweep both LOD boundaries during a fall to check continuous motion, fixed
   physical dimensions and real support edges. The synthetic fixed-camera
   trials do not cover the get-up, zoom sweep or production deck on their own.
3. After the scale checks pass, compare the capsule baseline, animation-only
   controls and falls at 1, 5, 10, 20 and 40 concurrent rigs. Match animated and
   fall cases by tier, view and count. `close` places five foreground positions
   at 5 m with 35 positions behind. `wide` uses 20 synthetic Hands per side.
   `high` uses the 80k mesh for the designated cohort and 6k for the rest.
   `medium` forces 6k to isolate rendering cost. Verify actual occupancy and
   visibility. Measure the wide natural battle separately against the same
   limits.

Run each case in a fresh process on the owner's game machine in the playtest
profile at live 1× speed, 1920 × 1080 physical pixels, with normal lighting and
shadows and Balanced GPU quality. Warm assets and shaders for 10 s, then measure
the 30 s capture-free window at `10 <= age_s < 40`. Use three repeats, reversing
trial order in round two. Split longer batches to fit the walker timeout. Keep
cold-start and motion captures separate from timing. Use the actual uncapped
native display with VSync off for acceptance. `xvfb -` can collect diagnostics.
Confirm the actual surface and pacing on native hardware, since `AutoNoVsync`
in the trace is the requested present mode. Report any substitute machine
separately.

The planned probe preserves the 20 Hz match clock. Its independent presentation
clock targets 120 Hz with six solver substeps, skips work while idle, clears its
fraction on pause and caps catch-up at eight steps per render. The remaining
fraction gives an interpolation alpha in `[0, 1)`. Excess steps are counted and
discarded. A fall trial resets the cohort every six seconds and
activates it together from a fresh animated pose. Expect five synchronized
activations in the window, one empty frame per reset, and `12 × N` bodies and
`11 × N` joints on active frames. Check zero occupancy after teardown and zero
solver steps in the controls. Any dropped solver step invalidates the run.

## Evidence per trial and repeat

Keep each trial directory under `target/playtest/`, including failed or partial
runs. Each directory is named `walk-soldier-<trial>-r<repeat>-o<order>-<batch>`,
with hyphens in place of the trial's commas. The walk writes `trial-status.txt`
with the walker and summary exit codes and its own verdict. Keep
`target/playtest/walk-soldier-batch-<batch>/aggregate.txt` or its copy in the
queue log. The walk prints the aggregate path and lists each trial directory
in the report.

| Evidence | What to check |
| --- | --- |
| `host.txt`, `settings.txt`, `game.log`, `walker.log` | Build SHA, trial, repeat, order, CPU, power mode, display, settings, hardware adapter and driver, and startup or harness faults. Record actual resolution and pacing with the run. |
| `frames.csv` and `probe.csv` | Require consecutive `frame_index` values in the window. Join by that index and check `elapsed_s` and `tick` agree. Use `frame_ms` for frame intervals and `pose_ms + solver_ms` for probe CPU work. `sim_ms` measures match simulation. Retain the active, ready and visible rig counts, occupancy, step drops, gap, penetration, spin, rest and sleep diagnostics. |
| `fixture.csv` and the fixture log | Per-step part transforms relative to the starting position, mass, principal inertia, support, rest and sleep, plus collider and joint definitions in the log. Review against the stock trace and separate motion evidence. |
| GPU and scene counters | Use fresh asynchronous `gpu_ms` samples for at least 90% of window frames. Keep main-camera CPU-visible triangles for every frame and GPU clipper output samples. Clipper output counts post-clipping primitives across sampled passes. Exact whole-scene draw counts require a backend counter. If supplied separately, place `draw-calls.csv` with `frame_index,draw_calls` beside `probe.csv` and rerun the summary. |
| `vram.csv` and `vram.log` | Process-wide NVIDIA sampler output when available. The summary requires at least 30 usable samples for one index matching the game adapter. Report peak used and minimum headroom or mark VRAM missing. |
| `summary.txt` | Nearest-rank p50, p95 and p99 with sample counts for frame intervals, pose plus solver CPU, and GPU time. Keep the worst interval following a synchronized activation, peak scene counters, occupancy and every finding. |

## Limits and result codes

Apply the proposed M3R limits to each repeat individually.

| Metric | Limit |
| --- | --- |
| Frame interval | p95 ≤ 16.6 ms and p99 ≤ 22 ms |
| Pose transfer plus solver CPU | p95 ≤ 3 ms |
| GPU | p95 ≤ 15 ms |
| Whole-scene draws | Peak < 1,500 |
| Whole-scene visible triangles | Peak ≤ 2,000,000 |

The summary and walk use the first applicable code in this order.

1. **`2` · Invalid or harness failed.** Includes invalid inputs, unreadable or
   malformed evidence, nonfinite measurements, failed trace or clock checks,
   software rendering, a panic, a failed walker and unknown errors. A failed
   walker takes priority over any verdict from its partial summary.
2. **`3` · Incomplete.** Required evidence is absent or unmeasured, such as a
   missing trace, no rows in the measurement window, insufficient fresh GPU or
   adapter-matched VRAM samples, missing whole-scene counters, an Xvfb-only
   repeat or pending edge-motion review. A window with rows that fails the span
   or continuity check is invalid. Blank counters stay missing. Keep any
   measured over-budget findings alongside the gaps.
3. **`4` · Over budget.** Valid, complete evidence exceeds at least one measured
   limit.
4. **`0` · Complete within the tool's thresholds.** The summary covers one
   window and the walk aggregates all requested trials and rounds. Read all
   trial statuses. A successful one-round diagnostic still needs the other
   repeats and the plan's separate motion and natural-battle evidence.

## Capacity decision

Choose the largest passing capacity through 20 for which every smaller tested
count also passes. Aim for 10 and require at least 5 for one focused Hand.
Forty is a stress case. Keep the highest visibly beneficial tier and solver
settings that pass together. Review handoff jumps, unsupported sleep,
tunnelling and entity growth independently of the counters. If five fail,
profile first, reduce distant rig and shadow work, then compare 60 Hz with six
substeps or 120 Hz with four against the same edge and slow-motion checks and
repeat the matrix.

Capacity stays undecided while the live wiring, hydrated assets, hardware floor,
complete counters, three uncapped repeats per case or required motion and battle
evidence are missing. If five still fail after profiling and retest, or the
required evidence is unavailable, retain the failed and missing rows. Bring the
available measurements and unresolved costs to the owner before Task 2. Repeat
the matrix on final assets in Task 7 after the Task 1 decision.
