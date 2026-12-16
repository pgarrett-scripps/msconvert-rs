# MSConvert RS

A native Rust command-line mass spectrometry converter and reusable library. Inputs are read-only. The implementation writes mzML, MGF, MS1 and MS2, with explicit representation policies and JSON conversion reports.

**Status: local alpha.** See the latest [calibration, recovery and biological validation delivery](docs/FIVE-AREA-DELIVERY-2026-09-25.md). The CLI now includes parallel isolated conversion, typed recipes, resource controls, selection and peak filters, experimental native centroiding, and an explicit Spectarr backend. Two Thermo fixtures pass exact nonzero profile comparisons. Bruker frame export preserves raw ion coordinates and counts but remains experimental. This is not a complete MSConvert replacement.

## Build and run

Build with the installed stable Rust toolchain. The current local qualification uses Rust 1.97.1 on Linux x86-64. The native reader integration requires Rust 1.97 or newer. Windows and macOS execution remain unqualified.

```sh
cargo build --release --locked
./target/release/msconvert-rs --help
./target/release/msconvert-rs capabilities --json
./target/release/msconvert-rs doctor --json
```

The shell examples use the Unix executable path. On Windows, use `.\target\release\msconvert-rs.exe`. Each conversion example assumes its output does not already exist.

No .NET runtime, Thermo vendor DLL, Bruker SDK or Docker daemon is required. Building initially needs Cargo registry access. Conversion runs offline.

```sh
# Preserve stored profile samples when available
./target/release/msconvert-rs sample.raw --mzML -o output --report conversion.json

# Export the instrument's stored centroid list, without running peak picking
./target/release/msconvert-rs sample.raw --mgf --stored-centroids -o output
./target/release/msconvert-rs sample.raw --ms2 --stored-centroids -o output

# Ordered filters. Retention-time bounds are in seconds
./target/release/msconvert-rs input.mzML --filter "msLevel 2" --filter "scanTime 60 600" -o filtered

# Explicitly opt into experimental precursor-associated Bruker MS2 export
./target/release/msconvert-rs sample.d --allow-experimental --allow-approximate-calibration --mobility-collapse -o output

./target/release/msconvert-rs inspect sample.raw --json
./target/release/msconvert-rs validate output/sample.mzML --json
```

## Input coverage

| Input | Reader | Current policy |
| --- | --- | --- |
| Thermo RAW | sage-plus-raw 0.2.0 (crates.io) | Limited fixture coverage. Reject inconsistent scan metadata, SRM/flat peaks, SPS/MSX, nondependent MS2 outside the strictly validated fixed-isolation v66 layout, MS3+ and acquisitions whose original parent identities are absent |
| mzML, mzML.gz | mzdata 0.67.1 with local writer corrections | Preserve decoded arrays and supported metadata. Preserve original chromatograms on unfiltered mzML conversion |
| MS1/MS2, including gzip | Project-owned f64 reader | MS2 charge hypotheses and original masses preserved. Reduced metadata semantics are documented |
| Agilent MassHunter QQQ MRM directory | OpenARaw 0.1.7 | Experimental stride-196 DynamicMRM export. Exact peaks, Q1, polarity, collision energy and 30 reconstructed traces checked on one acquisition. Nominal Q3 targets and unknown numeric isolation widths are reported explicitly |
| Waters MassLynx directory | OpenWRaw 1.2.9 | Blocked. Independent reference comparisons found incorrect peak decoding. Experimental consent cannot enable conversion |
| MGF, MGF.gz | Project-owned f64 reader | One precursor and at most one charge per spectrum. Reject global parameters, repeated fields and peak annotations |
| Bruker TDF DDA/DIA-PASEF directory | sage-plus-tdf 0.2.4 (crates.io) frames and metadata, vendored timsrust-tdf 0.6.6 processing | Experimental precursor-associated MS2 with `--mobility-collapse`, or MS1 and mobility-preserving frame segments with `--bruker-frames`. Both require `--allow-experimental`. Collapsed output and unsupported calibration models additionally require `--allow-approximate-calibration`. DIA requires frame-mode mzML with recorded nonoverlapping windows |

Thermo profile output contains stored samples. It does not reconstruct zero padding between signal chunks. The small reference fixture has identical nonzero m/z and intensity values, but different total point counts. This can affect downstream centroiding. `--stored-centroids` selects stored centroid arrays explicitly and is not equivalent to ProteoWizard vendor peak picking.

Thermo method text, audit logs, extra controllers and non-MS chromatograms are omitted. Instrument components that the adapter cannot map are marked unknown. Some metadata fields, including isolation bounds and injection time, use the upstream model's f32 representation. This is not a complete archival RAW export.

