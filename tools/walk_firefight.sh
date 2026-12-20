#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# M3 acceptance walk. pwq verify supplies the existing playtest binaries.
# For tracer review, queue this script with --contact-zoom 200 or --contact-zoom 1500.
# For the HUD edge ping, use --offscreen-ping.
set -eu
export LC_ALL=C

tag=firefight
contact_zoom=
offscreen_ping=0
look_tick=0
speed=2
hold_delay=8
late_delay=24
loss_wait='waitlog:Sim\s[0-9]+\x3a\sSquadLost.*cause\x3a\sCombat:90'
case ${1:-} in
    --contact-zoom)
        case ${2:-} in
            200|1500) contact_zoom=$2 ;;
            *) printf 'firefight: --contact-zoom requires 200 or 1500 metres\n' >&2; exit 2 ;;
        esac
        shift 2
        tag="firefight-${contact_zoom}m"
        # Leave the 260 m view in place through selection, recall and attack-move.
        look_tick=320
        look_view="-291 0 $contact_zoom"
        ;;
    --offscreen-ping)
        shift
        tag=firefight-ping
        offscreen_ping=1
        speed=1
        hold_delay=16
        # At 20 Hz the late wait adds about 640 ticks after Hold near tick 600.
        late_delay=32
        # Look at the West home deck, 309 m west of the Bellwether fight.
        look_tick=245
        look_view='-600 0 200'
        ;;
esac

tree=${PWQ_TREE:?run this walk through pwq verify}
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$tree/target/playtest/walk-$tag"
scenario=data/scenarios/plateau_firefight.ron
fixture=crates/af_sim/tests/fixtures/plateau_firefight
for file in "$scenario" "$fixture.log" "$fixture.hashes"; do
    if [ ! -s "$file" ]; then
        printf 'firefight: missing scenario or golden fixture from B025: %s\n' "$file" >&2
        exit 1
    fi
done

# Use the queue's output for this tag and require fresh evidence for every shot.
artifacts="game.log frames.csv firefight.log firefight.hashes
    $tag-start.png $tag-selected.png $tag-recalled.png
    $tag-attack_mode.png $tag-advancing.png $tag-contact.png
    $tag-holding.png $tag-late.png"
if [ -n "$contact_zoom" ]; then
    artifacts="$artifacts $tag-tracers.png"
fi
if [ "$offscreen_ping" -eq 1 ]; then
    artifacts="$artifacts $tag-ping.png"
fi
rm -f -- "$out/data/aetherfall/settings.txt"
for artifact in $artifacts; do
    rm -f -- "$out/$artifact"
done

# Pacing comes from the window and from input processed by the game. Keep each
# key held through its acknowledgement so a slow frame can't swallow the press.
steps='
    resize:roadside:1280:720
    waitlog:(^|\x3a\S*\s)Game\sready$:15
    waitlog:(^|\x3a\S*\s)Battle\sframe\spresented\sat\s1280x720$:15 shot:start
    at:60:80 drag:1:1160:600:0.6
    waitlog:(^|\x3a\S*\s)Box\sselected\s4\ssquads$:15 shot:selected
    down:Control_L down:1
    waitlog:(^|\x3a\S*\s)Control\sgroup\s1\sstored\s4\ssquads$:5
    up:1 up:Control_L
    at:1030:140 drag:1:100:60:0.4
    waitlog:(^|\x3a\S*\s)Box\sselected\s0\ssquads$:15
    down:1
    waitlog:(^|\x3a\S*\s)Control\sgroup\s1\srecalled\s4\ssquads$:5 shot:recalled
    up:1 at:640:360 down:a
    waitlog:(^|\x3a\S*\s)Attack\smove\sarmed\sfor\s4\ssquads$:5 shot:attack_mode
    up:a
'
if [ "$offscreen_ping" -eq 1 ]; then
    # Pace the click from the mortar volley at 199 using a separate log cursor.
    # Capture on the HUD event, then take a second shot while the marker blinks.
    steps="$steps"'    wait-ping-volley
    drag:1:0:0:0.2 shot:advancing
    waitlog:Ping\x3a\sunder\sattack\sSquad\(SquadId\([1-4]\)\)$:45 shot:ping
    sleep:0.2 shot:contact
