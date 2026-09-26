#!/usr/bin/env python3
"""Compare qualified Agilent MRM mzML with an independently generated vendor reference."""
import argparse
import hashlib
import json
from pathlib import Path
import numpy as np
from lxml import etree
from instrument_expansion_acceptance import arrays, cvs, NS, MZ, INTENSITY

def sha(path):
    return hashlib.file_digest(path.open("rb"), "sha256").hexdigest()

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--source", type=Path, required=True)
    p.add_argument("--mzml", type=Path, required=True)
    p.add_argument("--reference", type=Path, required=True)
    p.add_argument("--schema", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    parser = etree.XMLParser(resolve_entities=False, no_network=True)
    native = etree.parse(str(args.mzml), parser)
    reference = etree.parse(str(args.reference), parser)
    etree.XMLSchema(etree.parse(str(args.schema))).assertValid(native)
    source = native.find(".//m:sourceFile", NS)
    assert "MS:1002846" in cvs(source)
    assert "MS:1002848" in cvs(source)
    a = native.findall(".//m:spectrum", NS)
    b = reference.findall(".//m:spectrum", NS)
    assert len(a) == len(b)
    rt_error = 0.0
    peaks = 0
    channels = set()
    for own, ref in zip(a, b):
        assert own.get("id") == ref.get("id")
        oa, ra = arrays(own), arrays(ref)
        np.testing.assert_array_equal(oa[MZ], ra[MZ])
        np.testing.assert_array_equal(oa[INTENSITY], ra[INTENSITY])
        peaks += len(oa[MZ])
        own_rt = float(cvs(own.find("m:scanList/m:scan", NS))["MS:1000016"])
        ref_rt = float(cvs(ref.find("m:scanList/m:scan", NS))["MS:1000016"])
        rt_error = max(rt_error, abs(own_rt-ref_rt))
        assert abs(own_rt-ref_rt) < 1e-12
        assert cvs(own)["MS:1000511"] == cvs(ref)["MS:1000511"] == "2"
        assert "MS:1000127" in cvs(own) and "MS:1000127" in cvs(ref)
        assert "MS:1000128" not in cvs(own) and "MS:1000128" not in cvs(ref)
        assert "MS:1000130" not in cvs(own) and "MS:1000129" not in cvs(own)
        assert not own.findall("m:precursorList/m:precursor", NS)
        channel = own.find('m:userParam[@name="Agilent MRM channel"]', NS)
        assert channel is not None
        channels.add(channel.get("value"))
    evidence = {
        "schema_version": 1,
        "fixture": "PXD004747 Cdc19_ubp2_AQUA.d",
        "native_sha256": sha(args.mzml), "reference_sha256": sha(args.reference),
        "source_sha256": {name: sha(args.source / "AcqData" / name) for name in ["MSScan.bin", "MSPeak.bin", "Devices.xml"]},
        "reference_image": "proteowizard/pwiz-skyline-i-agree-to-the-vendor-licenses@sha256:52d830174eec595fc9fb17628effbbacec8b931fc13620a87fb44c77263daaef",
        "reference_flags": ["--mzML", "--srmAsSpectra", "--zlib"],
        "scan_ids_matched": len(a), "peak_pairs_exact": peaks,
        "ms_level_and_centroid_continuity_match": True,
        "retention_time_max_absolute_error_minutes": rt_error,
        "source_mrm_channels_retained": len(channels), "xsd_valid": True,
        "limitations": ["One QQQ MRM acquisition with stored peak format3", "Polarity and precursor isolation metadata absent", "Collision energy and transition chromatograms omitted", "QTOF format2 calibration and profile paths rejected", "No source channel to Q1/Q3 mapping is inferred"]
    }
    args.out.write_text(json.dumps(evidence, indent=2) + "\n")
    print(json.dumps(evidence, indent=2))

if __name__ == "__main__":
    main()
