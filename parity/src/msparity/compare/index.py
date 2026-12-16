"""Exact validation of the mzML / mzXML index and checksum, for plain and .gz outputs.

mzML: the index must hold exactly one `spectrum` index and one `chromatogram` index; each lists one offset per
element, in document order, whose idRef equals that element's id and whose value is the byte position of its
`<`. indexListOffset is the position of `<indexList`; fileChecksum is the SHA-1 of every byte through the
`<fileChecksum>` start tag. mzXML: the same for `<offset id="num">` -> `<scan num=...`, indexOffset -> `<index`,
and `<sha1>`. For .gz outputs everything is checked on the decompressed stream (pwiz's offsets count
uncompressed bytes).
"""

from __future__ import annotations

import gzip
import hashlib
import re
import shutil
import tempfile
from contextlib import contextmanager
from pathlib import Path

from .. import config

_ELEM_RE = re.compile(rb'^(\s*)<(spectrum|chromatogram) [^>]*?\bid="([^"]*)"')
_SCAN_RE = re.compile(rb'^(\s*)<scan num="(\d+)"')
_MZML_OFFSET_RE = re.compile(rb'<offset idRef="([^"]*)"[^>]*>(\d+)</offset>')
_MZXML_OFFSET_RE = re.compile(rb'<offset id="(\d+)"\s*>(\d+)</offset>')


@contextmanager
def plain_path(path: Path):
    """Yield a path to the uncompressed bytes (a temp copy for .gz)."""
    path = Path(path)
    if path.suffix != ".gz":
        yield path
        return
    with tempfile.TemporaryDirectory(prefix="msparity-", dir=config.CACHE_ROOT) as tmp:
        out = Path(tmp) / path.stem
        with gzip.open(path, "rb") as src, open(out, "wb") as dst:
            shutil.copyfileobj(src, dst, 1 << 20)
        yield out


def _positions(path: Path, regex) -> list[tuple]:
    found = []
    pos = 0
    with open(path, "rb") as fh:
        for line in fh:
            m = regex.match(line)
            if m:
                found.append((pos + len(m.group(1)), *m.groups()[1:]))
            pos += len(line)
    return found


def _sha1_through(path: Path, end: int) -> str:
    h = hashlib.sha1()
    with open(path, "rb") as fh:
        remaining = end
        while remaining:
            block = fh.read(min(remaining, 1 << 20))
            if not block:
                break
            h.update(block)
            remaining -= len(block)
    return h.hexdigest()


def _tail_from(path: Path, start: int) -> bytes:
    with open(path, "rb") as fh:
        fh.seek(start)
        return fh.read()


def _tail(path: Path, n: int = 1 << 16) -> tuple[int, bytes]:
    size = path.stat().st_size
    with open(path, "rb") as fh:
        fh.seek(max(0, size - n))
        return max(0, size - n), fh.read()


def validate_mzml(path: Path) -> list[str]:
    with plain_path(path) as p:
        start, tail = _tail(p)
        m = re.search(rb"<indexListOffset>(\d+)</indexListOffset>", tail)
        if not m:
            return ["no <indexListOffset>"]
        ilo = int(m.group(1))
        index = _tail_from(p, ilo)
        problems = []
        if not index.startswith(b"<indexList"):
            problems.append(f"indexListOffset {ilo} does not point at <indexList")
        names = re.findall(rb'<index name="([^"]*)"', index)
        if names != [b"spectrum", b"chromatogram"]:
            problems.append(f"index names {names} != [spectrum, chromatogram]")
        elements = _positions(p, _ELEM_RE)
        for kind in (b"spectrum", b"chromatogram"):
            body = re.search(rb'<index name="' + kind + rb'">(.*?)</index>', index, re.S)
            entries = [(int(o), i) for i, o in _MZML_OFFSET_RE.findall(body.group(1))] if body else []
            expected = [(pos, i) for pos, k, i in elements if k == kind]
            if entries != expected:
                n = min(len(entries), len(expected))
                bad = next((j for j, (x, y) in enumerate(zip(entries, expected)) if x != y), n)
                problems.append(
                    f"{kind.decode()} index has {len(entries)} entries, file has {len(expected)} elements; "
                    "first mismatch "
                    f"at #{bad}: index={entries[bad] if bad < len(entries) else None} "
                    f"file={expected[bad] if bad < len(expected) else None}"
                )
        mc = re.search(rb"<fileChecksum>([0-9a-f]{40})</fileChecksum>", index)
        if not mc:
            problems.append("no <fileChecksum>")
        else:
            got = _sha1_through(p, ilo + mc.start() + len(b"<fileChecksum>"))
            if got != mc.group(1).decode():
                problems.append(f"fileChecksum {mc.group(1).decode()} != computed {got}")
        return problems


def validate_mzxml(path: Path) -> list[str]:
    with plain_path(path) as p:
        start, tail = _tail(p)
        m = re.search(rb"<indexOffset>(\d+)</indexOffset>", tail)
        if not m:
            return ["no <indexOffset>"]
        io = int(m.group(1))
        index = _tail_from(p, io)
        problems = []
        if not index.startswith(b"<index"):
            problems.append(f"indexOffset {io} does not point at <index")
        entries = [(int(o), n) for n, o in _MZXML_OFFSET_RE.findall(index)]
        expected = [(pos, n) for pos, n in _positions(p, _SCAN_RE)]
        if entries != expected:
            problems.append(
                f"scan index has {len(entries)} entries, file has {len(expected)} scans, or positions differ"
            )
        ms = re.search(rb"<sha1>([0-9a-f]{40})</sha1>", index)
        if not ms:
            problems.append("no <sha1>")
        else:
            got = _sha1_through(p, io + ms.start() + len(b"<sha1>"))
            if got != ms.group(1).decode():
                problems.append(f"sha1 {ms.group(1).decode()} != computed {got}")
        return problems
