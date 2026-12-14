#!/bin/bash
# SPDX-License-Identifier: LicenseRef-VTL-1.0
# Instructions per run of each AOT-compiled benchmark program (valgrind/callgrind),
# compared with docs/reports/perf-instr.txt. Instruction counts do not depend on
# how busy the machine is, which timings do (D152). Needs valgrind and x86-64.
#   scripts/perf_count.sh            check against the baseline (3 % tolerance)
#   scripts/perf_count.sh --update   write the baseline
set -eu
cd "$(dirname "$0")/.."
base=docs/reports/perf-instr.txt
cargo test -q --release -p varde-aot --test perf_varde --no-run 2>/dev/null
bin=$(ls -t target/release/deps/perf_varde-* | grep -v '\.d$' | head -1)
bin=$PWD/$bin
programs="fib collatz primes mandelbrot bintrees nbody spectral dict dispatch strings"
out=$(mktemp)
tmp=$(mktemp -d)
for p in $programs; do
  count() { (cd "$tmp" && PERF_ONLY=$p PERF_PROFILE=$1 valgrind --tool=callgrind --smc-check=all \
      --callgrind-out-file="$tmp/cg.out" "$bin" --ignored --nocapture 2>&1 | awk '/Collected/ {print $4}'); }
  a=$(count 1); b=$(count 3)
  echo "$p $(( (b - a) / 2 ))" >> "$out"
done
if [ "${1:-}" = "--update" ]; then cp "$out" "$base"; cat "$base"; exit 0; fi
status=0
while read -r p n; do
  want=$(awk -v p="$p" '$1 == p {print $2}' "$base")
  lo=$(( want * 97 / 100 )); hi=$(( want * 103 / 100 ))
  if [ "$n" -lt "$lo" ] || [ "$n" -gt "$hi" ]; then
    echo "$p: $n instructions per run, baseline $want (outside 3 %)"; status=1
  else
    echo "$p: $n (baseline $want) ok"
  fi
done < "$out"
exit $status
