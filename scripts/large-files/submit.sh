#!/usr/bin/env bash
# Helpers to queue large-file jobs through ajs. Source this file.
S=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
LARGE=${LARGE:-$HOME/.cache/msconvert-rs/large}
_q() { ajs submit --project msconvert-rs "$@" 2>&1 | tee -a "$LARGE/logs/submit.log" | sed -n 's/^queued job \([0-9]*\).*/\1/p'; }
# conv TOOL ID INPUT MODE CPU MEM EST MAXRT DEPS... -- msconvert args
conv() {
  local tool=$1 id=$2 input=$3 mode=$4 cpu=$5 mem=$6 est=$7 maxrt=$8; shift 8
  local deps=(); while [ "$1" != -- ]; do deps+=("$1"); shift; done; shift
  local x=(); [ "$tool" = ours ] && x=(--exclusive)
  _q --cpu "$cpu" --mem "$mem" -t "$maxrt" "${x[@]}" "${deps[@]}" -T "msc large $id $tool" \
     -d "msconvert-rs 0.1.0 large-file test: $tool conversion of $(basename "$input") ($mode); timing/RSS for docs/clone/LARGE-FILES.md" \
     --meta est="$est" -- "$S/run_one.sh" "$tool" "$id" "$input" "$mode" "$@"
}
# cmp ID PREC DEPS...
cmpj() {
  local id=$1 p=$2; shift 2
  _q --cpu 2 --mem 6G -t 3h "$@" -T "msc large $id compare" \
     -d "msconvert-rs large-file test: tier A compare (harness + msc-msdiff) of $id, then delete outputs" \
     --meta est=20m -- "$S/compare.sh" "$id" "$p"
}
