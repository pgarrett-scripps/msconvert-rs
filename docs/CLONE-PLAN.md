# msconvert-rs: plan for a 1:1 msconvert clone

Drafted and approved 2026-12-15. Ty approved D1–D7 and set the acceptance bar at **parity tier A**. Execution is autonomous: a coordinator session runs implementer and reviewer agents and merges to main under D5. Rules for agents: `docs/clone/CONVENTIONS.md`. Live status: `docs/clone/WORKBOARD.md`. Research inputs: `docs/clone/research/`. pwiz source at the reference commit: `~/.cache/msconvert-rs/pwiz/`.

## 1. Target, precisely

- **Reference:** ProteoWizard msconvert 3.0.26121, C++ source at commit `ed8dc8a`.
  - This is exactly what the Docker image `proteowizard/pwiz-skyline-i-agree-to-the-vendor-licenses:3.0.26121-ed8dc8a` runs.
  - pwiz master moved to C# (.NET 10) on 2026-10-07. Do not follow master; its reference files drift.
- **Surface:**
  - 62 options plus positional filemasks.
  - 39 spectrum filters and 2 chromatogram filters.
  - 11 output formats: mzML, mzXML, mz5, mzMLb, MGF, MS1, CMS1, MS2, CMS2, text, plus gzip.
  - The inventory with source line references is in `research/cli-surface.json`, `research/filters.json` and `research/output-formats.md`.
  - The pwiz source files are cached offline at `~/.cache/msconvert-rs/pwiz-src-ed8dc8a/`.
- **Drop-in contract:**
  - Same argv and config-file syntax.
  - Same help text.
  - Same exit codes: 0 for help, 1 for a usage or user error, otherwise the number of failed files.
  - Same output file names, which come from `run.id`.
  - Output must match at **tier A** (the acceptance bar Ty set on 2026-12-15). Tiers B and C are recorded where reached but are not required.
- **Defined parity tiers** (from `research/parity-data.md`):
  - **A, semantic:** every spectrum, parameter and array value within pwiz's own tolerances, cross-checked with the image's `msdiff`.
  - **B, canonical text:** identical bytes after removing the index and checksum and normalising the software version and source location.
  - **C, byte-exact:** same SHA-1 as the oracle for the same input, flags and mount path. The oracle is deterministic; this was verified.
- **The deliverable is a parity matrix:** (fixture × flag set × output format) mapped to the tier reached. Every cell below tier A is either work in progress or a documented, deliberate difference.

## 2. What we port and what we reimplement

| Component | Source | How |
| --- | --- | --- |
| msconvert driver, CLI, filters, writers, nativeID rules, CV mapping, numpress, peak pickers, demultiplex and the rest | pwiz C++ at `ed8dc8a`, Apache-2.0 | **Direct port with attribution** (NOTICE file plus a per-file "ported from" header). A clean room is not needed for Apache code. Check each file's licence header first: `ScanFilter.cpp` is LGPL-2.1+; reimplement those from behaviour, do not port them. |
| Vendor binary formats | pwiz has no format knowledge here; it only calls the vendor SDKs | **Open readers only** (section 5). pwiz's vendor glue is still ported for instrument-model, CV and nativeID mapping. |
| Vendor SDK internals | Thermo, Bruker, SCIEX, Agilent and Waters .NET/C++ DLLs | **Not decompiled** (recommendation; decision D2). Every vendor EULA forbids it, Thermo also forbids reflection, and in the US the EULA is enforceable (Bowers v. Baystate). Both open reader projects refuse decompiled contributions. Black-box study of *data files* and *oracle output* is not restricted by any EULA. |
| Vendor peak picking, lockmass, ddaProcessing | Run inside the SDKs | Reimplement from published descriptions plus oracle output. Reach tier A at best. Deliberate differences are documented. |

## 3. Architecture: restructure inside this repo

The audit (`research/repo-audit.md`) shows the current code cannot become a byte-compatible clone by evolution:

1. **The data model is mzdata throughout.** It stores some fields as f32 and has its own XML style.
2. **The CLI is clap with subcommands.** A file named `inspect` would be taken as a subcommand.
3. **Adding a flag touches about 6 places in 4 files.**
4. **Filters process one spectrum at a time.** pwiz filters need random access to the whole spectrum list.

