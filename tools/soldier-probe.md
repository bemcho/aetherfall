# M3R simultaneous fall measurement protocol

B031 measures the scaled Roadside rig in Aetherfall before choosing the active
fall capacity, mesh tiers or solver settings. This document contains the test
conditions and pass criteria. Measured results belong in the retained job output.

## Commands and integration status

Run the offline tools from the root of this checkout. The summary and matrix
checker read retained trial directories and print their reports to stdout.
The help commands exit without reading trial evidence or starting a trial.

```bash
python3 -B tools/summarize_soldier_probe.py --help
python3 -B tools/check_soldier_matrix.py --help
bash tools/walk_soldier_probe.sh --help
```

### Offline summary and matrix check

Set `EVIDENCE_DIR` to the absolute path of a retained `target/playtest` directory.
Replace the example trial name with an existing directory to summarize one window.
Run the summarizer with `-h` or `--help` on its own for usage, required files,
and exit statuses. Help prints to stdout and exits `0`. Running the summarizer
with zero arguments prints usage to stderr and exits `2`.

```bash
python3 -B tools/summarize_soldier_probe.py \
  "$EVIDENCE_DIR/walk-soldier-fall-medium-close-5-flat-idle-r1-o4-example"
```

The matrix checker re-summarizes the raw files and checks the retained walker
status, settings and host metadata. Pass original `walk-soldier-*` trial
directories, including failed or partial captures. Select one `--tier` (`high`
or `medium`) and choose `--view close`, `--view wide` or `--view both`.
The defaults are `--surface flat --hit idle`. Use separate invocations for other
configurations and review stock and fixture evidence separately.

For each selected view and each repeat `1`, `2` and `3`, supply one capsule
baseline (its count label is ignored) and one animated and one fall capture at
each of `1`, `5`, `10` and `20` rigs. Include the `40`-rig pairs for the stress
report when available. With `--view both`, close and wide each need their own
baselines and repeats.
Match by repeat number across cases. Batch and order may differ. A second capture
for the same view, case and repeat is invalid, even across batches. Primary
captures must agree within and across selected views on recorded build SHA,
asset root, adapter and driver, CPU model and architecture, power profile, and
display and settings metadata. Native captures must show the current display at
1920 × 1080 and request fullscreen with VSync off.

This Bash example collects retained medium, close, flat, idle trials from one
directory. `nullglob` drops unmatched patterns so the checker can report missing
repeats. At least one trial directory is required. To use several evidence roots,
pass the matching trial paths from each root to the same invocation.

```bash
shopt -s nullglob
python3 -B tools/check_soldier_matrix.py --tier medium --view close \
  "$EVIDENCE_DIR"/walk-soldier-capsule-medium-close-{1,5,10,20,40}-flat-idle-r[123]-o[0-9]* \
  "$EVIDENCE_DIR"/walk-soldier-{animated,fall}-medium-close-{1,5,10,20,40}-flat-idle-r[123]-o[0-9]*
```

To check both views for the same tier, surface and hit, include both sets of
retained directories. A missing view appears as missing baselines and repeats.

```bash
shopt -s nullglob
python3 -B tools/check_soldier_matrix.py --tier medium --view both \
  "$EVIDENCE_DIR"/walk-soldier-{capsule,animated,fall}-medium-{close,wide}-{1,5,10,20,40}-flat-idle-r[123]-o[0-9]*
```

Run the focused Python suites with synthetic evidence from the checkout root.

```bash
python3 -B -m unittest discover -s tools -p 'test_summarize_soldier_probe.py'
python3 -B -m unittest discover -s tools -p 'test_check_soldier_matrix.py'
```

### Live trial prerequisites

