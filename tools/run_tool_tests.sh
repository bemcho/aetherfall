#!/bin/sh
# Run every tool test from the repository root, as the tests expect: each tools/test_*.py and
# tools/speed/test_*.py file as its own unittest process, discovered from its own folder, and each
# tools/test_*.sh script, TOOL_TEST_JOBS at a time (default 6). Each file writes to its
# own log; once all have run, each failing file's log and name are printed one after another, so parallel output
# never interleaves. A file that skipped tests is named, because a missing city or tool can hide a check.
# Any failure, or finding no tests at all, fails the run. The pwq gate calls this.
set -eu
cd "$(dirname "$0")/.."
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
count=0
for file in tools/test_*.py tools/speed/test_*.py tools/test_*.sh; do
  [ -e "$file" ] || continue
  printf '%s\0' "$file"
  count=$((count + 1))
done > "$logs/list"
[ "$count" -gt 0 ] || { echo "run_tool_tests: no tool tests found in tools/" >&2; exit 1; }
# Exported so the Python children the tests start also write no bytecode while files run side by side.
export PYTHONDONTWRITEBYTECODE=1 TOOL_TEST_LOGS="$logs"
status=0
xargs -0 -P "${TOOL_TEST_JOBS:-6}" -n 1 sh -c '
  log="$TOOL_TEST_LOGS/$(printf "%s" "$1" | tr "/ " "__").log"
  case $1 in
    *.py) python3 -B -m unittest discover -s "${1%/*}" -p "${1##*/}" ;;
    *) bash "$1" ;;
  esac > "$log" 2>&1 || { { cat "$log"; printf "tool tests failed: %s\n\n" "$1"; } > "$log.failed"; exit 1; }
' _ < "$logs/list" || status=1
for failed in "$logs"/*.failed; do
  [ -e "$failed" ] && cat "$failed"
done
grep -H "(.*skipped=" "$logs"/*.log | sed "s|^$logs/||; s|^|tool tests skipped: |" || true
[ "$status" -eq 0 ] || exit 1
echo "tool tests passed: $count files"
