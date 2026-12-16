"""Tier A comparator for mzXML 3.2 as written by pwiz Serializer_mzXML: msRun attributes, every
parentFile/msInstrument/dataProcessing element, every scan attribute (values compared with pwiz value
semantics), precursorMz attributes and value, and decoded peaks (m/z and intensity separately, within
tolerance). compressedLen is ignored (encoding detail). Candidate index offsets and the sha1 are validated
when the oracle has an index."""

from __future__ import annotations

import base64
import re
import zlib
from itertools import zip_longest
from pathlib import Path

import numpy as np
from lxml import etree

from .common import Normaliser, Report, TooManyDifferences, compare_arrays
from .xmlnode import Node, NodeComparer, guard_truncation, local, open_stream, release, to_node


def decode_peaks(node: Node) -> tuple[np.ndarray, np.ndarray, bool]:
    prec = node.attrs.get("precision", "32")
    order = node.attrs.get("byteOrder", "network")
    if order != "network":
        raise ValueError(f"unsupported byteOrder {order}")
    dtype = {"32": ">f4", "64": ">f8"}[prec]
    text = node.text or ""
    raw = base64.b64decode("".join(text.split())) if text else b""
    comp = node.attrs.get("compressionType", "none")
    if comp == "zlib" and raw:
        raw = zlib.decompress(raw)
    elif comp not in ("zlib", "none"):
        raise ValueError(f"unsupported compressionType {comp}")
    values = np.frombuffer(raw, dtype=dtype)
    if values.size % 2:
        raise ValueError("odd number of values in m/z-int pairs")
    return values[0::2], values[1::2], prec == "32"


def iter_mzxml(path: Path):
    stack: list[str] = []
    with open_stream(path) as fh:
        for ev, el in etree.iterparse(fh, events=("start", "end"), huge_tree=True, remove_comments=True):
            tag = local(el.tag)
            if ev == "start":
                stack.append(tag)
                if tag in ("mzXML", "msRun"):
                    yield tag, dict(el.attrib)
                continue
            stack.pop()
            parent = stack[-1] if stack else None
            if parent == "msRun":
                yield ("scan" if tag == "scan" else "header"), to_node(el)
                release(el)
            elif parent == "mzXML" and tag != "msRun":
                release(el)


def compare_mzxml(oracle: Path, candidate: Path, precision: float, normaliser: Normaliser, limit: int = 25) -> Report:
    rep = Report(limit=limit)
    cmp = NodeComparer(rep, precision, normaliser, numeric_attrs=True, location_attrs=(("parentFile", "fileName"),))

    def peaks(a: Node, b: Node, path: str) -> None:
        try:
            ma, ia, f32 = decode_peaks(a)
        except (ValueError, KeyError, zlib.error) as exc:
            rep.errors.append(f"{path}: cannot decode oracle peaks: {exc}")
            return
        try:
            mb, ib, _ = decode_peaks(b)
        except (ValueError, KeyError, zlib.error) as exc:
            rep.add(path, f"cannot decode candidate peaks: {exc}")
            return
        for name, va, vb in (("m/z", ma, mb), ("intensity", ia, ib)):
            res = compare_arrays(va, vb, precision, oracle_float32=f32)
            if res:
                what = res.pop("what")
                rep.add(
                    f"{path} [{name}]" + (f"[{res.get('index')}]" if "index" in res else ""),
                    f"{what} {res}",
                    res.get("oracle"),
                    res.get("candidate"),
                )

    cmp.special["peaks"] = peaks
    scans = 0
    try:
        for a, b in zip_longest(guard_truncation(iter_mzxml(oracle)), guard_truncation(iter_mzxml(candidate))):
            if a is None or b is None or a[0] != b[0]:
                rep.add(
                    f"/mzXML/msRun (after {scans} scans)",
                    "structure differs",
                    a[0] if a else "end of file",
                    b[0] if b else "end of file",
                )
                break
            kind = a[0]
            if kind == "truncated":
                rep.notes.append(f"both files end prematurely after {scans} scans (oracle: {a[1][:200]})")
                break
            if kind in ("mzXML", "msRun"):
                cmp.attrs(Node(kind, a[1]), Node(kind, b[1]), f"/{kind}")
            elif kind == "header":
                cmp.node(a[1], b[1], f"/mzXML/msRun/{a[1].tag}")
            else:
                scans += 1
                cmp.node(a[1], b[1], f"/scan[num={a[1].attrs.get('num')}]")
    except TooManyDifferences:
        pass
    except etree.XMLSyntaxError as exc:
        rep.errors.append(f"XML parse error: {exc}")
    rep.stats["scans_compared"] = scans
    return rep


def is_indexed(path: Path) -> bool:
    if str(path).endswith(".gz"):
        with open_stream(path) as fh:
            return b"<indexOffset>" in fh.read()
    size = Path(path).stat().st_size
    with open(path, "rb") as fh:
        fh.seek(max(0, size - 4096))
        return b"<indexOffset>" in fh.read()


def validate_index(path: Path) -> list[str]:
    from .index import validate_mzxml

    return validate_mzxml(path)


_FILENAME_RE = re.compile(rb'(<parentFile fileName=")([^"]*)(")')
_NUMBER_MASKS = (
    (re.compile(rb'(<offset id="\d+"\s*>)\d+(</offset>)'), rb"\1*\2"),
    (re.compile(rb"(<indexOffset>)\d+(</indexOffset>)"), rb"\1*\2"),
    (re.compile(rb"(<sha1>)[0-9a-f]+(</sha1>)"), rb"\1*\2"),
)


def canonical_lines(path: Path, normaliser: Normaliser):
    with open_stream(path) as fh:
        for line in fh:
            line = _FILENAME_RE.sub(
                lambda m: m.group(1) + normaliser.location(m.group(2).decode("latin-1")).encode("latin-1") + m.group(3),
                line,
            )
            for rx, rep in _NUMBER_MASKS:
                line = rx.sub(rep, line)
            yield line
