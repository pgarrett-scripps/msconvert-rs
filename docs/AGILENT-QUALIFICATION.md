# Agilent MassHunter targeted-data qualification

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

The experimental native Agilent path now exports Q1/Q3 transition identities, polarity, collision energy and reconstructed per-transition chromatograms. It remains limited to single-point QQQ DynamicMRM records with stored peak format 3, scan-record stride 196, one acquisition-method time segment and one scan element per channel. It requires `--allow-experimental` and mzML output.

`AcqData/acqmethod.xml` supplies explicit transition metadata. Its scan-segment index joins to the binary MRM channel identifier. Every scan must agree with its method Q1 target, Q3 target and collision energy in `MSScan.bin`. Missing, duplicate or contradictory metadata is rejected. Triggered MRM, multiple time segments, multiple elements per channel, QTOF and profile paths remain rejected. The parser has bounded XML size, depth and node counts and rejects DTD or entity references.

The public PRIDE acquisition [PXD004747 Cdc19_ubp2_AQUA.d](https://ftp.pride.ebi.ac.uk/pride/data/archive/2022/03/PXD004747/Cdc19_ubp2_AQUA.d.zip) was compared with the installed pinned ProteoWizard vendor reader using `--mzML --srmAsSpectra --zlib`.

- All 10,896 scan IDs and stored m/z/intensity pairs match exactly.
- Positive polarity, Q1 target and collision energy match on all 10,896 spectra.
- Spectral retention times agree within 3.38e-13 minutes, attributable to decimal output formatting.
- All 30 source MRM channel identities are retained and have independent transition chromatograms.
- All 10,896 transition intensity values match the vendor chromatograms exactly. Their binary retention-time arrays match exactly.
- Native output passes independent mzML 1.1.0 schema validation.

Transition traces are reconstructed from each channel's unfiltered stored MRM points, in acquisition order. They are not interpolated, summed across channels or inferred from a peak search. Their IDs retain the source channel number. Time and intensity arrays use f64 and preserve the original f32 intensity values exactly. Reconstructing traces requires another pass through the source points and memory proportional to the acquired point count, approximately 16 bytes of numeric trace data per point before allocation overhead. Existing worker memory limits apply.

The output records the method's nominal Q3 target. ProteoWizard's chromatogram metadata instead uses a calibrated Q3 target that differs by up to 0.004 m/z on this fixture. This calibration is not decoded or approximated. Numeric quadrupole isolation widths are unavailable and are omitted, rather than fabricated from the method's categorical resolution setting. Precursor charge and parent scan references are absent unless the source can provide them. No precursor abundance is inferred from the product-ion intensity.

Unfiltered conversion exports the transition chromatograms and suppresses generated TIC/BPC. Non-MS chromatograms and the vendor's source TIC are not copied. Conversion with filters omits the original transition traces and generates summaries of the filtered spectra, with an explicit warning and a machine-enforceable chromatogram-loss policy. Negative polarity and explicit zero collision energy have synthetic parser and conversion tests, but independent vendor qualification covers one positive-polarity acquisition only.

The [PXD030293 QTOF fixture](https://ftp.pride.ebi.ac.uk/pride/data/archive/2022/07/PXD030293/180814-Sample19.d.zip) remains a negative fixture. OpenARaw 0.1.7 and the vendor reference agree on 4,616 scan IDs and 58,753 stored points, but their m/z calibration disagrees. The first nonempty upstream spectrum reports 601.77057121 where the independent reference reports 423.98198358. This path is rejected before export.

The adapter uses pinned [OpenARaw 0.1.7](https://github.com/Sigilweaver/OpenARaw) low-level record and peak decoders. It avoids the upstream high-level iterator that suppresses decode errors and falls back from profile to centroid data. Channel-to-method mapping and stride-196 metadata offsets are fixture-qualified local adapters, not a claim of a published Agilent file specification.

Reproduce the current independent comparison with `scripts/agilent_targeted_acceptance.py` using NumPy and lxml. [Targeted evidence](agilent-targeted-evidence.json) records source and output hashes, independent reference provenance and numerical results. The earlier [spectral-only evidence](agilent-qualification-evidence.json) and `scripts/agilent_acceptance.py` describe the previous limited export and are historical.

`crates/core/tests/agilent_targeted.rs` covers metadata roundtrip, direct mzML chromatogram precursor/product structure, absent numerical isolation widths, explicit zero collision energy and fail-closed method inconsistencies. The ignored public-fixture test in `expanded_instruments.rs` checks all source peaks, transition counts, source immutability and missing or truncated peak data. Adapter unit tests reject ambiguous and malformed methods.
