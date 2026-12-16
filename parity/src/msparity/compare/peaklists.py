"""Tier A comparators for the peak-list formats: MGF, MS1/MS2 (text), CMS1/CMS2 (binary) and --text.

Every record field is compared (keys/line types exactly and in order, values token-wise with pwiz value
semantics) and every peak is compared within tolerance. Masked: the MS1/MS2/CMS `CreationDate` header
(ctime, local time) and, for --text, the input-directory location line.
"""

from __future__ import annotations

import re
import struct
import zlib
from pathlib import Path

import numpy as np

from .common import METADATA_PRECISION as META
from .common import Normaliser, Report, TooManyDifferences, compare_arrays, tokens_equal, values_equal
from .xmlnode import open_stream

_PEAK_RE = re.compile(r"^[-+]?(\d|\.\d)")


def _lines(path: Path):
    with open_stream(path) as fh:
        for raw in fh:
            yield raw.decode("utf-8", "replace").rstrip("\r\n")


def _peaks_compare(
    rep: Report, path: str, pa: list, pb: list, precision: float, columns=("m/z", "intensity"), float32_cols=()
):
    if len(pa) != len(pb):
        rep.add(path, "peak count differs", len(pa), len(pb))
        return
    if not pa:
        return
    ncol = max(len(r) for r in pa)
    if any(len(r) != ncol for r in pa + pb):
        rep.add(path, "peak column count differs", ncol, sorted({len(r) for r in pb}))
        return
    a = np.array(pa, dtype=np.float64)
    b = np.array(pb, dtype=np.float64)
    for c in range(ncol):
        name = columns[c] if c < len(columns) else f"column {c}"
        res = compare_arrays(a[:, c], b[:, c], precision, oracle_float32=c in float32_cols)
        if res:
            what = res.pop("what")
            rep.add(f"{path} [{name}][{res.get('index')}]", f"{what} {res}", res.get("oracle"), res.get("candidate"))


def _parse_peak(line: str):
    try:
        return [float(t) for t in line.split()]
    except ValueError:
        return None


# ---------------------------------------------------------------- MGF


def parse_mgf(path: Path):
    """Returns (outside_lines, records); a record is {'fields': [(key, value)], 'peaks': [[...]]}.
    Blank lines inside a record are kept as ('', '') fields: pwiz 3.0.26121 writes one after PEPMASS."""
    outside, records, cur = [], [], None
    for line in _lines(path):
        if line == "BEGIN IONS":
            cur = {"fields": [], "peaks": []}
            continue
        if line == "END IONS":
            records.append(cur)
            cur = None
            continue
        if cur is None:
            outside.append(line)
            continue
        if "=" not in line and _PEAK_RE.match(line):
            peak = _parse_peak(line)
            if peak is not None:
                cur["peaks"].append(peak)
                continue
        key, _, value = line.partition("=")
        cur["fields"].append((key, value))
    if cur is not None:
        records.append(cur)  # unterminated: compare what we have; the structure diff will show
    return outside, records


def compare_mgf(oracle: Path, candidate: Path, precision: float, normaliser: Normaliser, limit: int = 25) -> Report:
    rep = Report(limit=limit)
    oa, ra = parse_mgf(oracle)
    ob, rb = parse_mgf(candidate)
    try:
        if oa != ob:
            rep.add("/mgf header", "lines outside BEGIN/END IONS differ", oa[:5], ob[:5])
        if len(ra) != len(rb):
            rep.add("/mgf", "record count differs", len(ra), len(rb))
        for i, (a, b) in enumerate(zip(ra, rb)):
            title = next((v for k, v in a["fields"] if k == "TITLE"), "")
            path = f"/mgf/record[{i} TITLE={title!r}]"
            ka, kb = [k for k, _ in a["fields"]], [k for k, _ in b["fields"]]
            if ka != kb:
                rep.add(path, "field keys differ", ka, kb)
            for (k, va), (_, vb) in zip(a["fields"], b["fields"]):
                if va != vb and not tokens_equal(va, vb, META):
                    rep.add(f"{path}/{k}", "field value differs", va, vb)
            _peaks_compare(rep, path, a["peaks"], b["peaks"], precision)
    except TooManyDifferences:
        pass
    rep.stats["records_compared"] = min(len(ra), len(rb))
    return rep


# ---------------------------------------------------------------- MS1 / MS2


def parse_msn(path: Path):
    header, records, cur = [], [], None
    for line in _lines(path):
        if not line:
            continue
        kind = line[0]
        if kind == "H" and cur is None:
            header.append(line.split("\t"))
        elif kind == "S":
            cur = {"lines": [line.split("\t")], "peaks": []}
            records.append(cur)
        elif kind in "IZDH" and line[1:2] == "\t" and cur is not None:
            cur["lines"].append(line.split("\t"))
        else:
            peak = _parse_peak(line)
            if peak is None or cur is None:
                (cur["lines"] if cur else header).append(["?", line])
            else:
                cur["peaks"].append(peak)
    return header, records


