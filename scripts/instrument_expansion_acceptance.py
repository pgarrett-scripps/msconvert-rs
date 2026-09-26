#!/usr/bin/env python3
"""Check DIA mzML against source SQLite and an independent vendor conversion."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import sqlite3
import zlib
import numpy as np
from lxml import etree

NS = {"m": "http://psi.hupo.org/ms/mzml"}
MZ = "MS:1000514"
INTENSITY = "MS:1000515"
MOBILITY = ("MS:1003008", "MS:1003006", "MS:1002816")

def cvs(node):
    return {p.get("accession"): p.get("value") for p in node.findall("m:cvParam", NS)}

def arrays(spectrum):
    result = {}
    for node in spectrum.findall("m:binaryDataArrayList/m:binaryDataArray", NS):
        params = cvs(node)
        payload = base64.b64decode(node.findtext("m:binary", namespaces=NS) or "", validate=True)
        if "MS:1000574" in params and payload:
            payload = zlib.decompress(payload)
        dtype = "<f8" if "MS:1000523" in params else "<f4" if "MS:1000521" in params else "<i8"
        values = np.frombuffer(payload, dtype=dtype)
        assert len(values) == int(spectrum.get("defaultArrayLength"))
        for key in (MZ, INTENSITY, *MOBILITY):
            if key in params:
                result[key] = values
    return result

def sha(path):
    return hashlib.file_digest(path.open("rb"), "sha256").hexdigest()

def distribution(values):
    values = np.concatenate(values)
    return dict(zip(("min", "median", "p95", "p99", "max"), np.percentile(values, [0, 50, 95, 99, 100]).tolist()))

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--dia", type=Path, required=True)
    p.add_argument("--mzml", type=Path, required=True)
    p.add_argument("--reference", type=Path, required=True)
    p.add_argument("--schema", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    parser = etree.XMLParser(huge_tree=True, resolve_entities=False, no_network=True)
    native = etree.parse(str(args.mzml), parser)
    reference = etree.parse(str(args.reference), parser)
    etree.XMLSchema(etree.parse(str(args.schema))).assertValid(native)
    db = sqlite3.connect(args.dia.joinpath("analysis.tdf").resolve().as_uri() + "?mode=ro", uri=True)
    expected_count = db.execute("SELECT SUM(NumPeaks) FROM Frames").fetchone()[0]
    sources = {row[0]: row[1] for row in db.execute("SELECT Id,AccumulationTime FROM Frames")}
    ref_spectra = reference.findall(".//m:spectrum", NS)
    refs = {}
    for s in ref_spectra:
        ident = dict(part.split("=") for part in s.get("id").split())
        refs[(int(ident["frame"]), int(ident["scanStart"]) - 1, int(ident["scanEnd"]))] = s
    count = 0
    raw_intensity_sum = 0.0
    windows = 0
    unmatched_points = 0
    paired = 0
    mz_errors = []
    mobility_errors = []
    intensity_errors = []
    spectra = native.findall(".//m:spectrum", NS)
    for s in spectra:
        ident = dict(part.split("=") for part in s.get("id").split())
        frame, begin, end = (int(ident[k]) for k in ("frame", "scanStart", "scanEnd"))
        a = arrays(s)
        count += len(a[MZ])
        raw_intensity_sum += float(np.sum(a[INTENSITY]))
        expected = db.execute("SELECT w.IsolationMz,w.IsolationWidth,w.CollisionEnergy FROM DiaFrameMsMsInfo i JOIN DiaFrameMsMsWindows w USING(WindowGroup) WHERE Frame=? AND ScanNumBegin=? AND ScanNumEnd=?", (frame, begin, end)).fetchall()
        precursors = s.findall("m:precursorList/m:precursor", NS)
        if expected:
            assert len(precursors) == 1
            precursor = precursors[0]
            assert precursor.get("spectrumRef") is None
            assert not precursor.findall("m:selectedIonList/m:selectedIon", NS)
            mz, width, energy = expected[0]
            isolation = cvs(precursor.find("m:isolationWindow", NS))
            assert float(isolation["MS:1000827"]) == mz
            assert float(isolation["MS:1000828"]) == width / 2
            assert float(isolation["MS:1000829"]) == width / 2
            assert float(cvs(precursor.find("m:activation", NS))["MS:1000045"]) == energy
            windows += 1
        else:
            assert not precursors
        rs = refs.pop((frame, begin, end), None)
        if rs is None:
            assert not expected
            unmatched_points += len(a[MZ])
            continue
        b = arrays(rs)
        assert len(a[MZ]) == len(b[MZ])
        am = next(a[k] for k in MOBILITY if k in a)
        bm = next(b[k] for k in MOBILITY if k in b)
        ai = np.lexsort((a[MZ], -am))
        bi = np.lexsort((b[MZ], -bm))
        mz_errors.append(abs(a[MZ][ai] - b[MZ][bi]) / b[MZ][bi] * 1e6)
        mobility_errors.append(abs(am[ai] - bm[bi]))
        intensity_errors.append(abs(b[INTENSITY][bi] - a[INTENSITY][ai] * 100.0 / sources[frame]))
        paired += len(a[MZ])
    assert not refs
    assert count == expected_count
    assert max(float(np.max(v)) for v in intensity_errors if len(v)) <= 0.5001
    result = {
        "schema_version": 1,
        "fixture": "real timsTOF SCP idle-flow DIA acquisition",
        "source_sha256": {f.name: sha(f) for f in sorted(args.dia.iterdir()) if f.is_file()},
        "native_sha256": sha(args.mzml), "reference_sha256": sha(args.reference),
        "reference_image": "proteowizard/pwiz-skyline-i-agree-to-the-vendor-licenses@sha256:52d830174eec595fc9fb17628effbbacec8b931fc13620a87fb44c77263daaef",
        "reference_flags": ["--mzML", "--combineIonMobilitySpectra", "--zlib"],
        "native_spectra": len(spectra), "reference_spectra": len(ref_spectra),
        "raw_ions": count, "raw_intensity_sum": raw_intensity_sum,
        "paired_ions": paired, "preserved_outside_window_ions": unmatched_points,
        "source_isolation_windows_matched": windows, "xsd_valid": True,
        "mz_absolute_error_ppm": distribution(mz_errors),
        "inverse_mobility_absolute_error": distribution(mobility_errors),
        "normalized_intensity_absolute_error": distribution(intensity_errors),
        "calibration_equivalent": False,
        "pairing": "Same frame and mobility interval, equal point counts, ordered by decreasing mobility and increasing m/z. Rank correspondence is assumed within each mobility scan.",
        "limitations": ["One real DIA acquisition is not broad instrument qualification", "Pure Rust m/z and mobility calibration differ from the vendor reference", "Native intensities are raw counts, vendor intensities are accumulation-time normalized and rounded", "Native export retains mobility gaps that the reference omits"]
    }
    args.out.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))

if __name__ == "__main__":
    main()