We keep this repo and its history (your 2026-12-15 decision) and build a new workspace layout inside it. Reusable parts are ported in; the old crates retire once the new path passes their tests.

```
crates/
  cv/            generated CV table (psi-ms 4.1.232, UO pinned like the oracle)
  model/         pwiz MSData clone, f64 throughout, lazy SpectrumList/ChromatogramList traits
  numcodec/      base64, zlib (byte-identical to pwiz's zlib), zstd, numpress, precision, truncation
  xml/           pwiz-style XML writer: indentation, attribute order, number formatting
  io-mzml/  io-mzxml/  io-mgf/  io-ms12/  io-text/  io-mzmlb/  io-mz5/
  readers/       registry in pwiz ReaderList order; one line per reader
  reader-thermo/  reader-bruker/  reader-agilent/  reader-waters/  reader-sciex/  reader-uimf/ ...
  filters/       one module per filter plus a one-line registry; pwiz SpectrumListWrapper semantics
  convert/       driver: open, select runs, filter chain, write; merge; output naming
  cli-msconvert/ binary `msconvert`: boost-compatible parser, verbatim help, exit codes
  (no extras binary: D3, single binary `msconvert`)
  parity/        oracle runner, fixture manifest, comparators (tiers A, B, C), matrix generator
```

**Rules that make parallel agents possible:**

1. **Single owners for shared crates.** `model` and `numcodec` have one owner each. They freeze at the end of S0 and change only through a reviewed PR to that owner.
2. **Shared files are one line per entry.** Every other shared file is a registry (readers, filters, options). Adding a feature appends one line, so parallel PRs do not conflict.
3. **One unit of work per branch.** One filter, writer, reader or option group is one branch and one PR. It is done when it has unit tests ported from the matching pwiz `*Test.cpp`, its parity cells reach the target tier, and CI is green.
4. **The parity matrix is the shared scoreboard** (`parity/matrix.json`, regenerated by CI). Agents pick work from its red cells.

## 4. Testing and oracle infrastructure (built first, used by everyone)

1. **Oracle runner.** Runs the pinned Docker image with a fixed mount path (`sourceFile location` embeds it) and caches outputs by (input SHA, flags) under `~/.cache/msconvert-rs/oracle/`. Each conversion is about 1.6 s plus file time.
2. **Fixture manifest** (`parity/fixtures.toml`): source URL or path, SHA-256, vendor, acquisition mode, flag sets, oracle SHA-1.
   - **pwiz corpus:** the vendor test data at `ed8dc8a`, about 218 MB, Apache-2.0. Fetched at test time; no copies committed.
   - **Local Thermo** (532 RAW files): Velos 19 MB, Q Exactive HF 41 MB, Fusion Lumos DDA 91 MB, Fusion Lumos DIA 197 MB, Astral DIA 332 MB.
   - **Local Bruker** (248 TDF): timsTOF HT 132 MB, timsTOF SCP 268 MB, timsTOF Ultra 2 214 MB.
   - **Existing oracle output:** 160 local mzML files were already produced by exactly 3.0.26121 from local RAW files.
   - **Other vendors:** PRIDE PXD028735 has the same samples acquired on Thermo, Bruker, SCIEX and Waters instruments.
3. **Open-format input decouples everything from vendor readers.** The oracle converts mzML to any output format and applies any filter. So writers, filters and the CLI can reach tier C using mzML input alone, before any vendor reader exists.
4. **Comparators:**
   - Tier A: Rust semantic diff plus `msdiff`.
   - Tier B: canonicaliser.
   - Tier C: SHA-1.
   - On failure, print the first differing element and array index.
5. **CI levels:**
   - Fast: unit tests plus tier C on about 20 small mzML-input cells, no Docker.
   - Nightly: the full matrix through ajs.
   - Oracle outputs are cached, so CI never needs Wine.

## 5. Readers per input format (from `research/readers-licensing.md`)

