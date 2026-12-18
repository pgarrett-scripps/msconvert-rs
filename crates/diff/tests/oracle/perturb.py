#!/usr/bin/env python3
"""Make perturbed copies of small pwiz reference mzML files for msdiff agreement checks.

Usage: perturb.py PWIZ_ROOT OUTDIR

PWIZ_ROOT is the pwiz checkout at ed8dc8a (the directory holding pwiz/data/...).
For each base in BASES, writes OUTDIR/<base>/base.mzML (a copy) and one
OUTDIR/<base>/<case>.mzML per case. cases.json in this directory lists, per
(base, case, flags), the oracle msdiff exit code and stdout, and our expected
strict-mode verdict. Comparisons run inside OUTDIR/<base> as
`msdiff FLAGS base.mzML <case>.mzML`.
"""
import base64, math, pathlib, re, struct, sys, zlib

BASES = {
    "bsa": "pwiz/data/vendor_readers/Thermo/Reader_Thermo_Test.data/BSA-FT-HCD-centroid.mzML",
    "qc": "pwiz/data/vendor_readers/Waters/Reader_Waters_Test.data/QC_LCMS2-2_23_268-1-1.mzML",
}

PRECISION = {"MS:1000521": "f", "MS:1000523": "d", "MS:1000519": "i", "MS:1000522": "q"}
PRECISION_NAME = {"f": "32-bit float", "d": "64-bit float", "i": "32-bit integer", "q": "64-bit integer"}
PRECISION_ACC = {v: k for k, v in PRECISION.items()}


def sub1(pattern, repl, text):
    out, n = re.subn(pattern, repl, text, count=1, flags=re.S)
    if n != 1:
        raise SystemExit(f"pattern not found: {pattern}")
    return out


def element_span(text, tag, index):
    m = re.search(rf'<{tag} index="{index}"[^>]*>.*?</{tag}>', text, re.S)
    if not m:
        raise SystemExit(f"{tag} {index} not found")
    return m.start(), m.end()


def in_element(tag, index, fn):
    """Apply fn to the text of <tag index="index"> only."""
    def edit(text):
        s, e = element_span(text, tag, index)
        return text[:s] + fn(text[s:e]) + text[e:]
    return edit


def spectrum(i, fn):
    return in_element("spectrum", i, fn)


def chromatogram(i, fn):
    return in_element("chromatogram", i, fn)


ARRAY = re.compile(r'<binaryDataArray((?:\s[^>]*)?)>(.*?)<binary>([^<]*)</binary>', re.S)


def edit_array(j, values=None, precision=None, compression=None):
    """Edit the j-th binaryDataArray of a block: values(list) -> list, and/or re-encode."""
    def edit(block):
        m = list(ARRAY.finditer(block))[j]
        attrs, params, data = m.group(1), m.group(2), m.group(3)
        acc = re.search(r'accession="(MS:100052[1-3]|MS:1000519)"', params).group(1)
        fmt = PRECISION[acc]
        zipped = "MS:1000574" in params
        raw = base64.b64decode(data)
        if zipped:
            raw = zlib.decompress(raw)
        size = struct.calcsize(fmt)
        vals = list(struct.unpack(f"<{len(raw)//size}{fmt}", raw))
        if values:
            vals = values(vals)
        new_fmt = precision or fmt
        new_zip = zipped if compression is None else compression
        if new_fmt != fmt:
            params = params.replace(f'accession="{acc}" name="{PRECISION_NAME[fmt]}"',
                                    f'accession="{PRECISION_ACC[new_fmt]}" name="{PRECISION_NAME[new_fmt]}"')
        if new_zip != zipped:
            params = (params.replace('accession="MS:1000574" name="zlib compression"', 'accession="MS:1000576" name="no compression"')
                      if not new_zip else
                      params.replace('accession="MS:1000576" name="no compression"', 'accession="MS:1000574" name="zlib compression"'))
        out = struct.pack(f"<{len(vals)}{new_fmt}", *vals)
        if new_zip:
            out = zlib.compress(out)
        enc = base64.b64encode(out).decode()
        attrs = re.sub(r'encodedLength="\d+"', f'encodedLength="{len(enc)}"', attrs)
        attrs = re.sub(r'arrayLength="\d+"', f'arrayLength="{len(vals)}"', attrs)
        return block[: m.start()] + f"<binaryDataArray{attrs}>{params}<binary>{enc}</binary>" + block[m.end():]
    return edit


