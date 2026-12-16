# Conversion coverage and workflow expansion

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

September 25, 2026. Local implementation and qualification following the six-area expansion request. Nothing has been publicly released or deployed to the running Spectarr container.

## Delivered workflow changes

| Area | Implementation | Qualification boundary |
| --- | --- | --- |
| Corpus and benchmarking | Pinned manifests, bounded acquisition/extraction, source-integrity checks, timing/RSS/size benchmarks and semantic comparison | Twelve public entries contain 113 checksum-verified file records. Fixture provenance and redistribution status are recorded. Passing a fixture does not establish manufacturer-wide support |
| DIA-PASEF | Experimental frame segments with recorded isolation windows, aligned mobility and raw ion coordinates | Real and synthetic fixtures tested. Independent vendor calibration differs and is reported explicitly |
| File-specific preflight | Sampled or full inspection, expected losses, blockers, source metadata and coverage indicators | No future conversion guarantee or independent-reference certification |
| Open formats | MS2 and MS1 input/output, gzip, charge-hypothesis preservation, explicit representation and retention-time presence | Reduced text metadata policies remain explicit. MS1 is currently CLI-only in the Spectarr workflow |
| Additional vendor | Experimental Agilent QQQ MRM stored format 3 to mzML | One acquisition matches all 10,896 scan IDs and peak pairs. Transition metadata is incomplete. Waters and Agilent QTOF remain blocked |
| Compression | Explicit lossless levels 0 through 9, default level 6 and reproducible performance measurements | Measurements describe one acquisition and this host, not every instrument or storage system |

## Measured compression improvement

The previous mzdata encoder implicitly used zlib level 9. The application now selects level 6 explicitly. This changes compression effort, not numerical precision.

On the 5,445-scan Thermo fixture, one warmup and three measured repetitions produced:

| Configuration | Median wall time | Output bytes |
| --- | ---: | ---: |
| Previous default | 6.225 s | 53,117,890 |
| New level 6 default | 4.026 s | 53,218,055 |
| Optional level 1 | 2.519 s | 53,913,536 |

The new default uses 35.33% less time and produces a 0.189% larger file on this case. Level 1 uses 37.44% less time than the new default and produces a 1.307% larger file. Approximate maximum RSS remained 34 MiB. Warm caches, GNU time memory semantics, executable hashes and raw repetitions are documented in [benchmark evidence](BENCHMARKS-2026-09-25.md).

Independent semantic comparison verifies identical spectrum identities, numeric arrays and compared metadata across levels 1, 6 and 9 and the previous executable. It does not compare all archival metadata or chromatograms. See [comparison evidence](compression-equivalence-2026-09-25.json).

## Coverage findings change the support claims

The expanded Thermo corpus found silent precursor loss in specialized MSX and SPS acquisitions. These paths now fail explicitly. Nondependent MS2 outside the strictly validated fixed-isolation v66 layout, MS3+ precursor chains and acquisitions with missing original parent identities remain unsupported. The original large Thermo and DDA fixtures continue to pass. See [Thermo qualification](THERMO-QUALIFICATION.md).

The new real DIA-PASEF fixture demonstrates that extra output ions can be legitimate: our frame representation keeps gaps outside isolation windows that the independent reference omits. Matching counts for corresponding segments do not establish calibration equivalence. The measured m/z and mobility differences are retained in the instrument evidence rather than hidden by a loose whole-file success label.

Independent Waters conversions exposed upstream encoding and instrument-mode assumptions that disagree materially with vendor output. An experimental label is not sufficient justification for publishing known incorrect arrays. Those paths are blocked until a defensible decoder fix or another independently verified reader is available.

Agilent QQQ MRM stored format 3 is the additional admitted subset. All 10,896 source scan IDs and peak pairs match independent `--srmAsSpectra` output, and retention times agree within floating-point precision. Thirty opaque source channel IDs are retained. Polarity, precursor isolation, collision energy and transition chromatograms are not decoded. This is an explicit experimental mzML export with incomplete transition metadata, not general Agilent support. See [Agilent qualification](AGILENT-QUALIFICATION.md).

## Agent and Spectarr workflow

`--dry-run --json` returns actionable file-specific reports. Use `--preflight-full` to examine every spectrum rather than a prefix. Full inspection checks native identity uniqueness and references, copied chromatograms, scientific values, filters and representation constraints. Special files are refused before reader setup. A 32-spectrum prefix is never mistaken for an observed end of file. See [preflight semantics](PREFLIGHT.md).

Spectarr stores the preflight result in native conversion provenance and accepts typed compression levels for native mzML with zlib. Both creation and update paths reject incompatible backend or output combinations. The existing converter remains the default. MS1 export and the broader native filter grammar remain CLI capabilities until their application controls are implemented.

## Final local validation

The release executable was rebuilt after the independent review and acceptance fixes.

- Formatting and Clippy with warnings denied pass.
- All 90 ordinary Rust tests pass on the current compiler and Rust 1.88.
- All eight fixture tests were enabled locally and passed, with additional synthetic DIA and second Waters encoding variants.
- All 19 qualification-tool tests, 43 Spectarr converter tests and five targeted API/schema tests pass.
- Full conversion acceptance checks schema, indexing, checksums, text arrays, source immutability, cancellation and deadlines. Original Thermo and Bruker fixtures remain usable.
- Sage identifies the same synthetic peptide with the same 22 matched peaks and score through source MGF, converted mzML and native-centroid MGF. This is an interoperability smoke test, not a biological sensitivity benchmark.

Independent review fixes cover duplicate native IDs, incomplete sample coverage, source chromatogram validation, special-file rejection, stale MS2 precursor annotations, polarity contradictions and missing precursor-intensity preservation. Bundle hashing now uses a heap buffer and passes a small-stack regression. The original direct-infusion Thermo sample is admitted through a strictly checked fixed-isolation event layout. Multiplexed and cycling-window layouts remain blocked.

See [validation inventory and executable hash](expansion-validation-2026-09-25.json), [conversion acceptance](expansion-acceptance-2026-09-25.json) and [search evidence](expansion-search-2026-09-25.json). Windows/macOS execution, broad biological search qualification and public release are still separate work.

## Reproduction

- [Corpus, comparison and benchmark commands](QUALIFICATION-TOOLS.md)
- [MS1/MS2 metadata and roundtrip contract](OPEN-FORMATS.md)
- [Preflight coverage and output contract](PREFLIGHT.md)

The next qualification work is calibration across more real DIA acquisitions, specialized Thermo precursor models, supported additional-vendor encodings, real biological search comparisons and Windows/macOS runtime testing. More file extensions should be admitted only with explicit acquisition-mode and numerical evidence.