'
else
    steps="$steps"'    drag:1:0:0:0.2 sleep:1 shot:advancing
    waitlog:Ping\x3a\sunder\sattack:45
'
    if [ -n "$contact_zoom" ]; then
        # Allow ten ticks for the tick 320 look to settle. West hits can
        # skip from 326 to 388, so accept contact through tick 399.
        # Start a fresh log cursor after the contact capture. Keep the loss
        # check on that cursor so it still requires a loss after the volley.
        loss_wait=wait-zoom-loss
        steps="$steps"'    waitlog:(^|\x3a\S*\s)Sim\s3[3-9][0-9]\x3a\sUnderAttack\s\{\sseat\x3a\sWest,:15 shot:contact
    wait-zoom-volley shot:tracers
'
    else
        steps="$steps"'    shot:contact
'
    fi
fi
steps="$steps    sleep:$hold_delay key:h:0.2 sleep:0.5 shot:holding
    $loss_wait
    sleep:$late_delay shot:late
"

# East's two waves are tick-scripted. West acts through the window.
first_wave='Move(squads:[6,7],to:(island:1,layer:Deck,cell:(col:44,row:37)),attack:true)'
second_wave='Move(squads:[5,8],to:(island:1,layer:Deck,cell:(col:40,row:37)),attack:true)'
script="0 look -291 0 260; 100 cmd east $first_wave"
if [ "$look_tick" -gt 0 ]; then
    script="$script; $look_tick look $look_view"
fi
script="$script; 900 cmd east $second_wave"

# Use the walker's X11 helper override so the start checkpoint blocks the next
# input batch until the captured window contains a frame. A queued present can
# still leave a blank window, even at the expected resolution.
walk_dir=$(dirname "$(readlink -f "$walk")")
x11=$(python3 "$walk_dir/x11_tools.py")
helpers=$(mktemp -d)
trap 'rm -rf -- "$helpers"' EXIT
cat > "$helpers/capture.sh" <<'CAPTURE'
#!/bin/sh
for output do :; done
case ${output##*/} in
    "$FIREFIGHT_TAG-start.png") exec python3 - "$@" ;;
    *) exec "$FIREFIGHT_X11/capture.sh" "$@" ;;
esac <<'PYTHON'
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

from PIL import Image

# Release can precede presentation, so use a separate cursor for this wait.
sys.dont_write_bytecode = True
sys.path.insert(0, os.environ["FIREFIGHT_WALK_DIR"])
from steps import wait_for_log

log = Path(os.environ["FIREFIGHT_OUT"]) / "game.log"
try:
    ready = wait_for_log(log, 0, re.compile(r"(?:^|:\S*\s)Game ready$"), 15)
    wait_for_log(log, ready, re.compile(r"(?:^|:\S*\s)Battle shown after [0-9]+ ms$"), 15)
except ValueError as error:
    sys.exit(f"firefight: {error}")

*selection, output = sys.argv[1:]
output = Path(output)
capture = Path(os.environ["FIREFIGHT_X11"]) / "capture.sh"
deadline = time.monotonic() + 15
try:
    with TemporaryDirectory(dir=output.parent) as scratch:
        probe = Path(scratch) / output.name
        while (remaining := deadline - time.monotonic()) > 0:
            shot = subprocess.run([capture, *selection, probe], check=True,
                                  stdout=subprocess.PIPE, text=True, timeout=remaining)
            with Image.open(probe, formats=("PNG",)) as frame:
                # Sample the battle viewport away from window edges and HUD.
                if frame.size == (1280, 720) and any(
                    low != high for low, high in frame.crop((320, 180, 960, 540)).convert("RGB").getextrema()
                ):
                    probe.replace(output)
                    print(shot.stdout.replace(str(probe), str(output)), end="")
                    sys.exit(0)
            time.sleep(min(0.05, max(0, deadline - time.monotonic())))
except subprocess.TimeoutExpired:
    pass
except (OSError, subprocess.CalledProcessError) as error:
    sys.exit(f"firefight: startup capture failed: {error}")
