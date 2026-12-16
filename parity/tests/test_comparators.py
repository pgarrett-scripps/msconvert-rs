"""Comparator tests on pwiz corpus reference mzML (no docker) and on synthetic peak-list files."""

import struct
import zlib
from pathlib import Path

import numpy as np
import pytest

from msparity import config, oracle
from msparity.compare import compare_dirs, compare_file
from msparity.compare.common import Normaliser
from msparity.compare.peaklists import compare_cms, compare_mgf, compare_msn
from msparity.fixtures import load_manifest
from msparity.selftest import selftest_mzml

VR = config.PWIZ_ROOT / "pwiz" / "data" / "vendor_readers"
CORPUS = [
    VR / "Thermo" / "Reader_Thermo_Test.data" / "090701-LTQVelos-unittest-01.mzML",  # many spectra + chromatograms
    VR / "Bruker" / "Reader_Bruker_Test.data" / "timsTOF_autoMSMS_Urine_50s_neg.mzML",
    VR / "ABI" / "Reader_ABI_Test.data" / "Enolase_repeats_AQv1.4.2-20070918_en_01.mzML",  # SRM chromatograms
]
corpus = pytest.mark.skipif(not CORPUS[0].exists(), reason="pwiz checkout not present")


@corpus
@pytest.mark.parametrize("path", CORPUS, ids=lambda p: p.name)
def test_reference_mzml_equals_itself(path):
    res = compare_file("mzML", path, path, 1e-6, Normaliser())
    assert res["tier"] == "C", res


@corpus
@pytest.mark.parametrize("path", CORPUS, ids=lambda p: p.name)
def test_perturbations_are_caught(path, tmp_path):
    rows = selftest_mzml(path, 1e-6, tmp_path)
    applicable = [r for r in rows if r["applicable"]]
    assert len(applicable) >= 7
    bad = [r for r in applicable if not r["ok"]]
    assert not bad, bad


@corpus
def test_reordered_spectra_are_caught(tmp_path):
    rows = selftest_mzml(CORPUS[0], 1e-6, tmp_path)
    row = next(r for r in rows if r["perturbation"].startswith("reordered spectra"))
    assert row["applicable"] and not row["tier_a_pass"]
    assert "spectrum[0" in row["first"]


@corpus
def test_different_files_fail_with_precise_location():
    a = VR / "Thermo" / "Reader_Thermo_Test.data" / "BSA-FT-HCD.mzML"
    b = VR / "Thermo" / "Reader_Thermo_Test.data" / "BSA-FT-HCD-centroid.mzML"
    res = compare_file("mzML", a, b, 1e-6, Normaliser())
    assert res["tier"] == "fail"
    assert res["tier_a"]["differences"]


def _mgf(peaks, title="t.1.1.2"):
    body = "\n".join(f"{m} {i}" for m, i in peaks)
    return f"BEGIN IONS\nTITLE={title}\nRTINSECONDS=963.6375339\nPEPMASS=722.32421875\n\nCHARGE=2+\n{body}\nEND IONS\n"


def test_mgf(tmp_path):
    a, b, c = tmp_path / "a.mgf", tmp_path / "b.mgf", tmp_path / "c.mgf"
    a.write_text(_mgf([(100.1, 5.0), (200.2, 0.0)]))
    b.write_text(_mgf([(100.1000000001, 5.0), (200.2, 0.0)]))
    c.write_text(_mgf([(100.2, 5.0), (200.2, 0.0)]))
    assert compare_mgf(a, b, 1e-6, Normaliser()).ok
    rep = compare_mgf(a, c, 1e-6, Normaliser())
    assert not rep.ok and "[m/z][0]" in rep.diffs[0].path
    # the blank line after PEPMASS is a field: dropping it is a difference
    d = tmp_path / "d.mgf"
    d.write_text(_mgf([(100.1, 5.0), (200.2, 0.0)]).replace("\n\nCHARGE", "\nCHARGE"))
    assert not compare_mgf(a, d, 1e-6, Normaliser()).ok


def test_ms2_masks_creation_date(tmp_path):
    body = "H\tExtractor\tProteoWizard\nS\t1\t1\t722.3242\nI\tNativeID\tscan=1\nZ\t2\t1443.641\n118.8053 0\n"
    a, b, c = tmp_path / "a.ms2", tmp_path / "b.ms2", tmp_path / "c.ms2"
    a.write_text("H\tCreationDate Wed Dec 16 07:22:25 2026\n" + body)
    b.write_text("H\tCreationDate Thu Jan  1 00:00:00 1970\n" + body)
    c.write_text("H\tCreationDate Thu Jan  1 00:00:00 1970\n" + body.replace("Z\t2", "Z\t3"))
    assert compare_msn(a, b, 1e-6, Normaliser()).ok
    assert not compare_msn(a, c, 1e-6, Normaliser()).ok


