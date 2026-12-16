"""Oracle seeding, matrix runs and msdiff cross-checks."""

from __future__ import annotations

import json
import math
import shutil
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from . import ajs, config, oracle
from .candidate import candidate_id, cleanup, run_candidate
from .compare import compare_dirs, format_of
from .compare.common import Normaliser
from .fixtures import Cell, Manifest

ENTRY = str(config.PARITY_DIR / "parity")


# ---------------------------------------------------------------- estimates


def est_seconds(cell: Cell) -> float:
    """Rough oracle wall time: Wine start (~3 s) plus input-size dependent conversion time."""
    mb = (cell.fixture.size or 0) / 1e6
    per_mb = 0.2 if cell.fixture.is_open_format else (2.5 if cell.fixture.vendor.lower() == "bruker" else 1.0)
    factor = 1.5 if any(a in ("--mzXML", "--text") for a in cell.args) else 1.0
    return 4 + mb * per_mb * factor


def mem_for(cells: list[Cell]) -> str:
    worst = max((c.fixture.size or 0) for c in cells) if cells else 0
    gb = 2 + 8 * worst / 1e9
    return f"{min(32, max(2, math.ceil(gb)))}G"


def _fmt_minutes(seconds: float) -> str:
    return f"{max(1, math.ceil(seconds / 60))}m"


# ---------------------------------------------------------------- oracle


