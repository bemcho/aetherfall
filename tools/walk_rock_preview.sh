#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
set -eu

tree=${PWQ_TREE:-$PWD}
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
tag=rock-preview
size=1280x720
out="$tree/target/playtest/walk-$tag"
log="$out/game.log"
font_report="$out/font-audit.txt"
tools_dir=$(dirname "$0")
startup_shots='home-warmup-early home-warmup-later home-start home-start-later'

# On return either line can come first. Consume two matches on the shared
# cursor, then require one of each in the full log below.
return_wait='waitlog:(?:^|:\s)(Game\sready|Battle\sshown\safter\s0\sms)$:30'

# Every return to Home re-warms the 203-part city under a cover and logs
# `Home ready` once, when that cover clears. Wait for both in order so input
# never lands under the cover.
home_return_wait='waitlog:(?:^|:\s)New\sRock\sCity\sshown:\s203\sparts$:30
waitlog:Home\sready:30'

# Shadows and lighting can still move a second after a scene change, so each shot
# that the checker compares against a "nearly unchanged" limit is a burst: the shot
# and two more, half a second apart, enough for a few frames to render between them.
# The checker takes the first frame that equals its successor (settled_frame).
burst_gap=0.5
burst_shots='home-start home-start-later home-pause home-pause-later home-resumed
home-light-original home-light-night home-light-night-before-battle sky-off sky-on
bench-open bench-progress home-closed home-return-1 home-return-2 bench-return vista-start'

# Even with --still-people the hour changes the crowd size and the lamps.
# Hold the clock for pictures. Let it earn one Bench day and run again for F5,
# which advances one full day only when the clock is running.
hold='key:space:0.1 waitlog:(?:^|:\s)Home\sspeed:\spaused$:15'
resume='key:space:0.1 waitlog:(?:^|:\s)Home\sspeed:\s1x$:15'
clock_day_wait='waitlog:(?:^|:\s)Home\s[0-9]+\x3a\sBenchDay\s\{\sbench\x3a\sBenchId\(1\),:90'

# Sample the warmup and the two startup frames at the same hour.
# On first battle entry, pin the X11 window for the firefight walk's Bellwether box drag.
steps='waitlog:Home\sready:30 '"$hold"' sleep:1 shot:home-warmup-early
sleep:2 shot:home-warmup-later sleep:2 shot:home-start sleep:2 shot:home-start-later
'"$resume"' key:Escape:0.2 sleep:1 shot:home-pause sleep:2 shot:home-pause-later
key:Escape:0.2 '"$hold"' sleep:1 shot:home-resumed
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\sdawn$:30 sleep:1 shot:home-light-dawn
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\snight$:30 sleep:1 shot:home-light-night
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\soriginal$:30 sleep:1 shot:home-light-original
key:F6:0.2 waitlog:(?:^|:\s)Home\ssky\sdisabled$:30 sleep:1 shot:sky-off
key:F6:0.2 waitlog:(?:^|:\s)Home\ssky\senabled$:30 sleep:1 shot:sky-on
key:F7:0.2 waitlog:(?:^|:\s)Home\soverview\sopened$:30 sleep:1 shot:home-overview
key:F7:0.2 waitlog:(?:^|:\s)Home\soverview\sclosed$:30
'"$resume $clock_day_wait $hold"'
key:F8:0.2 waitlog:(?:^|:\s)Science\sBench\sopened$:30 sleep:1 shot:bench-open
'"$resume"' key:F5:0.2 waitlog:(?:^|:\s)Science\sBench\sadvanced$:30 '"$hold"' sleep:1 shot:bench-progress
key:F8:0.2 waitlog:(?:^|:\s)Science\sBench\sclosed$:30 sleep:1 shot:home-closed
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\sdawn$:30
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\snight$:30 sleep:1 shot:home-light-night-before-battle
key:F9:0.2 waitlog:Game\sready:30 resize:roadside:1280:720
waitlog:(?:^|:\s)Battle\sshown\safter\s[0-9]+\sms$:30 sleep:1 shot:battle-1
at:60:80 sleep:0.2 drag:1:1160:600:0.6 waitlog:^\S+\s+INFO\s+\S+:\sBox\sselected\s4\ssquads$:15 sleep:0.5 shot:battle-1-selected
key:F9:0.2 '"$home_return_wait"' sleep:1 shot:home-return-1
key:F9:0.2 '"$return_wait $return_wait"' sleep:1 shot:battle-2
key:F9:0.2 '"$home_return_wait"' sleep:1 shot:home-return-2
key:F8:0.2 waitlog:(?:^|:\s)Science\sBench\sopened$:30 sleep:1 shot:bench-return
key:F8:0.2 waitlog:(?:^|:\s)Science\sBench\sclosed$:30
at:640:360 sleep:0.5 shot:vista-start
scroll:-56 sleep:1 shot:vista-wide
drag:3:0:-225:0.8 sleep:0.6 shot:vista-low
at:640:360 drag:3:280:0:0.8 sleep:0.6 shot:vista-orbit'
# F12 is active in battle. Quit from the final Rock City view via Pause.
steps="$steps
key:Escape:0.2 sleep:0.5 key:Up:0.2 sleep:0.3 key:Return:0.2
sleep:0.5 key:Right:0.2 sleep:0.3 key:Return:0.2"