def set_at(k, f):
    def g(vals):
        vals = list(vals)
        vals[k] = f(vals[k])
        return vals
    return g


def first_nonzero(f):
    def g(vals):
        vals = list(vals)
        k = next(i for i, v in enumerate(vals) if v != 0)
        vals[k] = f(vals[k])
        return vals
    return g


def first_zero(f):
    def g(vals):
        vals = list(vals)
        k = next(i for i, v in enumerate(vals) if v == 0)
        vals[k] = f(vals[k])
        return vals
    return g


def drop_element(tag, list_tag, index):
    """Remove <tag index=index> (the last one) and decrement the list count."""
    def edit(text):
        s, e = element_span(text, tag, index)
        s = text.rfind("\n", 0, s)
        text = text[:s] + text[e:]
        return re.sub(rf'(<{list_tag} count=")(\d+)', lambda m: m.group(1) + str(int(m.group(2)) - 1), text, count=1)
    return edit


def swap_spectra(i, j):
    def edit(text):
        si, ei = element_span(text, "spectrum", i)
        sj, ej = element_span(text, "spectrum", j)
        a, b = text[si:ei], text[sj:ej]
        a2 = a.replace(f'<spectrum index="{i}"', f'<spectrum index="{j}"', 1)
        b2 = b.replace(f'<spectrum index="{j}"', f'<spectrum index="{i}"', 1)
        return text[:si] + b2 + text[ei:sj] + a2 + text[ej:]
    return edit


def drop_array(j):
    def edit(block):
        m = list(re.finditer(r'\s*<binaryDataArray(?:\s[^>]*)?>.*?</binaryDataArray>', block, re.S))[j]
        block = block[: m.start()] + block[m.end():]
        return re.sub(r'(<binaryDataArrayList count=")(\d+)', lambda x: x.group(1) + str(int(x.group(2)) - 1), block, count=1)
    return edit


def chain(*fns):
    def edit(text):
        for f in fns:
            text = f(text)
        return text
    return edit


def swap_lines(pattern_a, pattern_b):
    """Swap two adjacent lines matching the patterns (first occurrence)."""
    def edit(text):
        return sub1(rf'(\n[^\n]*{pattern_a}[^\n]*)(\n[^\n]*{pattern_b}[^\n]*)', r"\2\1", text)
    return edit


def duplicate_line(pattern):
    def edit(text):
        return sub1(rf'(\n[^\n]*{pattern}[^\n]*)', r"\1\1", text)
    return edit


