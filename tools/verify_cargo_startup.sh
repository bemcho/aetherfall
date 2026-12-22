#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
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

# Refuse a reused evidence directory so no previous capture can satisfy this run.
mkdir -- "$out"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET BEVY_ASSET_ROOT

# Validate the walker checkpoints independently of Bevy's window trace.
check_captures() {
  python3 - "$expected" "$@" <<'PY'
from os import SEEK_END
from pathlib import Path
from stat import S_ISREG
import sys

from PIL import Image

PNG_IEND = b"\x00\x00\x00\x00IEND\xae\x42\x60\x82"


def capture_time(path, expected, launch_time):
    try:
        info = path.lstat()
        if not S_ISREG(info.st_mode):
            raise SystemExit(f"{path}: not a regular PNG file")
        if info.st_mtime_ns <= launch_time:
            raise SystemExit(f"{path}: capture was not written after this Cargo launch")
        with path.open("rb") as capture:
            with Image.open(capture, formats=("PNG",)) as image:
                width, height = image.size
                if f"{width}x{height}" != expected:
                    raise SystemExit(f"{path}: expected {expected} PNG, got {width}x{height}")
                image.verify()

            # Pillow's verify stops before checking IEND and does not decode pixels.
            capture.seek(-len(PNG_IEND), SEEK_END)
            if capture.read(len(PNG_IEND)) != PNG_IEND:
                raise ValueError("missing or damaged IEND chunk")
            with Image.open(capture, formats=("PNG",)) as image:
                image.load()
    except FileNotFoundError:
        raise SystemExit(f"{path}: missing PNG capture") from None
    except (OSError, EOFError, SyntaxError, ValueError, Image.DecompressionBombError) as error:
        raise SystemExit(f"{path}: cannot decode PNG ({error})") from None
    return info.st_mtime_ns


expected = sys.argv[1]
launch, startup, settings = map(Path, sys.argv[2:])
try:
    receipt = launch.lstat()
except OSError as error:
    raise SystemExit(f"{launch}: cannot read Cargo launch receipt ({error.strerror})") from None
if not S_ISREG(receipt.st_mode) or not receipt.st_size:
    raise SystemExit(f"{launch}: expected a nonempty regular Cargo launch receipt")

# --launch writes this receipt before exec. The walker finishes each capture
# before driving the next input step against the same client window.
startup_time = capture_time(startup, expected, receipt.st_mtime_ns)
settings_time = capture_time(settings, expected, receipt.st_mtime_ns)
if settings_time <= startup_time:
    raise SystemExit(f"{settings}: must be captured after {startup}")
PY
}

settings_panel_visible() {
  # At the forced 1x scale, the Display tab, focused Mode row and Apply button
  # give the Settings panel three brass faces. The Home Pause menu
  # only highlights one row. Use the same brass mask as the dialog walk.
  convert "$1" -gravity north -crop 600x460+0+0 +repage -colorspace sRGB \
    -fx 'r >= 0.60 && r-g >= 0.06 && g-b >= 0.15 ? 1 : 0' \
    -depth 8 -colorspace gray -define connected-components:verbose=true \
    -connected-components 8 null: | awk '
      $5 == "gray(255)" && $2 ~ /^[0-9]+x[0-9]+\+[0-9]+\+[0-9]+$/ {
        split($2, box, /[x+]/)
        w = box[1]; h = box[2]; left = box[3]; top = box[4]
        if (h < 28 || h > 58 || $4 < 0.65 * w * h) next
        # Display, Mode and Apply start at y=40, 96 and 308 at 1920x1080.
        if (left < 35 || left > 55) next
        if (w >= 60 && w <= 110 && top >= 30 && top <= 50) tab = 1
        if (w >= 480 && top >= 86 && top <= 106) mode = 1
        if (w >= 480 && top >= 298 && top <= 318) apply = 1
      }
      END {
        if (!tab || !mode || !apply) exit 1
      }'
}

fail() {
  printf 'CARGO STARTUP FAIL form=%s: %s\n' "$1" "$2" | tee -a "$out/summary.txt" >&2
}

# Called as `probe FORM || status=1`, which disables errexit here: check every step.
probe() {
  local form=$1 case_dir="$out/$1"
  local log="$case_dir/game.log" settings="$case_dir/data/aetherfall/settings.txt"
  local walk_log="$out/$form.walk.log"
  local startup_shot="$case_dir/cargo-$form-startup.png"
  local settings_shot="$case_dir/cargo-$form-settings.png"
  local display="Display settings: file=$settings mode=windowed size=$expected window=$expected"
  local traces line capture_error
  local steps='sleep:2 shot:startup key:Escape:0.1 sleep:0.5 key:Up:0.1 key:Up:0.1 key:Return:0.1 sleep:1 at:4:4 sleep:0.2 shot:settings'
  steps+=' key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5 key:F9:0.2 waitlog:Game\sready:30'

  # Before launching the game, walk.sh reads a scratch-save seed from its incoming
  # data home. Point that read inside the job as well. -S always creates a new Xvfb.
  # Capture live Home and its Settings before editing anything. Return through
  # Pause to Home, then enter battle so the walker can quit with F12.
  if ! XDG_DATA_HOME="$out" XAUTHORITY=/dev/null PWQ_GPU_TARGET= ROADSIDE_WALK_OUT="$case_dir" \
    "$walk" -t "cargo-$form" -c "$tree" -b "$launcher" -S 2560x1440 \
      -r 'Home shown after' -i "$steps" \
      -- --launch "$form" "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" 2>&1 | tee "$walk_log"; then
    # A virtual workspace may reject bare cargo run before a game starts.
    if [[ $form == root && -s $case_dir/launch.txt ]] &&
      grep -Eq '^error: `cargo run` could not determine which binary to run\.' "$log" &&
      ! grep -Eq 'Home ready|Game ready|Display settings:|Agent playtest quit shortcut:' "$log"; then
      grep -E '^error:|^available binaries:' "$log" >&2
      printf 'CARGO STARTUP SKIP form=root: Cargo requires a binary selection; see %s\n' \
        "$log" | tee -a "$out/summary.txt"
      return
    fi
    fail "$form" "Cargo launch, Settings walk or F12 shutdown failed; see $walk_log and $log"
    if [[ -f $log ]]; then tail -n 40 "$log" >&2; fi
    return 1
  fi

  if ! grep -Fq 'Home ready' "$log" || ! grep -Fq 'Game ready' "$log"; then
    fail "$form" "missing Home or Match readiness in $log"
    return 1
  fi
  if ! grep -Eq 'Home view: live Home at tick [0-9]+ hash [0-9a-f]{16}$' "$log"; then
    fail "$form" "the plain launch did not open live Home in $log"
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
  if ! capture_error=$(check_captures "$case_dir/launch.txt" "$startup_shot" "$settings_shot" 2>&1); then
    fail "$form" "$capture_error"
    return 1
  fi
  if ! settings_panel_visible "$settings_shot"; then
    fail "$form" "the Settings Display panel was not detected in $settings_shot"
    return 1
  fi
  printf 'CARGO STARTUP PASS form=%s: saved windowed %s applied, Home and Settings captured at %s, F12 shutdown exited cleanly, saved mode and size retained\n' \
    "$form" "$expected" "$expected" | tee -a "$out/summary.txt"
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