M3 combat, fog, golden fixtures and the firefight walk must pass before the M3R
measurement gate. This checkout contains the probe config and clock pieces and
the walker. The live probe feature, app flag `--soldier-probe` and `pwq` verify
selector are unavailable. On 13/12/2026 the owner approved Avian for the native B031
presentation trial only. Gate it behind the app’s opt-in `soldier-probe`
feature. Keep default builds and simulation crates free of Avian. This
exception does not authorize B036 production physics. Dark Factory owns branch checks and runs builds, tests and playtests on
integration. B031 live trials and the capacity decision remain pending.

A future live walk needs `PWQ_TREE` pointing to the committed snapshot with a
probe-enabled playtest binary and summary script, plus the Dark Factory
Roadside walker (`DF_FACTORY` can override its checkout). Check queue disk and
cached dependencies before the first probe build. Use absolute queue-readable
asset directories containing the private B032 exports `probe-80000.glb` and
`probe-6000.glb`, and the hydrated Roadside `soldier_rigged.glb` for stock. The
walker supplies `AETHERFALL_SOLDIER_PROBE_ASSETS` and
`AETHERFALL_SOLDIER_PROBE_TRACE` for each trial.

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
| `vram.csv` and `vram.log` | NVIDIA GPU memory sampler output when available. The summary requires at least 30 usable samples for one index matching the game adapter. Report peak used and minimum headroom or mark VRAM missing. |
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

The summary, walk and matrix checker use the first applicable code in this order.

1. **`2` · Invalid or harness failed.** Includes invalid inputs, unreadable or
   malformed evidence, nonfinite measurements, failed trace or clock checks,
   software rendering, a panic, a failed walker and unknown errors. The walk
   and matrix checker give a retained harness failure priority over the
   verdict from a partial summary.
2. **`3` · Incomplete.** Required evidence is absent or unmeasured, such as a
   missing trace, no rows in the measurement window, insufficient fresh GPU or
   adapter-matched VRAM samples, missing whole-scene counters, an Xvfb-only
   repeat or pending edge-motion review. A window with rows that fails the span
   or continuity check is invalid. Blank counters stay missing. Keep any
   measured over-budget findings alongside the gaps.
3. **`4` · Over budget.** Valid, complete evidence exceeds at least one measured
   limit.
4. **`0` · Complete within the tool's thresholds.** The summary covers one
   window and the walk aggregates all requested trials and rounds. For the
   matrix checker, all three capsule baselines and all animated and fall
   repeats through `20` must pass in each selected view, with compatible
   metadata across views.

The matrix checker prints `40-rig stress only` with its own status code for each
selected view. That status affects neither the checker's process exit nor its
timing candidate. The walk's aggregate includes every requested trial, including
stress trials. Read the individual trial statuses and the matrix's stress results.

## Capacity decision

The matrix checker reports a timing candidate from the contiguous passing
counts through 20 after the capsule baseline passes. It reports `none` below
5. A higher passing count cannot bridge a failed or missing lower count. A
candidate can appear alongside a nonzero matrix exit when a higher count fails
or is incomplete.

With `--view both`, the checker reports each view's prefix and timing candidate
plus their common result. The common prefix is the lower of the two, and the
same minimum of 5 applies. Incompatible close and wide metadata invalidate the
common result and clear its candidate. The process exit uses the same precedence
across both views, with invalid input first.

For the eventual capacity decision, aim for 10 and require at least 5 for one
focused Hand. Keep the highest visibly beneficial tier and solver settings that
pass together. Review handoff jumps, unsupported sleep, tunnelling and entity
growth independently of the counters. If five fail,
profile first, reduce distant rig and shadow work, then compare 60 Hz with six
substeps or 120 Hz with four against the same edge and slow-motion checks and
repeat the matrix.

Capacity stays undecided while the live wiring, hydrated assets, hardware floor,
complete counters, three uncapped repeats per case, stock and scale comparison,
motion review or natural-battle evidence are missing. If five still fail after
profiling and retest, or the required evidence is unavailable, retain the failed
and missing rows. Bring the available measurements and unresolved costs to the
owner before Task 2. Repeat the matrix on final assets in Task 7 after the Task 1
decision.
