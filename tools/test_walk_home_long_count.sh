#!/bin/sh
# Exercise the adapter with a fake walker and checker. Run with sh.
set -eu

adapter=$(cd "$(dirname "$0")" && pwd -P)/walk_home_long_count.sh
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

export PWQ_TREE="$scratch/fake checkout"
export DF_FACTORY="$scratch/fake factory"
export XDG_DATA_HOME="$scratch/player data"
export ROADSIDE_WALK_OUT="$scratch/unrelated walk"
export WALK_TEST_ROOT="$scratch"
out="$PWQ_TREE/target/playtest/walk-home-long-count"
runner="$DF_FACTORY/integrations/roadside/walk/walk.sh"
fixture=crates/af_home/tests/fixtures/long_count_day10
mkdir -p "$(dirname "$runner")" "$PWQ_TREE/$(dirname "$fixture")" "$PWQ_TREE/tools" \
    "$out/data/aetherfall" "$XDG_DATA_HOME/aetherfall" "$ROADSIDE_WALK_OUT"
printf 'player settings\n' > "$XDG_DATA_HOME/aetherfall/settings.txt"
printf 'unrelated log\n' > "$ROADSIDE_WALK_OUT/game.log"
printf 'fixture replay\n' > "$PWQ_TREE/$fixture.log"
printf 'fixture hashes\n' > "$PWQ_TREE/$fixture.hashes"

printf '%s\n' -t home-long-count -c "$PWQ_TREE" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home ready' -i 'waitlog:Home\sreplay\sdone\s2400:90 sleep:1 shot:tender_open key:Escape:0.1 sleep:1 shot:day10_dusk' -s '0.5 1' -T 75 -- \
    --no-frame-rate --reduce-motion --no-edge-pan --short-splash --no-sky-flashes --no-sound --still-people --no-sky \
    --home-replay "$fixture.log" --speed 16 > "$scratch/expected-args"

cat > "$runner" <<'SH'
#!/bin/sh
set -eu
[ "$(pwd -P)" = "$PWQ_TREE" ]
[ -z "${ROADSIDE_WALK_OUT:-}" ]
printf '%s\n' "$@" > "$WALK_TEST_ROOT/actual-args"
diff -u "$WALK_TEST_ROOT/expected-args" "$WALK_TEST_ROOT/actual-args"

out="$PWQ_TREE/target/playtest/walk-home-long-count"
for path in game.log frames.csv home-long-count-tender_open.png home-long-count-day10_dusk.png; do
    if [ -e "$out/$path" ]; then
        printf 'fake walker found stale output: %s\n' "$out/$path" >&2
        exit 1
    fi
done
printf '%s\n' 'game.clouds = off' 'game.tooltips = off' 'game.next_step = off' | diff -u - "$out/data/aetherfall/settings.txt"
touch "$WALK_TEST_ROOT/runner-called"
[ "$RUNNER_STATUS" -eq 0 ] || exit "$RUNNER_STATUS"
if [ "$WRITE_GAME_LOG" = yes ]; then
    printf 'fresh game log\n' > "$out/game.log"
fi
SH
chmod +x "$runner"

cat > "$PWQ_TREE/tools/check_home_long_count.py" <<'PY'
import os
from pathlib import Path
import sys

root = Path(os.environ["PWQ_TREE"])
log = root / "target/playtest/walk-home-long-count/game.log"
hashes = root / "crates/af_home/tests/fixtures/long_count_day10.hashes"
Path(os.environ["WALK_TEST_ROOT"], "checker-called").touch()
assert Path.cwd() == root
assert sys.argv[1:] == [str(log), str(hashes)]
assert hashes.read_text() == "fixture hashes\n"
if not log.exists():
    sys.exit(38)
assert log.read_text() == "fresh game log\n"
sys.exit(int(os.environ["CHECKER_STATUS"]))
PY

run_case() {
    name=$1 runner_status=$2 checker_status=$3 write_game_log=$4 expected=$5
    rm -f -- "$scratch/runner-called" "$scratch/checker-called"
    for path in data/aetherfall/settings.txt game.log frames.csv home-long-count-tender_open.png \
        home-long-count-day10_dusk.png; do
        printf 'stale\n' > "$out/$path"
    done

    actual=0
    (cd "$scratch" && RUNNER_STATUS=$runner_status CHECKER_STATUS=$checker_status \
        WRITE_GAME_LOG=$write_game_log sh "$adapter" -s '0.5 1' -T 75) || actual=$?
    if [ "$actual" -ne "$expected" ]; then
        printf '%s: expected exit %s, got %s\n' "$name" "$expected" "$actual" >&2
        exit 1
    fi
    [ -f "$scratch/runner-called" ]
    if [ "$runner_status" -eq 0 ]; then
        [ -f "$scratch/checker-called" ]
    else
        [ ! -e "$scratch/checker-called" ]
    fi
    [ "$(cat "$XDG_DATA_HOME/aetherfall/settings.txt")" = 'player settings' ]
    [ "$(cat "$ROADSIDE_WALK_OUT/game.log")" = 'unrelated log' ]
    printf 'ok - %s\n' "$name"
}

run_case 'spaced paths, forwarded arguments and isolated settings' 0 0 yes 0
run_case 'runner failure skips the checker and preserves its exit status' 23 0 yes 23
run_case 'checker failure preserves its exit status' 0 37 yes 37
run_case 'a successful runner cannot reuse a stale game log' 0 0 no 38
