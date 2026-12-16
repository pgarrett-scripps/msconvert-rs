"""Compare a candidate output directory with an oracle output directory and assign parity tiers.

Tier A (semantic, the acceptance bar): same exit code, same output file names, and every output file passes
its format's strict tier A comparator; indexed iff the oracle is indexed, with an exactly valid index and
checksum (also inside .gz). When the oracle exit code is non-zero, or no output was written, stderr must
match too (Wine path spelling normalised).
Tier E: no output on either side, exit code and stderr match (an "error matches" pass; never C).
Tier A(truncated): msconvert crashed mid-write; equally truncated files (same length and tail) that agree
up to the cut.
Tier B (canonical text): identical bytes after masking the input location, index offsets, indexListOffset,
fileChecksum / sha1 and the MS1/MS2/CMS CreationDate.
Tier C (byte-exact): identical SHA-1.
"""

from __future__ import annotations

from itertools import zip_longest
from pathlib import Path

from ..fixtures import file_sha1
from . import mzml, mzxml, peaklists
from .common import Normaliser, Report

TIERS = ("fail", "A(truncated)", "A", "B", "C")  # file tiers, worst first; a cell may also be "E"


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
        (".tsv", "tsv"),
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
    if fmt == "tsv":  # side outputs such as <identfile>.mzRefinement.tsv: byte-exact (CRLF included)
        sha_o = oracle_sha1 or file_sha1(oracle)
        sha_c = file_sha1(candidate)
        same = sha_o == sha_c
        result.update(
            tier="C" if same else "fail",
            tier_c={"equal": same, "oracle_sha1": sha_o, "candidate_sha1": sha_c},
            error=None if same else "side output differs (byte-exact comparison)",
        )
        return result
    if fmt not in COMPARATORS:
        result.update(tier="error", error=f"no tier A comparator for {fmt}")
        return result
    rep: Report = COMPARATORS[fmt](oracle, candidate, precision, normaliser, limit=limit)
    index_problems = []
    truncated = any("end prematurely" in n for n in rep.notes)
    if truncated:
        # msconvert crashed mid-write: no index exists; require the same byte length and the same tail bytes
        index_problems += _same_truncation(oracle, candidate)
    elif fmt in ("mzML", "mzXML"):
        mod = mzml if fmt == "mzML" else mzxml
        io, ic = mod.is_indexed(oracle), mod.is_indexed(candidate)
        if io != ic:
            index_problems.append(f"oracle indexed={io}, candidate indexed={ic}")
        elif io:
            index_problems += mod.validate_index(candidate)
    tier_a = rep.ok and not index_problems
    canon = compare_canonical(fmt, oracle, candidate, normaliser)
    sha_o = oracle_sha1 or file_sha1(oracle)
    sha_c = file_sha1(candidate)
    tier_c = sha_o == sha_c
    if rep.errors:
        tier = "error"
    elif not tier_a:
        tier = "fail"
    elif truncated:
        tier = "A(truncated)"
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


def _same_truncation(oracle: Path, candidate: Path, tail: int = 4096) -> list[str]:
    from .xmlnode import open_stream

    def size_and_tail(p: Path):
        n, last = 0, b""
        with open_stream(p) as fh:
            for block in iter(lambda: fh.read(1 << 20), b""):
                n += len(block)
                last = (last + block)[-tail:]
        return n, last

    so, to = size_and_tail(oracle)
    sc, tc = size_and_tail(candidate)
    if so != sc:
        return [f"truncated outputs differ in length (oracle={so}, candidate={sc} bytes)"]
    if to != tc:
        return [f"truncated outputs differ in their last {tail} bytes"]
    return []


def normalise_stderr(text: str) -> list[str]:
    """Only the Wine path spelling is normalised: backslashes -> '/', 'Z:' drive prefixes, CRLF."""
    out = []
    for line in text.replace("\r\n", "\n").split("\n"):
        line = line.replace("\\", "/").replace("Z:/", "/").rstrip()
        if line:
            out.append(line)
    return out


PASS_TIERS = ("E", "A(truncated)", "A", "B", "C")


def passed_tier(tier: str) -> bool:
    return tier in PASS_TIERS


def compare_dirs(
    oracle_dir: Path,
    oracle_exit: int,
    candidate_dir: Path,
    candidate_exit: int,
    precision: float,
    normaliser: Normaliser,
    limit: int = 25,
    oracle_outputs: dict | None = None,
    oracle_stderr: str | None = None,
    candidate_stderr: str | None = None,
) -> dict:
    """Compare two output directories. Returns a cell result dict with 'tier' and per-file details.

    Tier "E": no output files on either side and the same exit code; when the oracle failed (exit != 0) its
    stderr must also match the candidate's (Wine path spelling normalised). Such a cell is never tier C.
    Whenever the oracle exit code is non-zero, stderr must match, also for cells that wrote partial output."""
    names_o = sorted(str(p.relative_to(oracle_dir)) for p in oracle_dir.rglob("*") if p.is_file())
    names_c = sorted(str(p.relative_to(candidate_dir)) for p in candidate_dir.rglob("*") if p.is_file())
    problems = []
    if oracle_exit != candidate_exit:
        problems.append(f"exit code differs (oracle={oracle_exit}, candidate={candidate_exit})")
    # The oracle leaves a partial file when it errors mid-run; a candidate that fails cleanly writes nothing.
    # Then only the exit code and the message are compared (tier E), and the oracle's partial output is ignored.
    ignore_partial = oracle_exit != 0 and not names_c
    if ignore_partial:
        names_o = []
    if names_o != names_c:
        problems.append(f"output files differ (oracle={names_o}, candidate={names_c})")
    stderr_checked = False
    if oracle_exit != 0 or not names_o:
        if oracle_stderr is None or candidate_stderr is None:
            if oracle_exit != 0:
                problems.append("oracle failed but stderr is unavailable for comparison")
        else:
            stderr_checked = True
            so, sc = normalise_stderr(oracle_stderr), normalise_stderr(candidate_stderr)
            if so != sc:
                first = next((i for i, (x, y) in enumerate(zip(so, sc)) if x != y), min(len(so), len(sc)))
                problems.append(
                    f"stderr differs at line {first + 1} (oracle={so[first] if first < len(so) else None!r}, "
                    f"candidate={sc[first] if first < len(sc) else None!r})"
                )
    files = {}
    for name in names_o:  # empty when the oracle's partial output is ignored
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
    elif not names_o:
        tier = "E"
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
    return {
        "tier": tier,
        "problems": problems,
        "files": files,
        "first_difference": first,
        "stderr_compared": stderr_checked,
        "oracle_partial_output_ignored": ignore_partial,
    }


def _first_diff(ta: dict) -> str:
    d = ta["differences"][0]
    s = f"{d['path']}: {d['what']}"
    if d.get("oracle") is not None or d.get("candidate") is not None:
        s += f" (oracle={d.get('oracle')}, candidate={d.get('candidate')})"
    return s
