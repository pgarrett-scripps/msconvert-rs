# MS1 and MS2 text conversion

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

The converter reads MS1 and MS2 text, including gzip input, and writes both formats. MS1 output automatically selects MS1 spectra. MGF and MS2 output select MS2 spectra. These are reduced representations. Original chromatograms, instrument configuration, acquisition settings, mobility arrays, activation and isolation metadata do not fit these text outputs.

Examples:

```sh
msconvert-rs acquisition.ms2 --mzML --outdir converted
msconvert-rs acquisition.mzML --ms1 --outdir survey
msconvert-rs acquisition.ms2.gz --ms2 --gzip --outdir normalized
```

## Metadata contract

- Peak m/z and intensity values use f64 throughout the reader and roundtrip text formatting.
- `I RTime` uses minutes. A missing value remains absent. Explicit zero remains measured zero.
- `I NativeID` preserves the complete spectrum identity. Otherwise the S scan number generates an identity. Scan ranges survive MS text to mzML to MS text conversion.
- MS2 has no precursor-intensity field. Missing precursor intensity remains absent in mzML, including subsequent mzML roundtrips. MGF PEPMASS without abundance follows the same rule, while an explicitly measured zero remains zero.
- MS2 without Z records has an unknown precursor charge. The S value is retained as the precursor m/z.
- An explicit `I Polarity unknown` remains unknown even when charge hypotheses are present. Positive polarity is inferred from positive Z charges only if the polarity field is absent.
- Positive Z records contain charge and singly protonated mass, M+H. Selected ion m/z is derived using a proton mass of 1.007276466621 Da. The original S precursor m/z and every original Z mass are retained as metadata. Export checks these source annotations against current selected-ion values and rejects stale contradictions rather than replacing the current precursor.
- Multiple Z records represent alternative charge hypotheses. They become multiple selected ions in one mzML precursor, with explicit source annotations. They roundtrip to MS2. Export to MGF fails rather than dropping alternatives.
- Zero or negative Z charges are rejected because their mass convention is ambiguous for this implementation. Absence of Z does not imply a positive charge or positive polarity.
- D metadata is attached to its preceding Z charge hypothesis and roundtrips through mzML. D records without a preceding Z fail.
- Unknown I metadata is retained as a user parameter and re-emitted in MS text. Global H headers are retained in mzML user parameters but are not republished in text output.
- MS2 defaults to the conventional centroid peak-list representation. An explicit `I Representation` can state profile, centroid or unknown. Profile or unknown spectra cannot be exported as MS2 or MGF without an explicit supported centroiding operation.
- MS1 has no assumed representation. Output emits `I Representation` with profile, centroid or unknown and `I Polarity` with positive, negative or unknown. No precursor is invented. These I records are converter extensions and another reader may ignore them.

Duplicate singleton I fields, repeated charge hypotheses, malformed scan ranges, nonfinite data and invalid metadata fail before publication. Empty spectra are permitted. An acquisition containing no selected spectra cannot be converted.

## Verification

`crates/core/tests/open_formats.rs` contains hand-authored fixtures independent of the writer and checks unknown metadata, f64 precision, negative polarity, absent and zero retention time, gzip limits, invalid data rejection and complete MS2 to mzML to MS2 roundtrips.

The multi-charge test exposed a vendored mzdata parser defect that overwrote the first selected ion with subsequent ions. The local patch allocates one selected ion per XML element and directs parameters to the current ion. This is covered by the complete roundtrip test.
