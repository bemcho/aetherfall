#!/usr/bin/env bash
# The speed suite: every measurement in this folder, one after the other. It is no part of the
# playtest, the gate or any schedule, and runs only when the owner asks for it.
#
#   run_all.sh              every measurement
#   run_all.sh steam taa    only these
#
# A failed measurement does not stop the others; the suite then fails at its end.
set -eu
export LC_ALL=C
folder=$(cd "$(dirname "$0")" && pwd -P)
. "$folder/speed.sh"

all_measurements() {
    local script name
    for script in "$folder"/*.sh; do
        name=$(basename "$script" .sh)
        [[ $name == speed || $name == run_all ]] || printf '%s\n' "$name"
    done
}

speed_require_the_card
if [[ $# -gt 0 ]]; then
    measurements=("$@")
else
    mapfile -t measurements < <(all_measurements)
fi
[[ ${#measurements[@]} -gt 0 ]] || speed_fail "no measurement in $folder"
for name in "${measurements[@]}"; do
    all_measurements | grep -Fxq -- "$name" || speed_fail "no measurement named $name"
done

failed=()
for name in "${measurements[@]}"; do
    printf 'speed: %s\n' "$name"
    bash "$folder/$name.sh" || failed+=("$name")
done
[[ ${#failed[@]} -eq 0 ]] || speed_fail "failed: ${failed[*]}"
printf 'speed: done: %s\n' "${measurements[*]}"
