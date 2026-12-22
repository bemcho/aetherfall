#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# Run by hand: it is not in pwq.json.
# M3R Task 1. Run each soldier probe trial once per round and keep its evidence.
set -uo pipefail

usage() {
  printf '%s\n' \
    'usage: walk_soldier_probe.sh native|xvfb DISPLAY|- DERIVATIVE_DIR STOCK_DIR ROUNDS TRIAL [TRIAL ...]' \
    '  Use native with an existing X display (e.g. :0), or xvfb with - for a private 1920x1080 display.' \
    '  Pass absolute asset directories and 1, 2 or 3 rounds.' \
    '  TRIAL: mode,tier,view,count,surface,hit (e.g. fall,medium,close,5,flat,front).' \
    '    capsule|animated|fall, high|medium|stock, close|wide|fixture, 1|5|10|20|40,' \
    '    flat|lean|moving|rim|seam|disappearing, idle|stride|front|rear|offcentre' \
    '  PWQ_TREE points at the checkout under test. DF_FACTORY can override the Dark Factory path.' \
    'Exit: 0 complete within thresholds, 2 invalid input/evidence or harness failure, 3 incomplete, 4 over budget.' \
    'Priority: 2, then 3, then 4, then 0.'
}

error() { printf 'walk_soldier_probe: %s\n' "$*" >&2; }
fail() { error "$*"; exit 2; }

need_cmd() {
  command -v "$1" >/dev/null 2>&1 || fail "missing dependency '$1'; $2"
}