Bruker has two explicit representations. Collapsed export produces 2,519 precursor-associated MS2 spectra in the local fixture. Frame export retains MS1 and splits MS2 at quadrupole boundaries, including unassigned gaps. All 26,086,520 raw ions are conserved with aligned mobility, TOF index and scan index arrays. Supported source-coefficient frame calibration now matches an independent DIA reference. Unsupported models require separate approximation consent. See [current calibration evidence](docs/CALIBRATION-2026-09-25.md).

## Output and compatibility

| Option | Behavior |
| --- | --- |
| `--mzML` | Default. Indexed mzML with zlib arrays. No deliberate peak precision reduction |
| `--mgf`, `--ms2` | MS2 centroid spectra only. MS2 preserves multiple charge hypotheses. MGF rejects ambiguity |
| `--ms1` | MS1 spectra only, preserving stated or unknown representation |
| `--compression-level 0..9` | Explicit lossless zlib/gzip effort, default 6 |
| `--no-zlib`, `--zlib`, `--noindex` | mzML array compression and indexing options |
| `--gzip` | Compress the complete output. mzML offsets apply to the decompressed byte stream |
| `--filter "msLevel 1-2"` | Inclusive MS-level selection. Open upper ranges such as `2-` are supported |
| `--filter "scanTime 60 600"` | Inclusive retention-time selection in seconds |
| `--filter "mzWindow 100 1500"` | Inclusive m/z selection |
| `--filter "threshold absolute 10"` | Absolute intensity cutoff |
| `--overwrite` | Explicit output replacement. Inputs and report files cannot be overwritten |
| `--timeout-seconds 60` | Per-acquisition worker deadline. Default 0 disables the deadline |
| `--report report.json`, `--json` | Versioned batch report with hashes, counts, policies, warnings and failures |

MGF and MS2 omit acquisition metadata, chromatograms, activation, isolation windows, mobility arrays, source scan numbering and most arbitrary annotations. Native IDs remain in MGF TITLE or MS2 NativeID. Retention times are MGF seconds and MS2 minutes. Unknown charge stays unknown. MS2 known charge uses positive-ion MH+ convention. Negative-charge MS2 export is rejected.

Peak filtering regenerates TIC/BPC and omits original chromatograms. Extra per-peak arrays are rejected by peak filters until their aligned filtering is implemented. Experimental `native-local-max-v1` centroiding requires explicit opt-in. Numpress, mscli presets, mzXML, recursive discovery, vendor output and a GUI are not implemented. Unknown filters fail. Familiar command shape does not imply complete ProteoWizard option compatibility.

## Recipes, filters and automation

```sh
# File-list paths are relative to the list. Config paths are relative to the config
./target/release/msconvert-rs -f acquisitions.txt -c conversion.cfg --jobs 2 --json
./target/release/msconvert-rs input.mzML --outfile selected.mzML --filter "msLevel 2" --dry-run --json
./target/release/msconvert-rs --recipe recipe.json --progress-jsonl --report report.json
./target/release/msconvert-rs --help-filter all

# Preserve mobility and require measured retention times
./target/release/msconvert-rs sample.d --allow-experimental --bruker-frames --require-mobility --require-retention-time

# Explicit experimental processing, distinct from stored or vendor centroids
./target/release/msconvert-rs input.mzML --allow-experimental --filter "peakPicking native-local-max" --mzML
```

`--dry-run` returns a reusable `recipe` object, planned outputs and file-specific capability/loss reports without creating the output directory. It examines up to 32 spectra. Add `--preflight-full` to inspect every spectrum. See [preflight coverage](docs/PREFLIGHT.md). Save that object as the file consumed by `--recipe`. JSON recipes have a versioned schema and reject conflicting CLI conversion options. Legacy configuration uses a strict `key=value` allowlist.

Selection includes MS level, time, index, native scan number, polarity, charge, activation, precursor m/z, isolation window and minimum peak count. Peak processing includes m/z windows and absolute, count, relative and TIC thresholds. `titleMaker` preserves explicit identity tokens. Filters run in command order. See [processing policies](docs/PROCESSING.md) and `--help-filter` for exact grammar.

The new default zlib effort is level 6, replacing the previous upstream implicit level 9. Decoded values remain exact. Use `--compression-level 9` for the previous effort level or `--compression-level 1` for a faster, somewhat larger output. Benchmark evidence is recorded in [the expansion report](docs/EXPANSION-2026-09-25.md).

Use `--32`, `--64`, `--mz32`, `--mz64`, `--inten32` or `--inten64` for explicit mzML binary precision. Precision reduction is reported and out-of-range values fail. Preservation requirements reject missing source metadata and incompatible output policies.

