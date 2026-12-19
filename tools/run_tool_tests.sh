#!/bin/sh
# Run every tool test from the repository root, as the tests expect: each tools/test_*.py file as its own
# unittest process and each tools/test_*.sh script, TOOL_TEST_JOBS at a time (default 6). A failing file
# prints its output and name; any failure, or finding no tests at all, fails the run. The pwq gate calls this.
set -eu
cd "$(dirname "$0")/.."
tests=$(for file in tools/test_*.py tools/test_*.sh; do [ -e "$file" ] && printf '%s\n' "$file"; done || true)
[ -n "$tests" ] || { echo "run_tool_tests: no tool tests found in tools/" >&2; exit 1; }
# Exported so the Python children the tests start also write no bytecode while files run side by side.
export PYTHONDONTWRITEBYTECODE=1
printf '%s\n' "$tests" | xargs -P "${TOOL_TEST_JOBS:-6}" -n 1 sh -c '
  case $1 in
    *.py) out=$(python3 -B -m unittest discover -s tools -p "${1#tools/}" 2>&1) ;;
    *) out=$(bash "$1" 2>&1) ;;
  esac || { printf "%s\ntool tests failed: %s\n" "$out" "$1"; exit 1; }' _
echo "tool tests passed: $(printf '%s\n' "$tests" | wc -l) files"
