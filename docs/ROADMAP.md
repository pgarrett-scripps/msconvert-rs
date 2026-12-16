# MSConvert RS improvement plan

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

September 25, 2026. This plan follows the [code review](REVIEW-2026-09-25.md) and the first local qualification. It records the original plan. The six requested work areas have now received implementations and tests. See [initial delivery status](DELIVERY-2026-09-25.md) and [subsequent six-area expansion](EXPANSION-2026-09-25.md) for completed work and remaining qualification gates.

Build a CLI that reliably converts acquisitions into useful open formats, preserves scientific meaning, and makes its capabilities and losses understandable to both researchers and automation. Keep the common workflow short: input, output format, destination. Advanced processing should be explicit, reproducible and separately qualified.

The first priority is data fidelity. More format flags cannot compensate for silently changed units, polarity or missing values.

## Delivery order

| Stage | Deliverable | Completion gate |
| --- | --- | --- |
| A | Correct metadata and validation | All eight review findings have regression tests and fixes. Independent structural, numerical and metadata checks pass |
| B | Qualified native Thermo path | Large fixture is understood and correctly converted, or its precise unsupported mode remains explicit. Representative instrument and acquisition fixtures pass |
| C | Familiar MSConvert CLI and useful filters | Supported legacy invocations have contract tests and equivalent filter results. Unsupported semantics fail clearly |
| D | Explicit profile and centroid processing | Stored peaks, profile zero handling and algorithmic centroiding each have a named policy and numerical qualification |
| E | Complete Bruker representations | MS1, mobility-preserving output and DDA mappings pass independent comparisons. DIA is qualified separately |
| F | Operational readiness and Spectarr integration | Resource controls, progress protocol, platform tests and application integration pass end-to-end checks |
| G | Additional vendors and advanced processing | Each capability is admitted using real fixtures, independent comparisons and a documented scope |

CLI convenience work in C can proceed while the upstream reader investigation in B is unresolved. Production promotion remains tied to qualified reader, mode and output combinations, not completion of a stage label.

## A. Fix the foundation

Fix unknown polarity and representation handling, injection-time units, validation completeness, dangling scan references, explicit zero collision energy, missing retention time, derived-array overflow and report directory planning.

Introduce a small adapter envelope around the existing mzdata spectrum model. It should retain field presence, source units, representation policy and reader provenance where the model loses that information. Avoid duplicating the entire scientific object model. Missing, zero, invalid and inferred values must remain distinguishable.

Refactor validation into three shared layers: document and reference structure, decoded arrays, and scientific metadata. Use the same checks for the validate command and staged outputs. Add a separate standards-validation result rather than implying that a successful XML parse establishes PSI semantic compliance.

Represent warnings and omissions with stable codes, severity and affected spectrum IDs or counts. A preservation policy should be enforceable. For example, a caller requiring retention times or mobility must receive a failure if the chosen output cannot preserve them. Ordinary MGF export can continue to permit its documented format losses.

Keep the mzdata patches narrow and covered by focused tests. Prepare upstream fixes for general reader/writer defects. Update the local patch inventory whenever its scope changes.

Acceptance: all review probes become automated tests requiring the corrected behavior. Both indexed and unindexed output pass independent schema, binary and reference checks. Missing values remain missing after round trips.

## B. Finish the Thermo qualification

Investigate the large fixture at scan 9, where the current reader reports no recognized MS level, and the previously exposed disagreement at scan 161. Compare scan index, scan events, trailers, precursor relationships and raw packet boundaries against the existing trusted conversion. Build a minimized upstream regression case if fixture licensing permits.

Do not copy search-specific repair heuristics without validating their effect on exported metadata. A repair must have an identifiable trigger, independently supported interpretation and recorded provenance.

Add reference cases covering multiple Orbitrap families, profile and stored centroids, positive and negative modes, MS1/MS2/MS3, DDA and DIA, mixed representations, empty scans and supported RAW revisions. Treat SRM/SIM and non-MS controllers as separate capabilities. Fix instrument model, analyzer and activation mappings with evidence, including the CID versus HCD heuristic.

