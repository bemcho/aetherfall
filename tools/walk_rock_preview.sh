#!/bin/sh
set -eu

tree=${PWQ_TREE:-$PWD}
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
tag=rock-preview
size=1280x720
out="$tree/target/playtest/walk-$tag"
log="$out/game.log"
font_report="$out/font-audit.txt"

# Sample the startup camera and light before opening any preview or changing light.
# On first battle entry, pin the X11 window for the firefight walk's Bellwether box drag.
steps='waitlog:Home\sready:30 sleep:1 shot:home-start
sleep:2 shot:home-start-later
key:Escape:0.2 sleep:1 shot:home-pause sleep:2 shot:home-pause-later
key:Escape:0.2 sleep:1 shot:home-resumed
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\sdawn$:30 sleep:1 shot:home-light-dawn
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\snight$:30 sleep:1 shot:home-light-night
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\soriginal$:30 sleep:1 shot:home-light-original
key:F6:0.2 waitlog:(?:^|:\s)Home\ssky\senabled$:30 sleep:1 shot:sky-on
key:F6:0.2 waitlog:(?:^|:\s)Home\ssky\sdisabled$:30 sleep:1 shot:sky-off
key:F7:0.2 waitlog:(?:^|:\s)Home\soverview\sopened$:30 sleep:1 shot:home-overview
key:F7:0.2 waitlog:(?:^|:\s)Home\soverview\sclosed$:30
key:F8:0.2 waitlog:(?:^|:\s)Science\sBench\sopened$:30 sleep:1 shot:bench-open
key:F5:0.2 waitlog:(?:^|:\s)Science\sBench\sadvanced$:30 sleep:1 shot:bench-progress
key:F8:0.2 waitlog:(?:^|:\s)Science\sBench\sclosed$:30 sleep:1 shot:home-closed
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\sdawn$:30
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\snight$:30 sleep:1 shot:home-light-night-before-battle
key:F9:0.2 waitlog:Game\sready:30 resize:roadside:1280:720 sleep:1 shot:battle-1
at:60:80 sleep:0.2 drag:1:1160:600:0.6 waitlog:^\S+\s+INFO\s+\S+:\sBox\sselected\s4\ssquads$:15 sleep:0.5 shot:battle-1-selected
key:F9:0.2 waitlog:Home\sready:30 sleep:1 shot:home-return-1
key:F9:0.2 waitlog:Game\sready:30 sleep:1 shot:battle-2
key:F9:0.2 waitlog:Home\sready:30 sleep:1 shot:home-return-2
key:F8:0.2 waitlog:(?:^|:\s)Science\sBench\sopened$:30 sleep:1 shot:bench-return
key:F8:0.2 waitlog:(?:^|:\s)Science\sBench\sclosed$:30'
# F12 is active in battle. Quit from the final Rock City view via Pause.
steps="$steps
key:Escape:0.2 sleep:0.5 key:Down:0.2 sleep:0.3 key:Down:0.2 sleep:0.3 key:Return:0.2
sleep:0.5 key:Right:0.2 sleep:0.3 key:Return:0.2"

# A reused output directory can still contain evidence from a prior run.
rm -f -- "$font_report"
started=$(mktemp)
trap 'rm -f -- "$started"' EXIT
ROADSIDE_WALK_OUT= AF_FONT_AUDIT=1 NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "$size" \
    -r 'Home ready' -i "$steps"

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
expected='Agent playtest quit shortcut: F12
Home ready
Home light dawn
Home light night
Home light original
Home sky enabled
Home sky disabled
Home overview opened
Home overview closed
Science Bench opened
Science Bench advanced
Science Bench closed
Home light dawn
Home light night
Game ready
Box selected 4 squads
Home ready
Game ready
Home ready
Science Bench opened
Science Bench closed'
actual=$(awk -v expected="$expected" '
    BEGIN {
        count = split(expected, lines, "\n")
        for (i = 1; i <= count; i++) markers[lines[i]] = 1
    }
    {
        sub(/^[^[:space:]]+[[:space:]]+INFO[[:space:]]+[^[:space:]]+: /, "")
        if ($0 in markers || /^Box selected [0-9]+ squads$/) print
    }
' "$log")
if [ "$actual" != "$expected" ]; then
    printf '%s\n' "Unexpected Rock City preview log sequence in $log" "$actual" >&2
    exit 1
fi

pause_samples='home-start-later home-pause home-pause-later home-resumed'
for shot in home-start $pause_samples home-light-dawn home-light-night home-light-original \
    sky-on sky-off home-overview bench-open bench-progress home-closed home-light-night-before-battle \
    battle-1 battle-1-selected home-return-1 battle-2 home-return-2 bench-return; do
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

python3 "$(dirname "$0")/check_rock_preview.py" "$out"
python3 "$(dirname "$0")/check_font_audit.py" "$log" --home --report "$font_report"

printf '%s\n' "$actual" 'Rock City preview completed two round trips and exited cleanly.'
