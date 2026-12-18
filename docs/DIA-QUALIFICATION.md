# DIA-PASEF frame export

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

DIA-PASEF mzML export uses `--allow-experimental --bruker-frames`. It preserves native frame identity, window group, mobility scan intervals, raw TOF coordinates and integer detector counts. Spectra are split at recorded quadrupole boundaries. Gaps remain present with unknown isolation metadata. No discrete selected ion, charge or DDA parent is invented for a DIA window.

Only unmixed TDF frame types 0/9 are admitted for DIA. DDA frame types 0/8 remain supported. Mixed DDA/DIA acquisitions, unknown types, absent DIA schedules, overlapping windows and out-of-range intervals are rejected. Mobility collapse is not permitted for DIA. These gates describe supported metadata structures, not every marketed acquisition mode or instrument revision.

Two fixture classes were checked:

- The pinned TimsRust synthetic DIA acquisition contains 6 frames and 9,050,385 raw ions. SQLite counts, interval metadata and raw array conservation pass.
- A public timsTOF SCP idle-flow acquisition contains 131 frames and 4,470,167 ions. It was acquired for 10 seconds by Dr. Daniele Canzani and distributed in the pinned timsrust_pyo3 test corpus. Native export produces 595 segments. The independent ProteoWizard export produces 363 segments with 4,469,756 ions. The additional 411 native ions are exactly the ions outside recorded isolation windows, which the reference omits.

All 348 recorded isolation windows match the real source SQLite database. The complete native mzML passes mzML 1.1.0 XSD validation. On the common segments, point counts match exactly. After applying the recorded accumulation-time normalization, every paired reference intensity differs by less than 0.5 detector count, consistent with rounding.

The initial boundary-based calibration was **not equivalent**. This historical result is superseded for the supported source-coefficient subset by the [source calibration pass](CALIBRATION-2026-09-25.md), which matches the same reference to floating-point precision. The original measurements follow for comparison. The paired m/z error has median 5.7644 ppm and maximum 7.0046 ppm. The inverse-mobility absolute error has median 0.016790 and maximum 0.036082 in inverse reduced mobility units. Pairing uses the same source frame and interval, then ranks points by mobility and m/z. This is not a broad instrument or downstream identification qualification. Raw coordinates are preserved for subsequent calibration work.

Run `scripts/instrument_expansion_acceptance.py` with NumPy and lxml to reproduce the source, schema and independent-reference checks. Exact hashes, image digest, options and measured distributions are in [instrument-expansion-evidence.json](instrument-expansion-evidence.json). Sources and license records are in the pinned corpus manifest.

The TimsRust filemanager dependency has a one-line compatibility patch restoring SQLite's case-insensitive identifier lookup. It fixes `GlobalMetaData` versus `GlobalMetadata` without modifying input files. See `vendor/filemanager/MSCONVERT-PATCH.md`.