def _cms(scan: int, mz: list[float], inten: list[float], date: str) -> bytes:
    hdr = struct.pack("<ii", 4, 3)
    lines = [f"CreationDate {date}", "Extractor ProteoWizard"]
    block = b"".join(ln.encode().ljust(128, b"\0") for ln in lines) + b"\xab" * (128 * (16 - len(lines)))
    cm = zlib.compress(np.array(mz, "<f8").tobytes())
    ci = zlib.compress(np.array(inten, "<f4").tobytes())
    rec = struct.pack("<iidffddddfiii", scan, scan, 722.3, 16.06, 100.0, 500.0, 0, 0, 1000.0, 0, 1, 0, len(mz))
    rec += struct.pack("<id", 2, 1443.6) + struct.pack("<ii", len(cm), len(ci)) + cm + ci
    return hdr + block + rec


def test_cms(tmp_path):
    a, b, c = tmp_path / "a.cms2", tmp_path / "b.cms2", tmp_path / "c.cms2"
    a.write_bytes(_cms(1, [100.0, 200.0], [1.0, 2.0], "Wed"))
    b.write_bytes(_cms(1, [100.0, 200.0], [1.0, 2.0], "Thu"))
    c.write_bytes(_cms(1, [100.0, 200.1], [1.0, 2.0], "Thu"))
    assert compare_cms(a, b, 1e-6, Normaliser()).ok
    rep = compare_cms(a, c, 1e-6, Normaliser())
    assert not rep.ok and "[mz][1]" in rep.diffs[0].path


def test_compare_dirs_checks_names_and_exit_codes(tmp_path):
    a, b = tmp_path / "a", tmp_path / "b"
    a.mkdir()
    b.mkdir()
    (a / "x.mgf").write_text(_mgf([(1.0, 1.0)]))
    (b / "y.mgf").write_text(_mgf([(1.0, 1.0)]))
    res = compare_dirs(a, 0, b, 0, 1e-6, Normaliser())
    assert res["tier"] == "fail" and "output files differ" in res["first_difference"]
    (b / "y.mgf").rename(b / "x.mgf")
    assert compare_dirs(a, 0, b, 0, 1e-6, Normaliser())["tier"] == "C"
    assert compare_dirs(a, 0, b, 1, 1e-6, Normaliser())["tier"] == "fail"


def _cached_output(cell_id: str):
    m = load_manifest()
    cell = next(c for c in m.cells(fixtures="pwiz-mzml-thermo-ltqvelos") if c.cell_id == cell_id)
    r = oracle.cached(cell)
    return (r.out_dir / next(iter(r.outputs))) if r and r.outputs else None


def test_numpress_decoding_matches_64bit_output():
    """Oracle `-n` (numpress linear + slof) decodes to the oracle `--64` arrays within numpress error."""
    from msparity.compare.mzml import decode_binary, iter_mzml

    n, d = _cached_output("numpress-all"), _cached_output("64")
    if not (n and d):
        pytest.skip("oracle cache for pwiz-mzml-thermo-ltqvelos not seeded")
    checked = 0
    for (ka, sa), (_kb, sb) in zip(iter_mzml(Path(n), {}), iter_mzml(Path(d), {})):
        if ka != "spectrum":
            continue
        for x, y in zip(sa.children[-1].children, sb.children[-1].children):
            vx, _ = decode_binary(x)
            vy, _ = decode_binary(y)
            assert vx.shape == vy.shape
            if vx.size:
                assert np.allclose(vx, vy, rtol=2e-4, atol=1e-3)
                checked += 1
        if checked > 40:
            break
    assert checked


@corpus
def test_equally_truncated_outputs_compare_up_to_the_cut(tmp_path):
    """msconvert can exit non-zero leaving a truncated file; equal truncation passes, unequal fails."""
    src = CORPUS[0].read_bytes()
    a, b, c = tmp_path / "a.mzML", tmp_path / "b.mzML", tmp_path / "c.mzML"
    src = src.replace(b"<mzML ", b'<indexedmzML xmlns="http://psi.hupo.org/ms/mzml">\n<mzML ', 1)  # as if indexed
    cut = src.index(b"<spectrum ", len(src) // 2) + 200
    a.write_bytes(src[:cut])
    b.write_bytes(src[:cut])
    c.write_bytes(src)
    same = compare_file("mzML", a, b, 1e-6, Normaliser())
    assert same["tier"] in ("A", "B", "C") and same["tier_a"]["notes"], same
    assert compare_file("mzML", a, c, 1e-6, Normaliser())["tier"] == "fail"
