"""Comparator self-test, entirely through compare_dirs: oracle vs oracle must reach tier C (E for error
cells without output, A(truncated) for crashed writes), and deliberately perturbed copies of oracle outputs
must be caught (or, for within-tolerance / masked probes, must still pass). Probes include metadata edits,
tolerance edges, index corruption / presence, gz outputs, error-cell stderr and the staging-location mask."""

from __future__ import annotations

import base64
import copy
import gzip
import hashlib
import re
import shutil
import struct
import tempfile
import zlib
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

import numpy as np
from lxml import etree

from . import config
from .compare import COMPARATORS, compare_dirs, format_of
from .compare.common import Normaliser
from .compare.mzml import DTYPES, NUMPRESS, decode_binary
from .compare.xmlnode import local, to_node

NS = "http://psi.hupo.org/ms/mzml"
FAKE_IN = "/tmp/parity-selftest/in"


@dataclass
class Perturbation:
    name: str
    expect_pass: bool
    apply: Callable  # (root or bytes) -> bool (False when not applicable)


def _q(tag: str) -> str:
    return f"{{{NS}}}{tag}"


def _spectra(root):
    return root.iter(_q("spectrum"))


def _bda_with(root, accession: str, min_len: int = 1):
    for bda in root.iter(_q("binaryDataArray")):
        accs = {p.get("accession") for p in bda.findall(_q("cvParam"))}
        if accession in accs:
            arr, _ = decode_binary(to_node(bda))
            if arr.size >= min_len:
                return bda, arr
    return None, None


def _write_array(bda, values: np.ndarray) -> None:
    accs = {p.get("accession") for p in bda.findall(_q("cvParam"))}
    dtype = next(DTYPES[a] for a in DTYPES if a in accs)
    raw = np.asarray(values).astype(dtype).tobytes()
    if "MS:1000574" in accs:
        raw = zlib.compress(raw)
    text = base64.b64encode(raw).decode()
    bda.find(_q("binary")).text = text
    bda.set("encodedLength", str(len(text)))


def _scale_array(accession: str, factor: float):
    def apply(root) -> bool:
        bda, arr = _bda_with(root, accession, min_len=3)
        if bda is None:
            return False
        accs = {p.get("accession") for p in bda.findall(_q("cvParam"))}
        if not any(a in accs for a in DTYPES) or accs & set(NUMPRESS):
            return False  # numpress arrays: no encoder here, so the perturbation is not applicable
        arr = arr.astype(np.float64).copy()
        ok = np.isfinite(arr) & (arr != 0)  # demux output has NaN intensities: NaN * factor changes nothing
        if not np.any(ok):
            return False
        k = int(np.argmax(ok))
        arr[k] = arr[k] * factor
        _write_array(bda, arr)
        return True

    return apply


def _first_spectrum_param(accession: str):
    for s in _spectra(_ROOT[0]):
        for p in s.iter(_q("cvParam")):
            if p.get("accession") == accession:
                return p
    return None


_ROOT: list = [None]


def _remove_cv(accession: str):
    def apply(root) -> bool:
        p = _first_spectrum_param(accession)
        if p is None:
            return False
        p.getparent().remove(p)
        return True

    return apply


def _scale_cv(accession: str, factor: float):
    def apply(root) -> bool:
        p = _first_spectrum_param(accession)
        if p is None:
            return False
        v = float(p.get("value"))
        if not v and abs(factor - 1) < 1e-3:
            return False  # a relative within-tolerance edit of 0 is not expressible; not applicable
        p.set("value", repr(v * factor if v else factor - 1))
        return True

    return apply


def _change_unit(root) -> bool:
    p = _first_spectrum_param("MS:1000016")
    if p is None or not p.get("unitAccession"):
        return False
    if p.get("unitAccession") == "UO:0000031":
        p.set("unitAccession", "UO:0000010")
        p.set("unitName", "second")
    else:
        p.set("unitAccession", "UO:0000031")
        p.set("unitName", "minute")
    return True


def _extra_user(root) -> bool:
    s = next(_spectra(root), None)
    if s is None:
        return False
    up = etree.Element(_q("userParam"), name="parity selftest", value="1", type="xsd:int")
    first_child = [c for c in s if local(c.tag) in ("cvParam", "userParam")]
    (first_child[-1].addnext(up) if first_child else s.insert(0, up))
    return True


