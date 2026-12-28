#!/usr/bin/env bash
# Run with bash tools/test_walk_soldier_probe.sh. The harness sees only a
# private PATH, fake dependencies and fixture files under a temporary root.
set -euo pipefail

tools_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
script="$tools_dir/walk_soldier_probe.sh"
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT

t1=capsule,high,close,1,flat,idle
t2=animated,medium,wide,5,lean,stride
t3=fall,high,close,10,moving,front
cases=0

die() {
  printf 'FAIL [%s] %s\n' "$name" "$*" >&2
  if [[ -f $stderr ]]; then cat "$stderr" >&2; fi
  if [[ -f $stdout ]]; then cat "$stdout" >&2; fi
  exit 1
}
has() { grep -Fq -- "$2" "$1" || die "$1 lacks '$2'"; }
lacks() { if grep -Fq -- "$2" "$1"; then die "$1 contains '$2'"; fi; }
has_arg() { grep -Fxq -- "$2" "$1" || die "$1 lacks argument '$2'"; }
lacks_arg() { if grep -Fxq -- "$2" "$1"; then die "$1 contains argument '$2'"; fi; }
equal() { [[ $1 == "$2" ]] || die "expected '$2', got '$1'"; }
stub() { { printf '#!%s\n' "$BASH"; cat; } > "$1"; chmod +x "$1"; }

