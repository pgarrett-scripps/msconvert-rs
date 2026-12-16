# msconvert-rs architecture audit (branch readers/sage-plus, HEAD d2c8717)

Read-only audit, 2026-12-15. Nothing was built, run or edited. Goal it serves: decide whether
to evolve this repo or restructure it into a new layout for a 1:1 CLI-compatible ProteoWizard
msconvert clone (reference: pwiz 3.0.26121, `reference-help/help.txt`), built by many agents in parallel.

**Verdict: restructure.** Build a new workspace with its own pwiz-shaped data model, a
boost-compatible argv parser and per-feature registries. Port the reader adapters,
codecs and the qualification tooling into it. The current code is a careful, conservative
"refuse unless qualified" converter. Its design goals clash with a drop-in msconvert clone at
three load-bearing points: the data model (mzdata), the CLI layer (clap with subcommands and
different defaults), and the central enums that every feature must edit.

---

## 1. Current architecture

### Size (lines / bytes; the code is dense, with 31 lines over 200 chars)

| Module | Lines | Bytes | Role |
| --- | --- | --- | --- |
| core/readers.rs | 832 | 35.7K | `Source` enum, `Reader::open` format sniffing, Thermo/Bruker/mzML/MGF mapping into mzdata |
| core/filters.rs | 841 | 31.4K | `Filter` enum with parse, validate, apply and registry JSON in one file |
| core/validation.rs | 549 | 21.3K | spectrum checks, XML inventory (offsets, SHA-1), MGF/MS2 structure |
| core/bruker_frames.rs | 541 | 20.4K | TDF frame segmentation with a mobility array |
| core/agilent.rs | 483 | 18.8K | openaraw DynamicMRM plus chromatograms |
| core/preflight.rs | 469 | 19.2K | dry-run planning JSON |
| core/convert.rs | 469 | 17.3K | two-pass pipeline: validate pass, then write pass |
| core/writers.rs | 459 | 16.7K | `Writer` enum: mzdata MzMLWriter or hand-written MGF/MS1/MS2 text |
| core/bruker_calibration.rs | 324 | 10.9K | TDF calibration equations |
| core/policy.rs | 268 | 9.9K | loss and require-field policy |
| core/centroid.rs | 271 | 8.9K | native-local-max-v1 picker |
| core/ms_text.rs | 253 | 10.2K | MS1/MS2 reader |
| core/lib.rs | 226 | 9.8K | `Options`, `Format`, `Report`, `Diagnostic`, hand-written `capabilities()` JSON |
| core/waters.rs | 206 | 7.5K | openwraw (blocked at runtime) |
| core/thermo_events.rs | 196 | 6.6K | Thermo scan-event policy gates |
| core/mgf.rs | 141 | 5.8K | MGF reader |
| core/limits.rs | 38 | 1.1K | decompression limit |
| cli/worker.rs | 871 | 28.9K | `__worker` child process, JSON over stdin, timeouts, rlimits, publish |
| cli/main.rs | 712 | 26.6K | clap `Cli`, recipe, batch scheduler, report JSON |
| cli/checkpoint.rs | 243 | 8.5K | resumable batch manifest |
| cli/config.rs | 141 | 4.8K | `-c` key=value allowlist expansion, filelist |
| **Total src** | **8,533** | 320K | core 6,566, cli 1,967 |

Tests are about 3,250 lines (section 5). Vendored code: mzdata I/O (36K lines, 2.9 MB), timsrust-tdf adapter and filemanager (5.9K lines).
Note that `agilent`, `bruker_frames`, `thermo_events` and `waters` are `#[path]` submodules of `readers.rs`, not top-level modules.

### Data model: mzdata is the model, all the way down

- `pub type Spectrum = mzdata::spectrum::MultiLayerSpectrum;` (lib.rs). 14 of 17 core files import mzdata. Filters, policy, validation, writers and every reader construct or mutate mzdata types directly. No project-owned model or adapter envelope exists. ROADMAP §A proposed one, but it was never built.
- File-level metadata is `mzdata::meta::FileMetadataConfig`. Params are `mzdata::params::Param` with a `Unit` enum.
- The vendored crate is only `mzdata` (the I/O layer). The model types come **unpatched from
  crates.io** `mzdata-spectrum/meta/param 0.67.1`, so they cannot be fixed locally. In
  `mzdata-spectrum-0.67.1/src/scan_properties.rs`, the following fields are `f32`:
  - isolation window `target` and `lower_bound`/`upper_bound`
  - scan window bounds
  - `injection_time`
  - `SelectedIon.intensity`
  - activation `energy`

  pwiz stores all of these as doubles and prints them with its own formatting.
  PATCHES.md already works around this for selected-ion intensity by retaining the source CV param.
