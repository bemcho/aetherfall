#!/bin/sh
# Opt-in queue command: sh tools/walk_retained_fonts.sh
set -eu

tree=${PWQ_TREE:?Run this adapter in the playtest queue}
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
steps='waitlog:Agent\splaytest\squit\sshortcut:\sF12:10 sleep:2 shot:match'

check_log() {
    # The Match HUD exercises the body and mono faces on startup.
    awk '
        BEGIN {
            settings = "Display settings: file=" ENVIRON["XDG_DATA_HOME"] "/aetherfall/settings.txt mode="
        }
        {
            gsub(/\033\[[0-9;]*m/, "")
            line = tolower($0)
        }
        /(^|[[:space:]])ERROR([[:space:]]|:)/ ||
        line ~ /panicked at|asset .*not found|asset (error|missing)|error (loading|reading) asset/ ||
        line ~ /(failed to|could not) (load|read) (asset|font)/ ||
        line ~ /bevy_asset.*(error|failed|not found|missing)/ {
            print "Game or asset error: " $0
            failed = 1
        }
        /Game ready$/ { ready = 1 }
        /Agent playtest quit shortcut: F12$/ { quit = 1 }
        /Display settings: file=/ {
            if (index($0, settings)) private_settings = 1
            else {
                print "Settings outside the walk data directory: " $0
                failed = 1
            }
        }
        /Font audit run .*face=unknown-fallback/ {
            print "Fallback font observed: " $0
            failed = 1
        }
        /Font audit run entity=[^[:space:]]+ line=[0-9]+ run=[0-9]+ face="Inter" weight=400 index=0$/ { inter = 1 }
        /Font audit run entity=[^[:space:]]+ line=[0-9]+ run=[0-9]+ face="IBM Plex Mono" weight=500 index=0$/ { mono = 1 }
        END {
            if (!ready || !quit) print "Missing Game ready or F12 shortcut evidence"
            if (!private_settings) print "Missing private settings evidence"
            if (!inter) print "Missing shaped Inter Regular evidence"
            if (!mono) print "Missing shaped IBM Plex Mono Medium evidence"
            exit (failed || !ready || !quit || !private_settings || !inter || !mono)
        }
    ' "$1"
}

run_case() (
    scenario=$1
    shift
    out=$(mktemp -d "$tree/target/playtest/walk-retained-$scenario.XXXXXX")
    tag=${out##*/walk-}
    log="$out/game.log"
    shot="$out/$tag-match.png"

    # The walker uses the tag directory in command mode and owns the F12 exit.
    export ROADSIDE_WALK_OUT= BEVY_ASSET_ROOT="$tree" AF_FONT_AUDIT=1 NO_COLOR=1
    export XDG_DATA_HOME="$out/data" XDG_CONFIG_HOME="$out/config"
    export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
    printf '%s\n' "Retained $scenario evidence directory $out"
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
        -r 'Game ready' -i "$steps" -- "$@"

    if [ ! -f "$log" ] || [ ! -s "$log" ]; then
        printf '%s\n' "Missing retained walk log $log" >&2
        exit 1
    fi
    if ! check_log "$log" >&2; then
        printf '%s\n' "Retained $scenario walk failed evidence checks in $log" >&2
        exit 1
    fi
    if [ ! -f "$shot" ] || [ ! -s "$shot" ]; then
        printf '%s\n' "Missing retained walk screenshot $shot" >&2
        exit 1
    fi
    printf '%s\n' "Retained $scenario walk observed bundled Inter Regular and IBM Plex Mono Medium and exited cleanly"
)

mkdir -p "$tree/target/playtest"
run_case skeleton --scenario data/scenarios/skeleton.ron
run_case sink-flood --skip-menu --scenario data/scenarios/sink_flood_and_fall.ron --speed 8
