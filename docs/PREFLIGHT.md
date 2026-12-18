# File-specific conversion preflight

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

`--dry-run --json` returns the intended recipe and output paths together with a report for each input. It does not create conversion outputs. A blocked report exits with status 1. Ready reports exit with status 0 and do not guarantee that subsequent conversion will succeed.

```sh
./target/release/msconvert-rs sample.raw --mgf --stored-centroids --dry-run --json
./target/release/msconvert-rs sample.d --allow-experimental --bruker-frames --dry-run --preflight-full --json
```

The report includes detected input format, acquisition mode when explicitly available, source instrument metadata, reader identity, requested output, qualification status, expected losses, warnings, blockers and suggested actions. It records source MS levels, representations, missing retention times and selected spectrum counts for the examined portion. It never identifies an arbitrary new acquisition as independently qualified merely because its extension or instrument matches a tested file.

The default inspects at most the first 32 spectra. `inspection.complete` and `spectra_examined` describe its coverage. `--preflight-full` examines every spectrum and validates source chromatograms that the recipe would copy to mzML. Chromatogram coverage has separate expected, examined and complete fields. Exactly 32 sampled spectra remain partial until EOF is observed. A late missing retention time or incompatible spectrum can therefore pass a sampled plan but fail a full preflight or conversion. Reader setup can still scan metadata, verify mzML XML or decompress a complete gzip input, even when spectrum inspection is sampled.

Filters run in the requested order during inspection. Text-output eligibility uses the same validator as the writer, including multiple MS2 charge hypotheses, representation requirements and negative-charge restrictions. Precision checks reject observed values that cannot fit the requested encoding. Preservation requirements detect missing retention time or mobility.

Expected losses distinguish reduced text metadata, automatic MS-level selection, mobility collapse, precision reduction and requested processing. Warnings retain adapter-specific limitations such as stored profile samples, unknown source continuity and unqualified calibration.

Both sampled and full plans state `conversion_guaranteed: false` and `reference_comparison_performed: false`. They do not test future destination capacity, establish source immutability, validate a future output or perform complete PSI semantic validation. The conversion pipeline performs its own full validation and final publication checks.

Preflight runs in the same child-process boundary as conversion, with the requested deadline, memory, temporary-storage, decompression and peak budgets. Spectarr stores the native preflight report in conversion provenance. MS1 conversion remains CLI-only until its artifact and UI integration is implemented.
