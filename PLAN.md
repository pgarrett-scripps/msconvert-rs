**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](docs/clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

Current implementation status is recorded in [the September 25 delivery report](docs/DELIVERY-2026-09-25.md). The original plan below is retained as design history.

# MSConvert RS implementation plan

Prepared September 25, 2026. Status: initial local alpha implemented. The CLI, reusable core, native readers, three writers, ordered filters, process isolation and reports are working. See README.md and docs/ACCEPTANCE.md for current coverage. This document retains the broader roadmap, including work not yet implemented. The large Thermo qualification gate and full Bruker qualification remain open.

Build a standalone Rust CLI and reusable library that converts supported mass spectrometry acquisitions into documented open formats. Preserve familiar MSConvert invocation patterns where their scientific meaning can be implemented correctly. Start with Thermo RAW, Bruker TDF, mzML, and MGF inputs and mzML, MGF, and MS2 outputs. Qualify each acquisition mode separately.

The first useful outcome is a validated Thermo RAW to indexed mzML conversion, with readable diagnostics and a machine-readable report. Full vendor parity with ProteoWizard is a longer-term coverage project, not an initial release promise.

**1. Upstream choices and feasibility gate**

| Concern | Proposed upstream | Qualification required |
| --- | --- | --- |
| Open-format model and I/O | mzdata | Metadata fidelity, indexed mzML, chromatograms, precision, compression, independent reader interoperability |
| Bruker TDF | MannLabs timsrust | DDA-PASEF, DIA-PASEF, frame and precursor mapping, mobility coordinates, calibration and SDK availability |
| Thermo RAW | opentfraw from OpenMassSpec, as used by Sage Plus | Instrument and RAW revisions, profile and centroid access, MSn, scan-event alignment, trailer metadata, completeness and platform qualification |
| Additional native readers | OpenMassSpec crates | Per-format and per-mode fixture coverage, metadata completeness, errors and resource use |
| Generic centroiding | Evaluate mzsignal and available vendor APIs | Numerical behavior and downstream search results before choosing defaults |
| MS2 output | Small explicit writer owned by this project | Independent parsing, precursor and charge semantics, scan identifiers and numeric precision |

[mzdata](https://docs.rs/mzdata/latest/mzdata/) already reads and writes mzML and MGF and offers optional vendor integrations. Reuse its model and serializers where qualified. Keep a narrow project-owned acquisition and capability interface for information that its model cannot represent without loss. Do not create a second full mass-spectrometry object model unnecessarily.

[TimsRust](https://github.com/MannLabs/timsrust) exposes frames, spectra and precursors, and supports optional SDK calibration. Choose and record the calibration backend explicitly. Benchmark pure Rust calibration against the SDK on the available acquisitions before assigning accuracy tolerances. Its current documented API and mzdata's integrated TDF adapter may target different versions, so prove their compatibility before deciding between a direct adapter and mzdata's adapter.

[OpenTFRaw](https://github.com/Sigilweaver/OpenTFRaw), crate `opentfraw`, is the selected Rust-only Thermo backend. Sage Plus declares and locks version 1.4.1 in `crates/sage-cloudpath/Cargo.toml` and `Cargo.lock`. Its adapter is `crates/sage-cloudpath/src/thermoraw.rs`. Use that known integration as the initial reference, then evaluate newer releases against the same fixtures before pinning. The default Thermo path requires no .NET runtime or Thermo vendor DLLs. Do not enable mzdata's `thermo` feature, which would reintroduce the .NET-backed reader. Write an OpenTFRaw adapter into the selected output model instead.

Sage Plus provides useful regression cases, but its adapter is tailored to search: it selects centroid peak lists, narrows m/z values to f32, loads spectra into a vector, and contains recovery logic for scan-event and trailer disagreements. Reuse its evidence and test cases rather than copying those policies into an archival converter. Preserve source precision and representation, stream peak payloads, verify decoded scan counts, and report unavailable metadata explicitly. Unresolved scan-event misalignment must fail strict archival conversion rather than invent analyzer, activation, precursor or MS-level values. Validate any trailer-based correction independently and record it in provenance.

The .NET-backed `thermorawfilereader.rs` may be used outside the shipped CLI as an independent validation reference. It is not part of the initial product dependency plan. Keep any later optional vendor backend a separate explicit design decision.

[OpenMassSpec](https://github.com/Sigilweaver/OpenMassSpec) is the reader family previously called OpenProteo. Its current repository lists Thermo, Bruker, Waters, Agilent, SCIEX and Shimadzu readers. Treat advertised coverage as candidate support. Start additional vendors as experimental and promote them only after independent qualification. The existing large Thermo fixture that requires fallback in Spectarr is a mandatory qualification case for OpenTFRaw. If it cannot be read completely and correctly, record that unsupported case and investigate the reader rather than silently adding a .NET dependency.

Deliver a locked dependency set, minimal reader probes, runtime inventory and a capability matrix. Each matrix entry includes reader version, platform, acquisition mode, metadata coverage, supported transformations and fixture evidence. Resolve license and packaging questions here. Do not build a large CLI around an untested reader assumption.

**2. CLI contract**

Target invocation examples. The current Thermo text exports require --stored-centroids and Bruker export requires --allow-experimental --mobility-collapse. See README.md for executable examples:

```bash
msconvert-rs sample.raw --mzML --zlib -o output/
msconvert-rs sample.raw --mgf --filter "msLevel 2" -o output/
msconvert-rs sample.d --mzML -o output/
msconvert-rs sample.raw --ms2 --report conversion.json -o output/
msconvert-rs inspect sample.d --json
msconvert-rs capabilities --json
msconvert-rs doctor --json
msconvert-rs validate output/sample.mzML --json
```

Keep conversion as the default action. Support multiple explicit input paths, output directory, explicit format flags, precision, zlib compression, gzip output, indexing options, and an allowlisted ordered subset of MSConvert filters. Support `--` to separate paths from options. Reject contradictory formats or incompatible flags during preflight.

Recognize vendor directories as atomic acquisitions before discovering files. Directory traversal must be explicit and deterministic. Prevent input and output aliasing, accidental overwrite, symlink escapes and batch naming collisions. Default to no overwrite. Require explicit recursion and overwrite flags.

Initially support MS-level and retention-time selection, then m/z ranges and intensity thresholds. Record filter order. Support `peakPicking vendor` only when the selected reader exposes a qualified vendor algorithm. Never translate it silently into a different centroiding method. Unknown flags, filters and unsupported configuration entries fail with actionable diagnostics.

Translate supported legacy MSConvert config entries to one typed internal configuration. Publish a compatibility table with supported, intentionally different and unsupported entries. Add existing mscli presets only after each transformation is implemented and verified. Full arbitrary ProteoWizard filter compatibility is out of scope for the first release.

Human-readable progress goes to stderr. A versioned JSON report contains input identity, selected reader and version, runtime and calibration choices, transformations, warnings, omissions, output counts, checksums, elapsed time and result. Optional JSONL progress events use a documented stream. `capabilities --json` identifies both compiled support and currently available runtimes. Stable exit statuses distinguish invalid requests, unavailable capabilities, corrupt inputs, conversion failures, cancellation and partial batch success.

**3. Conversion and output policies**

Use a pipeline of acquisition detection, reader adapter, acquisition metadata and spectrum or frame stream, ordered transformations, writer, validation and publication. Keep reader-specific interpretation inside adapters, with explicit provenance at the boundary.

Preserve source native IDs, retention times and units, polarity, MS level, profile or centroid state, precursor relationships, isolation windows, activation, collision energy, charge when known, instrument metadata and chromatograms when available. Preserve unknown values as unknown. Do not synthesize charge assignments or label profile data as centroided.

Default output is indexed mzML with zlib array compression and no numerical precision reduction. Make 32-bit precision an explicit choice and document its effect. Whole-file gzip is a separate option from array compression. Verify index offsets and clearly describe random-access behavior for compressed outputs. Defer Numpress until its numerical error and downstream compatibility are tested.

MGF and MS2 are intentionally reduced MS/MS representations. Selecting these formats permits their documented baseline omissions, which are summarized in the report. An optional strict preservation mode rejects conversions that lose requested metadata. Profile input needs an explicit qualified centroiding policy or a clear failure. Additional omissions and unsupported acquisition modes must never disappear behind a success exit code.

Bruker frame slicing, precursor aggregation and mobility collapse are distinct transformations. Define output spectrum identity and expected counts for each mode. Preserve mobility in mzML where the selected representation and consumers support it. Require an explicit policy for collapse into traditional spectra. Qualify DDA before DIA and do not infer a unique precursor for a DIA isolation window. Equal raw and converted spectrum counts are not a universal correctness criterion.

Add MS1 text output after the three requested writers if a concrete consumer needs it. Consider mzMLb later for storage performance, subject to its HDF5 dependency and consumer support. Defer mzXML, imaging outputs, Parquet and vendor-format writing. Spectarr's existing mzXML workflows retain their current converter until equivalent support is deliberately added.

**4. Implementation structure and operational behavior**

Start with a small Cargo workspace containing a library crate and a CLI crate. Keep adapters, transformations, writers, validation and reports as library modules initially. Split crates only when dependency isolation or independent reuse justifies it. Use Cargo features for optional readers. Prefer upstream fixes over permanent forks.

Use bounded streaming queues and preserve deterministic spectrum ordering. Start with serial conversion within an acquisition, then add bounded parallel decompression or transforms where benchmarks justify it. Reader metadata indexes may scale with acquisition size, but conversion must not retain the full peak payload in memory.

Use one worker process per acquisition for batch isolation, particularly around vendor runtimes. A failure or runtime crash must not corrupt other conversions. Bound worker counts and implement cancellation and timeouts. Report resource limits as best effort unless they are actually enforced by the operating system.

Write into temporary files in the destination filesystem. Finalize indexes, validate, flush and atomically publish only complete outputs. Interrupted conversions retain an explicit failed state and never publish a partial file under the final name. Start with safe restart rather than complicated mid-file resumability.

Inputs are read-only. Detect changes during conversion and fail if acquisition stability cannot be established. Completion detection remains an upstream instrument-agent responsibility. Parsing does not require network access. Remove any need for a Docker daemon from this CLI, while retaining optional container packaging for deployment convenience.

Keep runtime-heavy readers feature-gated so open-format conversion can remain lightweight. Test platform-specific packages on Linux and Windows first. Qualify macOS and ARM only for reader/runtime combinations that actually work. Publish capabilities with each build instead of claiming universal platform parity.

**5. Testing and evidence**

Reuse authorized local Spectarr fixtures without modifying them: the small Thermo RAW, large fallback RAW, Bruker DDA directory and simulated TimSim acquisitions. Add representative real profile data, multiple Thermo instrument families, MS3, DIA-PASEF and each additional vendor before claiming coverage. Keep redistribution-restricted fixtures out of the public repository. Record provenance and checksums for every fixture.

Validate through independently implemented readers and standards checks, not only a round trip through the writer's own library. Use existing mzMLPy or other independent tooling for numerical and metadata comparisons, schema and semantic validation for mzML, and downstream consumers such as Sage for practical compatibility. ProteoWizard is a reference comparator for matched conversion policies, not an assumption that every serialization difference is wrong.

For lossless paths, compare peak arrays at their retained precision. For transformed paths, define tolerances from the algorithm and calibration policy before evaluating results. Check native IDs, timestamps and units, MS levels, charge, isolation, activation, polarity, mobility, chromatograms, index lookups and precursor references. Explain legitimate Bruker count differences by representation.

Test empty and truncated inputs, malformed XML and binary arrays, missing bundle members, unknown charge, non-finite values, very large acquisitions, output collisions, disk exhaustion, read failures, interrupted workers and changed source files. Add parser-boundary fuzzing, dependency and license checks, SBOMs and targeted security review of unsafe and foreign-function boundaries.

Benchmark end-to-end elapsed time, peak resident memory, output size and CPU use on the same hardware and equivalent conversion settings. Separate cold and warm runs, reader time and writer/compression time. Rust alone is not evidence of improved speed. Correctness gates precede optimization targets.

**6. Delivery milestones and exit criteria**

1. Reader feasibility: compile pinned reader probes, inspect current fixtures, establish platform/runtime requirements, resolve calibration and representation choices, and publish the initial capability matrix.
2. Open-format core: mzML and MGF input, indexed mzML, MGF and MS2 writers, reports, basic filters, atomic outputs and independent interoperability tests pass.
3. Thermo vertical slice: both current RAW fixtures convert through OpenTFRaw, with metadata and peak checks, scan-event/trailer consistency, explicit profile and centroid behavior, process cancellation and a build check that excludes .NET dependencies. Unsupported fixtures block the corresponding coverage claim.
4. Bruker qualification: DDA TDF conversion passes frame/precursor/mobility and calibration checks. Add DIA-PASEF as a separate gated capability with its own fixtures and output policy.
5. Additional vendors: add OpenMassSpec adapters one at a time according to available real fixtures. Experimental support stays explicit until its matrix passes.
6. Compatibility and packaging: supported MSConvert flags and selected mscli presets pass contract tests. Linux and Windows CLI packages, resource controls, corrupted-input tests and benchmarks pass.
7. Spectarr integration: add a separate `msconvert-rs` backend with versioned recipes, capability preflight, structured progress, cancellation and provenance. Compare its results alongside the current backend. Make it the default only for qualified input/mode/output combinations.

Spectarr keeps explicit access to ProteoWizard for unsupported workflows during migration. Backend fallback is visible and recorded, and never swaps centroiding or mobility semantics silently. Once a deployment uses only native qualified conversions, assess removing its Docker socket requirement separately, since backup orchestration and other features may still use Docker.

The first stable release is complete when its published capability matrix passes independent scientific validation, failure handling, platform packaging and Spectarr integration checks. Full MSConvert parity, GUI development, instrument watching, cloud orchestration, identification, deconvolution and dynamic third-party plugins are outside that initial scope.

**Immediate implementation batch**

Start with OpenTFRaw feasibility probes and a Thermo RAW to indexed mzML path using the small and fallback fixtures. Include Sage Plus scan-event/trailer regression cases. Record exact reader versions and numerical comparisons, and verify the default dependency graph contains no .NET-backed Thermo reader. In parallel within the code structure, define the report schema and ordered transformation contract so MGF, MS2 and Bruker can extend the same pipeline. Do not change Spectarr's production converter during this batch.