CASES = {
    "bsa": {
        "same": lambda t: t,
        "cv_tiny": lambda t: sub1(r'(name="scan start time" value=")([0-9.]+)', lambda m: m.group(1) + repr(float(m.group(2)) * (1 + 1e-9)), t),
        "cv_big": lambda t: sub1(r'(name="collision energy" value=")30.0', r"\g<1>30.5", t),
        "int_leading_zero": lambda t: sub1(r'(name="charge state" value=")2"', r'\g<1>02"', t),
        "selected_ion": lambda t: sub1(r'(name="selected ion m/z" value=")722.32421875', r"\g<1>722.4", t),
        "user_param": lambda t: sub1(r'(<userParam name="ms level" value=")1', r"\g<1>2", t),
        "mz_tiny": spectrum(0, edit_array(0, set_at(3, lambda v: v * (1 + 5e-7)))),
        "mz_big": spectrum(0, edit_array(0, set_at(3, lambda v: v * (1 + 1e-4)))),
        "spectrum_id": lambda t: sub1(r'(<spectrum index="0" id=")([^"]*)"', r'\g<1>\g<2>9"', t),
        "software_version": lambda t: sub1(r'(<software id="pwiz" version=")[^"]*"', r'\g<1>9.9.9"', t),
        "chromatogram_intensity": chromatogram(0, edit_array(1, set_at(0, lambda v: v * (1 + 1e-3)))),
        "param_group": lambda t: sub1(r'(<referenceableParamGroup id="[^"]*">)',
                                      r'\1\n      <cvParam cvRef="MS" accession="MS:1000529" name="instrument serial number" value="X1"/>', t),
        "drop_cv": lambda t: sub1(r'\s*<cvParam [^>]*name="beam-type collision-induced dissociation"[^>]*/>', "", t),
    },
    "qc": {
        "same": lambda t: t,
        "drop_spectrum": drop_element("spectrum", "spectrumList", 9),
        "reorder_spectra": swap_spectra(0, 1),
        "drop_array": spectrum(0, drop_array(1)),
        "default_array_length": lambda t: sub1(r'(<spectrum index="0" [^>]*defaultArrayLength=")191"', r'\g<1>190"', t),
        "array_length": spectrum(0, chain(
            edit_array(0, lambda v: v[:-1]), edit_array(1, lambda v: v[:-1]),
            lambda b: b.replace('defaultArrayLength="191"', 'defaultArrayLength="190"', 1))),
        "precision_64": spectrum(0, edit_array(0, precision="d")),
        "no_compression": spectrum(0, edit_array(1, compression=False)),
        "int_array_plus_one": chromatogram(0, edit_array(2, set_at(0, lambda v: v + 1))),
        "int_array_negative": chromatogram(0, edit_array(2, first_nonzero(lambda v: -v))),
        "int_array_64": chromatogram(0, edit_array(2, precision="q")),
        "isolation_window": spectrum(8, lambda b: sub1(r'(name="isolation window target m/z" value=")500.0', r"\g<1>501.0", b)),
        "activation": spectrum(8, lambda b: sub1(r'(name="collision energy" value=")3.0', r"\g<1>4.0", b)),
        "scan_window": spectrum(8, lambda b: sub1(r'(name="scan window upper limit" value=")900.0', r"\g<1>901.0", b)),
        "instrument_configuration_ref": chain(
            lambda t: sub1(r'(\s*<instrumentConfiguration id="IC">.*?</instrumentConfiguration>)',
                           lambda m: m.group(1) + m.group(1).replace('id="IC"', 'id="IC2"'), t),
            lambda t: sub1(r'(<instrumentConfigurationList count=")1', r"\g<1>2", t),
            spectrum(8, lambda b: b.replace("<scan>", '<scan instrumentConfigurationRef="IC2">', 1))),
        "data_processing": lambda t: sub1(r'(<processingMethod order=")0"', r'\g<1>1"', t),
        "negative_value": spectrum(8, edit_array(1, first_nonzero(lambda v: -v))),
        "nan_value": spectrum(8, edit_array(1, first_nonzero(lambda v: math.nan))),
        "zero_value": spectrum(8, edit_array(1, first_nonzero(lambda v: 0.0))),
        "near_zero_value": spectrum(0, edit_array(1, first_zero(lambda v: 1e-9))),
        "drop_chromatogram": drop_element("chromatogram", "chromatogramList", 4),
        "cv_reorder": spectrum(8, swap_lines('name="ms level"', 'name="positive scan"')),
        "cv_duplicate": spectrum(8, duplicate_line('name="positive scan"')),
        "cv_large_value": spectrum(8, lambda b: sub1(r'(name="total ion current" value=")3.91191e05', r"\g<1>3.91192e05", b)),
    },
}


if __name__ == "__main__":
    root, outdir = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    for base, rel in BASES.items():
        d = outdir / base
        d.mkdir(parents=True, exist_ok=True)
        text = (root / rel).read_text(encoding="utf-8")
        (d / "base.mzML").write_text(text, encoding="utf-8")
        for name, f in CASES[base].items():
            out = f(text)
            if name != "same" and out == text:
                raise SystemExit(f"{base}/{name}: no change")
            (d / f"{name}.mzML").write_text(out, encoding="utf-8")