sys.exit(f"firefight: no visible 1280x720 battle frame within 15 s for {output}")
PYTHON
CAPTURE
chmod +x "$helpers/capture.sh"
if [ "$offscreen_ping" -eq 1 ] || [ -n "$contact_zoom" ]; then
    cat > "$helpers/xinput.py" <<'PYTHON'
import os
from pathlib import Path
import runpy
import sys

source = Path(os.environ["FIREFIGHT_X11"]) / "xinput.py"
args = sys.argv[1:]
zoom_wait = args and args[0] in ("wait-zoom-volley", "wait-zoom-loss")
if zoom_wait or "wait-ping-volley" in args:
    import re
    import time

    sys.dont_write_bytecode = True
    sys.path.insert(0, os.environ["FIREFIGHT_WALK_DIR"])
    from steps import wait_for_log

    path = Path(os.environ["FIREFIGHT_OUT"]) / "game.log"

if zoom_wait:
    cursor = Path(__file__).with_name("volley-end")
    waiting_for_volley = args.pop(0) == "wait-zoom-volley"
    event = "VolleyFired" if waiting_for_volley else "SquadLost"
    suffix = "" if waiting_for_volley else r".*cause: Combat \}$"
    pattern = re.compile(r"(?:^|:\S*\s)Sim ([0-9]+): " + event + r" \{" + suffix)
    deadline = time.monotonic() + (15 if waiting_for_volley else 90)
    try:
        with path.open("rb") as log:
            if waiting_for_volley:
                # Events written during the screenshot are already stale.
                checkpoint = log.read()
                offset = len(checkpoint)
                tick = max(map(int, re.findall(rb"Sim ([0-9]+):", checkpoint)))
            else:
                offset, tick = map(int, cursor.read_text().split())
                log.seek(offset)
            while (remaining := deadline - time.monotonic()) > 0:
                end = wait_for_log(path, offset, pattern, remaining)
                line = log.read(end - offset).splitlines()[-1].decode(errors="replace")
                offset = end
                event_tick = int(pattern.search(line)[1])
                if event_tick >= 900:
                    sys.exit(f"firefight: expected {event} before the second wave at tick 900")
                if event_tick > tick:
                    if waiting_for_volley:
                        cursor.write_text(f"{end} {event_tick}")
                    break
            else:
                sys.exit(f"firefight: timed out waiting for {event} after tick {tick}")
    except (OSError, ValueError) as error:
        sys.exit(f"firefight: {error}")
    if not args:
        sys.exit(0)
elif "wait-ping-volley" in args:
    from datetime import datetime
    import subprocess

    barrier = args.index("wait-ping-volley")
    # Deliver the A release before waiting. The arm step may have advanced the
    # walker's cursor past the volley, so read from the fresh log's beginning.
    subprocess.run([sys.executable, source, *args[:barrier]], check=True)
    try:
        end = wait_for_log(path, 0, re.compile(r"(?:^|:\S*\s)Sim 199: VolleyFired \{"), 20)
        with path.open("rb") as log:
            line = log.read(end).rstrip(b"\r\n").rsplit(b"\n", 1)[-1]
        timestamp = re.sub(rb"\x1b\[[0-9;]*m", b"", line).split()[0].decode()
        # Python 3.10 needs a numeric UTC offset and can parse a date plus
        # an offset as a naive datetime, so require a zone for the Z form.
        has_utc_suffix = timestamp.endswith("Z")
        volley_time = datetime.fromisoformat(timestamp[:-1] + "+00:00" if has_utc_suffix else timestamp)
        if has_utc_suffix and volley_time.tzinfo is None:
            raise ValueError(f"Invalid isoformat string: {timestamp!r}")
        # At 1x the 1.55 s delay, button hold and input overhead target tick 235.
        # If arming followed the volley, spend only the remaining time waiting.
        delay = volley_time.timestamp() + 1.55 - time.time()
    except (OSError, ValueError) as error:
        sys.exit(f"firefight: tick-199 ping volley: {error}")
    time.sleep(max(0, min(1.55, delay)))
    args = args[barrier + 1:]