- Writer patches (vendor/PATCHES.md) **make mzdata write compact XML** with no indentation. pwiz writes
  indented XML, with fixed element order, attribute order, id conventions (`controllerType=0 controllerNumber=1 scan=N`),
  `referenceableParamGroup`, software and dataProcessing naming (`pwiz_Reader_Thermo_conversion`),
  number formatting and index layout. Reaching byte-identical or even
  normalized-diff-identical mzML means replacing the mzML writer outright. mzdata's writer is generic, and its
  structure, param ordering and element emission follow mzdata's choices, not pwiz's.
- **Byte-compatible output is not achievable by patching mzdata.** The f32 model fields
  lose information before the writer ever sees it. The model has no slot for pwiz concepts
  that writers and filters need: `SpectrumIdentity` and `sourceFilePosition`, `DataProcessing` per list,
  `ParamGroup` refs, `ScanSettings`, multi-run `MSData`, and lazy random-access `SpectrumList` with
  `DetailLevel`.

### Reader abstraction

- A closed `enum Source` with 8 variants (Thermo, Mzml, Mgf, MsText, Waters, Agilent, BrukerFrames, Bruker).
  `Reader::open` is one long `if path.is_dir() && … else if …` chain that mixes format detection,
  policy gates (`--allow-experimental` and similar), metadata construction and warning strings.
  `next_spectrum()` is a `match` over all variants.
- The model is streaming only, with no random access. `convert.rs` opens the reader **twice**: a full validation pass, then a write pass.
  pwiz filters such as sortByScanTime, scanSumming, demultiplex, precursorRefine and mzRefiner, plus the
  pwiz index/id lookups, need random-access `SpectrumList` semantics.
- `writers.rs::copy_chromatograms` matches on `readers::Source::Agilent` and `Source::Mzml`
  directly. This couples the writer to reader internals.
- The vendor reader crates are the real asset: `sage-plus-raw 0.2.0` (Thermo), `sage-plus-tdf 0.2.4` and the
  vendored `timsrust-tdf` adapter (Bruker), `openaraw 0.1.7` (Agilent) and `openwraw 1.2.9` (Waters, blocked). They are
  pinned from crates.io and can be reused behind any interface.

### Filter pipeline

- A closed `enum Filter` with 13 variants. `parse()` is one big `match name`, `apply()` is a `match self`,
  and `registry()` is a hand-written JSON blob. Filters mutate a single `Spectrum` in place and return
  keep or drop. They are not SpectrumList decorators, so reorder, merge and multi-spectrum filters cannot be expressed.
- Filter grammar is "inspired by" pwiz, not pwiz. See the conflicts in section 2.

### Writer path

- `enum Writer { Mzml(MzMLWriter), Text(BufWriter, Format) }`. MGF, MS1 and MS2 are hand-written in `write_text`.
  The writer adds its own software entry (`msconvert-rs`) and a userParam that JSON-serialises the
  entire `Options`. Output can never match pwiz bytes, because pwiz writes its own pwiz software entry.
- Gzip is applied after writing. Index offsets are computed on the decompressed stream, as in pwiz.

### Worker and process isolation

- The parent re-execs itself as `msconvert-rs __worker` (checked as argv[1] before clap runs). The request
  is JSON on stdin and progress is JSONL events. A `ChildGuard` uses process groups or Job Objects. The parent enforces
  `--timeout-seconds`, `--max-memory-mb` (RLIMIT_AS / commit limit) and `--max-temp-bytes`.
  Output is staged in a temp dir, then the parent hashes the input before and after and publishes with `persist_noclobber`.
  Parallelism comes from a `std::thread::scope` pool of `--jobs` workers, each driving a child process.
- This is solid engineering and reusable, but msconvert has none of it. A drop-in must
  default to in-process conversion with pwiz's behaviour: overwrite, return the failed-file count, no staging.