def _reorder(root) -> bool:
    sl = root.find(f".//{_q('spectrumList')}")
    if sl is None or len(sl) < 2:
        return False
    a, b = sl[0], sl[1]
    ia, ib = a.get("index"), b.get("index")
    a.set("index", ib)
    b.set("index", ia)
    sl.remove(b)
    sl.insert(0, b)
    return True


def _drop_last(root) -> bool:
    sl = root.find(f".//{_q('spectrumList')}")
    if sl is None or len(sl) < 1:
        return False
    sl.remove(sl[-1])
    sl.set("count", str(len(sl)))
    return True


def _change_id(root) -> bool:
    s = next(_spectra(root), None)
    if s is None:
        return False
    s.set("id", s.get("id") + "1")
    return True


def _change_selected_ion(factor: float):
    def apply(root) -> bool:
        for si in root.iter(_q("selectedIon")):
            for p in si.findall(_q("cvParam")):
                if p.get("accession") == "MS:1000744":
                    p.set("value", repr(float(p.get("value")) * factor))
                    return True
        return False

    return apply


def _change_sha1(root) -> bool:
    for p in root.iter(_q("cvParam")):
        if p.get("accession") == "MS:1000569":
            v = p.get("value")
            p.set("value", ("0" if v[0] != "0" else "1") + v[1:])
            return True
    return False


def _change_software_version(root) -> bool:
    for sw in root.iter(_q("software")):
        if sw.get("version"):
            sw.set("version", sw.get("version") + ".1")
            return True
    return False


def _move_location(root) -> bool:
    for sf in root.iter(_q("sourceFile")):
        loc = sf.get("location", "")
        if "Z:\\in" in loc:
            rest = loc.split("Z:\\in", 1)[1].replace("\\", "/")
            sf.set("location", "file://" + FAKE_IN + rest)
            return True
    return False


def _reorder_params(root) -> bool:
    for s in _spectra(root):
        ps = [c for c in s if local(c.tag) == "cvParam"]
        if len(ps) >= 2 and ps[0].get("accession") != ps[1].get("accession"):
            tail0, tail1 = ps[0].tail, ps[1].tail
            ps[1].addnext(ps[0])  # move the first after the second
            ps[1].tail, ps[0].tail = tail0, tail1
            return True
    return False


def _drop_last_chromatogram(root) -> bool:
    cl = root.find(f".//{_q('chromatogramList')}")
    if cl is None or len(cl) < 2:
        return False
    cl.remove(cl[-1])
    cl.set("count", str(len(cl)))
    return True


def _change_chromatogram_id(root) -> bool:
    c = next(root.iter(_q("chromatogram")), None)
    if c is None:
        return False
    c.set("id", c.get("id") + " x")
    return True


def _change_product_target(root) -> bool:
    for prod in root.iter(_q("product")):
        for p in prod.iter(_q("cvParam")):
            if p.get("accession") == "MS:1000827":
                p.set("value", repr(float(p.get("value")) + 0.5))
                return True
    return False


def _param_setter(parent_tag: str, accession: str, fn):
    def apply(root) -> bool:
        for el in root.iter(_q(parent_tag)):
            for p in el.iter(_q("cvParam")):
                if p.get("accession") == accession:
                    return fn(p) is not False
        return False

    return apply


def _set_location(value_fn):
    def apply(root) -> bool:
        for sf in root.iter(_q("sourceFile")):
            loc = sf.get("location", "")
            if "Z:\\in" in loc:
                rest = loc.split("Z:\\in", 1)[1].replace("\\", "/")
                sf.set("location", value_fn() + rest)
                return True
        return False

    return apply


def _to_64bit(root) -> bool:
    bda, arr = _bda_with(root, "MS:1000515", min_len=1)
    if bda is None:
        return False
    accs = [p for p in bda.findall(_q("cvParam"))]
    prec = next((p for p in accs if p.get("accession") in ("MS:1000521", "MS:1000523")), None)
    if prec is None:
        return False
    if prec.get("accession") == "MS:1000521":
        prec.set("accession", "MS:1000523")
        prec.set("name", "64-bit float")
    else:
        prec.set("accession", "MS:1000521")
        prec.set("name", "32-bit float")
    _write_array(bda, arr)  # same values, other width
    return True