def _mask_header(fields: list[str]) -> list[str]:
    if len(fields) >= 2 and fields[0] == "H" and fields[1].startswith("CreationDate"):
        return ["H", "CreationDate <masked>"]
    return fields


def compare_msn(oracle: Path, candidate: Path, precision: float, normaliser: Normaliser, limit: int = 25) -> Report:
    rep = Report(limit=limit)
    ha, ra = parse_msn(oracle)
    hb, rb = parse_msn(candidate)
    try:
        ha2, hb2 = [_mask_header(x) for x in ha], [_mask_header(x) for x in hb]
        if ha2 != hb2:
            rep.add("/H", "header lines differ", ha2, hb2)
        if len(ra) != len(rb):
            rep.add("/", "spectrum (S) count differs", len(ra), len(rb))
        for i, (a, b) in enumerate(zip(ra, rb)):
            path = f"/S[{i} {' '.join(a['lines'][0][1:3])}]"
            la, lb = a["lines"], b["lines"]
            sig_a = [x[0] + ("\t" + x[1] if x[0] == "I" and len(x) > 1 else "") for x in la]
            sig_b = [x[0] + ("\t" + x[1] if x[0] == "I" and len(x) > 1 else "") for x in lb]
            if sig_a != sig_b:
                rep.add(path, "record line types differ", sig_a, sig_b)
            for xa, xb in zip(la, lb):
                if xa == xb:
                    continue
                if len(xa) != len(xb) or not all(values_equal(p, q, META) for p, q in zip(xa, xb)):
                    rep.add(
                        f"{path}/{xa[0]}" + (f" {xa[1]}" if xa[0] == "I" and len(xa) > 1 else ""),
                        "line differs",
                        "\t".join(xa),
                        "\t".join(xb),
                    )
            _peaks_compare(rep, path, a["peaks"], b["peaks"], precision)
    except TooManyDifferences:
        pass
    rep.stats["records_compared"] = min(len(ra), len(rb))
    return rep


# ---------------------------------------------------------------- CMS1 / CMS2 (binary, version 3)

_HDR = struct.Struct("<ii")
# scan, scan, precursor m/z, rt, bpi, bpm, convA, convB, tic, iit, nZ, nEZ, nPeaks
_SPEC = struct.Struct("<iidffddddfiii")
_FIELDS = (
    "scan",
    "scan2",
    "precursor_mz",
    "rt_min",
    "base_peak_intensity",
    "base_peak_mz",
    "conversion_a",
    "conversion_b",
    "tic",
    "ion_injection_time",
    "n_charge",
    "n_ez",
    "n_peaks",
)
_FLOAT32_FIELDS = {"rt_min", "base_peak_intensity", "ion_injection_time"}


def parse_cms(path: Path):
    with open_stream(path) as fh:
        data = fh.read()
    filetype, version = _HDR.unpack_from(data, 0)
    header = []
    for i in range(16):
        raw = data[8 + i * 128 : 8 + (i + 1) * 128]
        header.append(raw.split(b"\0", 1)[0].decode("latin-1"))
    pos = 8 + 2048
    records = []
    while pos < len(data):
        vals = _SPEC.unpack_from(data, pos)
        pos += _SPEC.size
        rec = dict(zip(_FIELDS, vals))
        nz, nez = rec["n_charge"], rec["n_ez"]
        rec["charges"] = [struct.unpack_from("<id", data, pos + 12 * k) for k in range(nz)]
        pos += 12 * nz
        rec["ez"] = [struct.unpack_from("<idff", data, pos + 20 * k) for k in range(nez)]
        pos += 20 * nez
        lm, li = struct.unpack_from("<ii", data, pos)
        pos += 8
        mz = zlib.decompress(data[pos : pos + lm]) if lm else b""
        pos += lm
        inten = zlib.decompress(data[pos : pos + li]) if li else b""
        pos += li
        rec["mz"] = np.frombuffer(mz, dtype="<f8")
        rec["intensity"] = np.frombuffer(inten, dtype="<f4")
        records.append(rec)
    return filetype, version, header, records