### Report JSON

- Per-file `Report` (lib.rs) has schema_version 1, input/output SHA-256, counts, elapsed time, the full `Options`, warnings,
  and `Diagnostic { code, severity, message }`. Diagnostic codes are derived by
  **string-prefix matching on warning text** (`Diagnostic::from_warning`), so they are fragile.
- The batch report (main.rs) is an untyped `serde_json::json!` object with results, recipe, cancelled and checkpoint_failed fields.
  Dry-run, capabilities and doctor output are also ad-hoc `json!` values.

## 2. CLI compatibility versus pwiz msconvert 3.0.26121

pwiz uses boost::program_options. That means positional filemasks, `--opt value` and `--opt=value`,
implicit values (`-z`, `--zlib=off`, `--singleThreaded=1`, `--numpressLinear[=tol]`), and **unique-prefix
abbreviation of long options** (boost `allow_guessing` is in default_style; verify against the real binary). The return value is **the number of failed files**.

### Same name, compatible meaning (11)
`-f/--filelist`, `-o/--outdir`, `--outfile`, `--mzML`, `--mgf`, `--ms1`, `--ms2`, `-g/--gzip`, `--noindex`,
`--32/--64`, `--mz32/--mz64`, `--inten32/--inten64` (flag semantics match, but defaults differ, see below), `--filter`
(the option itself), `--help-filter` (the option name only).

### Same name, different meaning (conflicts)

| Flag or behaviour | pwiz | msconvert-rs |
| --- | --- | --- |
| `-z/--zlib` | zlib **off** by default. `-z` enables it, `--zlib=off` disables it | zlib **on** by default. `-z` is a bool, so `--zlib=off` is a parse error. `--no-zlib` is invented |
| Default precision | m/z 64, intensity **32** | Preserve the source precision |
| `-c/--config` | Any long option as `optionName=value` | Strict allowlist that also accepts rs-only keys and rejects most pwiz keys |
| `--help-filter X` | Prints pwiz text help | Prints a JSON registry |
| `--help` | Long text including the filter docs | clap help |
| Existing output | Overwritten (believed; verify) | Refused unless `--overwrite` |
| Exit code | Number of failed files | 0/1/2/3/130 scheme |
| `-o -` | stdout | Not supported (treated as a directory name) |
| Filemasks | pwiz expands wildcard masks itself | Literal paths only, then canonicalized |
| Unsupported modes | Converts whatever the vendor reader yields | Refuses: SRM, SPS/MSX, MS3+, Waters (blocked), Bruker without the two opt-in flags, MGF with ambiguous charge |
| Bruker `.d` | Converts by default (per-scan spectra, or `--combineIonMobilitySpectra`) | Hard error without `--allow-experimental` plus `--mobility-collapse` or `--bruker-frames` |

Filter grammar conflicts (registry in filters.rs versus pwiz help):

- `threshold`: pwiz needs `<type> <thr> <orientation> [<mslevels>]` with most-intense or least-intense. rs makes orientation
  optional, supports only most-intense, has no mslevels argument, and adds a `topN` alias.
- `peakPicking`: pwiz takes `[vendor|cwt|true] [snr=] [peakSpace=] [msLevel=]` and defaults to local-max. rs takes only
  `native-local-max [MIN]` and requires `--allow-experimental`.
- `titleMaker`: pwiz tokens are `<RunId> <Index> <Id> <SourcePath> <ScanNumber> <IonMobility> <ActivationType>
  <IsolationMz> <PrecursorSpectrumId> <SelectedIonMz> <ChargeState> <SpectrumType> <ScanStartTimeIn*> <BasePeak*>
  <TotalIonCurrent> <MsLevel>`. rs uses `NativeID` and `PrecursorMZ`, which pwiz does not know, and limits titleMaker to MGF titles.
- `activation`: pwiz has `mode=include|exclude` and the types ETD, CID, SA, HCD, BIRD, ECD, IRMPD, PD, PSD, PQD, SID, SORI. rs supports only 6 types (adds UVPD) and has no mode.
- `polarity`: rs adds `unknown`.
- `chargeState`: pwiz treats `0` as "no charge" and tests possible charges too. rs excludes spectra with a missing charge.
- rs-only filters with pwiz-like names: `precursorMz` (pwiz has `mzPrecursors <list> [mzTol=] [mode=]` and more), `isolationWindow` (pwiz has `isolationWindows <list> [mzTol=]`),
  `minPeakCount` (pwiz has `defaultArrayLength`).