def _edit_attr(tag: str, attr: str, fn):
    def apply(root) -> bool:
        el = next(root.iter(_q(tag)), None)
        if el is None or el.get(attr) is None:
            return False
        el.set(attr, fn(el.get(attr)))
        return True

    return apply


def _drop_first_cv(tag: str):
    def apply(root) -> bool:
        el = next(root.iter(_q(tag)), None)
        if el is None:
            return False
        p = next(el.iter(_q("cvParam")), None)
        if p is None:
            return False
        p.getparent().remove(p)
        return True

    return apply


def mzml_perturbations(precision: float) -> list[Perturbation]:
    """(name, expect tier A pass, apply). Metadata is held to 1e-6 relative; arrays to the fixture tolerance."""
    return [
        Perturbation("re-serialised, unchanged", True, lambda root: True),
        Perturbation("m/z beyond tolerance (x(1+100p))", False, _scale_array("MS:1000514", 1 + 100 * precision)),
        Perturbation("m/z within tolerance (x(1+0.1p))", True, _scale_array("MS:1000514", 1 + 0.1 * precision)),
        Perturbation("intensity beyond tolerance", False, _scale_array("MS:1000515", 1 + 100 * precision)),
        Perturbation("intensity array 32<->64-bit term", False, _to_64bit),
        Perturbation("missing cvParam (ms level)", False, _remove_cv("MS:1000511")),
        Perturbation("missing cvParam (scan start time)", False, _remove_cv("MS:1000016")),
        Perturbation("scan start time x(1+1.5e-6) (just past 1e-6)", False, _scale_cv("MS:1000016", 1 + 1.5e-6)),
        Perturbation("scan start time x(1+0.5e-6) (within 1e-6)", True, _scale_cv("MS:1000016", 1 + 0.5e-6)),
        Perturbation("scan start time x1.07 (pwiz sigfig-equal at 1e-2)", False, _scale_cv("MS:1000016", 1.07)),
        Perturbation("scan start time unit changed", False, _change_unit),
        Perturbation("extra userParam", False, _extra_user),
        Perturbation("reordered spectra (indices kept)", False, _reorder),
        Perturbation("dropped last spectrum", False, _drop_last),
        Perturbation("changed native ID", False, _change_id),
        Perturbation("selected ion m/z changed", False, _change_selected_ion(1 + 100 * precision)),
        Perturbation("source file SHA-1 changed", False, _change_sha1),
        Perturbation("software version changed", False, _change_software_version),
        Perturbation("fileDescription: fileContent cvParam removed", False, _drop_first_cv("fileContent")),
        Perturbation(
            "instrumentConfiguration: first cvParam removed", False, _drop_first_cv("instrumentConfiguration")
        ),
        Perturbation(
            "dataProcessing: processingMethod order changed",
            False,
            _edit_attr("processingMethod", "order", lambda v: str(int(v) + 7)),
        ),
        Perturbation("run attribute edited (id)", False, _edit_attr("run", "id", lambda v: v + "x")),
        Perturbation("chromatogram time beyond tolerance", False, _scale_array("MS:1000595", 1 + 100 * precision)),
        Perturbation("dropped last chromatogram", False, _drop_last_chromatogram),
        Perturbation("changed chromatogram ID", False, _change_chromatogram_id),
        Perturbation("product isolation target changed", False, _change_product_target),
        Perturbation(
            "input location: candidate staging path, POSIX form (masked)",
            True,
            _set_location(lambda: "file:///" + FAKE_IN),
        ),
        Perturbation(
            "input location: a different non-staging path",
            False,
            _set_location(lambda: "file:////tmp/parity-elsewhere/in"),
        ),
        Perturbation("cvParam order swapped (strict: positional)", False, _reorder_params),
    ]


def _load_unindexed(path: Path):
    tree = etree.parse(str(path), etree.XMLParser(huge_tree=True, remove_blank_text=False))
    root = tree.getroot()
    if local(root.tag) == "indexedmzML":
        root = root.find(_q("mzML"))
    return copy.deepcopy(root)


_START_RE = re.compile(rb'^(\s*)<(spectrum|chromatogram) [^>]*?\bid="([^"]*)"', re.M)


