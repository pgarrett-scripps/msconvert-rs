# Waters reader qualification failed

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

OpenWRaw 1.2.9 is integrated for investigation but no Waters encoding is enabled. Experimental opt-in does not bypass this restriction. Independent ProteoWizard output exposed incorrect scientific data in both tested encodings.

## Legacy QTOF Encoding A

Source: `molecular_mass_P15_01.raw`, public PRIDE dataset PXD058812. Independent reference: ProteoWizard mzML generated from a read-only source using the pinned vendor-reader image.

Both outputs contain 197 scans, which alone is not evidence of correct decoding.

| Scan | Independent reference | OpenWRaw result |
|---|---|---|
| 1 through 3 | Two zero-intensity boundary points, no nonzero peaks | One nonzero peak at m/z 3156.8600 with intensity 74 |
| 4 | 1,050 points, 497 nonzero intensities, maximum intensity 17, m/z range 99.4957 to 2002.0988 | 1,040 nonzero points, maximum intensity 254, m/z range 825.3331 to 3282.6198 |
| 5 | 10,937 points, 4,476 nonzero intensities, maximum intensity 115 | 10,843 nonzero points, maximum intensity 254 |

The upstream decoder reads only byte 3 of each six-byte record as intensity and derives a TOF scale from the acquisition upper range. Its own format document states that intensity block-tier multipliers and byte 0/sub-bin semantics remain unresolved. That document's validation describes plausible protein-envelope values rather than an independent vendor comparison. There is no justified one-line repair for the m/z, intensity and blank-scan discrepancies.

## SYNAPT Encoding B selection

Source: `ITEM_M11_7_His_tag_01.raw`. The upstream reader selects IMS Encoding B solely because the instrument name begins with SYNAPT and the index uses Variant B. The vendor reference is profile data without a mobility array. The upstream path produced 816,140 points versus 1,424,196 reference profile points.

Changing the selected decoder to Encoding C would be a guess. It would not establish the correctness of the calibration, intensity encoding or scan representation.

## Required next evidence

A source-supported binary specification or independently checked decoder is needed before enabling an encoding. Qualification must compare per-scan peak values, zero-signal behavior, calibration and acquisition metadata. Matching the upstream reader against itself is insufficient.

`expanded_instruments.rs` verifies that both real fixture encodings are refused even with experimental consent. No Waters output from these earlier investigations should be treated as qualified conversion data.
