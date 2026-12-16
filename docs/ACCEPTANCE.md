# Local qualification, September 25, 2026

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

This is a Linux x86-64 local alpha qualification. It is not a platform-wide or manufacturer-wide support claim. Private acquisitions remain outside this repository.

## Passed

- 71 Rust tests pass on the installed stable toolchain and Rust 1.88.0. The two private instrument tests also pass when explicitly supplied with the local fixtures.
- Formatting and strict workspace Clippy pass.
- Independent mzML 1.1.0 schema, byte-offset, SHA-1 checksum and reference checks pass on the full Thermo and mobility-preserving Bruker exports.
- All 5,445 scans in the large Thermo fixture decode. All 2,754,412 nonzero m/z and intensity pairs agree exactly with the pinned reference. The narrow v66 event-layout bug is fixed by structural decoding, not a trailer repair heuristic.
- All 26,086,520 raw Bruker ions retain their detector count, TOF index and mobility scan index across 9,976 output segments. MS1 is included. Five per-point arrays remain aligned.
- Native centroiding passes synthetic shape tests and a descriptive small real-file comparison. It remains experimental.
- A known-peptide Sage test returns the same peptide, 22 matched peaks and the same score for original MGF, converted mzML and native-centroid MGF.
- Worker tests cover interruption during hashing, deterministic timeout, bounded protocols, resource failures, concurrent publication and preservation of existing outputs after failure.
- Spectarr integration tests exercise explicit native selection, real conversion, content-addressed source aliases, indexed-gzip postprocessing, recipe snapshots and artifact provenance. Backend API tests cover recipe storage and queued job snapshots.
- Parser fuzz harnesses compile. Cross-platform, advisory and fuzz-smoke workflows are provided.

## Evidence

- [Final complete acceptance run](acceptance-2026-09-25.json)

- [Instrument checks and precise metadata differences](instrument-qualification-2026-09-25.json)
- [Centroid comparison](centroid-qualification.json)
- [Sage interoperability comparison](search-acceptance-2026-09-25.json)
- [Complete implementation and remaining work](DELIVERY-2026-09-25.md)
- [Worker guarantees and limits](WORKER-HARDENING.md)

The original review and its probe evidence are retained as historical records. The eight review findings now have regression coverage. General reader/writer corrections remain recorded in [the vendored patch inventory](../vendor/PATCHES.md).

## Remaining qualification

Stored Thermo profiles omit reconstructed zero padding. Four selected-ion masses preserve explicit source values that differ from the reference converter's selection. Isolation offsets retain the upstream model's f32 precision. Extra controllers, method logs and complete archival metadata are not exported.

Bruker pure Rust calibration has not been independently qualified against vendor calibration. DIA-PASEF and unknown acquisition modes fail explicitly. Native centroiding is not vendor peak picking and has not been qualified across biological datasets.

Windows and macOS runtime execution, broad RAW revision and instrument coverage, MS3 reference coverage, full PSI semantic validation, prolonged fuzzing, disk-full fault injection, advisory scanning and distribution license review remain open. Resource budgets are optional and worker isolation is not a security sandbox.

No live Spectarr container was replaced as part of this pass. The native backend must be configured explicitly and the existing backend remains the default.
