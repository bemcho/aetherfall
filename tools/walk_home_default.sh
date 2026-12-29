#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
walk_omit_flag --no-sky-flashes
# Plain-launch walk (owner request 2026-12-17): the game opens live Home without a scene flag, saves the
# Month and opens it again, and F3 shows the Rock City preview over a Month that stands still. pwq
# verify supplies the playtest binary and runs this walk grouped, where the walker adds only
# --agent-playtest to the game's command line. The first run starts with no save, shoots the start
# card, presses Begin with the pointer and plays 60 ticks before F12 quits. The second run uses the
# same command and the same data folder: it must load that save, then goes to the preview and back
# with the clock running. No walk settings file is written here: the first run is a new player's, so
# its log and pictures show the defaults selected for the GPU.
set -eu
export LC_ALL=C

fail() {
    printf 'home-default: %s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'a plain launch takes no arguments'
tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
# An ungrouped walker would add --continue to the launch.
[ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -n "${PWQ_OUT:-}" ] || fail 'run this walk grouped, through pwq verify'
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
tag=home-default
out="$tree/target/playtest/walk-$tag"
log="$out/game.log"
first_log="$out/first-game.log"
# The walker sets XDG_DATA_HOME to <out>/data, so this is the save a plain launch finds.
home_dir="$out/data/aetherfall/home"
save="$home_dir/save.ron"

rm -f -- "$out/data/aetherfall/settings.txt" "$save" "$home_dir"/save.bad*.ron \
    "$log" "$first_log" "$out/$tag"-*.png

plain_launch() {
    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
        -r 'Home shown after' -i "$1" -- "${walk_still_flags[@]}" || fail "Dark Factory walk failed"
    ! grep -Eq '(^|[[:space:]])ERROR[[:space:]]|panicked at' "$log" || fail "an error in $log"
}

require_shots() {
    for shot; do
        [ -s "$out/$tag-$shot.png" ] || fail "missing $out/$tag-$shot.png"
    done
}

# A fresh start must draw the clouds selected for the active GPU preset.
require_the_default_clouds() {
    local startup expected
    startup=$(grep -m 1 'Startup graphics:' "$log") || fail "missing GPU preset in $log"
    case "$startup" in
        *'profile=Minimum '*) expected='limited graphics memory, so Clouds starts Off' ;;
        *'profile=Compact '*) expected='first frame drawn quality=Low |Clouds Low[^:]* cannot draw: ' ;;
        *'profile=Balanced '*) expected='first frame drawn quality=High |Clouds High[^:]* cannot draw: ' ;;
        *'profile=High '*|*'profile=Full '*)
            expected='first frame drawn quality=Ultra |Clouds Ultra[^:]* cannot draw: ' ;;
        *) fail "unknown GPU preset in $startup" ;;
    esac
    grep -Em 1 "Home weather: ($expected)" "$log" >&2 ||
        fail "missing weather evidence for $startup in $log"
}

# Begin spans about y 367-411 and still covers (640, 374) on the start card at 1280x720 (hud.rs spawn_start_card).
steps='waitlog:Home\s0:\sPromptOpened\(StartCard\):30 sleep:1 shot:start-card'
steps="$steps at:640:374 drag:1:0:0:0.1 waitlog:Home\s60\shash\s:45 sleep:1 shot:playing"
plain_launch "$steps"
require_shots start-card playing
require_the_default_clouds
[ -s "$save" ] || fail "the first run left no save at $save"
! grep -Eq 'Home [0-9]+: loaded ' "$log" || fail "the first run loaded a save in $log"
cp -- "$log" "$first_log"

# The loaded Month is paused. Run it, so that only the preview can hold the clock.
steps='waitlog:Home\s[0-9]+:\sloaded\s.*/home/save\.ron\shash\s[0-9a-f]{16}$:60 sleep:2 shot:loaded'
steps="$steps key:0:0.1 waitlog:Home\sspeed:\s1x\$:15 sleep:3"
steps="$steps key:F3:0.2 waitlog:Home\sview:\sRock\sCity\sat\stick\s:15 sleep:5 shot:rock-city"
steps="$steps key:F3:0.2 waitlog:Home\sview:\slive\sHome\sat\stick\s:15 sleep:1 shot:home-again"
steps="$steps waitlog:Home\s120\shash\s:45"
plain_launch "$steps"
require_shots loaded rock-city home-again

awk -v save="$save" '
    function fail(message) {
        print "home-default: " message
        bad = 1
        exit 1
    }
    # The text after the log prefix, as "Home <tick>: saved <path> hash <16 hex>".
    !match($0, /Home ([0-9]+: (saved|loaded) |view: )/) { next }
    { line = substr($0, RSTART); fields = split(line, word, " "); hash = word[fields] }
    FILENAME == ARGV[1] {
        if (word[3] == "saved") { saved_tick = word[2] + 0; saved_hash = hash }
        else if (word[2] == "view:") { first_views++; first_view = line }
        next
    }
    word[3] == "loaded" {
        if (!index(line, " loaded " save " hash ")) fail("loaded another save: " line)
        loaded_tick = word[2] + 0; loaded_hash = hash
    }
    word[2] == "view:" {
        match(line, / at tick [0-9]+ hash /)
        view[++views] = substr(line, 1, RSTART - 1)
        tick[views] = substr(line, RSTART + 9) + 0
        hashes[views] = hash
    }
    END {
        if (bad) exit 1
        if (first_views != 1 || first_view !~ /^Home view: live Home at tick 0 hash /)
            fail("the first run did not open on live Home alone: " first_view)
        if (saved_tick < 60) fail("the first run saved at tick " saved_tick + 0)
        if (loaded_tick != saved_tick || "x" loaded_hash != "x" saved_hash)
            fail("saved tick " saved_tick " hash " saved_hash ", loaded tick " loaded_tick + 0 " hash " loaded_hash)
        if (views != 3 || view[1] != "Home view: live Home" || view[2] != "Home view: Rock City" ||
            view[3] != "Home view: live Home")
            fail("expected live Home, Rock City and live Home, got " views + 0 " views")
        if (tick[1] != loaded_tick || tick[2] <= tick[1])
            fail("the clock did not run from tick " loaded_tick " before F3")
        if (tick[3] != tick[2] || "x" hashes[3] != "x" hashes[2])
            fail("the Month moved under the preview: tick " tick[2] " to " tick[3])
        printf "home-default: saved and loaded at tick %d, the preview held tick %d\n", loaded_tick, tick[2]
    }
' "$first_log" "$log" >&2 || fail "unexpected log evidence in $first_log or $log"

printf '%s\n' 'home-default: a plain launch opened live Home twice, and F3 went to Rock City and back'