- pwiz filters with no rs implementation (27 of 37): id, precursorRecalculation, mzRefiner, lockmassRefiner, precursorRefine,
  scanEvent, sortByScanTime, stripIT, metadataFixer, mzPrecursors, isolationWindows, isolationWidth, defaultArrayLength,
  zeroSamples, mzPresent, scanSumming, thermoScanFilter, mzShift, ETDFilter, demultiplex, chargeStatePredictor,
  turbocharger, collisionEnergy, analyzer, analyzerType, diaUmpire. `--chromatogramFilter` is also missing.

### pwiz options missing entirely (about 40)
`-e/--ext`, `--mzXML`, `--mz5`, `--mzMLb` plus chunk size and compression level, `--text`, `--cms1`, `--cms2`, `-v`,
`--mzTruncation`, `--intenTruncation`, `--mzDelta`, `--intenDelta`, `--mzLinear`, `--intenLinear`, `-i/--contactInfo`,
`--zstd`, `--mzShuffleZstd`, `--dictZstd`, all numpress options (`-n`), `--chromatogramFilter`, `--merge`, `--runIndexSet`,
`--simAsSpectra`, `--srmAsSpectra`, `--combineIonMobilitySpectra`, `--ddaProcessing`, `--ignoreCalibrationScans`,
`--acceptZeroLengthSpectra`, `--ignoreMissingZeroSamples`, `--ignoreUnknownInstrumentError`,
`--stripLocationFromSourceFiles`, `--stripVersionFromSoftware`, `--singleThreaded`, `--continueOnError`,
`--show-examples`, `--doc`.

### msconvert-rs-only extras
Subcommands `capabilities`, `doctor`, `inspect` and `validate`, plus the hidden `__worker`. Options:
`--recipe`, `--dry-run`, `--preflight-full`, `--report`, `--json`, `--progress-jsonl`, `--jobs`, `--fail-fast`, `--checkpoint`, `--resume`,
`--overwrite`, `--compression-level`, `--no-zlib`, `--stored-centroids`, `--allow-experimental`,
`--allow-approximate-calibration`, `--mobility-collapse`, `--bruker-frames`, `--require-retention-time`,
`--require-mobility`, `--require-field`, `--forbid-loss`, `--timeout-seconds`, `--max-memory-mb`, `--max-temp-bytes`,
`--max-decompressed-bytes`, `--max-peaks-per-spectrum`, the `--mzml` alias and `--output-dir`.

### Things that break exact-argv compatibility
1. **Subcommands share the positional namespace with filemasks.** An input file named `inspect`, `validate`,
   `doctor`, `capabilities` or `__worker` is hijacked. A drop-in binary must have no subcommands. Move the extras to a
   separate binary (`msconvert-rs`) or a namespaced flag.
2. clap cannot reproduce boost behaviour: implicit values (`--zlib=off`), prefix guessing, its error text, help layout,
   and exit code 1 (rs exits 2 on a syntax error).
3. Default-value differences (zlib, precision, overwrite, refusal policies) mean that the **same argv gives different
   output** even where the flags parse.
4. `-c` config pre-expansion runs before clap with its own key allowlist.

## 3. Coupling that blocks parallel agents

1. **`Options` (lib.rs)** is one struct with `deny_unknown_fields`, a `Default` impl and a `validate()` holding cross-field rules.
   Adding one flag means editing 6 places in 4 files: `Cli` in main.rs, the 40-term `ensure!` recipe-conflict check in main.rs, the
   `Options {…}` literal in main.rs, the `config.rs` allowlist, `Options` plus `Default` plus `validate` in lib.rs, and often
   `convert.rs` or `policy.rs`. Every CLI agent would conflict on these files.
2. **`enum Source` and `Reader::open`.** Every new reader edits the enum, the open chain and the `next_spectrum` match,
   and sometimes `writers::copy_chromatograms`, `preflight::input_kind` and `capabilities()`.
