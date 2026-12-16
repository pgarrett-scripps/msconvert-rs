"""Compare a candidate output directory with an oracle output directory and assign parity tiers.

Tier A (semantic, the acceptance bar): same exit code, same output file names, and every output file
passes its format's tier A comparator (plus a valid index/checksum when the oracle file is indexed).
Tier B (canonical text): identical bytes after removing index/checksum and masking the input location,
software versions and MS1/MS2/CMS CreationDate.
Tier C (byte-exact): identical SHA-1.
A cell's tier is the highest tier whose checks, and all lower tiers' checks, pass.
"""

from __future__ import annotations

from itertools import zip_longest
from pathlib import Path

from ..fixtures import file_sha1
from . import mzml, mzxml, peaklists
from .common import Normaliser, Report

TIERS = ("fail", "A", "B", "C")


def format_of(name: str) -> str | None:
    n = name.lower()
    n = n.removesuffix(".gz")
    for ext, fmt in (
        (".mzml", "mzML"),
        (".mzxml", "mzXML"),
        (".mgf", "MGF"),
        (".ms1", "MS1"),
        (".ms2", "MS2"),
        (".cms1", "CMS1"),
        (".cms2", "CMS2"),
        (".txt", "text"),
        (".mz5", "mz5"),
        (".mzmlb", "mzMLb"),
    ):
        if n.endswith(ext):
            return fmt
    return None


COMPARATORS = {
    "mzML": mzml.compare_mzml,
    "mzXML": mzxml.compare_mzxml,
    "MGF": peaklists.compare_mgf,
    "MS1": peaklists.compare_msn,
    "MS2": peaklists.compare_msn,
    "CMS1": peaklists.compare_cms,
    "CMS2": peaklists.compare_cms,
    "text": peaklists.compare_text,
}

CANONICAL = {
    "mzML": mzml.canonical_lines,
    "mzXML": mzxml.canonical_lines,
    "MGF": peaklists.canonical_lines_text,
    "MS1": peaklists.canonical_lines_text,
    "MS2": peaklists.canonical_lines_text,
    "CMS1": peaklists.canonical_lines_cms,
    "CMS2": peaklists.canonical_lines_cms,
    "text": peaklists.canonical_lines_text,
}


def compare_canonical(fmt: str, oracle: Path, candidate: Path, normaliser: Normaliser) -> dict:
    fn = CANONICAL[fmt]
    for i, (a, b) in enumerate(zip_longest(fn(oracle, normaliser), fn(candidate, normaliser))):
        if a != b:
            return {
                "equal": False,
                "first_difference_line": i + 1,
                "oracle": None if a is None else a[:200].decode("latin-1"),
                "candidate": None if b is None else b[:200].decode("latin-1"),
            }
    return {"equal": True}


def compare_file(
    fmt: str,
    oracle: Path,
    candidate: Path,
    precision: float,
    normaliser: Normaliser,
    limit: int = 25,
    oracle_sha1: str | None = None,
) -> dict:
    result: dict = {"format": fmt}
    if fmt not in COMPARATORS:
        result.update(tier="error", error=f"no tier A comparator for {fmt}")
        return result
    rep: Report = COMPARATORS[fmt](oracle, candidate, precision, normaliser, limit=limit)
    index_problems = []
    truncated = any("end prematurely" in n for n in rep.notes)  # both truncated alike: neither has an index
    if truncated:
        pass
    elif fmt == "mzML" and mzml.is_indexed(oracle):
        index_problems = (
            mzml.validate_index(candidate) if mzml.is_indexed(candidate) else ["oracle is indexed, candidate is not"]
        )
    elif fmt == "mzXML" and mzxml.is_indexed(oracle):
        index_problems = (
            mzxml.validate_index(candidate) if mzxml.is_indexed(candidate) else ["oracle is indexed, candidate is not"]
        )
    tier_a = rep.ok and not index_problems
    canon = compare_canonical(fmt, oracle, candidate, normaliser)
    sha_o = oracle_sha1 or file_sha1(oracle)
    sha_c = file_sha1(candidate)
    tier_c = sha_o == sha_c
    if rep.errors:
        tier = "error"
    elif not tier_a:
        tier = "fail"
    elif canon["equal"] and tier_c:
        tier = "C"
    elif canon["equal"]:
        tier = "B"
    else:
        tier = "A"
    result.update(
        tier=tier,
        tier_a=rep.to_json(),
        index_problems=index_problems,
        tier_b=canon,
        tier_c={"equal": tier_c, "oracle_sha1": sha_o, "candidate_sha1": sha_c},
    )
    return result


def compare_dirs(
    oracle_dir: Path,
    oracle_exit: int,
    candidate_dir: Path,
    candidate_exit: int,
    precision: float,
    normaliser: Normaliser,
    limit: int = 25,
    oracle_outputs: dict | None = None,
) -> dict:
    """Compare two output directories. Returns a cell result dict with 'tier' and per-file details."""
    names_o = sorted(str(p.relative_to(oracle_dir)) for p in oracle_dir.rglob("*") if p.is_file())
    names_c = sorted(str(p.relative_to(candidate_dir)) for p in candidate_dir.rglob("*") if p.is_file())
    problems = []
    if oracle_exit != candidate_exit:
        problems.append(f"exit code differs (oracle={oracle_exit}, candidate={candidate_exit})")
    if names_o != names_c:
        problems.append(f"output files differ (oracle={names_o}, candidate={names_c})")
    files = {}
    for name in names_o:
        if name not in names_c:
            continue
        fmt = format_of(name)
        sha = (oracle_outputs or {}).get(name, {}).get("sha1")
        files[name] = compare_file(
            fmt or "unknown",
            oracle_dir / name,
            candidate_dir / name,
            precision,
            normaliser,
            limit=limit,
            oracle_sha1=sha,
        )
    tiers = [f["tier"] for f in files.values()]
    if any(t == "error" for t in tiers):
        tier = "error"
    elif problems or any(t == "fail" for t in tiers):
        tier = "fail"
    elif not tiers:
        tier = "C"  # both produced nothing, with the same exit code
    else:
        tier = min(tiers, key=TIERS.index)
    first = problems[0] if problems else None
    if first is None:
        for name, f in files.items():
            if f["tier"] in ("fail", "error"):
                ta = f.get("tier_a") or {}
                msg = (
                    f.get("error")
                    or (ta.get("errors") or [None])[0]
                    or (str(_first_diff(ta)) if ta.get("differences") else None)
                    or (f.get("index_problems") or [None])[0]
                )
                first = f"{name}: {msg}"
                break
    return {"tier": tier, "problems": problems, "files": files, "first_difference": first}


def _first_diff(ta: dict) -> str:
    d = ta["differences"][0]
    s = f"{d['path']}: {d['what']}"
    if d.get("oracle") is not None or d.get("candidate") is not None:
        s += f" (oracle={d.get('oracle')}, candidate={d.get('candidate')})"
    return s