def emit_mzml(root, indexed: bool) -> bytes:
    """Serialise an mzML element; when `indexed`, wrap it the way pwiz does with a correct index + checksum."""
    body = etree.tostring(root, encoding="utf-8")
    decl = b'<?xml version="1.0" encoding="utf-8"?>\n'
    if not indexed:
        return decl + body + b"\n"
    doc = (
        decl + b'<indexedmzML xmlns="http://psi.hupo.org/ms/mzml" '
        b'xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" '
        b'xsi:schemaLocation="http://psi.hupo.org/ms/mzml '
        b'http://psidev.info/files/ms/mzML/xsd/mzML1.1.2_idx.xsd">\n  ' + body + b"\n"
    )
    found = [(m.start() + len(m.group(1)), m.group(2), m.group(3)) for m in _START_RE.finditer(doc)]
    idx = [b'<indexList count="2">\n']
    for kind in (b"spectrum", b"chromatogram"):
        idx.append(b'    <index name="' + kind + b'">\n')
        for pos, k, i in found:
            if k == kind:
                idx.append(b'      <offset idRef="' + i + b'">' + str(pos).encode() + b"</offset>\n")
        idx.append(b"    </index>\n")
    idx.append(b"  </indexList>\n")
    doc += b"  "
    ilo = len(doc)
    doc += b"".join(idx) + b"  <indexListOffset>" + str(ilo).encode() + b"</indexListOffset>\n  <fileChecksum>"
    return doc + hashlib.sha1(doc).hexdigest().encode() + b"</fileChecksum>\n</indexedmzML>\n"


def _index_probes(data: bytes) -> list[tuple[str, bytes]]:
    """Corruptions of a correct indexed document (all must fail)."""
    out = []
    m = re.search(rb'(<offset idRef="[^"]*">)(\d+)(</offset>)', data)
    if m:
        out.append(
            ("index: one offset off by one", data[: m.start(2)] + str(int(m.group(2)) + 1).encode() + data[m.end(2) :])
        )
    offs = list(re.finditer(rb'      <offset idRef="[^"]*">\d+</offset>\n', data))
    if len(offs) >= 2 and offs[0].end() == offs[1].start():
        a, b = offs[0].group(0), offs[1].group(0)
        out.append(("index: two entries swapped", data[: offs[0].start()] + b + a + data[offs[1].end() :]))
    if offs:
        o = offs[-1]
        out.append(("index: last entry dropped", data[: o.start()] + data[o.end() :]))
    m = re.search(rb"<fileChecksum>([0-9a-f]{40})", data)
    if m:
        bad = b"0" if data[m.start(1)] != ord("0") else b"1"
        out.append(("index: wrong fileChecksum", data[: m.start(1)] + bad + data[m.start(1) + 1 :]))
    return out


def _compare_probe(orc, name: str, data: bytes, precision: float, norm, workdir: Path, i: int) -> dict:
    cand = workdir / f"p{i:03d}"
    cand.mkdir(parents=True, exist_ok=True)
    for other in orc.outputs:  # multi-output cells (e.g. one mzML per wiff sample): the rest is unchanged
        if other != name:
            (cand / other).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(orc.out_dir / other, cand / other)
    (cand / name).write_bytes(gzip.compress(data, mtime=0) if name.endswith(".gz") else data)
    stderr = (orc.dir / "stderr.txt").read_text(errors="replace") if (orc.dir / "stderr.txt").exists() else ""
    res = compare_dirs(
        orc.out_dir,
        orc.exit_code,
        cand,
        orc.exit_code,
        precision,
        norm,
        oracle_outputs=orc.outputs,
        oracle_stderr=stderr,
        candidate_stderr=stderr,
        limit=5,
    )
    shutil.rmtree(cand, ignore_errors=True)
    return res