sys.argv = [str(source), *args]
runpy.run_path(str(source), run_name="__main__")
PYTHON
else
    ln -s "$x11/xinput.py" "$helpers/xinput.py"
fi
walk_status=0
FIREFIGHT_TAG="$tag" FIREFIGHT_X11="$x11" FIREFIGHT_WALK_DIR="$walk_dir" FIREFIGHT_OUT="$out" \
X11_APP_SCREENSHOT="$helpers" \
ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,aetherfall::input=debug,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Game ready' -f -i "$steps" "$@" -- "${walk_still_flags[@]}" --skip-menu --seat west --seed 1 --speed "$speed" \
    --scenario "$scenario" --record "$out/firefight.log" --script "$script" || walk_status=$?

if [ -f "$out/game.log" ] && grep -q 'Battle loading cover expired after' "$out/game.log"; then
    printf '%s\n' 'firefight: the battle opened at the cover limit. A slow start (around 9 frames per second) can legitimately reach this limit. This run cannot verify renderer readiness and does not imply a cover fault.' >&2
    if [ "$walk_status" -eq 0 ]; then
        exit 1
    fi
fi
if [ "$walk_status" -ne 0 ]; then
    exit "$walk_status"
fi

for artifact in $artifacts; do
    if [ ! -f "$out/$artifact" ] || [ ! -s "$out/$artifact" ]; then
        printf 'firefight: missing or empty evidence: %s\n' "$out/$artifact" >&2
        exit 1
    fi
done

require_match() {
    if ! grep -m 1 -E -- "$1" "$2"; then
        printf 'firefight: missing %s in %s\n' "$3" "$2" >&2
        exit 1
    fi
}

# The log prefix can have ANSI colour codes between the module colon and space.
require_match '(^|:[^ ]* )Game ready$' "$out/game.log" 'ready marker'
require_match '(^|:[^ ]* )Agent playtest quit shortcut: F12$' "$out/game.log" 'quit shortcut marker'
require_match '(^|:[^ ]* )Sim [0-9]+: VolleyFired \{' "$out/game.log" 'volley'
require_match '(^|:[^ ]* )Sim [0-9]+: SquadLost \{.*cause: Combat \}$' "$out/game.log" 'combat loss'
require_match '(^|:[^ ]* )Ping: under attack ' "$out/game.log" 'under-attack ping'

# The simulation and HUD log separately. Compare the first hit and first ping
# by target so either log line can be written first in the same frame.
if [ "$offscreen_ping" -eq 1 ] && ! awk -v look_tick="$look_tick" '
    !target && /(^|:[^ ]* )Sim [0-9]+: UnderAttack \{ seat: West, what: Squad\(SquadId\([1-4]\)\) \}$/ {
        match($0, /Sim [0-9]+:/)
        incoming_tick = substr($0, RSTART + 4) + 0
        target = $(NF - 1)
    }
    !ping && /(^|:[^ ]* )Ping: under attack Squad\(SquadId\([1-4]\)\)$/ {
        ping = $NF
    }
    END { exit !(incoming_tick > look_tick && ping == target) }
' "$out/game.log"; then
    printf 'firefight: expected first incoming fire after the off-screen look at tick %s and a ping for the same West squad in %s\n' "$look_tick" "$out/game.log" >&2
    exit 1
fi

# The initial box select also logs "Selected 4 squads". Require a group 1
# acknowledgement for each key action in sequence, including the actual count.
if ! awk '
    /(^|:[^ ]* )Game ready$/ { ready = 1 }
    /(^|:[^ ]* )Battle shown after [0-9]+ ms$/ {
        if (ready && !shown && stage < 2) shown = 1
        else bad = 1
    }
    /(^|:[^ ]* )Battle frame presented at 1280x720$/ {
        if (ready && !stage) stage = 1
        else bad = 1
    }
    /(^|:[^ ]* )Box selected [0-9]+ squads$/ {
        if (stage == 1 && shown && /Box selected 4 squads$/) stage = 2
        else if (stage == 3 && /Box selected 0 squads$/) stage = 4
        else bad = 1
    }
    /(^|:[^ ]* )Control group 1 stored [0-9]+ squads$/ {
        if (stage == 2 && /stored 4 squads$/) stage = 3
        else bad = 1
    }
    /(^|:[^ ]* )Control group 1 recalled [0-9]+ squads$/ {
        if (stage == 4 && /recalled 4 squads$/) stage = 5
        else bad = 1
    }
    /(^|:[^ ]* )Selected [0-9]+ squads$/ && (stage == 4 || stage == 5) {
        if (stage == 5 && /Selected 4 squads$/) stage = 6
        else bad = 1
    }
    /(^|:[^ ]* )Attack move armed for [0-9]+ squads$/ {
        if (stage == 6 && /armed for 4 squads$/) stage = 7
        else bad = 1
    }
    END { exit !(stage == 7 && !bad) }