def compare_cms(oracle: Path, candidate: Path, precision: float, normaliser: Normaliser, limit: int = 25) -> Report:
    rep = Report(limit=limit)
    try:
        fa, va, ha, ra = parse_cms(oracle)
    except (struct.error, zlib.error) as exc:
        rep.errors.append(f"cannot parse oracle CMS file: {exc}")
        return rep
    try:
        fb, vb, hb, rb = parse_cms(candidate)
    except (struct.error, zlib.error) as exc:
        rep.add("/", f"cannot parse candidate CMS file: {exc}")
        return rep
    try:
        if (fa, va) != (fb, vb):
            rep.add("/header", "file type or version differs", (fa, va), (fb, vb))
        mask = [("CreationDate <masked>" if h.startswith("CreationDate") else h) for h in ha]
        maskb = [("CreationDate <masked>" if h.startswith("CreationDate") else h) for h in hb]
        if mask != maskb:
            rep.add("/header", "header lines differ", mask, maskb)
        if len(ra) != len(rb):
            rep.add("/", "spectrum count differs", len(ra), len(rb))
        for i, (a, b) in enumerate(zip(ra, rb)):
            path = f"/spectrum[{i} scan={a['scan']}]"
            for f in _FIELDS:
                x, y = a[f], b[f]
                if isinstance(x, int):
                    ok = x == y
                else:
                    if f in _FLOAT32_FIELDS:
                        y = float(np.float32(y))
                    ok = compare_arrays(np.array([x]), np.array([y]), META) is None
                if not ok:
                    rep.add(f"{path}/{f}", "field differs", x, y)
            for name in ("charges", "ez"):
                if len(a[name]) != len(b[name]):
                    rep.add(f"{path}/{name}", "count differs", len(a[name]), len(b[name]))
                    continue
                for k, (x, y) in enumerate(zip(a[name], b[name])):
                    if x[0] != y[0] or compare_arrays(np.array(x[1:], float), np.array(y[1:], float), META):
                        rep.add(f"{path}/{name}[{k}]", "differs", x, y)
            for name, f32 in (("mz", False), ("intensity", True)):
                res = compare_arrays(a[name], b[name], precision, oracle_float32=f32)
                if res:
                    what = res.pop("what")
                    rep.add(
                        f"{path} [{name}][{res.get('index')}]", f"{what} {res}", res.get("oracle"), res.get("candidate")
                    )
    except TooManyDifferences:
        pass
    rep.stats["records_compared"] = min(len(ra), len(rb))
    return rep


# ---------------------------------------------------------------- --text (TextWriter dump)


def _text_line(line: str, normaliser: Normaliser) -> str:
    stripped = line.strip()
    if stripped.startswith("location: "):
        indent = line[: len(line) - len(line.lstrip())]
        return indent + "location: " + normaliser.location(stripped[len("location: ") :])
    return line


def compare_text(oracle: Path, candidate: Path, precision: float, normaliser: Normaliser, limit: int = 25) -> Report:
    """Line-by-line; each line's comma/space separated tokens are compared with pwiz value semantics.
    `binary: [n] v1 v2 ...` lines are compared as arrays (TextWriter prints 12 significant digits)."""
    rep = Report(limit=limit)
    la = list(_lines(oracle))
    lb = list(_lines(candidate))
    try:
        if len(la) != len(lb):
            rep.add("/", "line count differs", len(la), len(lb))
        for i, (a, b) in enumerate(zip(la, lb)):
            a, b = _text_line(a, normaliser), _text_line(b, normaliser)
            if a == b:
                continue
            if a.strip().startswith("binary: [") and b.strip().startswith("binary: ["):
                ta, tb = a.split("]", 1), b.split("]", 1)
                if ta[0] != tb[0]:
                    rep.add(f"/line[{i + 1}]", "array length differs", ta[0], tb[0])
                    continue
                res = compare_arrays(np.array(ta[1].split(), float), np.array(tb[1].split(), float), precision)
                if res:
                    what = res.pop("what")
                    rep.add(
                        f"/line[{i + 1}][{res.get('index')}]", f"{what} {res}", res.get("oracle"), res.get("candidate")
                    )
                continue
            sa = re.split(r"[,\s]+", a.strip())
            sb = re.split(r"[,\s]+", b.strip())
            ia = len(a) - len(a.lstrip())
            ib = len(b) - len(b.lstrip())
            if ia != ib or len(sa) != len(sb) or not all(values_equal(x, y, META) for x, y in zip(sa, sb)):
                rep.add(f"/line[{i + 1}]", "line differs", a, b)
    except TooManyDifferences:
        pass
    rep.stats["lines_compared"] = min(len(la), len(lb))
    return rep


# ---------------------------------------------------------------- tier B canonical lines


def canonical_lines_text(path: Path, normaliser: Normaliser):
    for line in _lines(path):
        if line.startswith("H\tCreationDate"):
            line = "H\tCreationDate <masked>"
        yield (_text_line(line, normaliser) + "\n").encode()


def canonical_lines_cms(path: Path, normaliser: Normaliser):
    """Header (bytes 8..2055) is masked: MSnHeader only NUL-terminates each 128-byte line, the rest is
    uninitialised memory, so only the C strings (minus CreationDate) are kept."""
    with open_stream(path) as fh:
        data = fh.read()
    yield data[:8]
    for i in range(16):
        raw = data[8 + i * 128 : 8 + (i + 1) * 128].split(b"\0", 1)[0]
        yield b"<masked>" if raw.startswith(b"CreationDate") else raw
    yield data[2056:]
