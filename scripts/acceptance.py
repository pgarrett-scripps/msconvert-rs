#!/usr/bin/env python3
"""Optional local qualification using independently parsed mzML and private fixtures.

Requires Python 3 and lxml. No fixture is downloaded or modified.
"""
import argparse
import base64
import gzip
import hashlib
import json
import signal
import struct
import subprocess
import time
import zlib
from pathlib import Path
from lxml import etree

NS = {"m": "http://psi.hupo.org/ms/mzml"}


def digest(path):
    paths = sorted(path.rglob("*")) if path.is_dir() else [path]
    return {str(p.relative_to(path) if path.is_dir() else p.name): hashlib.file_digest(p.open("rb"), "sha256").hexdigest() for p in paths if p.is_file()}


def arrays(element):
    out = {}
    for a in element.findall("m:binaryDataArrayList/m:binaryDataArray", NS):
        cv = {p.get("accession") for p in a.findall("m:cvParam", NS)}
        raw = base64.b64decode(a.findtext("m:binary", namespaces=NS) or "")
        if "MS:1000574" in cv:
            raw = zlib.decompress(raw)
        precision = "d" if "MS:1000523" in cv else "f"
        count = len(raw) // struct.calcsize(precision)
        values = struct.unpack("<" + precision * count, raw)
        for accession in ["MS:1000514", "MS:1000515", "MS:1000595"]:
            if accession in cv:
                out[accession] = values
    return out


def check_mzml(path, schema):
    raw = gzip.decompress(path.read_bytes()) if path.suffix == ".gz" else path.read_bytes()
    tree = etree.fromstring(raw)
    mzml = tree if etree.QName(tree).localname == "mzML" else tree.find("m:mzML", NS)
    schema.assertValid(mzml)
    spectra = mzml.findall(".//m:spectrum", NS)
    ids = {s.get("id") for s in spectra}
    assert len(ids) == len(spectra)
    for node in mzml.findall(".//m:precursor", NS):
        assert node.get("spectrumRef") is None or node.get("spectrumRef") in ids
    for element in spectra + mzml.findall(".//m:chromatogram", NS):
        decoded = arrays(element)
        assert all(len(v) == int(element.get("defaultArrayLength")) for v in decoded.values())
    if etree.QName(tree).localname == "indexedmzML":
        for index in tree.findall("m:indexList/m:index", NS):
            name = index.get("name")
            for item in index:
                start = int(item.text)
                head = raw[start:raw.index(b">", start) + 1]
                assert head.startswith(("<" + name + " ").encode()), head[:100]
                parsed = etree.fromstring(head[:-1] + b"/>")
                assert parsed.get("id") == item.get("idRef")
        offset = int(tree.findtext("m:indexListOffset", namespaces=NS))
        assert raw[offset:].startswith(b"<indexList ")
        end = raw.index(b"<fileChecksum>") + len(b"<fileChecksum>")
        assert hashlib.sha1(raw[:end]).hexdigest() == tree.findtext("m:fileChecksum", namespaces=NS)
    return spectra


