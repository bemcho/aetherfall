#!/usr/bin/env bash
# Run from the workspace snapshot with pwq test -- --firefight-timing.
set -euo pipefail

status=0
# Keep the test name in libtest output even when Cargo runs quietly.
output=$(cargo test -p af_sim --release --test plateau_firefight -- \
  --ignored --nocapture --format=pretty --exact twenty_a_side_step_time) || status=$?
printf '%s\n' "$output"
if ((status != 0)); then
  exit "$status"
fi

LC_ALL=C awk '
  # With one test thread, libtest prints the test prefix before uncaptured output.
  named_timing && /^ok$/ { named_passes++ }
  {
    named = sub(/^test twenty_a_side_step_time \.\.\. /, "")
    if (named && $0 == "ok") named_passes++
    named_timing = named && /^TIMING twenty_a_side([[:blank:]]|$)/
  }
  /^test result: / {
    summaries++
    if (/^test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out(;|$)/)
      single_pass = 1
  }
  /^TIMING twenty_a_side([[:blank:]]|$)/ {
    timings++
    if (/^TIMING twenty_a_side mean_us [0-9]+ max_us [0-9]+ lost [0-9]+$/) {
      valid_timing = 1
      mean_us = $4
    }
  }
  END {
    if (summaries != 1 || !single_pass || named_passes != 1)
      print "Expected exactly one successful test named twenty_a_side_step_time."
    else if (timings != 1 || !valid_timing)
      print "Expected exactly one valid TIMING twenty_a_side record."
    else if (mean_us + 0 >= 1000)
      print "Expected a mean below 1000 us, got " mean_us " us."
    else
      exit 0
    exit 1
  }
' <<< "$output" >&2