def selftest_mzml(orc, name: str, precision: float, workdir: Path, use_msdiff: bool = False) -> list[dict]:
    from .compare import passed_tier
    from .compare.mzml import is_indexed
    from .runner import msdiff_pair

    path = orc.out_dir / name
    indexed = is_indexed(path)
    base_root = _load_unindexed(path)
    norm = Normaliser([FAKE_IN])
    out = []
    probes: list[tuple[str, bool, bytes]] = []
    for p in mzml_perturbations(precision):
        root = copy.deepcopy(base_root)
        _ROOT[0] = root
        if not p.apply(root):
            out.append({"perturbation": p.name, "applicable": False})
            continue
        probes.append((p.name, p.expect_pass, emit_mzml(root, indexed)))
    good = emit_mzml(copy.deepcopy(base_root), indexed)
    probes.append(
        ("index removed" if indexed else "index added", False, emit_mzml(copy.deepcopy(base_root), not indexed))
    )
    if indexed:
        probes += [(n, False, d) for n, d in _index_probes(good)]
    for i, (pname, expect, data) in enumerate(probes):
        res = _compare_probe(orc, name, data, precision, norm, workdir, i)
        ok_tier = passed_tier(res["tier"])
        row = {
            "perturbation": pname,
            "applicable": True,
            "expect_pass": expect,
            "tier": res["tier"],
            "tier_a_pass": ok_tier,
            "ok": ok_tier == expect,
            "first": res["first_difference"],
        }
        if use_msdiff and not pname.startswith("index"):
            target = workdir / "msdiff" / name.removesuffix(".gz")
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
            md = msdiff_pair(path, target, precision, norm)
            row["msdiff_equal"] = md["equal"]
            row["msdiff_agrees"] = md["equal"] == ok_tier
            if not row["msdiff_agrees"]:
                row["msdiff_stdout"] = md["stdout"][:1500]
        out.append(row)
    return out


# ---------------------------------------------------------------- text-ish formats


def _perturb_bytes(fmt: str, data: bytes, precision: float) -> list[tuple[str, bool, bytes | None]]:
    """(name, expect_pass, perturbed bytes or None if not applicable)."""
    res = []
    if fmt in ("MGF", "MS1", "MS2", "text"):
        text = data.decode("utf-8", "replace")
        lines = text.split("\n")
        # a peak line: two numbers
        idx = next((i for i, ln in enumerate(lines) if re.fullmatch(r"\d+\.\d+ \S+", ln)), None)
        if fmt == "text":
            idx = next((i for i, ln in enumerate(lines) if "binary: [" in ln and re.search(r"\] \d", ln)), None)
        if idx is not None:
            ln = lines[idx]
            m = re.search(r"(\d+\.\d+)" if fmt != "text" else r"\] (\d+(\.\d+)?)", ln)
            val = float(m.group(1))
            new = repr(val * (1 + 100 * precision) + (1.0 if val == 0 else 0))
            bad = lines.copy()
            bad[idx] = ln[: m.start(1)] + new + ln[m.end(1) :]
            res.append(("peak value beyond tolerance", False, "\n".join(bad).encode()))
            drop = lines.copy()
            del drop[idx]
            res.append(("peak removed", False, "\n".join(drop).encode()))
        else:
            res.append(("peak value beyond tolerance", False, None))
        if fmt == "MGF":
            t = next((i for i, ln in enumerate(lines) if ln.startswith("TITLE=")), None)
            if t is not None:
                bad = lines.copy()
                bad[t] = bad[t] + "x"
                res.append(("TITLE changed", False, "\n".join(bad).encode()))
        if fmt in ("MS1", "MS2"):
            c = next((i for i, ln in enumerate(lines) if ln.startswith("H\tCreationDate")), None)
            if c is not None:
                ok = lines.copy()
                ok[c] = "H\tCreationDate Thu Jan  1 00:00:00 1970"
                res.append(("CreationDate changed (masked)", True, "\n".join(ok).encode()))
    elif fmt in ("CMS1", "CMS2"):
        if len(data) > 2056 + 8:
            bad = bytearray(data)
            scan = struct.unpack_from("<i", bad, 2056)[0]
            struct.pack_into("<i", bad, 2056, scan + 1)
            res.append(("scan number changed", False, bytes(bad)))
            ok = bytearray(data)
            ok[8 : 8 + 128] = b"CreationDate Thu Jan  1 00:00:00 1970\n".ljust(128, b"\0")
            res.append(("CreationDate changed (masked)", True, bytes(ok)))
    elif fmt == "mzXML":
        text = data.decode("latin-1")
        m = re.search(r'retentionTime="PT([0-9.]+)S"', text)
        if m:
            v = float(m.group(1)) * (1 + 1000 * precision) + 1
            bad = text[: m.start(1)] + f"{v:.6g}" + text[m.end(1) :]
            res.append(("scan retentionTime changed", False, bad.encode("latin-1")))
        m = re.search(r'<scan num="(\d+)"', text)
        if m:
            bad = text[: m.start(1)] + str(int(m.group(1)) + 100000) + text[m.end(1) :]
            res.append(("scan num changed", False, bad.encode("latin-1")))
    return res