def text_peaks(path):
    spectra = []
    for line in path.read_text().splitlines():
        if line == "BEGIN IONS" or line.startswith("S\t"):
            spectra.append([])
        elif line and (line[0].isdigit() or line[0] in ".-"):
            fields = line.split()
            if len(fields) == 2:
                spectra[-1].append(tuple(map(float, fields)))
    return spectra


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binary", type=Path, default=Path("target/release/msconvert-rs"))
    p.add_argument("--fixtures", type=Path, required=True)
    p.add_argument("--schema", type=Path, required=True)
    p.add_argument("--profile-reference", type=Path, required=True)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    binary = args.binary.resolve()
    args.out.mkdir(parents=True, exist_ok=False)
    schema = etree.XMLSchema(etree.parse(str(args.schema)))
    results = {"tool_version": subprocess.check_output([binary, "--version"], text=True).strip(), "checks": {}}
    before = digest(args.fixtures)

    def convert(name, flags=(), success=True, directory="converted"):
        command = [str(binary), str(args.fixtures / name), *flags, "-o", str(args.out / directory), "--json"]
        run = subprocess.run(command, capture_output=True, text=True, timeout=900)
        assert (run.returncode == 0) == success, run.stderr
        report = json.loads(run.stdout)
        result = report["results"][0]
        output_name = Path(result.get("report", result)["output"]).name
        (args.out / (directory + "-" + output_name + ".json")).write_text(json.dumps(report, indent=2) + "\n")
        return report

    convert("angiotensin.raw")
    convert("angiotensin.raw", ["--mzML", "--stored-centroids"], directory="centroid")
    convert("angiotensin.raw", ["--mgf", "--stored-centroids"])
    convert("angiotensin.raw", ["--ms2", "--stored-centroids"])
    spectra = check_mzml(args.out / "converted/angiotensin.mzML", schema)
    centroids = check_mzml(args.out / "centroid/angiotensin.mzML", schema)
    reference_file = gzip.open(args.profile_reference, "rb") if args.profile_reference.suffix == ".gz" else args.profile_reference.open("rb")
    with reference_file as stream:
        reference = etree.parse(stream).findall(".//m:spectrum", NS)
    assert len(spectra) == len(reference) == 10
    details = []
    for actual, expected in zip(spectra, reference):
        assert actual.get("id") == expected.get("id")
        a, e = arrays(actual), arrays(expected)
        actual_nonzero = [(x, y) for x, y in zip(a["MS:1000514"], a["MS:1000515"]) if y != 0]
        expected_nonzero = [(x, y) for x, y in zip(e["MS:1000514"], e["MS:1000515"]) if y != 0]
        assert actual_nonzero == expected_nonzero
        details.append({"id": actual.get("id"), "nonzero_points_exact": len(actual_nonzero), "stored_points": len(a["MS:1000514"]), "reference_points": len(e["MS:1000514"])})
    results["checks"]["thermo_profile"] = {"spectra": 10, "nonzero_values_match_exactly": True, "zero_padding_differs": True, "scans": details}
    expected_centroids = [list(zip(arrays(s)["MS:1000514"], arrays(s)["MS:1000515"])) for s in centroids]
    assert text_peaks(args.out / "converted/angiotensin.mgf") == expected_centroids
    assert text_peaks(args.out / "converted/angiotensin.ms2") == expected_centroids
    results["checks"]["thermo_text_outputs"] = {"spectra": len(centroids), "centroid_arrays_match_mzml_exactly": True}
    convert("large-vendor.raw")
    large = check_mzml(args.out / "converted/large-vendor.mzML", schema)
    assert len(large) == 5445
    results["checks"]["large_thermo"] = {"spectra": len(large), "schema_index_checksum_valid": True, "numerical_reference": "Run scripts/qualify_thermo.py for independent reference comparison"}
    convert("example-dda.d", ["--allow-experimental", "--allow-approximate-calibration", "--mobility-collapse"], directory="bruker")
    bruker = check_mzml(args.out / "bruker/example-dda.mzML", schema)
    assert len(bruker) == 2519
    results["checks"]["bruker"] = {"spectra": len(bruker), "schema_index_checksum_valid": True, "calibration_qualified": False, "representation": "precursor-associated MS2, mobility collapsed, no MS1"}
    timeout = convert("example-dda.d", ["--allow-experimental", "--allow-approximate-calibration", "--mobility-collapse", "--timeout-seconds", "1"], success=False, directory="timeout")
    assert "timed out" in timeout["results"][0]["error"]
    assert not list((args.out / "timeout").iterdir())
    if hasattr(signal, "SIGINT"):
        out = args.out / "cancel"
        child = subprocess.Popen([str(binary), str(args.fixtures / "example-dda.d"), "--allow-experimental", "--mobility-collapse", "-o", str(out)], stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        for _ in range(200):
            if out.exists() and list(out.glob(".msconvert-rs-*")):
                break
            time.sleep(0.01)
        child.send_signal(signal.SIGINT)
        _, stderr = child.communicate(timeout=10)
        assert child.returncode == 130, stderr
        assert not list(out.iterdir())
    assert before == digest(args.fixtures)
    results["checks"]["operational"] = {"timeout_cleanup": True, "sigint_cleanup": True, "inputs_unchanged": True}
    results["input_sha256"] = before
    (args.out / "summary.json").write_text(json.dumps(results, indent=2) + "\n")
    print(json.dumps(results, indent=2))

if __name__ == "__main__":
    main()