def run_oracle_cells(cells: list[Cell], jobs: int = 1, force: bool = False, log=print) -> list[dict]:
    cpus = max(1, config.ajs_cpu(jobs) // max(1, jobs))
    results = []

    def one(cell: Cell) -> dict:
        t0 = time.time()
        try:
            r = oracle.run_oracle(cell, cpus=cpus, force=force)
            msg = {
                "cell": cell.key,
                "exit_code": r.exit_code,
                "outputs": list(r.outputs),
                "dir": str(r.dir),
                "seconds": round(time.time() - t0, 1),
            }
        except Exception as exc:  # noqa: BLE001 - report and continue with other cells
            msg = {"cell": cell.key, "error": f"{type(exc).__name__}: {exc}"}
        log(json.dumps(msg))
        return msg

    with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        results = list(pool.map(one, cells))
    return results


def maybe_reexec_under_ajs(argv: list[str], cells: list[Cell], title: str, what: str, no_ajs: bool) -> int | None:
    """If any selected cell is heavy and we are not inside an ajs job, run the same command as an ajs job
    (waiting for it) and return its exit code. Returns None when the caller should run inline."""
    if no_ajs or config.in_ajs_job() or not any(c.fixture.heavy for c in cells):
        return None
    if not ajs.available():
        print("[parity] heavy cells selected but ajs is not on PATH; running inline", file=sys.stderr)
        return None
    est = sum(est_seconds(c) for c in cells) / 2
    data = ajs.submit(
        [ENTRY, *argv, "--no-ajs"],
        cpu=2,
        mem=mem_for(cells),
        max_runtime=_fmt_minutes(est * 3 + 600),
        title=title,
        est=_fmt_minutes(est),
        description=f"{what}; {len(cells)} cells incl. heavy vendor inputs",
        wait=True,
    )
    print(
        f"[parity] ran as ajs job {ajs.job_id(data)}: state={data.get('state')} exit={data.get('exit_code')}"
        f" log={data.get('log_path')}",
        file=sys.stderr,
    )
    code = data.get("exit_code")
    return int(code) if code is not None else 1


def seed(
    manifest: Manifest,
    cells: list[Cell],
    chunk_minutes: float = 25,
    chain: bool = True,
    dry_run: bool = False,
    force: bool = False,
) -> list[dict]:
    """Submit ajs jobs that fill the oracle cache for `cells`, in chunks under `chunk_minutes`."""
    todo = [c for c in cells if force or oracle.cached(c) is None]
    # group by fixture so each chunk touches few inputs; heavy fixtures get their own chunks
    todo.sort(key=lambda c: ((c.fixture.size or 0), c.fixture.id, c.cell_id))
    jobs_per_chunk = 2
    chunks: list[list[Cell]] = []
    cur: list[Cell] = []
    cur_s = 0.0
    budget = chunk_minutes * 60 * jobs_per_chunk
    for c in todo:
        s = est_seconds(c)
        # heavy (vendor, > 50 MB) cells get one chunk each so other agents' jobs can run in between
        if cur and (cur_s + s > budget or cur[0].fixture.heavy != c.fixture.heavy or c.fixture.heavy):
            chunks.append(cur)
            cur, cur_s = [], 0.0
        cur.append(c)
        cur_s += s
    if cur:
        chunks.append(cur)
    config.JOBS_DIR.mkdir(parents=True, exist_ok=True)
    submitted = []
    prev = None
    stamp = time.strftime("%Y%m%d-%H%M%S")
    for i, chunk in enumerate(chunks):
        cell_file = config.JOBS_DIR / f"seed-{stamp}-{i:03d}.cells"
        cell_file.write_text("\n".join(c.key for c in chunk) + "\n")
        est = sum(est_seconds(c) for c in chunk) / jobs_per_chunk
        cmd = [ENTRY, "oracle", "--cell-file", str(cell_file), "--jobs", str(jobs_per_chunk), "--no-ajs"]
        if force:
            cmd.append("--force")
        fixtures = sorted({c.fixture.id for c in chunk})
        entry = {
            "chunk": i,
            "cells": len(chunk),
            "fixtures": fixtures,
            "est": _fmt_minutes(est),
            "mem": mem_for(chunk),
            "cell_file": str(cell_file),
        }
        if not dry_run:
            heavy = chunk[0].fixture.heavy
            max_rt = max(est * 4, 2700) if heavy else max(est * 3, 600)
            disk = f"{max(1, math.ceil(20 * sum(c.fixture.size or 0 for c in chunk) / 1e9))}G" if heavy else None
            data = ajs.submit(
                cmd,
                cpu=2,
                mem=mem_for(chunk),
                max_runtime=_fmt_minutes(max_rt),
                disk=disk,
                title=f"parity seed {i + 1}/{len(chunks)}",
                description=(
                    f"msconvert-rs S0-parity: oracle outputs for {len(chunk)} cells "
                    f"({', '.join(fixtures)[:120]}); unblocks parity runs"
                ),
                est=_fmt_minutes(est),
                after_ok=[prev] if (chain and prev and chunk[0].fixture.heavy) else [],
            )
            entry["job"] = ajs.job_id(data)
            entry["state"] = data.get("state")
            if data.get("returncode"):
                entry["error"] = data.get("stderr") or data.get("raw")
            if chunk[0].fixture.heavy:
                prev = entry["job"]
        submitted.append(entry)
    return submitted


# ---------------------------------------------------------------- msdiff cross-check


def _msdiff_copy(src: Path, dst: Path, normaliser: Normaliser) -> None:
    """Unindexed copy with the input location masked (both sides get the same transform)."""
    import re

    loc = re.compile(rb'(<sourceFile [^>]*location=")([^"]*)(")')
    with open(src, "rb") as fin, open(dst, "wb") as fout:
        for line in fin:
            s = line.lstrip()
            if s.startswith(b"<indexedmzML") or s.startswith(b"</indexedmzML"):
                continue
            if s.startswith(b"<indexList"):
                break
            fout.write(
                loc.sub(
                    lambda m: (
                        m.group(1)
                        + b"file:///"
                        + normaliser.location(m.group(2).decode()).replace("<IN>", "IN").encode()
                        + m.group(3)
                    ),
                    line,
                )
            )


def msdiff_pair(oracle_file: Path, candidate_file: Path, precision: float, normaliser: Normaliser) -> dict:
    with tempfile.TemporaryDirectory(prefix="msparity-", dir=config.CACHE_ROOT) as tmp:
        a = Path(tmp) / "a"
        b = Path(tmp) / "b"
        a.mkdir()
        b.mkdir()
        if format_of(oracle_file.name) == "mzML" and not oracle_file.name.endswith(".gz"):
            _msdiff_copy(oracle_file, a / oracle_file.name, normaliser)
            _msdiff_copy(candidate_file, b / candidate_file.name, normaliser)
        else:
            shutil.copy(oracle_file, a / oracle_file.name)
            shutil.copy(candidate_file, b / candidate_file.name)
        return oracle.msdiff(a / oracle_file.name, b / candidate_file.name, precision=precision)


# ---------------------------------------------------------------- matrix run


def run_matrix(
    cells: list[Cell],
    candidate: str,
    jobs: int = 1,
    keep: bool = False,
    use_msdiff: bool = False,
    limit: int = 25,
    log=print,
) -> dict:
    cand_id = candidate_id(candidate)
    started = time.strftime("%Y-%m-%dT%H:%M:%S%z")

    def one(cell: Cell) -> tuple[str, dict]:
        entry = {
            "fixture": cell.fixture.id,
            "cell": cell.cell_id,
            "kind": cell.kind,
            "args": list(cell.args),
            "vendor": cell.fixture.vendor,
            "input_format": cell.fixture.input_format,
            "precision": cell.fixture.diff_precision,
        }
        try:
            orc = oracle.cached(cell)
            if orc is None:
                if cell.fixture.heavy and not config.in_ajs_job():
                    raise RuntimeError("oracle output not cached for a heavy cell; run `parity seed` first")
                orc = oracle.run_oracle(cell)
            entry["oracle"] = {"dir": str(orc.dir), "exit_code": orc.exit_code, "outputs": list(orc.outputs)}
            cand = run_candidate(candidate, cell)
            entry["candidate"] = {
                "exit_code": cand.exit_code,
                "duration_s": cand.duration_s,
                "outputs": cand.outputs,
                "argv": cand.argv[-len(cell.args) - 3 :],
                "stderr_tail": cand.stderr[-1500:] if cand.exit_code else "",
            }
            norm = Normaliser([cand.in_dir, cand.in_dir.resolve()])
            result = compare_dirs(
                orc.out_dir,
                orc.exit_code,
                cand.out_dir,
                cand.exit_code,
                cell.fixture.diff_precision,
                norm,
                limit=limit,
                oracle_outputs=orc.outputs,
            )
            entry.update(result)
            if use_msdiff:
                entry["msdiff"] = {}
                for name, f in result["files"].items():
                    if f.get("format") == "mzML":
                        md = msdiff_pair(orc.out_dir / name, cand.out_dir / name, cell.fixture.diff_precision, norm)
                        tier_a = f["tier"] in ("A", "B", "C")
                        md["agrees_with_tier_a"] = md["equal"] == tier_a
                        entry["msdiff"][name] = md
            if keep or entry["tier"] in ("fail", "error"):
                entry["candidate"]["staging"] = str(cand.staging)
            else:
                cleanup(cand)
        except Exception as exc:  # noqa: BLE001
            entry["tier"] = "error"
            entry["first_difference"] = f"{type(exc).__name__}: {exc}"
        log(
            f"{entry['tier']:>5}  {cell.key}"
            + (f"  -- {entry.get('first_difference')}" if entry["tier"] in ("fail", "error") else "")
        )
        return cell.key, entry

    with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        results = dict(pool.map(one, cells))
    summary: dict = {}
    for e in results.values():
        summary[e["tier"]] = summary.get(e["tier"], 0) + 1
    return {
        "generated": started,
        "candidate": candidate,
        "candidate_id": cand_id,
        "oracle_image": config.ORACLE_IMAGE,
        "acceptance_tier": "A",
        "summary": summary,
        "cells": results,
    }


def passed(entry: dict) -> bool:
    return entry.get("tier") in ("A", "B", "C")


def write_results(matrix: dict, out: Path) -> Path:
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(matrix, indent=1, default=str) + "\n")
    md = (
        out.with_name(out.stem.replace("matrix", "summary") + ".md") if "matrix" in out.stem else out.with_suffix(".md")
    )
    md.write_text(summary_markdown(matrix))
    return md


