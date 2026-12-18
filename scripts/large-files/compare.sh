#!/usr/bin/env bash
# Compare oracle vs ours for one large-file run, then delete both outputs (reports kept).
# usage: compare.sh ID PRECISION
# 1. parity harness tier A comparator (streaming lxml, first 50 differences)
# 2. msc-msdiff --strict (crates/diff) at the same precision
set -uo pipefail
ID=$1 P=$2
LARGE=${LARGE:-$HOME/.cache/msconvert-rs/large}
REPO=$(cd "$(dirname "$0")/../.." && pwd)
O=$LARGE/out/$ID/oracle C=$LARGE/out/$ID/ours R=$LARGE/reports
of=$(ls "$O" | head -1); cf=$(ls "$C" | head -1)
/usr/bin/time -v -o "$R/$ID.compare.time.txt" "$REPO/parity/parity" compare "$O" "$C" --precision "$P" --limit 50 \
  --mask-prefix "$LARGE/stage/$ID.ours/in" > "$R/$ID.compare.json" 2> "$R/$ID.compare.err"
echo "harness compare rc=$?"
# full metadata (strict) and data-only (-i) runs; keep the first 300 kB, count spectrum/chromatogram blocks
for mode in strict ignore; do
  extra=(--strict); [ $mode = ignore ] && extra=(--strict -i)
  /usr/bin/time -v -o "$R/$ID.msdiff-$mode.time.txt" "$LARGE/bin/msc-msdiff" "${extra[@]}" -p "$P" "$O/$of" "$C/$cf" 2> "$R/$ID.msdiff-$mode.err" \
    | tee -p >(head -c 300000 > "$R/$ID.msdiff-$mode.txt") | grep -cE '^ +(spectrum|chromatogram):' > "$R/$ID.msdiff-$mode.blocks"
  echo "msdiff $mode rc=${PIPESTATUS[0]} blocks=$(cat "$R/$ID.msdiff-$mode.blocks")"
done
python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print("tier", d.get("tier"), "ndiff", len(d.get("differences", d.get("diffs", []))) )' "$R/$ID.compare.json" 2>&1
[ "${KEEP:-0}" = 1 ] || rm -rf "$LARGE/out/$ID"
du -sh "$LARGE"
