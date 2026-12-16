"""Tier A comparator for mzML (streaming; handles multi-GB files), plus index validation and the tier B
canonical form.

Checked: mzML root attributes; every top-level metadata list (cvList, fileDescription incl. sourceFiles
with SHA-1, referenceableParamGroupList, sampleList, softwareList, scanSettingsList,
instrumentConfigurationList, dataProcessingList); run attributes and params; spectrumList and
chromatogramList attributes; every spectrum/chromatogram in order with all attributes (except
encodedLength), params (referenceableParamGroupRefs expanded), scanList/scan/scanWindow,
precursor/isolationWindow/selectedIon/activation, product, and binary arrays decoded and compared within
tolerance. Masked: sourceFile/@location of the input directory (see Normaliser). If the oracle output is
indexed, the candidate's index offsets and fileChecksum are validated.
"""

from __future__ import annotations

import base64
import hashlib
import re
import zlib
from itertools import zip_longest
from pathlib import Path

import numpy as np
from lxml import etree

from . import numpress
from .common import Normaliser, Report, TooManyDifferences, compare_arrays
from .xmlnode import Node, NodeComparer, guard_truncation, local, open_stream, release, to_node

DTYPES = {"MS:1000521": "<f4", "MS:1000523": "<f8", "MS:1000519": "<i4", "MS:1000522": "<i8"}
INTEGER_TYPES = {"MS:1000519", "MS:1000522"}
COMPRESSION_NONE = "MS:1000576"
COMPRESSION_ZLIB = "MS:1000574"
NUMPRESS = {
    "MS:1002312": (numpress.decode_linear, False),
    "MS:1002313": (numpress.decode_pic, False),
    "MS:1002314": (numpress.decode_slof, False),
    "MS:1002746": (numpress.decode_linear, True),
    "MS:1002747": (numpress.decode_pic, True),
    "MS:1002748": (numpress.decode_slof, True),
}
UNSUPPORTED_ENCODINGS = {
    "MS:1003780": "zstd",
    "MS:1003781": "byte-shuffled zstd",
    "MS:1003782": "dictionary zstd",
    "MS:1003783": "numpress linear + zstd",
    "MS:1003784": "numpress pic + zstd",
    "MS:1003785": "numpress slof + zstd",
}
ARRAY_TYPES = {
    "MS:1000514": "m/z array",
    "MS:1000515": "intensity array",
    "MS:1000595": "time array",
    "MS:1000516": "charge array",
    "MS:1000517": "signal to noise array",
    "MS:1000786": "non-standard data array",
    "MS:1002476": "mean ion mobility array",
    "MS:1002477": "mean drift time array",
    "MS:1002816": "mean inverse reduced ion mobility array",
    "MS:1003006": "raw ion mobility array",
    "MS:1003007": "raw inverse reduced ion mobility array",
    "MS:1003008": "raw drift time array",
    "MS:1000617": "wavelength array",
    "MS:1000820": "flow rate array",
    "MS:1000821": "pressure array",
    "MS:1000822": "temperature array",
}


class UnsupportedEncoding(Exception):
    pass


def decode_binary(node: Node) -> tuple[np.ndarray, str]:
    """Decode a binaryDataArray Node; returns (values, dtype code accession)."""
    accs = {p[0] for p in node.cv}
    for acc, name in UNSUPPORTED_ENCODINGS.items():
        if acc in accs:
            raise UnsupportedEncoding(f"{acc} {name}")
    binary = next((c for c in node.children if c.tag == "binary"), None)
    text = (binary.text if binary is not None else "") or ""
    numpress_acc = [a for a in NUMPRESS if a in accs]
    if numpress_acc:
        decoder, zlib_first = NUMPRESS[numpress_acc[0]]
        raw = base64.b64decode("".join(text.split()))
        if zlib_first and raw:
            raw = zlib.decompress(raw)
        values = decoder(raw) if raw else np.zeros(0)
        return values, "numpress:" + numpress_acc[0]
    dtype_acc = [a for a in DTYPES if a in accs]
    if len(dtype_acc) != 1:
        raise UnsupportedEncoding(f"binaryDataArray needs exactly one precision term, has {dtype_acc}")
    raw = base64.b64decode("".join(text.split()))
    if COMPRESSION_ZLIB in accs:
        raw = zlib.decompress(raw) if raw else b""
    elif COMPRESSION_NONE not in accs:
        raise UnsupportedEncoding("no supported compression term")
    return np.frombuffer(raw, dtype=DTYPES[dtype_acc[0]]), dtype_acc[0]


def array_label(node: Node) -> str:
    for p in node.cv:
        if p[0] in ARRAY_TYPES:
            if p[0] == "MS:1000786":
                return f"{p[0]} {p[1]}"
            return f"{p[0]} {p[3] or ARRAY_TYPES[p[0]]}"
    for p in node.user:
        return f"userParam {p[0]}"
    return "unknown array"


