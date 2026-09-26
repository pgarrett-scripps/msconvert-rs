#!/usr/bin/env python3
"""Independently compare a Thermo mzML export with a pinned reference."""
import argparse
import base64
import collections
import gzip
import json
import struct
import zlib
from lxml import etree

NS = {"m": "http://psi.hupo.org/ms/mzml"}

def spectra(path):
    source = gzip.open(path, "rb") if path.endswith(".gz") else open(path, "rb")
    with source:
        return etree.parse(source).findall(".//m:spectrum", NS)

def values(spectrum, accession):
    return [p.get("value", "") for p in spectrum.findall(f'.//m:cvParam[@accession="MS:{accession}"]', NS)]

def arrays(spectrum):
    result = {}
    for array in spectrum.findall("m:binaryDataArrayList/m:binaryDataArray", NS):
        accessions = {p.get("accession") for p in array.findall("m:cvParam", NS)}
        binary = base64.b64decode(array.findtext("m:binary", namespaces=NS) or "")
        if "MS:1000574" in accessions:
            binary = zlib.decompress(binary)
        code = "d" if "MS:1000523" in accessions else "f"
        data = struct.unpack("<" + code * (len(binary) // struct.calcsize(code)), binary)
        if "MS:1000514" in accessions:
            result["mz"] = data
        if "MS:1000515" in accessions:
            result["intensity"] = data
    return [(mz, intensity) for mz, intensity in zip(result["mz"], result["intensity"]) if intensity != 0]

def compare(actual, reference):
    left, right = spectra(actual), spectra(reference)
    counts = collections.Counter()
    mismatches = collections.defaultdict(list)
    max_mz_error = 0.0
    for a, b in zip(left, right):
        assert a.get("id") == b.get("id")
        ap, bp = arrays(a), arrays(b)
        assert len(ap) == len(bp), a.get("id")
        counts["nonzero_peaks"] += len(ap)
        for x, y in zip(ap, bp):
            max_mz_error = max(max_mz_error, abs(x[0] - y[0]))
            counts["intensity_mismatches"] += x[1] != y[1]
        for accession in ["1000511", "1000129", "1000130", "1000512", "1000041", "1001581", "1000045", "1000138", "1000016", "1000827", "1000828", "1000829", "1000744"]:
            av, bv = values(a, accession), values(b, accession)
            same = av == bv
            if not same and len(av) == len(bv) and accession not in ["1000512", "1000129", "1000130"]:
                try:
                    same = all(abs(float(x) - float(y)) <= max(1e-6, abs(float(y)) * 1e-7) for x, y in zip(av, bv))
                except ValueError:
                    pass
            if not same:
                mismatches[accession].append({"id": a.get("id"), "actual": av, "reference": bv})
        ar = [p.get("spectrumRef") for p in a.findall(".//m:precursor", NS)]
        br = [p.get("spectrumRef") for p in b.findall(".//m:precursor", NS)]
        counts["parent_reference_mismatches"] += ar != br
    assert len(left) == len(right)
    summary = {}
    for accession, rows in mismatches.items():
        deltas = []
        for row in rows:
            try:
                deltas.extend(abs(float(x) - float(y)) for x, y in zip(row["actual"], row["reference"]))
            except ValueError:
                pass
        summary[accession] = {"count": len(rows), "examples": rows[:8], "max_absolute_error": max(deltas) if deltas else None}
    return {"spectrum_count": len(left), "max_nonzero_mz_error": max_mz_error, **counts, "metadata_mismatches": summary, "profile_policy": "stored nonzero samples compared, synthetic zero padding excluded"}

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("actual")
    parser.add_argument("reference")
    args = parser.parse_args()
    result = compare(args.actual, args.reference)
    print(json.dumps(result, indent=2))
    if result["max_nonzero_mz_error"] != 0.0 or result["intensity_mismatches"] or result["parent_reference_mismatches"]:
        raise SystemExit("Qualification failed: nonzero peaks or parent references differ")