begin() {
  local cmd path
  name=$1
  cases=$((cases + 1))
  fixture="$root/$cases"
  tree="$fixture/checkout with spaces-d-S"
  bin="$fixture/bin"
  df="$fixture/factory"
  walk="$df/integrations/roadside/walk/walk.sh"
  playtest="$tree/target/playtest"
  derivatives="$fixture/derivatives"
  stock="$fixture/stock"
  stdout="$fixture/stdout"
  stderr="$fixture/stderr"
  mkdir -p "$bin" "$tree/tools" "$playtest" "${walk%/*}" "$derivatives" "$stock"
  : > "$tree/tools/summarize_soldier_probe.py"
  touch "$derivatives/probe-80000.glb" "$derivatives/probe-6000.glb" "$stock/soldier_rigged.glb"
  for cmd in mkdir mktemp cp cat sleep dirname; do ln -s "$(command -v "$cmd")" "$bin/$cmd"; done
  envs=(PATH="$bin" HOME="$fixture" PWQ_TREE="$tree" DF_FACTORY="$df" FIXTURE="$fixture"
    ROADSIDE_WALK_OUT="$fixture/foreign-output")

  # Even an accidental invocation of these executables cannot start a real app or display.
  for path in "$playtest/aetherfall" "$bin/Xvfb"; do
    stub "$path" <<'STUB'
printf '%s\n' "$0" >> "$FIXTURE/unexpected"
exit 99
STUB
  done
  stub "$bin/git" <<'STUB'
[[ $# == 5 && $1 == -C && $2 == "$PWQ_TREE" && $3 == rev-parse && $4 == --verify && $5 == HEAD ]] || exit 99
echo 0123456789abcdef0123456789abcdef01234567
STUB
  stub "$bin/uname" <<'STUB'
echo 'stub system'
STUB
  stub "$bin/lscpu" <<'STUB'
echo 'stub CPU'
STUB
  stub "$bin/xrandr" <<'STUB'
[[ $* == '--display :0 --current' ]] || exit 99
echo queried >> "$FIXTURE/xrandr.calls"
if [[ ${DISPLAY_FAIL:-} == yes ]] ||
    [[ ${DISPLAY_FAIL:-} == after-preflight && $(<"$FIXTURE/xrandr.calls") == *$'\n'* ]]; then
  echo "Can't open display :0" >&2
  exit 1
fi
echo 'current 1920 x 1080'
STUB
  stub "$bin/xdpyinfo" <<'STUB'
[[ $# == 0 && $DISPLAY == :0 ]] || exit 99
echo queried >> "$FIXTURE/xdpyinfo.calls"
if [[ ${XDPYINFO_FAIL:-} == yes ]]; then
  echo "xdpyinfo: unable to open display :0" >&2
  exit 1
fi
STUB
  stub "$walk" <<'STUB'
[[ $1 == -t && $3 == -c && $4 == "$PWQ_TREE" && $5 == -b && $6 == target/playtest/aetherfall ]] || exit 99
tag=$2
out="$PWQ_TREE/target/playtest/walk-$tag"
[[ ! ${ROADSIDE_WALK_OUT+x} && $AETHERFALL_SOLDIER_PROBE_TRACE == "$out/probe.csv" ]] || exit 99
[[ -f $out/settings-run.txt && -f $out/host.txt ]] || exit 99
printf '%s\n' "$out" >> "$FIXTURE/walk.calls"
printf '%s\n' "$@" > "$out/args"
printf '%s\n' "$AETHERFALL_SOLDIER_PROBE_ASSETS" > "$out/assets"
if [[ ${REAL_SUMMARY:-} == yes ]]; then
  [[ -z ${PWQ_GPU_TARGET:-} ]] || exit 99
  frames=no
  while getopts 't:c:b:d:S:fgT:r:i:' option; do
    if [[ $option == f ]]; then frames=yes; fi
  done
  shift "$((OPTIND - 1))"
  [[ $frames == yes && $# == 14 &&
    $1 == --no-frame-rate && $2 == --reduce-motion && $3 == --no-edge-pan &&
    $4 == --short-splash && $5 == --no-sky-flashes && $6 == --no-sound &&
    $7 == --still-people && $8 == --skip-menu &&
    $9 == --settings && ${10} == "$out/settings-run.txt" &&
    ${11} == --gpu-quality && ${12} == 2 && ${13} == --soldier-probe ]] || exit 99
  IFS=' ' read -r -a variants <<< "${EVIDENCE_CASES:-complete}"
  order=${tag#*-o}
  python3 -B - "$out" "$AETHERFALL_SOLDIER_PROBE_TRACE" "${14}" "${variants[${order%%-*}]:-complete}" <<'PY' || exit 99
import os
from pathlib import Path
import sys

out, probe_path, trial, variant = sys.argv[1:]
out, probe_path = Path(out), Path(probe_path)
sys.path.insert(0, str(Path(os.environ["PWQ_TREE"]) / "tools"))
from test_summarize_soldier_probe import Evidence

label = trial.replace(",", "/")
if variant == "wrong-trial":
    label = label.rsplit("/", 1)[0] + "/front"
evidence = Evidence(label)
for row in evidence.rows:
    row["draw_calls"] = ""  # As emitted by the probe before backend capture.
if variant != "incomplete":
    evidence.draw_trace = evidence.full_draw_trace("1500" if variant == "over-budget" else "400")
evidence.write_traces(out, probe_path)
if ",fixture," in trial:
    probe_path.with_name("fixture.csv").write_text("cohort,step,part\n0,0,pelvis\n", encoding="utf-8")
PY
else
  echo 'stub application output' > "$out/game.log"
  echo 'stub fixture data' > "$out/fixture.csv"
  echo 'frame,ms' > "$AETHERFALL_SOLDIER_PROBE_TRACE"
fi
echo 'walker diagnostic' >&2
if [[ -n ${HANG_WALKER:-} ]]; then
  echo $$ > "$FIXTURE/walker.pid"
  exec sleep 15
fi
if [[ ${REAL_SUMMARY:-} == yes ]]; then
  for ((i = 0; i < 100; i++)); do
    [[ $(<"$out/vram.csv") == *'10:00:29.000,'* ]] && break
    sleep 0.02
  done
  [[ $(<"$out/vram.csv") == *'10:00:29.000,'* ]] || exit 98
elif [[ -n ${WAIT_FOR_SAMPLER:-} ]]; then
  for ((i = 0; i < 100; i++)); do
    [[ -s $FIXTURE/sampler.pid ]] && break
    sleep 0.02
  done
  [[ -s $FIXTURE/sampler.pid ]] || exit 98
  if [[ $WAIT_FOR_SAMPLER == exit ]]; then
    pid=$(<"$FIXTURE/sampler.pid")
    for ((i = 0; i < 100; i++)); do
      kill -0 "$pid" 2>/dev/null || break
      sleep 0.02
    done
    if kill -0 "$pid" 2>/dev/null; then exit 98; fi
  fi
fi
if [[ -n ${BLOCK_STATUS:-} && $tag == *-o0-* ]]; then mkdir "$out/trial-status.txt"; fi
# Emulate a write by the application to its working settings file.
echo 'working settings changed' > "$out/settings-run.txt"
IFS=' ' read -r -a codes <<< "${WALK_CODES:-0}"
order=${tag#*-o}
exit "${codes[${order%%-*}]:-0}"
STUB
  stub "$bin/python3" <<'STUB'
[[ $# == 2 && $1 == "$PWQ_TREE/tools/summarize_soldier_probe.py" &&
  $2 == "$PWQ_TREE/target/playtest/walk-soldier-"* && -f $2/probe.csv ]] || exit 99
printf '%s\n' "$2" >> "$FIXTURE/summary.calls"
IFS=' ' read -r -a codes <<< "${SUMMARY_CODES:-0}"
tag=${2##*/}
order=${tag#*-o}
code=${codes[${order%%-*}]:-0}
echo "stub summary exit $code"
exit "$code"
STUB
}

begin_contract() {
  begin "$1"
  cp "$tools_dir/summarize_soldier_probe.py" "$tools_dir/test_summarize_soldier_probe.py" "$tree/tools/"
  ln -sf "$(command -v python3)" "$bin/python3"
  mkdir "$fixture/queue-output"
  envs+=(REAL_SUMMARY=yes PWQ_GPU_TARGET=90 PWQ_OUT="$fixture/queue-output")
  stub "$bin/nvidia-smi" <<'STUB'
[[ $# == 4 && $1 == '--query-gpu=timestamp,index,name,driver_version,memory.total,memory.used,pstate' &&
  $2 == --format=csv && $3 == -l && $4 == 1 ]] || exit 99
echo 'timestamp, index, name, driver_version, memory.total [MiB], memory.used [MiB], pstate'
for ((i = 0; i < 30; i++)); do
  printf '2026/12/12 10:00:%02d.000, 0, Test GPU 9000, 555.01, 12288 MiB, 4000 MiB, P0\n' "$i"
done
exec sleep 15
STUB
}

run() {
  rc=0
  env -i "${envs[@]}" "$BASH" "$script" "$@" > "$stdout" 2> "$stderr" || rc=$?
  [[ ! -e $fixture/unexpected ]] || die 'unexpected attempt to start the app or display'
}
probe() { run xvfb - "$derivatives" "$stock" "$@"; }
refused() {
  equal "$rc" 2
  has "$stderr" "$1"
  [[ ! -e $fixture/walk.calls && ! -e $fixture/summary.calls ]] || die 'preflight invoked a stub'
}

begin 'invalid positional arguments'
run
refused 'expected at least 6 arguments'
run vnc - "$derivatives" "$stock" 1 "$t1"
refused 'unknown display kind'
run xvfb :0 "$derivatives" "$stock" 1 "$t1"
refused "pass '-'"
run native :bad "$derivatives" "$stock" 1 "$t1"
refused 'requires a local X display'
run xvfb - relative "$stock" 1 "$t1"
refused 'DERIVATIVE_DIR must be an absolute path'
run xvfb - "$derivatives" relative 1 "$t1"
refused 'STOCK_DIR must be an absolute path'
probe 4 "$t1"
refused 'ROUNDS must be 1, 2 or 3'
probe 1 "$t1" 'invalid,trial'
refused "invalid trial 'invalid,trial'"
probe 1 fall,stock,close,1,flat,idle
refused 'stock supports only the single-rig fixture'
probe 1 fall,high,fixture,5,flat,idle
refused 'fixture requires count 1'
run --help
equal "$rc" 0
has "$stdout" 'Priority: 2, then 3, then 4, then 0.'

begin 'asset preflight uses exactly the required files'
rm "$derivatives/probe-6000.glb" "$stock/soldier_rigged.glb"
probe 1 "$t1" "$t3"
refused "asset '$derivatives/probe-6000.glb' is missing (trial '$t3')"
probe 1 fall,stock,fixture,1,flat,idle
refused "asset '$stock/soldier_rigged.glb' is missing"
run xvfb - "$fixture/missing" "$stock" 1 "$t2"
refused "asset directory '$fixture/missing' is missing or inaccessible"
probe 1 fall,high,fixture,1,flat,idle "$t1"
equal "$rc" 0

begin 'a named pipe cannot be a model asset'
rm "$derivatives/probe-6000.glb"
mkfifo "$derivatives/probe-6000.glb"
probe 1 "$t2"
refused "asset '$derivatives/probe-6000.glb' must be a readable regular file"

if (( EUID != 0 )); then
  begin 'an unreadable model asset identifies its path'
  chmod 000 "$derivatives/probe-6000.glb"
  probe 1 "$t2"
  refused "asset '$derivatives/probe-6000.glb' must be a readable regular file"
fi

for cmd in git python3 lscpu Xvfb xrandr xdpyinfo; do
  begin "missing $cmd gives a dependency error"
  rm "$bin/$cmd"
  case $cmd in
    xrandr|xdpyinfo) run native :0 "$derivatives" "$stock" 1 "$t1" ;;
    *) probe 1 "$t1" ;;
  esac
  refused "missing dependency '$cmd'"
done

begin 'missing executable and companion files'
rm "$playtest/aetherfall"
probe 1 "$t1"
refused "missing executable '$playtest/aetherfall'"
cp "$bin/Xvfb" "$playtest/aetherfall"
rm "$tree/tools/summarize_soldier_probe.py"
probe 1 "$t1"
refused "summarizer '$tree/tools/summarize_soldier_probe.py' is missing or unreadable"
touch "$tree/tools/summarize_soldier_probe.py"
rm "$walk"
probe 1 "$t1"
refused "walker '$walk' is missing or not executable"
envs+=(PWQ_TREE=)
probe 1 "$t1"
refused 'set PWQ_TREE'

begin 'native display query reports the underlying X failure'
envs+=(DISPLAY_FAIL=yes)
run native :0 "$derivatives" "$stock" 1 "$t1"
refused "cannot query display ':0'"
has "$stderr" "Can't open display :0"

begin 'native display must also pass the walker display check'
envs+=(XDPYINFO_FAIL=yes)
run native :0 "$derivatives" "$stock" 1 "$t1"
refused "cannot query display ':0'"
has "$stderr" 'xdpyinfo: unable to open display :0'

begin 'display query failure at trial setup is a harness failure'
envs+=(DISPLAY_FAIL=after-preflight)
run native :0 "$derivatives" "$stock" 1 "$t1"
equal "$rc" 2
has "$stdout" 'status=harness-failed code=2 walker_exit=not-run summary_exit=not-run'
has "$stdout" 'host/display evidence'
[[ ! -e $fixture/walk.calls ]] || die 'walker started after display failure'

begin 'native keeps fullscreen settings, host query and stock asset path'
run native :0 "$derivatives" "$stock" 1 fall,stock,fixture,1,flat,idle
equal "$rc" 0
out=$(<"$fixture/walk.calls")
has_arg "$out/args" '-d'
has_arg "$out/args" ':0'
lacks_arg "$out/args" '-S'
has "$out/settings.txt" 'display.mode = fullscreen'
has "$out/host.txt" 'current 1920 x 1080'
equal "$(wc -l < "$fixture/xdpyinfo.calls")" 2
equal "$(<"$out/assets")" "$stock"

for row in '0 complete 0' '2 invalid 2' '3 incomplete 3' '4 over-budget 4' '1 invalid 2' '139 invalid 2'; do
  read -r summary status expected <<< "$row"
  begin "summarizer exit $summary maps to $status"
  envs+=("SUMMARY_CODES=$summary")
  probe 1 "$t1"
  equal "$rc" "$expected"
  has "$stdout" "status=$status code=$expected walker_exit=0 summary_exit=$summary"
  out=$(<"$fixture/walk.calls")
  has "$out/trial-status.txt" "status=$status"
  has "$out/summary.txt" "stub summary exit $summary"
  if (( expected == 0 )); then
    has "$stdout" 'acceptance: yes'
  else
    has "$stdout" 'acceptance: no'
    lacks "$stdout" 'acceptance: yes'
  fi
done

for row in '0 4 0:4' '3 0 4:3' '4 3 2:2' '0 127 4:2'; do
  begin "summary priority for $row"
  envs+=("SUMMARY_CODES=${row%:*}")
  probe 1 "$t1" "$t2" "$t3"
  equal "$rc" "${row#*:}"
  equal "$(wc -l < "$fixture/walk.calls")" 3
  cmp "$fixture/walk.calls" "$fixture/summary.calls"
  has "$stdout" 'acceptance: no'
done

begin 'failed walker keeps its measurement and runs later trials'
envs+=('WALK_CODES=0 7 0' 'SUMMARY_CODES=3 0 4')
probe 1 "$t1" "$t2" "$t3"
equal "$rc" 2
has "$stdout" 'status=incomplete code=3 walker_exit=0 summary_exit=3'
has "$stdout" 'status=harness-failed code=2 walker_exit=7 summary_exit=0'
has "$stdout" 'status=over-budget code=4 walker_exit=0 summary_exit=4'
has "$stderr" 'walker diagnostic'
mapfile -t output_dirs < "$fixture/walk.calls"
out=${output_dirs[1]}
has "$out/game.log" 'stub application output'
has "$out/fixture.csv" 'stub fixture data'
has "$out/walker.log" 'walker diagnostic'
has "$out/summary.txt" 'stub summary exit 0'
has "$out/trial-status.txt" 'status=harness-failed'
cmp "$fixture/walk.calls" "$fixture/summary.calls"
reports=("$playtest"/walk-soldier-batch-*/aggregate.txt)
has "${reports[0]}" 'exit: 2'
has "${reports[0]}" "$out"

begin 'a status write failure invalidates the batch and leaves later trials running'
envs+=(BLOCK_STATUS=yes)
probe 1 "$t1" "$t2"
equal "$rc" 2
has "$stdout" 'status=harness-failed code=2 walker_exit=0 summary_exit=0'
has "$stdout" 'cannot write trial-status.txt'
has "$stdout" 'status=complete code=0 walker_exit=0 summary_exit=0'

begin 'rounds alternate order and keep evidence through identical reruns'
probe 2 "$t1" "$t2" "$t1"
equal "$rc" 0
mapfile -t output_dirs < "$fixture/walk.calls"
equal "${#output_dirs[@]}" 6
for i in 0 2 3 5; do has "${output_dirs[i]}/host.txt" "trial=$t1"; done
# Use distinct trial inputs as well to demonstrate the reversal.
probe 2 "$t1" "$t2"
equal "$rc" 0
mapfile -t output_dirs < "$fixture/walk.calls"
for i in 6 9; do has "${output_dirs[i]}/host.txt" "trial=$t1"; done
for i in 7 8; do has "${output_dirs[i]}/host.txt" "trial=$t2"; done
out=${output_dirs[6]}
has_arg "$out/args" '-S'
lacks_arg "$out/args" '-d'
has_arg "$out/args" 'waitlog:Soldier\sprobe\swarmed\sassets:90 sleep:42'
has "$out/settings.txt" 'display.mode = windowed'
has "$out/settings.txt" 'display.vsync = off'
has "$out/settings-run.txt" 'working settings changed'
has "$out/host.txt" 'stub CPU'
has "$out/vram.log" 'nvidia-smi unavailable'
prior_report=$(sed -n 's/^soldier probe aggregate: //p' "$stdout")
echo 'prior evidence' >> "$out/probe.csv"
probe 2 "$t1" "$t2"
equal "$rc" 0
has "$out/probe.csv" 'prior evidence'
has "$prior_report" "evidence: $out"
reports=("$playtest"/walk-soldier-batch-*/aggregate.txt)
equal "${#reports[@]}" 3
equal "$(wc -l < "$fixture/walk.calls")" 14

begin 'VRAM sampler evidence is kept and its process is reaped'
stub "$bin/nvidia-smi" <<'STUB'
echo timestamp,index,name,driver_version,memory.total,memory.used,pstate
echo $$ > "$FIXTURE/sampler.pid"
exec sleep 15
STUB
envs+=(WAIT_FOR_SAMPLER=yes)
probe 1 "$t1"
equal "$rc" 0
out=$(<"$fixture/walk.calls")
has "$out/vram.csv" 'memory.total,memory.used'
has "$out/trial-status.txt" 'sampler_exit=143'
if kill -0 "$(<"$fixture/sampler.pid")" 2>/dev/null; then die 'sampler still running'; fi

begin 'a crashed sampler invalidates an otherwise complete summary'
stub "$bin/nvidia-smi" <<'STUB'
echo timestamp,index,name,driver_version,memory.total,memory.used,pstate
echo 'stub GPU query failed' >&2
echo $$ > "$FIXTURE/sampler.pid"
exit 7
STUB
envs+=(WAIT_FOR_SAMPLER=exit)
probe 1 "$t1"
equal "$rc" 2
has "$stdout" 'status=harness-failed code=2 walker_exit=0 summary_exit=0'
has "$stdout" 'VRAM sampler stopped unexpectedly (exit 7)'
has "$stdout" 'acceptance: no'
out=$(<"$fixture/walk.calls")
has "$out/vram.log" 'stub GPU query failed'
has "$out/trial-status.txt" 'sampler_exit=7'
has "$out/summary.txt" 'stub summary exit 0'

begin 'SIGTERM keeps the attempted trial and reports unstarted trials'
envs+=(HANG_WALKER=yes)
env -i "${envs[@]}" "$BASH" "$script" xvfb - "$derivatives" "$stock" 1 "$t1" "$t2" > "$stdout" 2> "$stderr" &
probe_pid=$!
for ((i = 0; i < 100; i++)); do
  [[ -s $fixture/walker.pid ]] && break
  sleep 0.02
done
kill -TERM "$probe_pid"
rc=0
wait "$probe_pid" || rc=$?
equal "$rc" 2
[[ -s $fixture/walker.pid ]] || die 'walker did not start'
if kill -0 "$(<"$fixture/walker.pid")" 2>/dev/null; then die 'walker still running'; fi
has "$stdout" 'status=harness-failed code=2'
has "$stdout" 'status=not-run code=3 (SIGTERM)'
has "$stdout" 'aborted: interrupted by SIGTERM'
has "$stdout" 'acceptance: no'

stock_trial=fall,stock,fixture,1,flat,idle

begin_contract 'real summary reads the requested trial and artifacts under each generated tag'
run native :0 "$derivatives" "$stock" 2 "$stock_trial" "$t1"
equal "$rc" 0
report=$(sed -n 's/^soldier probe aggregate: //p' "$stdout")
batch_dir=${report%/*}
batch=${batch_dir##*/walk-soldier-batch-}
equal "$report" "$playtest/walk-soldier-batch-$batch/aggregate.txt"
mapfile -t output_dirs < "$fixture/walk.calls"
equal "${#output_dirs[@]}" 4
expected_trials=("$stock_trial" "$t1" "$t1" "$stock_trial")
for i in "${!expected_trials[@]}"; do
  trial=${expected_trials[i]}
  repeat=$((1 + i / 2))
  order=$((i % 2))
  tag="soldier-${trial//,/-}-r$repeat-o$order-$batch"
  out=${output_dirs[i]}
  equal "$out" "$playtest/walk-$tag"
  has "$out/host.txt" "trial=$trial"
  has "$out/host.txt" "repeat=$repeat"
  has "$out/host.txt" "order=$order"
  has "$out/settings.txt" 'display.mode = fullscreen'
  has "$out/settings-run.txt" 'working settings changed'
  has "$out/game.log" 'Soldier probe adapter Vulkan, Test GPU 9000,'
  has "$out/walker.log" 'walker diagnostic'
  has "$out/summary.txt" "${trial//,//} | 600 frames"
  has "$out/summary.txt" 'VRAM peak = 4000 MiB, minimum headroom = 8288 MiB'
  has "$out/summary.txt" 'peak draw calls = 400'
  has "$out/trial-status.txt" "tag=$tag"
  has "$out/trial-status.txt" 'summary_exit=0'
  has "$report" "$tag status=complete code=0 walker_exit=0 summary_exit=0"
  has "$report" "evidence: $out"
  if [[ $trial == "$stock_trial" ]]; then
    equal "$(<"$out/assets")" "$stock"
    has "$out/fixture.csv" '0,0,pelvis'
  else
    equal "$(<"$out/assets")" "$derivatives"
    [[ ! -e $out/fixture.csv ]] || die 'control unexpectedly produced fixture.csv'
  fi
done
has "$report" 'exit: 0'
has "$report" 'acceptance: yes'
[[ ! -e $fixture/foreign-output ]] || die 'walk used inherited output directory'

begin_contract 'real summary statuses are retained and invalid evidence wins the mixed batch'
envs+=('EVIDENCE_CASES=complete over-budget incomplete wrong-trial')
run native :0 "$derivatives" "$stock" 1 "$stock_trial" "$t2" "$t3" "$t1"
equal "$rc" 2
mapfile -t output_dirs < "$fixture/walk.calls"
equal "${#output_dirs[@]}" 4
for row in '0 complete 0' '1 over-budget 4' '2 incomplete 3' '3 invalid 2'; do
  read -r i status expected <<< "$row"
  has "$stdout" "status=$status code=$expected walker_exit=0 summary_exit=$expected"
  has "${output_dirs[i]}/summary.txt" "(exit $expected)"
done
has "${output_dirs[1]}/summary.txt" 'OVER BUDGET: peak draw count at or above 1,500'
has "${output_dirs[2]}/summary.txt" 'INCOMPLETE: exact draw counts for the complete window'
has "${output_dirs[3]}/summary.txt" 'INVALID: host trial does not match probe trial'
has "$stdout" 'acceptance: no'

begin_contract 'real complete evidence cannot mask a walker failure'
envs+=('WALK_CODES=7 0')
run native :0 "$derivatives" "$stock" 1 "$stock_trial" "$t1"
equal "$rc" 2
mapfile -t output_dirs < "$fixture/walk.calls"
equal "${#output_dirs[@]}" 2
has "${output_dirs[0]}/summary.txt" '(exit 0)'
has "$stdout" 'status=harness-failed code=2 walker_exit=7 summary_exit=0'
has "$stdout" 'status=complete code=0 walker_exit=0 summary_exit=0'
has "$stdout" 'acceptance: no'

begin_contract 'real summary treats Xvfb evidence as diagnostic'
probe 1 "$stock_trial"
equal "$rc" 3
out=$(<"$fixture/walk.calls")
has "$out/settings.txt" 'display.mode = windowed'
has "$out/summary.txt" 'INCOMPLETE: uncapped native repeat'
has "$stdout" 'status=incomplete code=3 walker_exit=0 summary_exit=3'
has "$stdout" 'acceptance: no'

printf '%d offline cases passed\n' "$cases"
