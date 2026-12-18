# Native reader integration

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

Thermo input uses `sage-plus-raw` 0.2.0 from crates.io, the published successor of the strict `opentfraw-reader` revision used before 2026-12-15. MSConvert uses full-precision profile arrays and delegates the qualified v66 variable-length event stream parser to the library. Its redundant stream rewrite, isolation-target repair and disabled-FAIMS cleanup are removed after regression comparisons. Consumer acquisition policy gates remain.

Bruker raw frame IO and metadata use `sage-plus-tdf` 0.3.0 from crates.io, the published successor of `timsrust-reader`. The consumer-owned `vendor/timsrust-tdf` adapter preserves the public upstream 0.6.6 processing algorithms, including DDA precursor merging, DIA windows, smoothing and centroiding. See its MIGRATION.md for source provenance and the narrow adapter changes. No private library source is vendored. Source calibration equations, approximation flags and Sage application denoising remain consumer policy. Sage aborts imports on frame decoding failures.

The Rust SQLite dependency raises the required compiler to Rust 1.97. The normal build graph may retain C dependencies for other formats and application processing. This is not a claim that the entire consumer is Rust-only.

## Reader dependencies

Both readers are pinned exact versions from crates.io, owned by the Sage Plus team. No Git dependencies, deploy keys or private repository access are needed to build; the former `.github/actions/private-readers` CI action is removed. Reader defects are reported to the Sage Plus maintainers with the fixture path and both values, and reach this project only through a new crates.io release. A local `[patch.crates-io]` override may be used for testing but is never committed.

## Validation

Run the workspace tests and Clippy on Rust 1.97.1. The new guard regressions prove the active processing adapter invokes the native reader and corrupted frames fail the entire import. Compare real input spectra and writer outputs against a frozen pre-migration checkout. Explain intentional corrected Thermo metadata differences separately from numerical changes. Qualification evidence is recorded by the integration run, not inferred from successful compilation.

## Expected metadata corrections

The Angiotensin qualification fixture has v66 reaction tag 1, raw reaction energy 35 and an HCD Energy trailer value of -1. The latter is an unset sentinel. The former fields do not establish an independently qualified activation method or energy unit. The previous reader inferred HCD and energy from those ambiguous fields. The strict reader leaves them unknown. Peak arrays are expected to remain exact, while activation metadata and Sage acquisition grouping may change. These omissions are reported in MSConvert warnings and Sage logs.

The trimmed HCD fixture also loses a dangling precursor link to scan 3163 outside its acquisition range of 1 through 1. A missing source parent cannot be represented as a valid internal spectrum reference.

## Recorded adoption qualification

See `READER-ADOPTION-QUALIFICATION.json` for baseline and reader revisions, exact numerical comparisons, intentional metadata corrections and qualification limits. The three Bruker conversion cases match the prior implementation at zero numerical tolerance across 13,090 exported spectra. The two Thermo acquisitions preserve 5,455 scans in both profile and centroid modes. Sage preserves complete processed spectra for the Bruker DDA and DIA cases, while the larger Thermo acquisition now reads successfully. These checks qualify conversion and search input. They do not claim peptide search result equivalence.

The compatibility file manager uses object_store 0.14.1, Arrow and Parquet 59, and serde_arrow 0.15. These match Sage's maintained dependency stack and remove the vulnerable quick-xml 0.37 dependency and unmaintained paste and rustls-pemfile dependencies. Cloud support stays enabled. In-memory transfer, HTTP range, S3 XML listing, and Parquet roundtrip tests cover the required API migration. The fuzz workspace uses the same local processing adapters.