Compare timestamps, units, charges, isolation windows, energies, precursor references and chromatograms alongside peak arrays. The existing exact nonzero-profile comparison is valuable but does not establish all metadata or acquisition-mode correctness.

Acceptance: publish a matrix keyed by reader version, instrument family, acquisition mode, representation, output format and platform. An unsupported case should give a precise reason and a remediation path.

## C. Add MSConvert compatibility where it helps

The comparison is based on the current upstream [MSConvert command definitions](https://github.com/ProteoWizard/pwiz/blob/master/pwiz_tools/commandline/msconvert.cpp). MSConvert includes file lists, configuration files, custom output names, per-array precision, multiple output formats, compression choices, merging and run selection. We currently implement a small subset.

Start with file lists, output-name overrides, familiar short aliases, explicit m/z and intensity precision, filter-specific help and readable examples. Translate legacy configuration into one typed internal recipe. Reject unknown entries and conflicting sources of configuration. Add a JSON recipe for agents and a dry-run command that returns intended outputs, selected capabilities, transformations and expected losses.

Adopt compatible filter grammar while preserving existing shorthand as an alias. The upstream [filter factory](https://github.com/ProteoWizard/pwiz/blob/master/pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp) uses bracketed ranges such as `scanTime [60,120]` and `mzWindow [100,1000]`, and supports integer sets, selection, thresholding, titles and signal processing.

Recommended first additions:

| Feature group | Planned additions | Reason |
| --- | --- | --- |
| Spectrum selection | Index, native scan number, polarity, charge, activation, precursor/isolation ranges and minimum peak count | Common preprocessing without inventing new measurements |
| Peak selection | Top-N, relative intensity thresholds and explicit tie handling | Useful size reduction with testable semantics |
| Identification | Configurable MGF titles and preserved source scan identity | More predictable downstream search integration |
| Batch control | File lists, bounded jobs and continue/fail-fast per acquisition | Practical local automation |
| Open formats | MS1 output and MS2 input next. mzXML only for a demonstrated consumer | Close useful workflow gaps without excessive format maintenance |
| Storage | Explicit per-array precision, then qualified Numpress or mzMLb | Choose size and speed tradeoffs deliberately |

Keep conversion failure distinct from intentional spectrum selection. Do not silently skip corrupt scans to obtain a success status. Multi-file merging and multi-run selection need source identity, metadata reconciliation and reference remapping tests before implementation.

Acceptance: fixtures compare supported filter results with the chosen reference policy. Help and capabilities are generated from the same registry as execution. Every advertised example is exercised in CI.

## D. Profile handling and centroiding

Define three separate operations: retaining stored profile samples, reading stored centroid lists, and running a centroiding algorithm. Users must be able to tell which happened from the command, output provenance and report.

Qualify the zero-padding policy first. Establish which samples are recorded and which are reconstructed, and compare peak shapes and downstream centroiding outcomes. Support the familiar ignore-missing-zeros concept only with documented equivalence. A padding algorithm must operate on the correct native sampling coordinates, not an assumed uniform m/z grid.

Evaluate [mzsignal](https://docs.rs/mzsignal/latest/mzsignal/) for a native centroiding implementation. Its documented peak picker uses Gaussian shape fitting, so it should have its own algorithm name and version. It should not be labeled equivalent to ProteoWizard CWT or a vendor algorithm without evidence. Audit intensity precision and dependencies before adopting it.

Measure centroid m/z error, peak count, integrated signal, low-intensity peak behavior and downstream search outcomes on reference spectra. Set tolerances before selecting defaults. Store parameters and algorithm version in processing provenance.

Acceptance: synthetic peaks with known answers plus real profile acquisitions. Any vendor-peak-picking request remains unsupported unless an actual qualified vendor implementation is available.

## E. Complete Bruker support deliberately

Retain TimsRust as the selected upstream reader. Build separate adapters or explicit modes for full frames, mobility-preserving spectra, and precursor-associated DDA exports. Add MS1 output. Preserve isolation, charge, collision energy, frame identity and mobility coordinate units.

Compare pure Rust calibration against independently produced reference m/z and mobility values. Different representations legitimately produce different spectrum counts, so compare mapped acquisition content rather than asserting equal counts.

Add DIA-PASEF only after isolation-window scheduling and frame/mobility mapping are modeled correctly. Do not assign a unique selected precursor to a DIA window merely to satisfy MGF or MS2 output requirements.

Acceptance: real DDA and DIA acquisitions plus controlled simulated cases. Verify calibration, peak conservation under each documented transformation, scan identity and downstream readability. The current 2,519-spectrum fixture remains a precursor-aggregation test, not proof of full TDF export.

## F. Reliability, speed and agent integration

Add structured JSONL progress with stage, processed counts and cancellation status. Keep stdout machine-readable and diagnostics on stderr. Extend inspect with file-specific capability checks. Return structured errors for unsupported modes, corrupt inputs, resource limits, output conflicts and interrupted work. Reports should account for every requested acquisition, including those not started after cancellation.

Run inspect and validate through the same interruptible isolation boundary as conversion. Enforce or clearly expose limits for decompressed bytes, temporary disk use, peak-array allocation and worker count. Add cleanup handling for stale staging directories. Test atomic publication on the actual filesystems users employ, including destinations without hard-link support.

Benchmark decode, filtering, writing, compression, hashing and temporary storage separately. Optimize the current two full decoding passes only after profiling. A metadata-only planning pass or staged single-pass design may reduce work while retaining complete validation and correct reference handling. Maintain deterministic ordering and bounded peak memory. Keep correctness checks during optimization.

Add Linux and Windows CI, then macOS qualification. Test the declared Rust minimum, locked builds, feature combinations, release binaries, dependency advisories and licenses. Add parser fuzz targets, disk-full and read-error injection, cancellation at each stage, and large-file memory tests. A native dependency graph still needs security review.

Integrate with Spectarr through a separate backend adapter. Query capabilities, save the typed recipe, consume progress, cancel the worker tree and persist source/output identities and omission reports. Run both backends on reference acquisitions and compare results. Choose the new backend by qualified capability, with visible fallback for unsupported cases.

Acceptance: a local upload or discovered acquisition passes preflight, conversion, validation, artifact registration and provenance inspection. A reader crash or disk error leaves an explicit failed record and no completed artifact.

## G. Broader coverage and advanced processing

[OpenMassSpec](https://github.com/Sigilweaver/OpenMassSpec) already provides native readers across six vendor families and a vendor-to-mzML CLI. Reuse its readers where suitable. Our value should be qualified conversion policies, compatible workflows, multiple outputs, safe operation and integration. Evaluate its shared writer as a candidate against the same qualification suite before considering replacement of mzdata.

Add Waters, Agilent, SCIEX or Shimadzu according to available real acquisitions and user demand. Feature-gate readers. Require at least representative instrument/mode cases, malformed-input tests and an independent numerical/metadata comparator before changing a capability from experimental to qualified.

Defer deconvolution, deisotoping, charge prediction, precursor recalculation, lock-mass correction, scan summing, demultiplexing and DIA-to-pseudo-DDA conversion until a real workflow justifies each algorithm. They alter scientific interpretation and need separate validation datasets. Keep GUI development outside scope.

## Concrete next batch

1. Convert the eight reproduced findings into regression tests and fix them without expanding vendor scope.
2. Introduce metadata presence and unit handling, and one shared complete validation path.
3. Add the CLI compatibility parser, file lists, output-name control and a typed dry-run recipe.
4. Add low-risk selection filters and deterministic title formatting.
5. Investigate the large RAW failure and extend the reference corpus before broadening Thermo support claims.

This batch is complete when supported open-format transformations preserve metadata truth, malformed payloads fail before publication, the new CLI contracts pass, and every remaining vendor limitation is machine-readable. It does not require every ProteoWizard feature to be implemented.