' "$out/game.log"; then
    printf 'firefight: expected battle presentation and release, box select 4, group 1 store 4, clear to 0, recall 4 and attack-move arming in %s\n' "$out/game.log" >&2
    exit 1
fi

# Get an independent replay endpoint. Window recordings publish on the
# 40-tick cadence from data/balance.ron, so the final frame can be between hashes.
replay_until=$(awk -F, '
    NR == 1 {
        for (i = 1; i <= NF; i++) {
            if ($i == "tick") tick_col = i
            if ($i == "seen") seen_col = i
        }
        next
    }
    tick_col && seen_col {
        if ($tick_col !~ /^[0-9]+$/ || $tick_col + 0 < last_tick) {
            bad = 1
            next
        }
        last_tick = $tick_col + 0
        if (!first_tick && last_tick > 0) {
            first_tick = last_tick
            seen = $seen_col
        }
    }
    END {
        if (bad || !first_tick || seen !~ /^2$/) exit 1
        print last_tick - last_tick % 40
    }
' "$out/frames.csv") || {
    printf 'firefight: expected ordered frame ticks and 2 seen at the first positive tick in %s\n' "$out/frames.csv" >&2
    exit 1
}

# West uses only the window inputs. East uses only the two staged commands,
# stamped one tick after the script times. Their order relative to West can vary.
if ! awk -F, -v first="$first_wave" -v second="$second_wave" -v until="$replay_until" \
    -v look_tick="$look_tick" -v offscreen_ping="$offscreen_ping" '
    /^\(tick:/ {
        tick = substr($1, 7) + 0
        if ($1 !~ /^\(tick:[1-9][0-9]*$/ || tick < last_tick) bad = 1
        last_tick = tick
        if ($2 == "seat:West") {
            west++
            if (west == 1 && /,action:Move\(squads:\[1,2,3,4\],to:\(island:1,layer:Deck,cell:\(col:37,row:37\)\),attack:true\)\)$/) {
                move_tick = tick
                next
            }
            if (west == 2 && tick > move_tick && /,action:Hold\(squads:\[[1-4](,[1-4])*\]\)\)$/) next
        } else if ($2 == "seat:East") {
            east++
            if (east == 1 && $0 == "(tick:101,seat:East,action:" first ")") next
            if (east == 2 && $0 == "(tick:901,seat:East,action:" second ")") next
        }
        bad = 1
    }
    END {
        if (look_tick && move_tick > look_tick) exit 1
        if (offscreen_ping && move_tick == look_tick) exit 1
        exit !(west == 2 && east == 2 && !bad && last_tick < until)
    }
' "$out/firefight.log"; then
    printf 'firefight: expected West deck-centre attack-move then Hold and both scripted East waves covered by the frame trace in %s\n' "$out/firefight.log" >&2
    if [ -n "$contact_zoom" ]; then
        printf 'firefight: the attack-move must be stamped by the contact look at tick %s\n' "$look_tick" >&2
    elif [ "$offscreen_ping" -eq 1 ]; then
        printf 'firefight: the attack-move must be stamped before the off-screen look at tick %s\n' "$look_tick" >&2
    fi
    exit 1
fi

headless=target/playtest/af-headless
"$headless" replay "$out/firefight.log" --hashes "$out/firefight.hashes" --until "$replay_until"
"$headless" replay "$fixture.log" --hashes "$fixture.hashes" --until 3600
