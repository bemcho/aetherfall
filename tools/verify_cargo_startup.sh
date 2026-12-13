#!/usr/bin/env bash
# U019 startup on private Xvfb with seeded windowed 1920x1080 settings.
#   pwq test -- --cargo-startup
set -euo pipefail

tree=${PWQ_TREE:?run this probe through pwq}
out=${PWQ_OUT:?run this probe through pwq}/cargo-startup
expected=1920x1080
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-${PWQ_JOBS:?run this probe through pwq}}
export CARGO_NET_OFFLINE=true CARGO_TERM_COLOR=never RUSTUP_AUTO_INSTALL=0
export NO_COLOR=1 RUST_LOG=warn,aetherfall=info,gt_playtest=info
cd -- "$tree"

# walk.sh calls this executable with the private display and its per-form data directory.
if [[ ${1:-} == --launch ]]; then
  form=${2:?--launch needs root, member or package}
  shift 2
  selection=()
  case $form in
    root) ;;
    member) cd crates/aetherfall ;;
    package) selection=(-p aetherfall) ;;
    *) printf 'unknown Cargo form: %s\n' "$form" >&2; exit 2 ;;
  esac
  case_dir="$out/$form"
  data_home="$case_dir/data"
  if [[ $out != /* || ${ROADSIDE_WALK_OUT:-} != "$case_dir" ||
    ${XDG_DATA_HOME:-} != "$data_home" || ! ${DISPLAY:-} =~ ^:[0-9]+$ ]]; then
    printf 'Cargo launch requires the private walk display and data directory\n' >&2
    exit 2
  fi
  export XDG_CONFIG_HOME="$case_dir/config" XDG_CACHE_HOME="$case_dir/cache"
  export XDG_STATE_HOME="$case_dir/state" XDG_RUNTIME_DIR="$case_dir/runtime"
  export ALSA_CONFIG_PATH=/dev/null WINIT_X11_SCALE_FACTOR=1
  unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY WAYLAND_SOCKET
  install -d -m 700 "$data_home/aetherfall" "$XDG_RUNTIME_DIR"
  printf '%s\n' 'display.mode = windowed' "display.size = $expected" \
    | tee "$case_dir/settings.before.txt" > "$data_home/aetherfall/settings.txt"

  # Let the workspace's Cargo config supply the asset root. Use pwq's Cargo on PATH.
  unset BEVY_ASSET_ROOT
  {
    printf 'DISPLAY=%s\nXDG_DATA_HOME=%s\ncwd=%s\n' "$DISPLAY" "$data_home" "$PWD"
    printf '%q ' cargo run "${selection[@]}" -- "$@"
    printf '\n'
  } > "$case_dir/launch.txt"
  exec cargo run "${selection[@]}" -- "$@"
fi

if (($#)) || [[ $out != /* ]]; then
  printf 'usage: pwq test -- --cargo-startup\n' >&2
  exit 2
fi

factory=${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}
walk="$factory/integrations/roadside/walk/walk.sh"
launcher="$tree/tools/verify_cargo_startup.sh"
if [[ ! -x $walk ]]; then
  printf 'missing walker: %s\n' "$walk" >&2
  exit 2
fi
if [[ ! -x $launcher ]]; then
  printf '%s must be executable (git mode 100755): walk.sh runs it as the game binary\n' \
    "$launcher" >&2
  exit 2
fi

mkdir -- "$out"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET BEVY_ASSET_ROOT

# Check the client capture independently of Bevy's window trace.
png_size() {
  python3 - "$1" <<'PY'
import struct
import sys

with open(sys.argv[1], "rb") as image:
    header = image.read(24)
if len(header) != 24 or header[:8] != b"\x89PNG\r\n\x1a\n" or header[12:16] != b"IHDR":
    raise SystemExit(f"{sys.argv[1]}: invalid PNG header")
width, height = struct.unpack(">II", header[16:24])
print(f"{width}x{height}")
PY
}

fail() {
  printf 'CARGO STARTUP FAIL form=%s: %s\n' "$1" "$2" | tee -a "$out/summary.txt" >&2
}

# Called as `probe FORM || status=1`, which disables errexit here: check every step.
probe() {
  local form=$1 case_dir="$out/$1"
  local log="$case_dir/game.log" settings="$case_dir/data/aetherfall/settings.txt"
  local walk_log="$out/$form.walk.log"
  local shot="$case_dir/cargo-$form-startup.png"
  local display="Display settings: file=$settings mode=windowed size=$expected window=$expected"
  local traces line dims

  # Before launching the game, walk.sh reads a scratch-save seed from its incoming
  # data home. Point that read inside the job as well. -S always creates a new Xvfb.
  # Capture ordinary Home startup, then enter battle so the walker can quit with F12.
  if ! XDG_DATA_HOME="$out" XAUTHORITY=/dev/null PWQ_GPU_TARGET= ROADSIDE_WALK_OUT="$case_dir" \
    "$walk" -t "cargo-$form" -c "$tree" -b "$launcher" -S 2560x1440 \
      -r 'Home ready' -i 'sleep:2 shot:startup key:F9:0.2 waitlog:Game\sready:30' \
      -- --launch "$form" --no-sound 2>&1 | tee "$walk_log"; then
    # A virtual workspace may reject bare cargo run before a game starts.
    if [[ $form == root && -s $case_dir/launch.txt ]] &&
      grep -Eq '^error: `cargo run` could not determine which binary to run\.' "$log" &&
      ! grep -Eq 'Home ready|Game ready|Display settings:|Agent playtest quit shortcut:' "$log"; then
      grep -E '^error:|^available binaries:' "$log" >&2
      printf 'CARGO STARTUP SKIP form=root: Cargo requires a binary selection; see %s\n' \
        "$log" | tee -a "$out/summary.txt"
      return
    fi
    fail "$form" "Cargo startup or F12 shutdown failed; see $walk_log and $log"
    if [[ -f $log ]]; then tail -n 40 "$log" >&2; fi
    return 1
  fi

  if ! grep -Fq 'Home ready' "$log" || ! grep -Fq 'Game ready' "$log"; then
    fail "$form" "missing Home or Match readiness in $log"
    return 1
  fi
  if ! traces=$(sed -n 's/^.*Display settings: /Display settings: /p' "$log") || [[ -z $traces ]]; then
    fail "$form" "no display settings trace in $log"
    return 1
  fi
  printf '%s startup trace:\n%s\n' "$form" "$traces"
  while IFS= read -r line; do
    if [[ $line != "$display" ]]; then
      fail "$form" "FALLBACK: expected $display; observed $line"
      return 1
    fi
  done <<< "$traces"
  if ! grep -Fq 'Agent playtest quit shortcut: F12' "$log"; then
    fail "$form" "no F12 quit shortcut line in $log"
    return 1
  fi
  if ! grep -Fxq 'display.mode = windowed' "$settings" ||
    ! grep -Fxq "display.size = $expected" "$settings"; then
    fail "$form" "the saved display values were lost from $settings"
    return 1
  fi
  dims=$(png_size "$shot") || dims='missing or not a PNG'
  if [[ $dims != "$expected" ]]; then
    fail "$form" "the client window screenshot $shot is $dims, expected $expected"
    return 1
  fi
  printf 'CARGO STARTUP PASS form=%s: saved windowed %s applied, window and screenshot %s, F12 shutdown exited cleanly, saved mode and size retained\n' \
    "$form" "$expected" "$dims" | tee -a "$out/summary.txt"
}

printf 'Cargo startup probe evidence: %s\n' "$out"
# Compile under the queue timeout before the walk starts its shorter readiness timer.
if ! cargo build -p aetherfall 2>&1 | tee "$out/build.log"; then
  fail build "could not prepare the dev binary; see $out/build.log"
  exit 1
fi

status=0
probe root || status=1
probe member || status=1
probe package || status=1
printf 'Cargo startup probe evidence: %s\n' "$out"
exit "$status"
