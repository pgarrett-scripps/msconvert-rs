#!/usr/bin/env python3
"""Compare mobility-resolved TDF output against independent vendor spectra."""
import argparse
import json
from pathlib import Path
import numpy as np
from lxml import etree
from instrument_expansion_acceptance import NS, MZ, MOBILITY, arrays, distribution, sha


def identity(spectrum, vendor=False):
    values = dict(item.split("=") for item in spectrum.get("id").split())
    return (int(values["frame"]), int(values["scanStart"]) - int(vendor), int(values["scanEnd"]))


def compare(native, reference):
    parser = etree.XMLParser(resolve_entities=False, no_network=True, huge_tree=True)
    tree = etree.parse(str(reference), parser)
    spectra = tree.findall(".//m:spectrum", NS)
    refs = {identity(s, True): arrays(s) for s in spectra}
    if len(refs) != len(spectra):
        raise ValueError("Duplicate reference frame and scan interval")
    mz_errors, mobility_errors = [], []
    methods = set()
    pairs = 0
    for _, spectrum in etree.iterparse(str(native), events=("end",), tag="{" + NS["m"] + "}spectrum", resolve_entities=False, no_network=True, huge_tree=True):
        key = identity(spectrum)
        if key in refs:
            a, b = arrays(spectrum), refs.pop(key)
            if len(a[MZ]) != len(b[MZ]):
                raise ValueError(f"Different point counts for {key}")
            am = next(a[k] for k in MOBILITY if k in a)
            bm = next(b[k] for k in MOBILITY if k in b)
            if not all(np.isfinite(v).all() for v in (a[MZ], b[MZ], am, bm)):
                raise ValueError(f"Non-finite calibration values for {key}")
            if not all((v > 0).all() for v in (a[MZ], b[MZ], am, bm)):
                raise ValueError(f"Non-positive calibration values for {key}")
            ai, bi = np.lexsort((a[MZ], -am)), np.lexsort((b[MZ], -bm))
            mz_errors.append(abs(a[MZ][ai] - b[MZ][bi]) / b[MZ][bi] * 1e6)
            mobility_errors.append(abs(am[ai] - bm[bi]))
            pairs += 1
            for param in spectrum.findall("m:userParam", NS):
                if param.get("name") in ("TDF m/z calibration", "TDF mobility calibration"):
                    methods.add((param.get("name"), param.get("value")))
        spectrum.clear()
        while spectrum.getprevious() is not None:
            del spectrum.getparent()[0]
        if not refs:
            break
    if refs:
        raise ValueError(f"Reference segments absent from output: {len(refs)}")
    if not mz_errors or not sum(map(len, mz_errors)):
        raise ValueError("No comparable ions")
    return {
        "compared_segments": pairs,
        "compared_ions": sum(map(len, mz_errors)),
        "mz_absolute_error_ppm": distribution(mz_errors),
        "inverse_mobility_absolute_error": distribution(mobility_errors),
        "calibration_methods": [dict(name=n, value=v) for n, v in sorted(methods)],
    }


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--native", type=Path, required=True)
    p.add_argument("--reference", type=Path, required=True)
    p.add_argument("--baseline", type=Path)
    p.add_argument("--reference-filter", help="Record the exact filter used for the vendor reference")
    p.add_argument("--source", type=Path, required=True)
    p.add_argument("--max-mz-ppm", type=float)
    p.add_argument("--max-mobility-error", type=float)
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    for threshold in (args.max_mz_ppm, args.max_mobility_error):
        if threshold is not None and (not np.isfinite(threshold) or threshold < 0):
            p.error("Numeric thresholds must be finite and nonnegative")
    result = compare(args.native, args.reference)
    result.update({
        "schema_version": 1,
        "source_sha256": {f.name: sha(f) for f in sorted(args.source.iterdir()) if f.is_file()},
        "native_sha256": sha(args.native),
        "reference_sha256": sha(args.reference),
        "reference_flags": ["--mzML", "--combineIonMobilitySpectra", "--zlib"] + (["--filter", args.reference_filter] if args.reference_filter else []),
        "reference_image": "proteowizard/pwiz-skyline-i-agree-to-the-vendor-licenses@sha256:52d830174eec595fc9fb17628effbbacec8b931fc13620a87fb44c77263daaef",
        "pairing": "Same source frame and scan interval, equal point counts, decreasing mobility and increasing m/z. Rank correspondence is assumed within each mobility scan.",
        "broad_calibration_qualification": False,
        "limitations": ["Source calibration coefficients are used without reference fitting", "Static mobility formula does not implement pressure compensation", "Unsupported m/z models retain an explicitly labeled boundary approximation", "Agreement on these acquisitions does not qualify other instruments or coefficient layouts"],
    })
    if args.baseline:
        result["baseline"] = compare(args.baseline, args.reference)
        result["baseline_sha256"] = sha(args.baseline)
    failures = []
    if args.max_mz_ppm is not None and result["mz_absolute_error_ppm"]["max"] > args.max_mz_ppm:
        failures.append("m/z error exceeds requested limit")
    if args.max_mobility_error is not None and result["inverse_mobility_absolute_error"]["max"] > args.max_mobility_error:
        failures.append("mobility error exceeds requested limit")
    result["failures"] = failures
    args.out.write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps(result, indent=2))
    return int(bool(failures))


if __name__ == "__main__":
    raise SystemExit(main())
