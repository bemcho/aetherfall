#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# M9 Home skeleton walk. pwq verify supplies the existing playtest binaries.
set -eu
export LC_ALL=C

fail() {
    printf 'home-skeleton: %s\n' "$*" >&2
    exit 1
}

require_file() {
    [ -s "$1" ] || fail "missing or empty $1"
}

run_headless() {
    output=$1
    shift
    if ! "$headless" "$@" > "$output" 2> "$output.err"; then
        cat "$output.err" >&2
        fail "af-headless $1 failed"
    fi
    # A data-hash mismatch only warns, even when the log header contains all zeroes.
    if [ -s "$output.err" ]; then
        cat "$output.err" >&2
        fail "af-headless $1 wrote to stderr"
    fi
}

check_log() {
    awk -v cadence="$hash_step" -v end_tick="$ref_end" '
        function fail(message) {
            print "home-skeleton: " message
            bad++
        }
        BEGIN {
            expected[++n] = "Home ready"
            expected[++n] = "Home 0: PromptOpened[(]StartCard[)]"
            expected[++n] = "Home speed: 3x"
            expected[++n] = "Home 180 hash [0-9a-f]+"
            expected[++n] = "Home 240: DayBegan [{] day: 2 [}]"
            expected[++n] = "Home speed: 1x"
            expected[++n] = "Home speed: paused"
            expected[++n] = "Home speed: 1x"
            step = 1
        }
        FILENAME == ARGV[1] {
            if (NF != 2 || $1 !~ /^[1-9][0-9]*$/ || length($2) != 16 || $2 !~ /^[0-9a-f]+$/) {
                fail("malformed headless hash row: " $0)
                next
            }
            if ($1 != ref_tick + cadence) {
                fail("headless hash tick " $1 ", expected " ref_tick + cadence)
            }
            ref_tick = $1 + 0
            hashes[ref_tick] = $2
            next
        }
        /(^|[[:space:]])(Home|Sim) [0-9]+: Refused([[:space:]]|$)/ {
            fail("refused command: " $0)
        }
        /(^|[[:space:]])ERROR[[:space:]]/ || /panicked at/ {
            fail("error: " $0)
        }
        {
            if (step <= n && $0 ~ ("(^|[[:space:]])" expected[step] "$")) {
                step++
            } else if ($0 ~ /(^|[[:space:]])(Home ready|Game ready)$/) {
                # This walk stays at Home. R012 and R013 own the Home-Match round trip.
                fail("unexpected scene marker: " $0)
            }
        }
        match($0, /(^|[[:space:]])Home [0-9]+ hash([[:space:]]|$)/) {
            message = substr($0, RSTART)
            fields = split(message, row, " ")
            tick = row[2] + 0
            if (fields != 4 || row[2] !~ /^[1-9][0-9]*$/ || length(row[4]) != 16 || row[4] !~ /^[0-9a-f]+$/) {
                fail("malformed window hash row: " message)
                next
            }
            if (tick != window_tick + cadence) {
                fail("window hash tick " tick ", expected " window_tick + cadence)
            }
            if (!(tick in hashes)) {
                fail("no headless hash for window tick " tick)
            } else if ("x" hashes[tick] != "x" row[4]) {
                fail("hash mismatch at tick " tick " (window " row[4] ", headless " hashes[tick] ")")
            }
            window_tick = tick
            rows++
        }
        END {
            if (ref_tick != end_tick) {
                fail("headless hashes stop at tick " ref_tick + 0 ", expected " end_tick)
            }
            if (rows < 4 || window_tick < 240) {
                fail("need at least four window hash rows through day 2 (tick 240)")
            }
            if (step <= n) {
                fail("missing or out of order: " expected[step])
            }
            printf "home hash rows %d bad %d\n", rows, bad
            exit (bad != 0)
        }
    ' "$out/headless.hashes" "$log"
}

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$tree/target/playtest/walk-home-skeleton"
log="$out/game.log"
headless=target/playtest/af-headless
fixture=crates/af_home/tests/fixtures/home_clock_days
until_day=5
ref_end=$((until_day * 240)) # af_home::time::TICKS_PER_DAY

require_file "$fixture.log"
require_file "$fixture.hashes"
for executable in "$walk" "$headless" target/playtest/aetherfall; do
    [ -x "$executable" ] || fail "missing executable $executable"
done
hash_step=$(awk 'NR == 2 { print $1; exit }' "$fixture.hashes")
case $hash_step in
    '' | 0* | *[!0-9]*) fail "missing or invalid hash cadence in $fixture.hashes" ;;
esac

# DF sets XDG_DATA_HOME to this walk's data directory. Home has its own explicit save path.
mkdir -p "$out"
rm -f -- "$out/data/aetherfall/settings.txt" "$out/save.ron" \
    "$log" "$out/frames.csv" "$out"/home-skeleton-*.png
mkdir -p -- "$out/data/aetherfall"
walk_settings >"$out/data/aetherfall/settings.txt"