def selftest_file(orc, name: str, precision: float, workdir: Path, use_msdiff: bool = False) -> list[dict]:
    from .compare import passed_tier

    fmt = format_of(name)
    if fmt == "mzML":
        return selftest_mzml(orc, name, precision, workdir, use_msdiff)
    if fmt not in COMPARATORS:
        return []
    path = orc.out_dir / name
    data = gzip.decompress(path.read_bytes()) if name.endswith(".gz") else path.read_bytes()
    out = []
    for i, (pname, expect_pass, bad) in enumerate(_perturb_bytes(fmt, data, precision)):
        if bad is None:
            out.append({"perturbation": pname, "applicable": False})
            continue
        res = _compare_probe(orc, name, bad, precision, Normaliser(), workdir, i)
        ok_tier = passed_tier(res["tier"])
        out.append(
            {
                "perturbation": pname,
                "applicable": True,
                "expect_pass": expect_pass,
                "tier": res["tier"],
                "tier_a_pass": ok_tier,
                "ok": ok_tier == expect_pass,
                "first": res["first_difference"],
            }
        )
    return out


def oracle_vs_oracle(orc, precision: float) -> dict:
    """The cached oracle output compared with itself through compare_dirs (stderr included)."""
    stderr = (orc.dir / "stderr.txt").read_text(errors="replace") if (orc.dir / "stderr.txt").exists() else ""
    return compare_dirs(
        orc.out_dir,
        orc.exit_code,
        orc.out_dir,
        orc.exit_code,
        precision,
        Normaliser(),
        oracle_outputs=orc.outputs,
        oracle_stderr=stderr,
        candidate_stderr=stderr,
    )


def error_cell_probes(orc, precision: float, workdir: Path) -> list[dict]:
    """For an oracle cell that failed (exit != 0): matching stderr -> E (or A(truncated)); a different message,
    a different exit code, or an extra output file -> fail."""
    from .compare import passed_tier

    stderr = (orc.dir / "stderr.txt").read_text(errors="replace")
    cand = workdir / "err"
    if cand.exists():
        shutil.rmtree(cand)
    shutil.copytree(orc.out_dir, cand)
    rows = []

    def probe(name, expect, cexit, cerr, extra=False):
        if extra:
            (cand / "extra.mzML").write_text("<mzML/>")
        res = compare_dirs(
            orc.out_dir,
            orc.exit_code,
            cand,
            cexit,
            precision,
            Normaliser(),
            oracle_outputs=orc.outputs,
            oracle_stderr=stderr,
            candidate_stderr=cerr,
        )
        if extra:
            (cand / "extra.mzML").unlink()
        ok_tier = passed_tier(res["tier"])
        rows.append(
            {
                "perturbation": name,
                "applicable": True,
                "expect_pass": expect,
                "tier": res["tier"],
                "tier_a_pass": ok_tier,
                "ok": ok_tier == expect,
                "first": res["first_difference"],
            }
        )

    probe("error cell: same exit code and stderr", True, orc.exit_code, stderr)
    probe(
        "error cell: same exit code, Wine-style path spelling in stderr", True, orc.exit_code, stderr.replace("/", "\\")
    )
    probe(
        "error cell: same exit code, different stderr message",
        False,
        orc.exit_code,
        stderr + "\n[candidate] some other error\n",
    )
    probe("error cell: different exit code", False, orc.exit_code + 1, stderr)
    probe("error cell: candidate writes an extra output", False, orc.exit_code, stderr, extra=True)
    if orc.outputs:  # oracle left a partial file; a clean candidate failure writes nothing -> E
        for name in orc.outputs:
            (cand / name).unlink()
        probe("error cell: oracle partial output, candidate writes nothing", True, orc.exit_code, stderr)
        probe(
            "error cell: oracle partial output, candidate writes nothing, other message",
            False,
            orc.exit_code,
            stderr + "\nother\n",
        )
        for name in orc.outputs:
            shutil.copy(orc.out_dir / name, cand / name)
    if not orc.outputs:
        res = compare_dirs(
            orc.out_dir,
            orc.exit_code,
            cand,
            orc.exit_code,
            precision,
            Normaliser(),
            oracle_outputs=orc.outputs,
            oracle_stderr=stderr,
            candidate_stderr=stderr,
        )
        rows.append(
            {
                "perturbation": "error cell without output is tier E, never C",
                "applicable": True,
                "expect_pass": True,
                "tier": res["tier"],
                "tier_a_pass": res["tier"] == "E",
                "ok": res["tier"] == "E",
                "first": res["first_difference"],
            }
        )
    for name in orc.outputs:  # truncated partial outputs: one byte shorter must fail
        f = cand / name
        f.write_bytes(f.read_bytes()[:-1])
        res = compare_dirs(
            orc.out_dir,
            orc.exit_code,
            cand,
            orc.exit_code,
            precision,
            Normaliser(),
            oracle_outputs=orc.outputs,
            oracle_stderr=stderr,
            candidate_stderr=stderr,
        )
        rows.append(
            {
                "perturbation": "error cell: partial output one byte shorter",
                "applicable": True,
                "expect_pass": False,
                "tier": res["tier"],
                "tier_a_pass": passed_tier(res["tier"]),
                "ok": not passed_tier(res["tier"]),
                "first": res["first_difference"],
            }
        )
        shutil.copy(orc.out_dir / name, f)
    shutil.rmtree(cand, ignore_errors=True)
    return rows