| Input | Plan | Licence | Risk |
| --- | --- | --- | --- |
| Thermo RAW | sage-plus-raw (ours) | Apache-2.0 | Scan events misread on 34 of 291 corpus files, mostly Fusion Lumos. Cross-check against OpenReadout. |
| Bruker TDF, TSF, miniTDF | sage-plus-tdf (ours) | Apache-2.0 AND MIT | Low. Vendor calibration needs evaluation. |
| Bruker BAF, FID | Port from OpenReadout | MIT OR Apache-2.0 | Medium: young project |
| Agilent MassHunter QTOF/QQQ | OpenARaw, plus MRM Q1 from OpenReadout | Apache-2.0 | Medium |
| Waters MassLynx (no IM) | OpenWRaw plus our own lockmass correction | Apache-2.0 | Medium: 46 ppm median error without lockmass |
| Waters IM / SONAR / HDMSe | Port from OpenReadout | MIT OR Apache-2.0 | High |
| SCIEX .wiff | Port from OpenReadout, plus the ZenoTOF codec (MIT) | MIT / Apache | High |
| UIMF | Reimplement on SQLite; the ECL-2.0 library serves as the specification | ours | Low |
| SCIEX .wiff2, Bruker YEP/U2, Agilent IM, Shimadzu LCD (except SQ/MRM), Mobilion | **Unsupported, fails with a reason** | n/a | .wiff2 is encrypted (DMCA §1201) |
| mzML, mzXML, MGF, MS1/MS2, mzMLb, mz5 | Ported from pwiz | Apache-2.0 | Low |

**Reader defects go upstream, not into local fixes:**
- **Our readers (sage-plus):** go through sageplus-lead, one message with the fixture path and both values.
- **Third-party readers:** an upstream issue.
- **Local `[patch]` overrides:** allowed only for testing, never committed.

## 6. Stages and gates

The estimates are agent time with ajs queueing, and they are rough. Stages overlap where the gate allows.

**S0. Foundations** (serial core, 3 agents, about 2 to 3 days)

- **Work:**
  - New workspace skeleton.
  - `cv`, plus `model` v1 frozen.
  - `numcodec`, including a zlib stream byte-identical to pwiz.
  - `xml` writer.
  - Parity harness, oracle cache and fixture manifest.
  - CI.
- **Gate:**
  - The model passes a round trip of 20 pwiz corpus mzML files.
  - The harness produces a matrix for 10 fixtures.
  - The zlib streams match pwiz byte for byte.

**S1. Vertical slice: mzML to mzML** (2 to 3 agents, about 3 days)

- **Work:**
  - mzML reader and pwiz-exact mzML writer (indexed, SHA-1, number formatting).
  - `cli-msconvert`: boost parser (prefix guessing, implicit `=` values, config-file precedence), verbatim help, exit codes.
  - Output naming, filemask and filelist handling.
- **Gate:** tier C for mzML input with default flags, `--32 --zlib --noindex`, `--64`, `-z`, `-n` and `--gzip`, plus the argv contract tests.

**S2 and S3 in parallel. Writers and filters** (5 to 8 agents, about 1 to 2 weeks)

- **Writers** (one agent each):
  - mzXML, MGF, MS1/CMS1/MS2/CMS2, text.
  - Numpress variants and zstd.
  - Gate: tier C from mzML input.
- **Simple filters** (25 S-rated, batches of 5 per agent):
  - The selection filters, sortByScanTime, stripIT, metadataFixer, thermoScanFilter, mzShift and similar.
  - Gate: pwiz unit tests ported, and tier C from mzML input.
- **M/L-rated filters:**
  - titleMaker, threshold, zeroSamples, mzPresent, MS2Denoise, ETDFilter, chargeStatePredictor (simple), scanSumming, MS2Deisotope, peakPicking with local maximum and with cwt.
  - Gate: tier C where the arithmetic is deterministic, tier B or A otherwise.

**S4. Vendor readers** (one agent per vendor, starts after S1; about 1 to 3 weeks each)

- **Order:** Thermo, then Bruker TDF/TSF, Agilent, Waters, then SCIEX .wiff, Bruker BAF and Waters IM.
- **Includes the vendor switches:** `--simAsSpectra`, `--srmAsSpectra`, `--combineIonMobilitySpectra`, `--ddaProcessing`, `--ignoreZeroIntensityPoints` and the other reader options.
- **Gate:**
  - Tier A on every pwiz corpus file for that vendor and on the local fixtures.
  - Tier B where no vendor algorithm is involved.
  - Each mode we cannot qualify fails with a precise reason; we never emit output that merely looks plausible.