Resource flags are `--timeout-seconds`, `--max-memory-mb`, `--max-temp-bytes`, `--max-decompressed-bytes` and `--max-peaks-per-spectrum`. Structured JSONL progress goes to stderr. Batch reports retain input ordering and account for inputs not started after fail-fast or cancellation. Inspect and validate use the same worker isolation.

## Checkpoint recovery and loss policies

Use `--checkpoint batch.json` to persist per-acquisition progress and add `--resume` to verify and reuse completed outputs. Use repeated `--require-field` and `--forbid-loss` flags to turn supported preservation requirements into publication gates. Spectarr supports the same typed policy object. See [complete contracts and examples](docs/RECOVERY-AND-POLICIES.md).

## Reliability contract

Conversions run in isolated child processes, sequentially by default or with bounded `--jobs`. Each child validates and counts a full acquisition before writing a second streaming pass. Spectrum IDs and reader metadata indexes scale with acquisition size. Peak payloads are not accumulated across the whole run. Gzip input is spooled to a temporary seekable file.

The parent publishes only a successful, finalized output from its temporary staging directory. File outputs use SHA-256. Directory inputs use a deterministic manifest digest of sorted relative paths, lengths and member hashes. Inputs are hashed before and after conversion. This detects ordinary concurrent changes but is not an operating-system snapshot or file lock.

Ctrl+C and per-acquisition timeouts stop active worker process groups and remove staging directories. A hard kill of the parent or machine shutdown can leave a hidden `.msconvert-rs-*` directory for manual cleanup. Optional limits bound worker memory, decompressed input bytes and peaks per spectrum. Temporary storage is monitored and can briefly exceed its configured threshold between checks. These limits default to disabled. Peak limits are checked after upstream decoding, so use a memory limit to bound allocation. Linux uses address-space limits and Windows uses process commit limits. Other platforms reject a requested memory limit. No CPU-time quota is enforced. Process isolation contains parser failures but is not a security sandbox.

Exit codes: 0 success, 1 conversion or preflight failure, 2 command-line syntax error, 3 partial batch success, 130 cancellation. Human diagnostics go to stderr. `--json` conversion reports go to stdout. `inspect` reads metadata only and does not prove that every spectrum is decodable. `validate` decodes peak arrays and checks structure, counts and finite values. It is not full PSI semantic validation. MS1 and MS2 are conversion inputs and outputs, with documented [text metadata policies](docs/OPEN-FORMATS.md).

## Tests and local qualification

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

The optional `scripts/acceptance.py` uses Python and lxml to independently check the mzML schema, byte offsets, SHA-1 checksum, precursor references and decoded arrays. It also compares nonzero Thermo profile samples with a pinned ProteoWizard reference and tests real-acquisition timeouts and cancellation. Supply your own authorized fixtures and schema. Nothing is downloaded or modified.

```sh
python3 scripts/acceptance.py \
  --fixtures /path/to/fixture-directory \
  --schema /path/to/mzML1.1.0.xsd \
  --profile-reference /path/to/angiotensin-reference.mzML.gz \
  --out /path/to/new-qualification-directory
```

The expected private fixture names are `angiotensin.raw`, `large-vendor.raw` and `example-dda.d`. See [local evidence](docs/ACCEPTANCE.md), [the remaining plan](PLAN.md) and [the mzdata patch rationale](vendor/PATCHES.md).

The remaining gates include broader real instrument fixtures, Bruker calibration and Waters decoding, broader DIA and RAW-mode coverage, centroiding qualification across real datasets, Windows/macOS execution and distribution licensing. Spectarr supports the native converter as an explicit backend. Its existing converter remains the default. See [expansion status](docs/EXPANSION-2026-09-25.md).

## Licensing

Project code is Apache-2.0. Dependencies retain their own licenses. The vendored mzdata source retains its upstream license and attribution. Dependency licensing needs a distribution audit before public binary packaging.

### Agilent MRM input

Experimental Agilent QQQ DynamicMRM records with stored peak format 3 and scan stride 196 can be exported to mzML using `--allow-experimental`. The acquisition method supplies Q1/Q3 targets, polarity and collision energy, checked against binary scan metadata. One public acquisition matches the vendor reference for all 10,896 spectral peak pairs and every intensity/time point across 30 reconstructed transition chromatograms. Method nominal Q3 targets differ from vendor calibrated targets by up to 0.004 m/z. Numeric isolation widths and non-MS chromatograms remain unavailable. Missing or contradictory methods, triggered MRM, QTOF and profile decoding are rejected. See [Agilent qualification](docs/AGILENT-QUALIFICATION.md).