# Expand `shot:NAME` of every burst shot into the shot and its two settle captures.
steps=$(printf '%s\n' "$steps" | awk -v bursts="$burst_shots" -v gap="$burst_gap" '
    BEGIN { count = split(bursts, names, /[[:space:]]+/); for (i = 1; i <= count; i++) burst["shot:" names[i]] = 1 }
    {
        for (i = 1; i <= NF; i++) {
            if ($i in burst) {
                name = substr($i, 6)
                $i = $i " sleep:" gap " shot:" name "-settle-1 sleep:" gap " shot:" name "-settle-2"
            }
        }
        print
    }
')

# A reused output directory can still contain evidence from a prior run.
settings="$out/data/aetherfall/settings.txt"
rm -f -- "$font_report" "$log" "$settings"
# The walk stores SMAA itself, so the default does not matter: TAA moves the picture a little
# every frame, and this walk judges stillness. Gardens Off: Ultra, the default, plants over the
# pictures whose brass is counted and whose change is measured.
mkdir -p -- "${settings%/*}"
walk_settings 'game.gfx_aa = smaa' 'game.gardens = off' > "$settings"
started=$(mktemp)
trap 'rm -f -- "$started"' EXIT
# Let the Table-specific check judge startup, including any early black frame.
walk_status=0
ROADSIDE_WALK_OUT= AF_FONT_AUDIT=1 NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "$size" \
    -r 'Home ready' -F 0 -i "$steps" \
    -- "${walk_still_flags[@]}" --rock-city || walk_status=$?

if [ -f "$log" ] && grep -q 'Battle loading cover expired after' "$log"; then
    printf '%s\n' 'Rock City preview: the battle opened at the cover limit. A slow start (around 9 frames per second) can legitimately reach this limit. This run cannot verify renderer readiness and does not imply a cover fault.' >&2
    if [ "$walk_status" -eq 0 ]; then
        exit 1
    fi
fi
if [ "$walk_status" -ne 0 ]; then
    exit "$walk_status"
fi

# Bevy reports shader and render failures at ERROR. Also catch diagnostics
# printed outside tracing or logged as recoverable shader/pipeline failures.
if ! awk '
    { line = tolower($0) }
    /(^|[[:space:]])ERROR([[:space:]]|:)/ ||
    line ~ /panicked at|wgpu (error|validation error)|shadererror|rendererror/ ||
    line ~ /(shader|render(er| pipeline)?)[^:]* (error|failed|failure)/ ||
    line ~ /(error (processing|compiling|loading)|failed to (process|compile|load)) shader/ {
        print
        failed = 1
    }
    END { exit failed }
' "$log" >&2; then
    printf '%s\n' "Rock City preview game errors in $log" >&2
    exit 1
fi

# Compare all occurrences, including any duplicates the live waits skipped.
rewarm='New Rock City shown: 203 parts'
before_return="Agent playtest quit shortcut: F12
$rewarm
Home ready
Home speed: paused
Home speed: 1x
Home speed: paused
Home light dawn
Home light night
Home light original
Home sky disabled
Home sky enabled
Home overview opened
Home overview closed
Home speed: 1x
Home speed: paused
Science Bench opened
Home speed: 1x
Science Bench advanced
Home speed: paused
Science Bench closed
Home light dawn
Home light night
Game ready
Battle shown
Box selected 4 squads
$rewarm
Home ready"
after_return="$rewarm
Home ready
Science Bench opened
Science Bench closed"
expected="$before_return
Battle shown after 0 ms
Game ready
$after_return"
ready_first="$before_return
Game ready
Battle shown after 0 ms
$after_return"
actual=$(awk -v expected="$expected" '
    BEGIN {
        count = split(expected, lines, "\n")
        for (i = 1; i <= count; i++) markers[lines[i]] = 1
    }
    {
        sub(/^[^[:space:]]+[[:space:]]+INFO[[:space:]]+[^[:space:]]+: /, "")
        if ($0 in markers || /^Box selected [0-9]+ squads$/ || /^Battle shown after [0-9]+ ms$/) print
    }
' "$log")
# Only the first duration varies. Keep it in the walk output.
sequence=$(printf '%s\n' "$actual" | sed '1,/^Box selected /s/^Battle shown after [0-9][0-9]* ms$/Battle shown/')
if [ "$sequence" != "$expected" ] && [ "$sequence" != "$ready_first" ]; then
    printf '%s\n' "Unexpected Rock City preview log sequence in $log" "$actual" >&2
    exit 1
fi

pause_samples='home-pause home-pause-later home-resumed'
settle_captures=
for shot in $burst_shots; do
    settle_captures="$settle_captures $shot-settle-1 $shot-settle-2"
done
for shot in $startup_shots $pause_samples home-light-dawn home-light-night home-light-original \
    sky-off sky-on home-overview bench-open bench-progress home-closed home-light-night-before-battle \
    battle-1 battle-1-selected home-return-1 battle-2 home-return-2 bench-return \
    vista-start vista-wide vista-low vista-orbit $settle_captures; do
    path="$out/$tag-$shot.png"
    if [ ! -f "$path" ] || [ ! -s "$path" ]; then
        printf '%s\n' "Missing Rock City preview screenshot $path" >&2
        exit 1
    fi
    if [ ! "$path" -nt "$started" ]; then
        printf '%s\n' "Stale Rock City preview screenshot $path" >&2
        exit 1
    fi
done

# Check the format and geometry of the timed and selected captures.
for shot in $pause_samples battle-1-selected; do
    path="$out/$tag-$shot.png"
    if ! geometry=$(identify -regard-warnings -format '%m %wx%h' "$path") || [ "$geometry" != "PNG $size" ]; then
        printf '%s\n' "Expected $size PNG in $path" >&2
        exit 1
    fi
done

python3 -B - "$tools_dir" "$out" $startup_shots <<'PY'
import sys
from pathlib import Path

from PIL import ImageChops

tools, output, *shots = sys.argv[1:]
sys.path.insert(0, tools)
from check_rock_preview import (
    MAX_RESTORED, TABLE, changed_percent, check_bench_clock, check_walk, percent_text, settled_frame,
    table_coverage,
)

directory = Path(output)
warmup_shots = shots[:-2]
# Below the city, where the grey Stillworks block stands once F2 shows the districts. A fresh
# start hides them, so the cloud sea shows here. With the block drawn the brightest channel of
# the strip is at most 61; the cloud sea around the block is at least 105.
STILLWORKS_STRIP = (220, 630, 1020, 660)
MAX_BLOCK_BRIGHTNESS = 85
BLOCK_SHOWN = "district block shown"


def load(shot):
    return settled_frame(directory, shot)


def block_coverage(frame):
    red, green, blue = frame.crop(STILLWORKS_STRIP).split()
    brightest = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    dark = sum(brightest.histogram()[:MAX_BLOCK_BRIGHTNESS + 1])
    return 100 * dark / (brightest.width * brightest.height)


# The log says why a bar moved, so judge it before the pixels.
try:
    for line in check_bench_clock((directory / "game.log").read_text(encoding="utf-8")):
        print(f"Rock City Bench clock: {line}")
except ValueError as error:
    sys.exit(f"Rock City Bench clock: {error}")

try:
    # Require deck coverage across at least half the Table crop. The sky,
    # labels, plot lines and buildings can appear before the deck.
    rendered = {}
    for shot in shots:
        frame = load(shot)
        black = frame.getbbox() is None
        coverage = table_coverage(frame)
        block = block_coverage(frame)
        status = "Table visible"
        if black:
            status = "black frame"
        elif coverage < 50:
            status = "Table missing"
        elif block >= 50:
            status = BLOCK_SHOWN
        print(f"Rock City startup: {shot}: {status} ({coverage:.2f}% Table coverage, "
              f"{block:.2f}% district block coverage)")
        # No frame with the Table may show a block before F2, not even a warmup frame. Without the
        # Table the strip is dark by itself, so nothing can be said there.
        if status == BLOCK_SHOWN:
            raise ValueError(f"{shot}: {status}; the districts start hidden")
        if status == "Table visible":
            rendered[shot] = frame
        elif shot not in warmup_shots or rendered:
            raise ValueError(f"{shot}: {status}; expected two rendered startup samples after warmup")

    # The baseline and later sample are fixed by the walk schedule. Every
    # already-rendered warmup frame also counts as restoration evidence.
    report = check_walk(directory)
    baseline = rendered["home-start"]
    reset = load("home-light-original")
    for shot, frame in rendered.items():
        comparisons = []
        if shot in warmup_shots:
            comparisons.append(("home-start", baseline))
        if shot != "home-start":
            comparisons.append(("home-light-original", reset))
        for target, reference in comparisons:
            changed = changed_percent(frame, reference, TABLE)
            result = f"Startup restoration ({shot} -> {target}): {percent_text(changed)} changed"
            if changed > MAX_RESTORED:
                raise ValueError(f"{result}, expected 0% to {MAX_RESTORED:g}%")
            report.append(result)
    for line in report:
        print(f"Rock City pixels: {line}")
except ValueError as error:
    sys.exit(f"Rock City pixels: {error}")
PY
python3 "$tools_dir/check_font_audit.py" "$log" --home-strict --report "$font_report"

printf '%s\n' "$actual" 'Rock City preview completed two round trips and exited cleanly.'
