"""Comparator self-test: oracle vs oracle must reach tier C, and deliberately perturbed copies of oracle
outputs must be caught (or, for within-tolerance / masked perturbations, must still pass tier A)."""

from __future__ import annotations

import base64
import copy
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
        k = int(np.argmax(arr != 0)) if np.any(arr != 0) else 1
        arr[k] = arr[k] * factor if arr[k] != 0 else 1.0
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
        if len(ps) >= 2:
            ps[0].addnext(copy.deepcopy(ps[1]))
            s.remove(ps[1])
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


def mzml_perturbations(precision: float) -> list[Perturbation]:
    return [
        Perturbation("m/z beyond tolerance (x(1+100p))", False, _scale_array("MS:1000514", 1 + 100 * precision)),
        Perturbation("m/z within tolerance (x(1+0.1p))", True, _scale_array("MS:1000514", 1 + 0.1 * precision)),
        Perturbation("intensity beyond tolerance", False, _scale_array("MS:1000515", 1 + 100 * precision)),
        Perturbation("missing cvParam (ms level)", False, _remove_cv("MS:1000511")),
        Perturbation("missing cvParam (scan start time)", False, _remove_cv("MS:1000016")),
        Perturbation("scan start time value beyond tolerance", False, _scale_cv("MS:1000016", 1 + 1000 * precision)),
        Perturbation("scan start time unit changed", False, _change_unit),
        Perturbation("extra userParam", False, _extra_user),
        Perturbation("reordered spectra (indices kept)", False, _reorder),
        Perturbation("dropped last spectrum", False, _drop_last),
        Perturbation("changed native ID", False, _change_id),
        Perturbation("selected ion m/z changed", False, _change_selected_ion(1 + 100 * precision)),
        Perturbation("source file SHA-1 changed", False, _change_sha1),
        Perturbation("software version changed", False, _change_software_version),
        Perturbation("chromatogram time beyond tolerance", False, _scale_array("MS:1000595", 1 + 100 * precision)),
        Perturbation("dropped last chromatogram", False, _drop_last_chromatogram),
        Perturbation("changed chromatogram ID", False, _change_chromatogram_id),
        Perturbation("product isolation target changed", False, _change_product_target),
        Perturbation("input location moved (masked)", True, _move_location),
        Perturbation("cvParam order swapped (pwiz Diff is order-insensitive)", True, _reorder_params),
    ]


def _load_unindexed(path: Path):
    tree = etree.parse(str(path), etree.XMLParser(huge_tree=True, remove_blank_text=False))
    root = tree.getroot()
    if local(root.tag) == "indexedmzML":
        root = root.find(_q("mzML"))
    return copy.deepcopy(root)


def _write(root, path: Path) -> None:
    etree.ElementTree(root).write(str(path), xml_declaration=True, encoding="utf-8")


def selftest_mzml(path: Path, precision: float, workdir: Path, use_msdiff: bool = False) -> list[dict]:
    from .runner import msdiff_pair

    base_root = _load_unindexed(path)
    name = path.name.removesuffix(".gz")
    base = workdir / "base" / name
    base.parent.mkdir(parents=True, exist_ok=True)
    _write(base_root, base)
    norm = Normaliser([FAKE_IN])
    out = []
    for i, p in enumerate(mzml_perturbations(precision)):
        root = copy.deepcopy(base_root)
        _ROOT[0] = root
        if not p.apply(root):
            out.append({"perturbation": p.name, "applicable": False})
            continue
        target = workdir / f"p{i:02d}" / name
        target.parent.mkdir(parents=True, exist_ok=True)
        _write(root, target)
        rep = COMPARATORS["mzML"](base, target, precision, norm, limit=5)
        passed = rep.ok
        row = {
            "perturbation": p.name,
            "applicable": True,
            "expect_pass": p.expect_pass,
            "tier_a_pass": passed,
            "ok": passed == p.expect_pass,
            "first": rep.first(),
        }
        if use_msdiff:
            md = msdiff_pair(base, target, precision, norm)
            row["msdiff_equal"] = md["equal"]
            row["msdiff_agrees"] = md["equal"] == passed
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


def _strip_xml_index(fmt: str, data: bytes) -> bytes:
    if fmt == "mzXML":
        cut = data.find(b"<index ")
        if cut >= 0:
            data = data[:cut] + b"</mzXML>\n"
    return data


def selftest_file(path: Path, precision: float, workdir: Path, use_msdiff: bool = False) -> list[dict]:
    fmt = format_of(path.name)
    if fmt == "mzML":
        return selftest_mzml(path, precision, workdir, use_msdiff)
    if fmt not in COMPARATORS or path.name.endswith(".gz"):
        return []
    data = _strip_xml_index(fmt, path.read_bytes())
    base = workdir / "base" / path.name
    base.parent.mkdir(parents=True, exist_ok=True)
    base.write_bytes(data)
    out = []
    for i, (name, expect_pass, bad) in enumerate(_perturb_bytes(fmt, data, precision)):
        if bad is None:
            out.append({"perturbation": name, "applicable": False})
            continue
        target = workdir / f"p{i:02d}" / path.name
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(bad)
        rep = COMPARATORS[fmt](base, target, precision, Normaliser(), limit=5)
        out.append(
            {
                "perturbation": name,
                "applicable": True,
                "expect_pass": expect_pass,
                "tier_a_pass": rep.ok,
                "ok": rep.ok == expect_pass,
                "first": rep.first(),
            }
        )
    return out


def oracle_vs_oracle(out_dir: Path, exit_code: int, outputs: dict, precision: float) -> dict:
    """The cached oracle output compared with itself must be tier C."""
    return compare_dirs(out_dir, exit_code, out_dir, exit_code, precision, Normaliser(), oracle_outputs=outputs)


def run_selftest(cells, use_msdiff: bool = False, perturb: str | None = None, log=print) -> dict:
    """Oracle vs oracle for every cell; perturbations for cells matching the `perturb` globs (default all)."""
    import fnmatch

    from . import oracle

    results = {"oracle_vs_oracle": {}, "perturbations": {}}
    with tempfile.TemporaryDirectory(prefix="msparity-", dir=config.CACHE_ROOT) as tmp:
        for cell in cells:
            orc = oracle.cached(cell)
            if orc is None:
                continue
            prec = cell.fixture.diff_precision
            r = oracle_vs_oracle(orc.out_dir, orc.exit_code, orc.outputs, prec)
            results["oracle_vs_oracle"][cell.key] = r["tier"]
            if perturb and not any(fnmatch.fnmatchcase(cell.cell_id, p) for p in perturb.split(",")):
                continue
            for name in orc.outputs:
                f = orc.out_dir / name
                if f.stat().st_size > 50 * 1024 * 1024:
                    continue
                wd = Path(tmp) / cell.fixture.id / cell.flags_hash
                rows = selftest_file(f, prec, wd, use_msdiff=use_msdiff)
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
