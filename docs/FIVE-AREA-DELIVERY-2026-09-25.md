# Calibration, recovery and scientific workflow improvements

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

All work remains local. The CLI and Spectarr backend integration were updated, with no public release, live container replacement or GUI changes.

## Delivered work

| Area | Result | Boundary |
| --- | --- | --- |
| Bruker calibration | Per-frame source coefficient models replace boundary interpolation where supported. Real DIA comparison now agrees to floating-point precision. A second DDA acquisition verifies mobility correction | Higher-order m/z and pressure compensation remain unsupported. Known approximate paths require separate explicit consent |
| Resumable batches | Durable manifests, exclusive locks, atomic updates, hash-verified reuse and retry of failed or unfinished acquisitions | Recovery restarts an unfinished acquisition. Published output without a checkpoint record requires explicit reconciliation |
| Enforceable loss policies | Typed forbidden-loss and required-metadata lists enforced by preflight, conversion and Spectarr recipes | Supported checks are explicit. They do not claim complete archival fidelity |
| Biological validation | Attributable HEK SILAC data, immutable executable/input identities and six paired repeated Sage searches | Qualifies this real biological mzML roundtrip, not RAW decoding, centroiding or broad identification sensitivity |
| Agilent targeted metadata | Method/binary-checked transition targets, polarity, collision energy and 30 reconstructed transition traces | Restricted DynamicMRM layout. Numeric isolation widths, vendor-calibrated product targets, source TIC and non-MS traces remain unavailable |

## Scientific evidence

For the real DIA acquisition, all 4,469,756 common ions agree with the independent reference with maximum m/z discrepancy approximately 2.89e-8 ppm and maximum mobility discrepancy 4.44e-16. No coefficients were fitted to the reference. The unsupported older DDA m/z model showed errors up to 1235 ppm, so its approximate export is now blocked by default. See [calibration evidence](CALIBRATION-2026-09-25.md).

The Agilent comparison preserves all 10,896 stored spectral pairs and the exact intensity/time arrays of all 30 transition chromatograms. Q1, polarity and collision energy match the independent reference. Q3 is the source method's nominal target and differs from the vendor-calibrated target by up to 0.004 m/z. See [targeted qualification](AGILENT-QUALIFICATION.md).

The real HEK dataset contains 8,098 spectra with identical decoded peak arrays after conversion. Every repeated search produces 4,840 rank-one matches, 3,268 target PSMs at the configured spectrum-q threshold and 2,235 modified peptide strings. Paired scan assignments, precursor errors, retention times and scores agree. This work also fixed selected-ion intensity units being changed during mzML roundtripping. Exact isolation metadata still differs because of upstream f32 storage, with measured maximum target error 0.000110089520 m/z. The exact comparison failure is retained alongside bounded results. See [biological validation](BIOLOGICAL-VALIDATION.md).

## Using the workflow

See [checkpoint and policy contracts](RECOVERY-AND-POLICIES.md) for commands, recovery boundaries and policy semantics. The native executable remains `target/release/msconvert-rs`. Existing batch JSON remains compatible and successful reused results include `resumed: true`.

Windows and macOS execution remain unverified locally. The repository has CI jobs for those platforms, but a configured job is not evidence of execution. No scientific support claim has been expanded based solely on compilation or file extensions.
