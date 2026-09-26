The vendored mzdata 0.67.1 retains its upstream license and attribution.

Local writer corrections prevent invented metadata:

- Write compact XML so recorded byte offsets point at opening tags rather than indentation. Flush buffered bytes before calculating the indexed mzML SHA-1 checksum.
- Preserve the run identifier and acquisition timestamp, with a schema-valid fallback ID.
- Omit isolation windows whose state is unknown.
- Preserve explicit collision-energy parameters without adding a duplicate default zero eV value. An unset or non-finite fallback energy is omitted.

Reader and writer correctness patches additionally preserve unknown polarity and signal representation, explicit zero energy with its original CV type and units, and original scan time and injection time parameters. Numeric time fields are normalized to minutes and milliseconds respectively. Unsupported units become invalid values and the core validator rejects them. Internal presence markers distinguish missing times from measured zero.

Generated TIC and BPC use finite f64 values calculated from peak arrays. Missing scan times do not become fabricated zero-time chromatogram samples. The writer rejects overflow.

Unit accessions take precedence over display names regardless of XML attribute order.

These changes affect src/io/mzml/reader.rs, src/io/mzml/reading_shared.rs and src/io/mzml/writer.rs and need upstream review. The exact source is pinned by this directory and Cargo.lock. The upstream crate checksum is retained in vendor/mzdata/.cargo-checksum.json for provenance, not as a claim that the patched tree has the original checksum.

Parameter lists write CV parameters before user parameters and reference groups before both, as required by mzML. Empty optional scan, precursor and selected-ion lists are omitted.

## Multiple selected ions

The mzML reader now allocates a selected ion for every selectedIon element and targets the current ion when decoding its parameters. Upstream 0.67.1 overwrote the first ion when a precursor contained multiple selected ions. The MS2 charge-hypothesis roundtrip in `crates/core/tests/open_formats.rs` covers the correction.

The mzML writer exposes an explicit lossless zlib effort level from 0 through 9. Binary bytes are decoded and re-encoded at the requested level for spectrum and chromatogram arrays. The application now chooses level 6 explicitly. Previously mzdata used its implicit best-compression level 9. This is a lossless speed/size policy change, with level 9 still available explicitly. Core tests compare exact f64 arrays across levels, while independent benchmark comparison checks the complete decoded spectral content.

## Selected-ion intensity presence

Selected ions parsed from mzML start with an absent-intensity marker. A peak-intensity parameter removes that marker, including when its value is zero. The writer omits the intensity CV when the marker remains. MS2 and MGF without precursor abundance use the same marker, avoiding fabricated measured zero values across roundtrips. Focused regressions also preserve explicit zero.

## Targeted chromatogram metadata

Chromatogram precursor and product elements are written directly, without spectrum-only precursorList/productList wrappers. Target-only isolation windows with absent numerical bounds emit the recorded target and omit fabricated offsets. The Agilent targeted end-to-end test checks these structures and the independent public-fixture comparison validates mzML 1.1.0 schema compliance.

## Selected-ion intensity units and precision

The reader retains the source peak-intensity CV parameter because the SelectedIon scalar has no unit field and only f32 precision. The writer preserves its original unit and f64 value when unchanged, or uses the processed scalar with the retained unit when modified. An absent source unit remains absent and the retained parameter is emitted exactly once. The biological HEK comparison exposed percent-of-base-peak values being relabeled as detector counts. `crates/core/tests/precursor_units.rs` covers units, precision and subsequent scalar modification.
