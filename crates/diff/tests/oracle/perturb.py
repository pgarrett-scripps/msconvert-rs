#!/usr/bin/env python3
"""Make perturbed copies of a small pwiz reference mzML for msdiff agreement checks.

Usage: perturb.py BASE.mzML OUTDIR

Writes OUTDIR/base.mzML (a copy) and one OUTDIR/<case>.mzML per case in CASES.
cases.json in this directory lists (case, msdiff flags, oracle verdict).
The base must be a non-indexed pwiz mzML with zlib 32-bit arrays, like
pwiz/data/vendor_readers/Thermo/Reader_Thermo_Test.data/BSA-FT-HCD-centroid.mzML.
"""
import base64, pathlib, re, struct, sys, zlib


def sub1(pattern, repl, text):
    out, n = re.subn(pattern, repl, text, count=1, flags=re.S)
    if n != 1:
        raise SystemExit(f"pattern not found: {pattern}")
    return out


def scale_array(text, which, element, factor):
    """Scale one element of the `which`-th (0-based) zlib float32 binary array."""
    matches = list(re.finditer(r'<binaryDataArray encodedLength="\d+">(.*?)<binary>([^<]*)</binary>', text, re.S))
    m = matches[which]
    raw = zlib.decompress(base64.b64decode(m.group(2)))
    vals = list(struct.unpack(f"<{len(raw)//4}f", raw))
    vals[element] *= factor
    enc = base64.b64encode(zlib.compress(struct.pack(f"<{len(vals)}f", *vals))).decode()
    new = f'<binaryDataArray encodedLength="{len(enc)}">{m.group(1)}<binary>{enc}</binary>'
    return text[: m.start()] + new + text[m.end():]


CASES = {
    "same": lambda t: t,
    "cv_tiny": lambda t: sub1(r'(name="scan start time" value=")([0-9.]+)', lambda m: m.group(1) + repr(float(m.group(2)) * (1 + 1e-9)), t),
    "cv_big": lambda t: sub1(r'(name="collision energy" value=")30.0', r"\g<1>30.5", t),
    "int_leading_zero": lambda t: sub1(r'(name="charge state" value=")2"', r'\g<1>02"', t),
    "selected_ion": lambda t: sub1(r'(name="selected ion m/z" value=")722.32421875', r"\g<1>722.4", t),
    "user_param": lambda t: sub1(r'(<userParam name="ms level" value=")1', r"\g<1>2", t),
    "mz_tiny": lambda t: scale_array(t, 0, 3, 1 + 5e-7),
    "mz_big": lambda t: scale_array(t, 0, 3, 1 + 1e-4),
    "spectrum_id": lambda t: sub1(r'(<spectrum index="0" id=")([^"]*)"', r'\g<1>\g<2>9"', t),
    "software_version": lambda t: sub1(r'(<software id="pwiz" version=")[^"]*"', r'\g<1>9.9.9"', t),
    "chromatogram_intensity": lambda t: scale_array(t, 3, 0, 1 + 1e-3),
    "drop_cv": lambda t: sub1(r'\s*<cvParam [^>]*name="beam-type collision-induced dissociation"[^>]*/>', "", t),
}

if __name__ == "__main__":
    base, outdir = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    outdir.mkdir(parents=True, exist_ok=True)
    text = base.read_text(encoding="utf-8")
    (outdir / "base.mzML").write_text(text, encoding="utf-8")
    for name, f in CASES.items():
        (outdir / f"{name}.mzML").write_text(f(text), encoding="utf-8")