need_asset() {
  local path=$1 trial=$2 root=${1%/*}
  [[ -d $root && -x $root ]] ||
    fail "asset directory '$root' is missing or inaccessible (trial '$trial'); check the export path and directory permissions"
  [[ -e $path ]] || fail "asset '$path' is missing (trial '$trial'); check the export or symlink target"
  [[ -f $path && -r $path ]] ||
    fail "asset '$path' must be a readable regular file (trial '$trial'); check the file type and permissions"
}

validate_trial() {
  local trial=$1 mode tier view count
  local pattern='^(capsule|animated|fall),(high|medium|stock),(close|wide|fixture),(1|5|10|20|40),(flat|lean|moving|rim|seam|disappearing),(idle|stride|front|rear|offcentre)$'
  [[ $trial =~ $pattern ]] || fail "invalid trial '$trial'; use mode,tier,view,count,surface,hit (see --help)"
  IFS=, read -r mode tier view count _ <<< "$trial"
  if [[ $tier == stock && $view != fixture ]]; then
    fail "trial '$trial': stock supports only the single-rig fixture view"
  fi
  if [[ $view == fixture && $count != 1 ]]; then
    fail "trial '$trial': fixture requires count 1"
  fi
  case "$mode,$tier,$view" in
    capsule,*) ;;
    *,stock,fixture) need_asset "$stock/soldier_rigged.glb" "$trial" ;;
    *,high,fixture) need_asset "$derivatives/probe-80000.glb" "$trial" ;;
    *,high,*)
      need_asset "$derivatives/probe-80000.glb" "$trial"
      need_asset "$derivatives/probe-6000.glb" "$trial"
      ;;
    *,medium,*) need_asset "$derivatives/probe-6000.glb" "$trial" ;;
  esac
}

capture_optional() {
  if command -v "$1" >/dev/null 2>&1; then
    "$@" || printf '%s exited %s\n' "$1" "$?"
  else
    printf '%s unavailable\n' "$1"
  fi
}

query_native_display() {
  xrandr --display "$display" --current && DISPLAY="$display" xdpyinfo >/dev/null
}

write_inputs() {
  local out=$1 trial=$2 repeat=$3 order=$4 asset_root=$5
  printf '%s\n' 'version = 1' "display.mode = $display_mode" 'display.size = 1920x1080' \
    'display.vsync = off' > "$out/settings.txt" || return 1
  # The app can update its settings file. Keep the requested settings as evidence.
  cp -- "$out/settings.txt" "$out/settings-run.txt" || return 1
  {
    printf 'trial=%s\nrepeat=%s\norder=%s\ndisplay_kind=%s\ndisplay=%s\nsha=%s\nasset_root=%s\n' \
      "$trial" "$repeat" "$order" "$display_kind" "$display" "$sha" "$asset_root" &&
      uname -srmo &&
      LC_ALL=C lscpu &&
      capture_optional powerprofilesctl get
  } > "$out/host.txt" 2>&1 || return 1
  if [[ $display_kind == native ]]; then
    query_native_display >> "$out/host.txt" 2>&1 || return 1
  fi
}

start_sampler() {
  local out=$1
  if command -v nvidia-smi >/dev/null 2>&1; then
    : > "$out/vram.csv" && : > "$out/vram.log" || return 1
    nvidia-smi --query-gpu=timestamp,index,name,driver_version,memory.total,memory.used,pstate --format=csv -l 1 \
      > "$out/vram.csv" 2> "$out/vram.log" &
    sampler_pid=$!
  else
    printf '%s\n' 'nvidia-smi unavailable; VRAM was not sampled' > "$out/vram.log" || return 1
  fi
}

stop_sampler() {
  local stopping=no
  [[ -n $sampler_pid ]] || return 0
  if kill "$sampler_pid" 2>/dev/null; then stopping=yes; fi
  sampler_exit=0
  wait "$sampler_pid" 2>/dev/null || sampler_exit=$?
  sampler_pid=
  # Continuous sampling should end only when we stop it.
  [[ $stopping == yes && ( $sampler_exit == 0 || $sampler_exit == 143 ) ]]
}

interrupt() {
  interrupted=$1
  if [[ -n $walker_pid ]]; then kill "$walker_pid" 2>/dev/null || true; fi
}

publish() {
  if ! printf '%s\n' "$@" >> "$report"; then
    error "cannot write aggregate report '$report'; check permissions and free space"
    return 1
  fi
  printf '%s\n' "$@"
}

combine() {
  # Status precedence is independent of the order in which the trials finish.
  case "$aggregate:$1" in
    2:*|*:2) aggregate=2 ;;
    3:*|*:3) aggregate=3 ;;
    4:*|*:4) aggregate=4 ;;
  esac
}

run_trial() {
  local trial=$1 repeat=$2 order=$3 tag out asset_root created=no
  local walker_rc=not-run summary_rc=not-run status=harness-failed code=2 detail= sampler_failed=no
  sampler_exit=not-run
  tag="soldier-${trial//,/-}-r$repeat-o$order-$batch"
  out="$playtest/walk-$tag"
  asset_root=$derivatives
  if [[ $trial == *,stock,* ]]; then asset_root=$stock; fi

  if [[ -n $interrupted ]]; then
    publish "$tag status=not-run code=3 ($interrupted)" || aggregate=2
    return
  fi

  # Allocate a fresh directory, even for repeats of an identical input batch.
  if mkdir -- "$out"; then
    created=yes
    if ! write_inputs "$out" "$trial" "$repeat" "$order" "$asset_root"; then
      detail='cannot record settings or host/display evidence; check host.txt, display access and disk space'
    elif ! start_sampler "$out"; then
      detail='cannot write VRAM evidence; check permissions and free space'
    elif [[ -z $interrupted ]]; then
      # Timing uses the walker's exclusive GPU lock and allows a native display.
      PWQ_GPU_TARGET= AETHERFALL_SOLDIER_PROBE_ASSETS="$asset_root" AETHERFALL_SOLDIER_PROBE_TRACE="$out/probe.csv" \
        "$walk" -t "$tag" -c "$tree" -b "$binary" "${display_args[@]}" \
        -f -g -T 100 -r 'Game ready' -i 'waitlog:Soldier\sprobe\swarmed\sassets:90 sleep:42' \
        -- "${walk_still_flags[@]}" --skip-menu --settings "$out/settings-run.txt" --gpu-quality 2 --soldier-probe "$trial" \
        > "$out/walker.log" 2>&1 &
      walker_pid=$!
      if [[ -n $interrupted ]]; then interrupt "$interrupted"; fi
      walker_rc=0
      wait "$walker_pid" || walker_rc=$?
      if [[ -n $interrupted ]]; then wait "$walker_pid" 2>/dev/null || true; fi
      walker_pid=
      stop_sampler || sampler_failed=yes

      # Summarize even after a failed walk so partial measurements stay visible.
      summary_rc=0
      python3 "$summarizer" "$out" > "$out/summary.txt" 2>&1 || summary_rc=$?
      if (( walker_rc != 0 )); then
        detail="walker exited $walker_rc; see walker.log and game.log"
        cat -- "$out/walker.log" >&2
      elif ! cat -- "$out/summary.txt"; then
        detail='cannot read summary.txt; check permissions and free space'
      else
        case $summary_rc in
          0) status=complete; code=0 ;;
          2) status=invalid; detail='invalid evidence; see summary.txt' ;;
          3) status=incomplete; code=3; detail='incomplete evidence; see summary.txt' ;;
          4) status=over-budget; code=4; detail='over budget; see summary.txt' ;;
          *) status=invalid; detail="unexpected summarizer exit $summary_rc; expected 0, 2, 3 or 4; see summary.txt" ;;
        esac
      fi
    fi
  else
    detail="cannot create fresh evidence directory '$out'; check permissions and free space"
  fi
  stop_sampler || sampler_failed=yes
  if [[ $sampler_failed == yes ]]; then
    status=harness-failed
    code=2
    detail="VRAM sampler stopped unexpectedly (exit $sampler_exit); see vram.log${detail:+; $detail}"
  fi
  if [[ -n $interrupted ]]; then
    status=harness-failed
    code=2
    detail="interrupted by $interrupted${detail:+; $detail}"
  fi

  if [[ $created == yes ]] &&
    ! printf 'tag=%s\nstatus=%s\ncode=%s\nwalker_exit=%s\nsummary_exit=%s\nsampler_exit=%s\ndetail=%s\n' \
      "$tag" "$status" "$code" "$walker_rc" "$summary_rc" "$sampler_exit" "$detail" > "$out/trial-status.txt"; then
    status=harness-failed
    code=2
    detail="cannot write trial-status.txt${detail:+; $detail}"
  fi
  publish "$tag status=$status code=$code walker_exit=$walker_rc summary_exit=$summary_rc" \
    "  evidence: $out${detail:+$'\n  note: '$detail}" || aggregate=2
  combine "$code"
}

if (( $# == 1 )) && [[ $1 == --help || $1 == -h ]]; then usage; exit 0; fi
if (( $# < 6 )); then
  usage >&2
  fail "expected at least 6 arguments, got $#"
fi
display_kind=$1 display=$2 derivatives=$3 stock=$4 rounds=$5
shift 5
trials=("$@")

case $display_kind in
  native)
    [[ $display =~ ^:[0-9]+(\.[0-9]+)?$ ]] || fail "native mode requires a local X display such as :0, got '$display'"
    display_args=(-d "$display")
    display_mode=fullscreen
    ;;
  xvfb)
    [[ $display == - ]] || fail "xvfb mode creates its own display; pass '-' instead of '$display'"
    display_args=(-S 1920x1080)
    display_mode=windowed
    ;;
  *) fail "unknown display kind '$display_kind'; use native or xvfb" ;;
esac
[[ $rounds =~ ^[1-3]$ ]] || fail "ROUNDS must be 1, 2 or 3, got '$rounds'"
[[ $derivatives == /* ]] || fail "DERIVATIVE_DIR must be an absolute path, got '$derivatives'"
[[ $stock == /* ]] || fail "STOCK_DIR must be an absolute path, got '$stock'"
for trial in "${trials[@]}"; do validate_trial "$trial"; done

need_cmd git 'install Git to record the checkout revision'
need_cmd python3 'install Python 3 to run the soldier probe summarizer'
for cmd in mkdir mktemp cp cat uname; do need_cmd "$cmd" 'install coreutils to record trial evidence'; done
need_cmd lscpu 'install util-linux to record CPU details'
if [[ $display_kind == native ]]; then
  need_cmd xrandr 'install the X11 RandR utility for native display checks'
  need_cmd xdpyinfo 'install X11 display utilities for the walker'
else
  need_cmd Xvfb 'install Xvfb for a private display or use native mode with an existing X display'
fi

[[ -n ${PWQ_TREE:-} ]] || fail 'set PWQ_TREE to the checkout under test'
tree=$(CDPATH= cd -- "$PWQ_TREE" && pwd -P) || fail "cannot access PWQ_TREE '$PWQ_TREE'; use the checkout under test"
sha=$(git -C "$tree" rev-parse --verify HEAD) || fail "cannot resolve HEAD in '$tree'; use a Git checkout with a commit"
playtest="$tree/target/playtest"
binary=target/playtest/aetherfall
[[ -f $tree/$binary && -x $tree/$binary ]] ||
  fail "missing executable '$tree/$binary'; provide the playtest build with the soldier-probe feature"
summarizer="$tree/tools/summarize_soldier_probe.py"
[[ -f $summarizer && -r $summarizer ]] ||
  fail "summarizer '$summarizer' is missing or unreadable; use a checkout with the soldier probe summarizer"
walk="${DF_FACTORY:-${HOME:-}/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[[ -f $walk && -x $walk ]] ||
  fail "walker '$walk' is missing or not executable; set DF_FACTORY to the Dark Factory checkout and check permissions"
if [[ $display_kind == native ]]; then
  query_native_display >/dev/null ||
    fail "cannot query display '$display'; verify the display number, X session and XAUTHORITY"
fi

mkdir -p -- "$playtest" || fail "cannot create '$playtest'; check permissions and free space"
# Keep the batch report alongside the trial evidence under the walk-* layout.
report_dir=$(mktemp -d "$playtest/walk-soldier-batch-XXXXXXXX") ||
  fail "cannot create an aggregate evidence directory in '$playtest'; check permissions and free space"
batch=${report_dir##*/walk-soldier-batch-}
report="$report_dir/aggregate.txt"
publish "soldier probe aggregate: $report" "sha=$sha display_kind=$display_kind display=$display rounds=$rounds" || exit 2

unset ROADSIDE_WALK_OUT
sampler_pid=
sampler_exit=not-run
walker_pid=
interrupted=
trap stop_sampler EXIT
trap 'interrupt SIGTERM' TERM
trap 'interrupt SIGINT' INT

aggregate=0
for ((repeat = 1; repeat <= rounds; repeat++)); do
  for ((order = 0; order < ${#trials[@]}; order++)); do
    index=$order
    if (( repeat % 2 == 0 )); then index=$(( ${#trials[@]} - order - 1 )); fi
    run_trial "${trials[index]}" "$repeat" "$order"
  done
done
if [[ -n $interrupted ]]; then
  publish "aborted: interrupted by $interrupted" || aggregate=2
  aggregate=2
fi
acceptance=no
if (( aggregate == 0 )); then acceptance=yes; fi
publish "exit: $aggregate" "acceptance: $acceptance" || exit 2
exit "$aggregate"