3. **`enum Filter`.** parse, validate, apply, requires_experimental and registry all live in one 841-line file.
   Each new filter touches 4 to 5 match arms in that file.
4. **`enum Format`.** Changing it touches lib.rs, writers.rs, convert.rs (output_path and warnings), main.rs (flag mapping), config.rs and policy.rs.
5. **`capabilities()`** is a hand-maintained JSON literal that every reader, filter and writer edit must update.
6. **`Diagnostic::from_warning`** classifies by string prefix. Rewording any warning anywhere silently changes report codes.
7. **convert.rs::convert_with_progress** is one ~300-line function holding the whole pipeline, policy and precursor-ref rewrite.

## 4. Reuse, rewrite and proposed layout

### Reuse (port behind new traits)
- Vendor reader glue: the Thermo mapping in `readers.rs::thermo_spectrum` and `validate_thermo_acquisition`, `thermo_events.rs`,
  `bruker_frames.rs`, `bruker_calibration.rs`, `agilent.rs` and the TDF precursor helpers. This is domain knowledge with tests. Convert it
  from mzdata types to the new model and **drop the refusal gates** (or move them to strict-mode opt-ins).
- `filters::IntegerSet` (this is pwiz `int_set`), `threshold_mask`, `float_range` and centroid.rs (as the default "local maxima" picker
  candidate, after a parity check).
- `mgf.rs` and `ms_text.rs` readers, and the text writers' logic (rework them for pwiz MGF and MS2 formatting).
- cli/worker.rs, checkpoint.rs and the report concepts. Keep them in an `msconvert-rs` extras binary, not in the drop-in path.
- validation.rs `xml_inventory` (offset and SHA-1 checks) belongs in the parity harness. Also keep scripts/semantic_compare.py, qualify_thermo.py,
  acceptance.py and corpus.py (checksum-pinned fixture fetch), plus the fuzz targets.
- vendor/timsrust-tdf and filemanager. Retire vendored mzdata. If mzML input parsing is wanted early, keep mzdata only as a
  temporary reader behind the `Reader` trait, converted into the new model.

### Rewrite
Data model, mzML writer (pwiz-exact), CLI parser, filter framework (decorators), config parsing, output naming, exit codes and CV tables
(generated from the psi-ms.obo version pwiz 3.0.26121 ships).

### Proposed workspace (one owner per crate; registries are one line per entry)

```
crates/
  cv/              generated CV term table + Unit; build-time codegen from pinned psi-ms.obo/unit.obo
  model/           pwiz msdata clone: MSData, Run, SpectrumList/ChromatogramList traits, Spectrum, ParamContainer
  numcodec/        zlib, zstd, numpress (linear/pic/slof), truncation, delta/linear prediction, base64
  io-mzml/         mzML reader + pwiz-exact writer (indented, attribute/element order, number formatting, index, SHA-1)
  io-mzxml/ io-mgf/ io-ms12/ (ms1,cms1,ms2,cms2)  io-text/  io-mzmlb/ io-mz5/   one crate per format family
  reader-thermo/ reader-bruker-tdf/ reader-bruker-baf?/ reader-agilent/ reader-waters/ reader-sciex?/ ...
  readers/         ReaderRegistry: ordered list of &dyn Reader, identify() dispatch (pwiz ReaderList order)
  filters-spectrum/   one module per filter, each a SpectrumListFactory; registry.rs is a flat slice
  filters-chrom/      same for --chromatogramFilter
  convert/         msconvert driver: open -> run selection -> filter chain -> writer; merge; output naming
  cli-msconvert/   bin `msconvert`: boost-compatible argv/config parser, help text verbatim, exit = failed count
  cli-extras/      bin `msconvert-rs`: worker isolation, reports, checkpoints, recipes, inspect/validate
  parity/          harness: run pwiz reference (Docker/Wine) or golden outputs, byte diff + normalized semantic diff
```

### Stable interfaces (sketch)

