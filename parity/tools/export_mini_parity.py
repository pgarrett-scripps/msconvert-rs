"""Export the CI mini parity set: small pwiz-corpus mzML inputs plus cached oracle outputs.

Usage: python3 parity/tools/export_mini_parity.py MATRIX.json crates/app/tests/data/mini-parity

Copies each input (pwiz test data, Apache-2.0) and the oracle's output files for the cells in `CELLS` into
DEST, and writes DEST/cells.json (args, oracle exit code, output files, tier in MATRIX). The cargo test
`crates/app/tests/mini_parity.rs` runs the built `msconvert` on them. Refuses to write more than 5 MB.
"""

from __future__ import annotations

import json
import os
import shutil
import sys
import tomllib
from pathlib import Path

CELLS = {
    "pwiz-mzml-thermo-bsa-ft-hcd": [
        "default", "32-zlib-noindex", "64", "numpress-all", "mzXML", "mgf", "ms2",
        "filter-peakPicking-cwt", "filter-threshold",
    ],
    "pwiz-mzml-thermo-bsa-ft-etd": ["default", "mzXML", "mgf", "filter-msLevel"],
    "pwiz-mzml-thermo-ft-hcd-msx": ["default", "32-zlib-noindex", "mgf", "filter-peakPicking-localmax"],
    "pwiz-mzml-waters-dda-isolationwindow": ["default", "64", "numpress-all", "filter-peakPicking-vendor"],
    "pwiz-mzml-thermo-it-hcd-sps": ["default", "mzXML", "filter-threshold"],
}  # fmt: skip
LIMIT = 5 * 1024 * 1024


def main(matrix_path: str, dest: str) -> int:
    root = Path(__file__).resolve().parents[2]
    manifest = tomllib.loads((root / "parity/fixtures.toml").read_text())
    fixtures = {f["id"]: f for f in manifest["fixture"]}
    matrix = json.loads(Path(matrix_path).read_text())["cells"]
    pwiz = os.path.expanduser("~/.cache/msconvert-rs/pwiz")
    out = Path(dest)
    if out.exists():
        shutil.rmtree(out)
    (out / "inputs").mkdir(parents=True)
    rows = []
    for fixture, cells in CELLS.items():
        fx = fixtures[fixture]
        src = Path(fx["path"].replace("${PWIZ}", pwiz))
        shutil.copyfile(src, out / "inputs" / src.name)
        for cell in cells:
            entry = matrix[f"{fixture}::{cell}"]
            if entry["tier"] not in ("A", "B", "C"):
                raise SystemExit(f"{fixture}::{cell} is tier {entry['tier']}, not a passing output cell")
            cell_dir = out / "oracle" / f"{fixture}__{cell}"
            cell_dir.mkdir(parents=True)
            for name in entry["oracle"]["outputs"]:
                shutil.copyfile(Path(entry["oracle"]["dir"]) / "out" / name, cell_dir / name)
            rows.append(
                {
                    "fixture": fixture,
                    "cell": cell,
                    "input": src.name,
                    "args": entry["args"],
                    "exit_code": entry["oracle"]["exit_code"],
                    "outputs": entry["oracle"]["outputs"],
                    "matrix_tier": entry["tier"],
                }
            )
    (out / "cells.json").write_text(json.dumps({"source_matrix": matrix_path, "cells": rows}, indent=1) + "\n")
    total = sum(p.stat().st_size for p in out.rglob("*") if p.is_file())
    if total > LIMIT:
        shutil.rmtree(out)
        raise SystemExit(f"mini parity set is {total} bytes, over the 5 MB limit")
    print(f"{len(rows)} cells, {total} bytes in {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main(*sys.argv[1:]))