def iter_mzml(path: Path, groups: dict):
    """Yield ('mzML', attrs) ('header', Node) ('run', Node) ('<list>', attrs) ('spectrum'|'chromatogram', Node)
    ('<list>-end', None) in document order."""
    stack: list[str] = []
    with open_stream(path) as fh:
        ctx = etree.iterparse(fh, events=("start", "end"), huge_tree=True, remove_comments=True, remove_pis=True)
        for ev, el in ctx:
            tag = local(el.tag)
            if ev == "start":
                stack.append(tag)
                if tag == "mzML":
                    yield "mzML", dict(el.attrib)
                elif tag in ("spectrumList", "chromatogramList"):
                    yield tag, dict(el.attrib)
                continue
            stack.pop()
            parent = stack[-1] if stack else None
            if tag in ("spectrum", "chromatogram") and parent in ("spectrumList", "chromatogramList"):
                yield tag, to_node(el, groups)
                release(el)
            elif tag in ("spectrumList", "chromatogramList") and parent == "run":
                yield tag + "-end", None
            elif tag == "run":
                yield "run", to_node(el, groups, skip_children=("spectrumList", "chromatogramList"))
                release(el)
            elif parent == "mzML":
                if tag == "referenceableParamGroupList":
                    for g in el:
                        if local(g.tag) == "referenceableParamGroup":
                            n = to_node(g)
                            groups[g.get("id")] = (n.cv, n.user)
                    yield "header", to_node(el)
                else:
                    yield "header", to_node(el, groups)
                release(el)
            elif parent == "indexedmzML":
                release(el)


def _label(kind: str, node: Node) -> str:
    return f"/{kind}[{node.attrs.get('index', '?')} id={node.attrs.get('id', '?')!r}]"


def compare_mzml(oracle: Path, candidate: Path, precision: float, normaliser: Normaliser, limit: int = 25) -> Report:
    rep = Report(limit=limit)
    cmp = NodeComparer(rep, precision, normaliser)

    def bda(a: Node, b: Node, path: str) -> None:
        label = array_label(a)
        try:
            va, ta = decode_binary(a)
        except (UnsupportedEncoding, zlib.error, ValueError) as exc:
            rep.errors.append(f"{path} [{label}]: cannot decode oracle array: {exc}")
            return
        try:
            vb, _tb = decode_binary(b)
        except (UnsupportedEncoding, zlib.error, ValueError) as exc:
            rep.add(f"{path} [{label}]", f"cannot decode candidate array: {exc}")
            return
        declared = b.attrs.get("arrayLength") or ctx_len.get("n")
        if declared is not None and str(vb.size) != str(declared):
            rep.add(f"{path} [{label}]", "candidate array length disagrees with declared length", declared, vb.size)
        res = compare_arrays(va, vb, precision, oracle_float32=(ta == "MS:1000521"), integer=ta in INTEGER_TYPES)
        if res:
            what = res.pop("what")
            idx = res.get("index")
            where = f"{path} [{label}]" + (f"[{idx}]" if idx is not None else "")
            rep.add(where, f"{what} {res}", res.get("oracle"), res.get("candidate"))

    ctx_len: dict = {}

    def spectrum_like(a: Node, b: Node, path: str) -> None:
        ctx_len["n"] = b.attrs.get("defaultArrayLength")
        if (a.text or "") != (b.text or ""):
            rep.add(f"{path}/text()", "text differs", a.text, b.text)
        cmp.children(a.children, b.children, path)

    cmp.special["binaryDataArray"] = bda
    cmp.special["spectrum"] = spectrum_like
    cmp.special["chromatogram"] = spectrum_like

    counts = {"spectrum": 0, "chromatogram": 0}
    ga: dict = {}
    gb: dict = {}
    ea, eb = guard_truncation(iter_mzml(oracle, ga)), guard_truncation(iter_mzml(candidate, gb))
    try:
        # metadata section: buffer the header lists of both files, compare them by element name
        ha, hb = [], []
        a = next(ea, None)
        while a is not None and a[0] in ("mzML", "header"):
            ha.append(a)
            a = next(ea, None)
        b = next(eb, None)
        while b is not None and b[0] in ("mzML", "header"):
            hb.append(b)
            b = next(eb, None)
        _compare_headers(ha, hb, cmp, rep)
        pending_a, pending_b = a, b

        def chain(first, rest):
            if first is not None:
                yield first
            yield from rest

        for a, b in zip_longest(chain(pending_a, ea), chain(pending_b, eb)):
            if a is None or b is None or a[0] != b[0]:
                ka = a[0] if a else "end of file"
                kb = b[0] if b else "end of file"
                where = _label(a[0], a[1]) if a and a[0] in counts else "/mzML/run"
                rep.add(
                    where,
                    f"structure differs after {counts['spectrum']} spectra and {counts['chromatogram']} chromatograms",
                    ka,
                    kb,
                )
                break
            kind = a[0]
            if kind in counts:
                counts[kind] += 1
                cmp.node(a[1], b[1], _label(kind, a[1]))
            elif kind in ("spectrumList", "chromatogramList"):
                cmp.attrs(Node(kind, a[1]), Node(kind, b[1]), f"/mzML/run/{kind}")
            elif kind == "run":
                cmp.node(a[1], b[1], "/mzML/run")
            elif kind == "truncated":
                rep.notes.append(
                    f"both files end prematurely after {counts['spectrum']} spectra and "
                    f"{counts['chromatogram']} chromatograms (oracle: {a[1][:200]})"
                )
                break
    except TooManyDifferences:
        pass
    except etree.XMLSyntaxError as exc:
        rep.errors.append(f"XML parse error: {exc}")
    rep.stats.update({"spectra_compared": counts["spectrum"], "chromatograms_compared": counts["chromatogram"]})
    return rep