def run_selftest(cells, use_msdiff: bool = False, perturb: str | None = None, log=print) -> dict:
    """Oracle vs oracle for every cell; perturbations for cells matching the `perturb` globs (default all)."""
    import fnmatch

    from . import oracle

    results = {"oracle_vs_oracle": {}, "perturbations": {}}
    error_probes_done = 0
    with tempfile.TemporaryDirectory(prefix="msparity-", dir=config.CACHE_ROOT) as tmp:
        for cell in cells:
            orc = oracle.cached(cell)
            if orc is None:
                continue
            prec = cell.fixture.diff_precision
            if cell.ub_reason:
                results["oracle_vs_oracle"][cell.key] = "UB"
                continue
            r = oracle_vs_oracle(orc, prec)
            results["oracle_vs_oracle"][cell.key] = r["tier"]
            wd = Path(tmp) / cell.fixture.id / cell.flags_hash
            if orc.exit_code != 0 and (not perturb or error_probes_done < 6):
                error_probes_done += 1
                rows = error_cell_probes(orc, prec, wd)
                results["perturbations"][f"{cell.key}/<error cell>"] = rows
                bad = [x for x in rows if not x["ok"]]
                log(
                    f"{'ok ' if not bad else 'BAD'} {cell.key}/<error cell>: {len(rows)} probes"
                    + (f"; unexpected: {[b['perturbation'] for b in bad]}" if bad else "")
                )
            if perturb and not any(fnmatch.fnmatchcase(cell.cell_id, p) for p in perturb.split(",")):
                continue
            for name in orc.outputs:
                f = orc.out_dir / name
                if f.stat().st_size > 50 * 1024 * 1024:
                    continue
                rows = selftest_file(orc, name, prec, wd, use_msdiff=use_msdiff)
                shutil.rmtree(wd, ignore_errors=True)
                if rows:
                    results["perturbations"][f"{cell.key}/{name}"] = rows
                    bad = [r for r in rows if r.get("applicable") and not r["ok"]]
                    log(
                        f"{'ok ' if not bad else 'BAD'} {cell.key}/{name}: "
                        f"{sum(1 for r in rows if r.get('applicable'))} perturbations"
                        + (f"; unexpected: {[b['perturbation'] for b in bad]}" if bad else "")
                    )
    rows = [r for v in results["perturbations"].values() for r in v if r.get("applicable")]
    results["summary"] = {
        "oracle_vs_oracle_cells": len(results["oracle_vs_oracle"]),
        "oracle_vs_oracle_tiers": {
            t: sum(1 for x in results["oracle_vs_oracle"].values() if x == t)
            for t in set(results["oracle_vs_oracle"].values())
        },
        "perturbation_checks": len(rows),
        "perturbation_unexpected": sum(1 for r in rows if not r["ok"]),
        "msdiff_checks": sum(1 for r in rows if "msdiff_agrees" in r),
        "msdiff_disagreements": [
            {"perturbation": r["perturbation"], "tier_a_pass": r["tier_a_pass"], "msdiff_equal": r["msdiff_equal"]}
            for r in rows
            if r.get("msdiff_agrees") is False
        ],
    }
    return results