```rust
// model
pub struct MSData {
    pub id: String,
    pub cv_list: Vec<Cv>,
    pub file_description: FileDescription,
    pub param_groups: Vec<ParamGroup>,
    pub samples: Vec<Sample>,
    pub software: Vec<Software>,
    pub scan_settings: Vec<ScanSettings>,
    pub instrument_configurations: Vec<InstrumentConfiguration>,
    pub data_processing: Vec<Arc<DataProcessing>>,
    pub run: Run,
}
pub struct Run {
    pub id: String,
    pub default_instrument_configuration: Option<InstrumentConfigurationRef>,
    pub default_source_file: Option<SourceFileRef>,
    pub start_time_stamp: Option<String>,          // keep source string verbatim
    pub spectrum_list: Option<Box<dyn SpectrumList>>,
    pub chromatogram_list: Option<Box<dyn ChromatogramList>>,
    pub params: ParamContainer,
}
#[derive(Clone)]
pub struct CvParam { pub cv: CvId, pub value: String, pub unit: Option<CvId> } // value kept as text, pwiz-formatted on write
pub struct ParamContainer { pub refs: Vec<ParamGroupRef>, pub cv: Vec<CvParam>, pub user: Vec<UserParam> }

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DetailLevel { InstantMetadata, FastMetadata, FullMetadata, FullData }

pub struct SpectrumIdentity { pub index: usize, pub id: String, pub spot_id: Option<String>, pub source_file_position: Option<u64> }

pub trait SpectrumList: Send {
    fn len(&self) -> usize;
    fn identity(&self, index: usize) -> &SpectrumIdentity;
    fn find(&self, id: &str) -> Option<usize>;               // default: linear scan
    fn spectrum(&self, index: usize, detail: DetailLevel) -> Result<Arc<Spectrum>>;
    fn data_processing(&self) -> Option<Arc<DataProcessing>>;
}
pub trait ChromatogramList: Send { /* same shape */ }

pub struct Spectrum {
    pub identity: SpectrumIdentity,
    pub default_array_length: usize,
    pub data_processing: Option<Arc<DataProcessing>>,
    pub source_file: Option<SourceFileRef>,
    pub params: ParamContainer,                 // ms level, polarity, TIC, BPI ... as CvParams (pwiz style)
    pub scan_list: ScanList,
    pub precursors: Vec<Precursor>,             // f64 everywhere, isolation window as ParamContainer
    pub products: Vec<Product>,
    pub binary_data_arrays: Vec<BinaryDataArray>,
}
pub struct BinaryDataArray { pub params: ParamContainer, pub data: ArrayData /* F64(Vec<f64>) | I64 | Str */ }

// readers
pub struct ReaderConfig {
    pub sim_as_spectra: bool, pub srm_as_spectra: bool, pub combine_ion_mobility_spectra: bool,
    pub dda_processing: bool, pub ignore_calibration_scans: bool, pub accept_zero_length_spectra: bool,
    pub ignore_missing_zero_samples: bool, pub ignore_unknown_instrument_error: bool,
    pub run_indexes: Option<IntSet>, pub prefer_only_ms_level: u32, pub global_charge_state_override: bool,
}
pub trait Reader: Send + Sync {
    fn type_name(&self) -> &'static str;                          // pwiz name, e.g. "Thermo RAW"
    fn identify(&self, path: &Path, head: &[u8]) -> Option<&'static str>; // returns file-format CV name or None
    fn read(&self, path: &Path, head: &[u8], cfg: &ReaderConfig) -> Result<Vec<MSData>>; // multi-run
    fn read_ids(&self, path: &Path) -> Result<Vec<String>> { Ok(vec![]) }
}

// filters
pub struct FilterContext<'a> { pub msd: &'a MSData, pub source_path: &'a Path }
pub trait SpectrumFilterFactory: Send + Sync {
    fn name(&self) -> &'static str;                 // "threshold"
    fn usage(&self) -> &'static str;                // verbatim pwiz help paragraph
    fn wrap(&self, inner: Box<dyn SpectrumList>, args: &str, ctx: &FilterContext)
        -> Result<Box<dyn SpectrumList>>;           // decorator, pwiz SpectrumListWrapper semantics
}
pub static SPECTRUM_FILTERS: &[&dyn SpectrumFilterFactory] = &[ &index::F, &id::F, &ms_level::F, /* one line each */ ];

// writers
pub struct WriteConfig {
    pub format: OutputFormat, pub precision_mz: Precision, pub precision_inten: Precision,
    pub compression: Compression /* None|Zlib|Zstd{..} */, pub numpress: NumpressConfig,
    pub truncation: TruncationConfig, pub indexed: bool, pub gzip: bool,
    pub strip_location: bool, pub strip_version: bool, pub use_worker_threads: bool,
}
pub trait Writer: Send + Sync {
    fn format(&self) -> OutputFormat;
    fn extension(&self, cfg: &WriteConfig) -> &'static str;
    fn write(&self, msd: &MSData, out: &mut dyn std::io::Write, cfg: &WriteConfig,
             progress: &mut dyn FnMut(usize, usize)) -> Result<()>;
}

// cli-msconvert
pub fn parse_argv(argv: &[OsString]) -> Result<Config, UsageError>;  // boost-compatible incl. -c merge + prefix guessing
pub fn run(cfg: &Config) -> i32;                                      // returns failed-file count
```