def _compare_headers(ha, hb, cmp: NodeComparer, rep: Report) -> None:
    roots_a = [x[1] for x in ha if x[0] == "mzML"]
    roots_b = [x[1] for x in hb if x[0] == "mzML"]
    if roots_a and roots_b:
        cmp.attrs(Node("mzML", roots_a[0]), Node("mzML", roots_b[0]), "/mzML")
    elif roots_a != roots_b:
        rep.add("/mzML", "mzML element missing", bool(roots_a), bool(roots_b))
    na = [x[1] for x in ha if x[0] == "header"]
    nb = [x[1] for x in hb if x[0] == "header"]
    cmp.children(na, nb, "/mzML")


# ---------------------------------------------------------------- index validation

_OFFSET_RE = re.compile(rb'<offset idRef="([^"]*)"[^>]*>(\d+)</offset>')


def validate_index(path: Path) -> list[str]:
    """Check an indexed mzML: offsets point at the right <spectrum>/<chromatogram>, indexListOffset points
    at <indexList, fileChecksum is the SHA-1 of every byte through the <fileChecksum> start tag."""
    if Path(path).suffix == ".gz":
        return []
    problems = []
    size = Path(path).stat().st_size
    with open(path, "rb") as fh:
        tail_len = min(size, 1 << 16)
        fh.seek(size - tail_len)
        tail = fh.read()
        m = re.search(rb"<indexListOffset>(\d+)</indexListOffset>", tail)
        if not m:
            return ["no <indexListOffset>"]
        ilo = int(m.group(1))
        fh.seek(ilo)
        if not fh.read(10).startswith(b"<indexList"):
            problems.append(f"indexListOffset {ilo} does not point at <indexList")
        fh.seek(ilo)
        index_bytes = fh.read()
        mc = re.search(rb"<fileChecksum>([0-9a-f]{40})</fileChecksum>", index_bytes)
        current = None
        for line in index_bytes.splitlines():
            if b'<index name="spectrum"' in line:
                current = b"<spectrum"
            elif b'<index name="chromatogram"' in line:
                current = b"<chromatogram"
            mo = _OFFSET_RE.search(line)
            if mo and current:
                pos = int(mo.group(2))
                fh.seek(pos)
                head = fh.read(400)
                if not head.startswith(current):
                    problems.append(f"offset {pos} for {mo.group(1).decode()!r} does not point at {current.decode()}")
                elif b'id="' + mo.group(1) + b'"' not in head:
                    problems.append(f"offset {pos} points at a different id than {mo.group(1).decode()!r}")
                if len(problems) > 10:
                    break
        if not mc:
            problems.append("no <fileChecksum>")
        else:
            end = ilo + mc.start() + len(b"<fileChecksum>")
            fh.seek(0)
            h = hashlib.sha1()
            remaining = end
            while remaining:
                block = fh.read(min(remaining, 1 << 20))
                if not block:
                    break
                h.update(block)
                remaining -= len(block)
            if h.hexdigest() != mc.group(1).decode():
                problems.append(f"fileChecksum {mc.group(1).decode()} != computed {h.hexdigest()}")
    return problems


def is_indexed(path: Path) -> bool:
    with open_stream(path) as fh:
        head = fh.read(4096)
    return b"<indexedmzML" in head


# ---------------------------------------------------------------- tier B canonical lines

_LOCATION_RE = re.compile(rb'(<sourceFile [^>]*location=")([^"]*)(")')
_SOFTWARE_VERSION_RE = re.compile(rb'(<software id="[^"]*" version=")([^"]*)(")')


def canonical_lines(path: Path, normaliser: Normaliser):
    """Lines of the file without the index wrapper/index/checksum, with the input location and software
    versions masked."""
    with open_stream(path) as fh:
        for line in fh:
            s = line.lstrip()
            if s.startswith(b"<indexedmzML") or s.startswith(b"</indexedmzML"):
                continue
            if s.startswith(b"<indexList"):
                break
            line = _LOCATION_RE.sub(
                lambda m: m.group(1) + normaliser.location(m.group(2).decode()).encode() + m.group(3), line
            )
            line = _SOFTWARE_VERSION_RE.sub(lambda m: m.group(1) + b"*" + m.group(3), line)
            yield line