**S5. Hard algorithms** (one agent each, about 1 to 2 weeks each)

- demultiplex
- precursorRecalculation
- precursorRefine
- turbocharger
- chargeStatePredictor `makeMS2` (libsvm models)
- mzRefiner (needs pepXML and mzIdentML readers)
- diaUmpire
- mzMLb and mz5 (HDF5; semantic tier only)
- `peakPicking vendor` approximations

**S6. Release qualification** (2 agents, about 1 week)

- Full matrix on Linux, Windows and macOS.
- `docs/DIFFERENCES.md` lists every cell below tier C with its reason.
- Performance comparison against the oracle.
- Retire the old crates.

**Overall:**
- **Wall clock:** about 6 to 10 weeks with 5 to 8 agents running concurrently.
- **Usable early:** tier C for open formats and simple filters is realistic in about 3 weeks.
- **Long tail:** vendor-reader fidelity, not CLI coverage.

## 7. How agents run it

- **One coordinator session** (this one) owns the plan, the model and the matrix. Workers are agent-deck child sessions, one per work unit, each with the following brief:
  - the crate it owns
  - its pwiz source files and line numbers (from the research JSON)
  - its target parity cells
  - the done criteria in section 3
- **Workers never edit another owner's crate.** If a worker needs a model change, it sends one message to the coordinator.
- **Heavy work goes through ajs:** builds, matrix runs and oracle conversions, with honest cpu and mem. Oracle outputs are cached once and shared.
- **Branches:** one per unit, pushed to origin. Merges to main need your approval (standing rule). Alternatively you approve a merge policy, e.g. "green CI plus coordinator review" (decision D5).

## 8. Already done (task 1)

- **Branch `readers/sage-plus`:** Thermo and Bruker now read through sage-plus-raw 0.2.0 and sage-plus-tdf 0.2.4 from crates.io, and the private-readers CI action is gone.
- **Tests:** workspace tests pass.
- **Thermo, real data:** 788 of 788 spectra are identical to `main` in both profile and stored-centroid modes.
- **Bruker:** the adapter passed `analysis.tdf` where sage-plus-tdf 0.2 expects the `.d` directory. This is fixed, and a test that previously passed vacuously is tightened.
- **Bruker, real data:** a timsTOF HT DDA acquisition gives byte-identical mzML (174,340 spectra, same SHA-256).
- **Pushed:** the branch is on origin; it is not merged.

## 9. Decisions for Ty

- **D1. Restructure.** Build the new crate layout inside this repo, port the reusable parts and retire the old crates. Recommended: yes.
- **D2. No decompiling vendor DLLs.** Vendor formats come only from open readers and black-box study of data files plus oracle output. Recommended: yes. Decompiling is a contract breach under US law, and both open reader projects would refuse to accept code derived that way.
- **D3. Binary names.** (Superseded 2026-12-18, rawbridge P4: the default binary is `rawbridge`, which runs the drop-in as `rawbridge convert`; a binary named `msconvert`, same code path, is built only with the off-by-default feature `msconvert-bin` of package `rawbridge-cli`, crates/app.) Single binary `msconvert`; msconvert-rs CLI retired 2026-12-16. The drop-in `msconvert` is the only product, so scripts call it unchanged. The prototype `msconvert-rs` CLI and its `msconvert-rs-core` library were removed with no shim or alias; dropped features are listed in docs/clone/RETIREMENT.md and return to `msconvert` only if needed. (Originally: a second extras binary `msconvert-rs` keeping reports, workers and `--strict`.)
- **D4. Fidelity over coverage.** Where msconvert converts a mode we cannot qualify, we fail with a reason and record it in DIFFERENCES.md. Recommended: yes; this follows the brief.
- **D5. Merge policy.** Either you approve every merge to main, or you pre-approve "green CI + tier gates met + coordinator review" for work branches. Recommended: pre-approve; otherwise 5 to 8 agents queue on you.
- **D6. Third-party readers.** Depend on OpenMassSpec crates (OpenARaw, OpenWRaw) and port from OpenReadout for formats our sage-plus crates do not cover. Recommended: yes.
- **D7. pwiz test corpus.** Fetch it at test time from the pinned commit rather than committing copies. Recommended: yes.