def summary_markdown(matrix: dict) -> str:
    cells = matrix["cells"]
    lines = [
        f"# Parity matrix ({matrix['generated']})",
        "",
        f"- Candidate: `{matrix['candidate']}` (id {matrix['candidate_id']})",
        f"- Oracle: `{matrix['oracle_image']}`",
        f"- Acceptance: tier {matrix['acceptance_tier']}",
        "- Tiers: " + ", ".join(f"{k}: {v}" for k, v in sorted(matrix["summary"].items())),
        "",
    ]
    by_fixture: dict = {}
    for e in cells.values():
        by_fixture.setdefault(e["fixture"], []).append((e["cell"], e))
    lines += ["| Fixture | Cells | C | B | A | fail | error |", "| --- | --- | --- | --- | --- | --- | --- |"]
    for fx, items in sorted(by_fixture.items()):
        counts = {t: sum(1 for _, e in items if e["tier"] == t) for t in ("C", "B", "A", "fail", "error")}
        lines.append(
            f"| {fx} | {len(items)} | {counts['C']} | {counts['B']} | {counts['A']} | {counts['fail']} "
            f"| {counts['error']} |"
        )
    failing = [(k, e) for k, e in cells.items() if not passed(e)]
    if failing:
        lines += ["", "## Below tier A", ""]
        for k, e in sorted(failing)[:200]:
            lines.append(f"- `{k}` ({e['tier']}): {str(e.get('first_difference'))[:300]}")
    md = [e for e in cells.values() if e.get("msdiff")]
    if md:
        agree = sum(1 for e in md for v in e["msdiff"].values() if v.get("agrees_with_tier_a"))
        total = sum(len(e["msdiff"]) for e in md)
        lines += ["", f"msdiff agreement with tier A: {agree}/{total} mzML files"]
    return "\n".join(lines) + "\n"
