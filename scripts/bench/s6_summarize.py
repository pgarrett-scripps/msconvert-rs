#!/usr/bin/env python3
"""Summarise scripts/bench/s6_perf.sh runs.tsv: median of repeats per cell and side, markdown table.

    python3 scripts/bench/s6_summarize.py [runs.tsv] [--exclude-jobs ID,ID]

Startup correction: each chunk's own oracle no-op (`wine msconvert --help`) median raw wall is subtracted from
the oracle's raw wall (floored at 0); its median CPU is subtracted from the oracle CPU. When a cell was run in
several jobs (a rerun of a contended chunk), only the rows of the latest job are used.
"""

import csv
import statistics
import sys
from collections import defaultdict
from pathlib import Path


def med(xs):
    xs = [float(x) for x in xs if x not in ("NA", "", None)]
    return statistics.median(xs) if xs else float("nan")


def main() -> None:
    args = sys.argv[1:]
    exclude = set()
    if "--exclude-jobs" in args:
        i = args.index("--exclude-jobs")
        exclude = set(args[i + 1].split(","))
        del args[i : i + 2]
    path = Path(args[0]) if args else Path.home() / ".cache/msconvert-rs/s6-perf/runs.tsv"
    rows = [r for r in csv.DictReader(path.open(), delimiter="\t") if r["job"] not in exclude]

    latest_job = {}
    for r in rows:
        key = (r["chunk"], r["cell"])
        latest_job[key] = max(latest_job.get(key, r["job"]), r["job"], key=lambda j: int(j or 0))
    rows = [r for r in rows if r["job"] == latest_job[(r["chunk"], r["cell"])]]

    groups = defaultdict(list)
    for r in rows:
        groups[(r["chunk"], r["cell"], r["side"])].append(r)

    noop = {}
    for (chunk, cell, side), rs in groups.items():
        if cell.startswith("oracle-noop"):
            noop[chunk] = (
                med(r["wall_s"] for r in rs),
                med(float(r["user_s"]) + float(r["sys_s"]) for r in rs),
                med(r["inner_wall_s"] for r in rs),
            )

    print("| chunk | cell | cand wall s | cand CPU s | cand RSS MB | oracle wall s (raw) | oracle wall s (corr.) "
          "| oracle wine wall s | oracle CPU s (raw / corr.) | oracle RSS MB | speedup raw / corr. | out MB c / o | rc c / o | jobs |")
    print("|" + "---|" * 14)
    cells = sorted({(c, cell) for (c, cell, _s) in groups if not cell.startswith("oracle-noop")},
                   key=lambda k: (["open", "vendor-small", "vendor-large", "combineims", "filters"].index(k[0])
                                  if k[0] in ["open", "vendor-small", "vendor-large", "combineims", "filters"] else 9, k[1]))
    for chunk, cell in cells:
        c = groups.get((chunk, cell, "candidate"), [])
        o = groups.get((chunk, cell, "oracle"), [])
        cw = med(r["wall_s"] for r in c)
        ccpu = med(float(r["user_s"]) + float(r["sys_s"]) for r in c)
        crss = med(r["peak_rss_kb"] for r in c) / 1024
        ow = med(r["wall_s"] for r in o)
        nw, ncpu, _ni = noop.get(chunk, (0.0, 0.0, 0.0))
        owc = max(ow - nw, 0.0)
        oin = med(r["inner_wall_s"] for r in o)
        ocpu = med(float(r["user_s"]) + float(r["sys_s"]) for r in o)
        ocpuc = max(ocpu - ncpu, 0.0)
        orss = med(r["peak_rss_kb"] for r in o) / 1024
        cmb = med(r["out_bytes"] for r in c) / 1e6
        omb = med(r["out_bytes"] for r in o) / 1e6
        crc = ",".join(sorted({r["rc"] for r in c}))
        orc = ",".join(sorted({r["rc"] for r in o}))
        jobs = ",".join(sorted({r["job"] for r in c + o}))
        sp = ow / cw if cw else float("nan")
        spc = owc / cw if cw else float("nan")
        print(f"| {chunk} | {cell} | {cw:.2f} | {ccpu:.2f} | {crss:.0f} | {ow:.2f} | {owc:.2f} | {oin:.2f} "
              f"| {ocpu:.2f} / {ocpuc:.2f} | {orss:.0f} | {sp:.1f}x / {spc:.1f}x | {cmb:.1f} / {omb:.1f} "
              f"| {crc} / {orc} | {jobs} |")
    print()
    for chunk, (nw, ncpu, ni) in sorted(noop.items()):
        print(f"- oracle no-op (`wine msconvert --help`) in chunk {chunk}: raw wall {nw:.2f} s, wine wall {ni:.2f} s, "
              f"CPU {ncpu:.2f} s")


if __name__ == "__main__":
    main()
