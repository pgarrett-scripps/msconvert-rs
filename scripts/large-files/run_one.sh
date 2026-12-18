#!/usr/bin/env bash
# Large-file run: one conversion by one tool, with wall time and peak RSS.
# usage: run_one.sh ours|oracle ID INPUT file|stdout [msconvert args...]
#   file:   write to $LARGE/out/ID/TOOL/ (compare later, then delete)
#   stdout: `-o -`, stream counted and discarded (for outputs too big for the disk budget)
# Report: $LARGE/reports/ID.TOOL.json. Mirrors parity/src/msparity (oracle.py, candidate.py):
# input parent mounted/symlinked as `in`, msconvert gets `in/<name>`.
set -uo pipefail
TOOL=$1 ID=$2 INPUT=$3 MODE=$4; shift 4
LARGE=${LARGE:-$HOME/.cache/msconvert-rs/large}
BIN=${MSC_BIN:-$LARGE/bin/msconvert}
IMAGE=proteowizard/pwiz-skyline-i-agree-to-the-vendor-licenses:3.0.26121-ed8dc8a
CPUS=${AJS_CPU:-2}
NAME=$(basename "$INPUT"); PARENT=$(cd "$(dirname "$INPUT")" && pwd)
OUT=$LARGE/out/$ID/$TOOL; REP=$LARGE/reports; W=$LARGE/stage/$ID.$TOOL
rm -rf "$OUT" "$W"; mkdir -p "$OUT" "$REP" "$W"
OUTARG=out; [ "$MODE" = stdout ] && OUTARG=-
count() { tee -p >(grep -c '<spectrum ' > "$W/nspec") >(grep -c '<chromatogram ' > "$W/nchrom") | wc -c > "$W/bytes"; }
t0=$(date +%s.%N)
if [ "$TOOL" = ours ]; then
  ln -s "$PARENT" "$W/in"; ln -s "$OUT" "$W/out"
  cd "$W"
  export RAYON_NUM_THREADS=$CPUS
  if [ "$MODE" = stdout ]; then
    /usr/bin/time -v -o "$W/time.txt" "$BIN" "in/$NAME" -o - "$@" 2> "$W/stderr.txt" | count; rc=${PIPESTATUS[0]}
  else
    /usr/bin/time -v -o "$W/time.txt" "$BIN" "in/$NAME" -o out "$@" > "$W/stdout.txt" 2> "$W/stderr.txt"; rc=$?
  fi
  rss_kb=$(awk -F': ' '/Maximum resident/{print $2}' "$W/time.txt")
  cpu_s=$(awk -F': ' '/User time/{u=$2}/System time/{s=$2}END{print u+s}' "$W/time.txt")
else
  CN=msc-large-$ID-$$
  trap 'docker kill $CN >/dev/null 2>&1' EXIT INT TERM
  ( m=0; while sleep 1; do
      for p in $(pgrep -f 'msconvert\.exe'); do
        v=$(awk '/VmHWM/{print $2}' /proc/$p/status 2>/dev/null); [ -n "$v" ] && [ "$v" -gt "$m" ] && m=$v && echo $m > "$W/oracle_hwm"
      done; done ) & SAMPLER=$!
  DARGS=(docker run --rm --name "$CN" --cpus "$CPUS" -e WINEDEBUG=-all -w / -v "$PARENT:/in:ro" -v "$OUT:/out" "$IMAGE"
         sh -c "wine msconvert \"\$@\"; rc=\$?; chown -R $(id -u):$(id -g) /out; exit \$rc" sh "in/$NAME" -o "$OUTARG" "$@")
  if [ "$MODE" = stdout ]; then
    "${DARGS[@]}" 2> "$W/stderr.txt" | count; rc=${PIPESTATUS[0]}
  else
    "${DARGS[@]}" > "$W/stdout.txt" 2> "$W/stderr.txt"; rc=$?
  fi
  kill $SAMPLER 2>/dev/null
  rss_kb=$(cat "$W/oracle_hwm" 2>/dev/null || echo 0); cpu_s=None
fi
wall=$(python3 -I -c "import sys,time;print(time.time()-float(sys.argv[1]))" $t0)
if [ "$MODE" = file ]; then
  f=$(ls "$OUT" | head -1)
  bytes=$(stat -c %s "$OUT/$f" 2>/dev/null || echo 0)
  nspec=$(grep -m1 -o '<spectrumList count="[0-9]*"' "$OUT/$f" 2>/dev/null | grep -o '[0-9]*' || echo 0)
  nchrom=$(grep -m1 -o '<chromatogramList count="[0-9]*"' "$OUT/$f" 2>/dev/null | grep -o '[0-9]*' || echo 0)
else
  bytes=$(cat "$W/bytes"); nspec=$(cat "$W/nspec"); nchrom=$(cat "$W/nchrom")
fi
python3 -I - "$REP/$ID.$TOOL.json" <<PY
import json, sys
json.dump({"id": "$ID", "tool": "$TOOL", "input": "$INPUT", "mode": "$MODE", "args": $(python3 -I -c 'import json,sys;print(json.dumps(sys.argv[1:]))' "$@"),
  "exit_code": $rc, "wall_s": round($wall, 1), "peak_rss_mb": round(${rss_kb:-0}/1024), "cpu_s": ${cpu_s:-None},
  "out_bytes": ${bytes:-0}, "spectra": ${nspec:-0}, "chromatograms": ${nchrom:-0},
  "stderr_tail": open("$W/stderr.txt", errors="replace").read()[-3000:]}, open(sys.argv[1], "w"), indent=1)
PY
[ "${CLEAN:-0}" = 1 ] && rm -rf "$OUT"
cat "$REP/$ID.$TOOL.json"; cp "$W/time.txt" "$REP/$ID.$TOOL.time.txt" 2>/dev/null
exit $rc
