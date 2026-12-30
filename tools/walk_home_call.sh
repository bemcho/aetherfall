#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# M12 Call walk, the Home part (R066, M12 Task 15). pwq verify supplies the playtest binaries.
# A new Month from day 1 to the Weighing gate: the script assigns Long Count, the walker keeps its
# Trial closed, files Planet on the Tender card, passes Nadia's box and the Sealing banner, and Home
# runs to the gate.
# Then af-headless applies an explicit Home report to a committed fixture. That part is
# deterministic fixture evidence, not a live round trip.
#
# Not checked here: Home holds at the gate because this walk has a `--home-script`, and the trip to
# the Weighing is built only without one. tools/walk_month_end.sh plays the live round trip.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
headless=target/playtest/af-headless
fixture=crates/af_home/tests/fixtures/tender_each_area_planet.log
out="$tree/target/playtest/walk-home-call"
log="$out/game.log"
# A scratch save: the player's own save is never written.
save="$out/home-call.ron"
fixture_report="$out/fixture-report.ron"
fixture_run="$out/fixture-home-run.txt"
if [ ! -s "$fixture" ]; then
    printf 'home-call: missing or empty fixture: %s\n' "$fixture" >&2
    exit 1
fi

# The walker gives the game a private XDG_DATA_HOME at $out/data.
rm -f -- "$out/data/aetherfall/settings.txt" "$log" "$out/frames.csv" \
    "$out/home-call-trial.png" "$out/home-call-proved.png" "$out/home-call-nadia.png" \
    "$out/home-call-banner.png" "$out/home-call-gate.png" "$save" "$fixture_report" "$fixture_run"
mkdir -p -- "$out/data/aetherfall"
walk_settings >"$out/data/aetherfall/settings.txt"

# Long Count's Trial asks at the dawn of day 5 (tick 960) and pauses Home at tick 961. Right picks
# the closed Trial and Return sends it.
# Long Count proves at the dusk of day 10 (tick 2340). Home pauses itself at tick 2341 with the
# Tender card open. A scripted filing at 2341 would close the card within a frame or two, so the
# walker files: at 1280x720 the Planet seal is centred at (640, 412), and (1100, 616) is on
# Confirm. The Call opens at the dawn of day 15 (3360). Return passes Nadia's box, and Return on
# the banner runs Home to the gate (3600) in one frame, whose event lines follow its save line.
steps='sleep:1 key:equal:0.1 waitlog:Home\sspeed:\s3x$:15'
steps="$steps waitlog:Home\s960:\sPromptOpened\(Trial\s:60 sleep:1 key:Right:0.1 sleep:0.5 shot:trial"
steps="$steps key:Return:0.1 waitlog:Home\s961:\sTrialChosen\s:15 sleep:0.5"
steps="$steps key:equal:0.1 waitlog:Home\sspeed:\s3x\$:15"
steps="$steps waitlog:Home\s2340:\sProjectDone\s.*PLA-2c:90 sleep:1 shot:proved"
steps="$steps at:640:412 drag:1:0:0:0.1 sleep:0.5 at:1100:616 drag:1:0:0:0.1"
steps="$steps waitlog:Home\s2341:\sTenderFiled\s:15"
steps="$steps key:equal:0.1 waitlog:Home\sspeed:\s3x\$:15"
steps="$steps waitlog:Home\s3360:\sPromptOpened\(Call\):60 sleep:1 shot:nadia"
steps="$steps key:Return:0.1 sleep:1 shot:banner"
steps="$steps key:Return:0.1 waitlog:Home\s3600:\sPromptOpened\(AwaitResult\):15 sleep:1 shot:gate"

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-call -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home shown after' -i "$steps" "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --new --home-debug --home-save "$save" --speed 16 \
    --home-script '1 Dismiss(StartCard);1 Assign(bench: 0, job: Research(discovery: "PLA-2c"))'

# Fails the walk unless file $1 has a line containing the fixed text $2.
require_text() {
    if ! grep -Fq -- "$2" "$1"; then
        printf 'home-call: no line containing %s in %s\n' "$2" "$1" >&2
        exit 1
    fi
}

# Fails the walk unless exactly one line of the game log matches the extended regular expression $1.
require_once() {
    count=$(grep -Ec -- "$1" "$log" || true)
    if [ "$count" != 1 ]; then
        printf 'home-call: %s lines matching %s in %s, expected 1\n' "$count" "$1" "$log" >&2
        exit 1
    fi
}

# Fails the walk if the game log has a line containing the fixed text $1.
refuse_text() {
    if grep -Fq -- "$1" "$log"; then
        printf 'home-call: a line containing %s in %s\n' "$1" "$log" >&2
        exit 1
    fi
}

require_once 'Home ready'
require_once 'PromptOpened\(Trial '
require_text "$log" 'Home 960: PromptOpened(Trial { discovery: "PLA-2c" })'
require_once 'TrialChosen '
require_text "$log" 'Home 961: TrialChosen { discovery: "PLA-2c", manner: Closed, by_default: false }'
require_text "$log" 'Home 2340: PromptOpened(Tender)'
require_text "$log" 'Home 2341: TenderFiled { faction: Tidewardens, area: Planet, by_keepers: false }'
require_text "$log" 'Home 2400: TenderFiled { faction: Ironcrown, area: People, by_keepers: false }'
require_once 'Home [0-9]+: Called'
require_text "$log" 'Home 3360: PromptOpened(Call)'
# The run to the gate stepped through the dusk of day 15.
require_text "$log" 'Home 3540: Dusk'
# Held steps at the gate add no hash line.
require_once 'Home 3600 hash'
require_once 'Home 3600: PromptOpened\(AwaitResult\)'
refuse_text 'Game ready'
refuse_text 'panicked'

# The gate's own save is logged before that frame's events, so the F12 quit save, which comes
# later at the same tick, cannot stand in for it.
gate_save=$(awk -v saved="Home 3600: saved $save hash " '
    index($0, "Home 3600: PromptOpened(AwaitResult)") { exit }
    at = index($0, saved) { print substr($0, at + length(saved), 16); exit }
' "$log")
if [ -z "$gate_save" ] || [ ! -s "$save" ]; then
    printf 'home-call: no gate save of %s in %s\n' "$save" "$log" >&2
    exit 1
fi
printf 'home-call: Tender, Nadia, Sealing and the gate; gate save hash %s\n' "$gate_save"

# Deterministic Home fixture, not a live round trip: a made-up report is applied at the gate of
# the committed Planet log. The Say then holds day 16 at tick 3601, as the log does not answer it.
cat > "$fixture_report" <<'EOF'
// A made-up Home report for the home-call walk's fixture replay. No battle produced it.
(
    winner: Some(Tidewardens),
    reason: Timeout,
    end_tick: 36000,
    standing: (tidewardens: 1050, ironcrown: 450),
    anchors_destroyed: (tidewardens: 3, ironcrown: 2),
    hands_lost: (tidewardens: 2, ironcrown: 3),
    aether_at_bell: (tidewardens: 410, ironcrown: 280),
)
EOF
"$headless" home-run --log "$fixture" --report "$fixture_report" --until-day 16 \
    --print events > "$fixture_run"
require_text "$fixture_run" 'Home 3600: WeighingRecorded { result: Weighed }'
require_text "$fixture_run" 'Home 3600: DayBegan { day: 16 }'
require_text "$fixture_run" 'home-run: weighing recorded at tick 3600: Weighed'
require_text "$fixture_run" 'home-run: stopped at tick 3601, day 16'
printf 'home-call: deterministic Home fixture (not a live round trip): report Weighed, day 16 began\n'