Ownership rules for agents: one crate per agent family. Shared files are limited to
`readers/src/registry.rs`, `filters-spectrum/src/registry.rs` and `cli-msconvert/src/options.rs`
(one table row per option, generated help). Model and numcodec are frozen early and changed only by a single model owner.

## 5. Test inventory

| Location | #[test] | Fixture-gated |
| --- | --- | --- |
| core/src unit tests (filters 9, centroid 6, bruker_calibration 4, others 2 each) | 36 | no |
| core/tests: correctness 12, open_formats 8, expanded_instruments 5, agilent_targeted 2, calibration 2, instruments 2, policy_roundtrip 2, thermo_qualification 2, compression/digest/native_reader/precursor_units 1 each | 40 | expanded_instruments, calibration, instruments and thermo_qualification are env-var gated (`MSCONVERT_*_FIXTURE(S)`), so they skip silently without fixtures |
| cli/tests: cli 15, operations 11, worker_operations 7, preflight 6, resume_policy 6, preflight_special_files 2 | 47 | mostly synthetic. Some need instrument fixtures |
| fuzz/fuzz_targets: filters, open_formats | 2 targets | no |
| scripts/*.py (14) | acceptance, semantic_compare, qualify_thermo, Agilent/Bruker/DIA/biological/Sage search acceptance | all need private fixtures and a pwiz reference |

The only committed fixture is `tests/fixtures/two.mgf`. Corpus manifests (`tests/corpus/*.json`) pin checksums for
external data. ACCEPTANCE.md last reports 71 passing tests (Sept 25); the count is now about 123.

Gaps for the clone:
- No pwiz-golden comparison in `cargo test`. No byte or normalized-diff harness against pwiz output for any input.
- No CLI argv-compatibility tests against pwiz (option parsing, help text, exit codes, config files).
- No filter-parity tests against pwiz (threshold, titleMaker and peakPicking semantics differ today).
- Only Thermo (2 files), Bruker DDA/DIA (1 each), Agilent MRM (1) and Waters (blocked) have real-data checks.
- No mzXML, mz5, mzMLb, numpress or zstd tests, because those features do not exist.
- No SIM/SRM-as-spectra, multi-run or merge tests.
- No Windows or macOS runs. Gated tests pass vacuously in CI.

## Top risks
1. **Byte-compat definition.** pwiz output embeds its version, build-specific software ids and run timestamps.
   Agree on "byte-identical after normalizing these N fields" before agents start, or the parity harness thrashes.
2. **Vendor reader fidelity is the real long pole.** Thermo, Bruker and Agilent readers are third-party crates with narrow
   qualification. pwiz uses the vendor DLLs (centroiding, ddaProcessing, combineIonMobilitySpectra, lockmass,
   SIM/SRM chromatograms). `peakPicking vendor` cannot be byte-matched without reimplementing vendor algorithms.
3. **Reference oracle availability.** pwiz msconvert with vendor DLLs runs on Windows, or in Docker/Wine. Parity CI needs a
   pinned 3.0.26121 container and a private corpus. Both are gating infrastructure for every agent.
4. **Model freeze timing.** If the model crate is not stable before reader, filter and writer agents fan out, every model
   change becomes a cross-crate merge storm. That is the same coupling problem the current enums have, moved one level up.
5. **Policy reversal.** This repo's safety gates (refuse unqualified modes) are the opposite of pwiz behaviour. A clone that
   silently converts unqualified Thermo or Bruker modes will produce scientifically wrong data unless the readers are correct.
   Keep a `--strict` extra in the msconvert-rs binary.