# The app runs on the shipped pack, so the debug log names that pack in place of the fixture's none.
pack_file=packs/slice/pack.ron
require_file "$pack_file"
pack_hash=$(sed -n 's/.*content_hash: "\([^"]*\)".*/\1/p' "$pack_file")
case $pack_hash in
    '' | *[!0-9a-z:]*) fail "cannot read one content_hash from $pack_file" ;;
esac

# The start card holds the clock at tick 1. Debug unlocks 3x from the start.
# Preserve the fixture's other metadata and the single Begin command.
if ! awk -v pack="pack=$pack_hash" '
    NR == 1 { pack_ok = sub(/pack=none$/, pack) }
    { compact = $0; gsub(/[[:space:]]/, "", compact) }
    NR == 2 {
        setup_ok = compact == "(age_seed:1,fast_from_start:false)"
        sub(/false/, "true")
    }
    NR == 3 { command_ok = compact == "(tick:1,action:Dismiss(StartCard))" }
    { print }
    END { exit !(NR == 3 && pack_ok && setup_ok && command_ok) }
' "$fixture.log" > "$out/debug.log"; then
    fail "expected pack=none, seed 1 and one StartCard dismissal at tick 1 in $fixture.log"
fi

run_headless "$out/fixture-replay.out" home-replay "$fixture.log" --hashes "$fixture.hashes"
grep -Ex 'home replay ok: [0-9]+ lines, last [0-9]+ [0-9a-f]{16}' "$out/fixture-replay.out" ||
    fail "missing home replay confirmation"
run_headless "$out/headless.hashes" home-run --log "$out/debug.log" \
    --until-day "$until_day" --print hashes
require_file "$out/headless.hashes"

# life-plaza-close looks at Compass Plaza, 40 m east and 100 m north of the opening focus, at Dawn,
# when all 200 people are out. A middle drag moves the ground 0.97 m a pixel at the opening 970 m.
# Each X11 wheel notch is two winit lines, its press and its release, so scroll:7 zooms to 222 m and
# a second one to 51 m for life-street-close, taken soon after so that Dawn's crowd is still out.
# Stay inside the 5-2,400 m limits: a clamped zoom would not return to 970 m, and the return drag,
# which scales with distance, would miss the opening focus. scroll:-14 undoes both zooms and the drag
# its own before the next shot.
#
# Let the lighting settle at night (tick 180) and dawn (tick 240) before taking shots.
# Only after resumed, clamp to 2,400 m and the southeast corner (600, 400) to
# remove timing drift from the Right key. At 2.4 m/px the drag puts the focus
# at (9.6, 100), beside the plaza gate (8, 100). The final zoom goes into the 5 m stop (30 notches
# of 0.81 would reach it, so 32) and 10 notches back out: 5 / 0.81^10 = 41.1 m. The two need their
# own frames, so a sleep stands between them.
steps='
    resize:roadside:1280:720 center:roadside sleep:2
    waitlog:Home\s0\x3a\sPromptOpened\(StartCard\):15 shot:startcard
    key:Return:0.1 sleep:1 shot:table
    at:640:360 drag:2:-41:103:0.5 sleep:0.3 scroll:7 sleep:5 shot:life-plaza-close
    scroll:7 sleep:2 shot:life-street-close
    scroll:-14 sleep:0.3 at:640:360 drag:2:41:-103:0.5 at:640:360 sleep:0.5
    down:Right sleep:1 up:Right sleep:0.5 shot:panned
    scroll:3 sleep:1 shot:zoomed
    key:equal:0.1 waitlog:Home\sspeed\x3a\s3x$:15
    waitlog:Home\s180\shash\s:45 sleep:2.5 shot:night
    waitlog:Home\s240\x3a\sDayBegan\s\{\sday\x3a\s2\s\}:30 sleep:2 shot:day2
    key:minus:0.1 waitlog:Home\sspeed\x3a\s1x$:15 sleep:0.5
    key:space:0.1 waitlog:Home\sspeed\x3a\spaused$:15 sleep:1 shot:paused
    key:space:0.1 waitlog:Home\sspeed\x3a\s1x$:15 sleep:2 shot:resumed
    at:640:360 scroll:-9 sleep:0.3 down:Right down:Down sleep:0.7 up:Down up:Right sleep:0.3
    at:640:360 drag:2:246:125:1 sleep:0.3 at:640:360 scroll:32 sleep:0.5 scroll:-10 sleep:2 shot:life-plaza-gate
'

ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-skeleton -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home shown after' -f -i "$steps" "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" --home --new --age-seed 1 --home-debug \
    --home-save "$out/save.ron" ||
    fail "Dark Factory walk failed"

require_file "$log"
check_log
grep -E 'Home life: people 200 dogs [1-9][0-9]* groups [1-9][0-9]*$' "$log" ||
    fail "missing the Home life line with 200 people, dogs and groups"
require_file "$out/frames.csv"
set -f
for step in $steps; do
    case $step in shot:*) require_file "$out/home-skeleton-${step#shot:}.png" ;; esac
done
