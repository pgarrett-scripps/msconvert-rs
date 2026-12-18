# Legacy crate retirement (work unit S6-retire)

**Outcome: retired per Ty 2026-12-16, one binary.** The drop-in `msconvert` (package `msconvert`, crates/app on the new crates) is the only product. The prototype CLI `msconvert-rs` and everything only it used were deleted on branch `clone/retire-legacy`, with no shims or aliases:

- `crates/core` (package `msconvert-rs-core`, library) and `crates/cli` (package and binary `msconvert-rs`, plus hidden `__worker` mode)
- `vendor/timsrust-tdf`, `vendor/filemanager`, `vendor/mzdata` and their `[patch.crates-io]` entries, plus vendor/PATCHES.md
- legacy-only scripts and fixtures: `scripts/acceptance.py`, `scripts/benchmark.py`, `scripts/review_probes.py`, `scripts/search_acceptance.py`, `tests/corpus/benchmark-*.json`, `tests/fixtures/two.mgf`

`fuzz/` was ported to the new crates (msc-filters filter strings, msc-mzml and msc-mgf readers). Decision D3 in docs/CLONE-PLAN.md now reads: single binary `msconvert`; msconvert-rs CLI retired 2026-12-16.

Sections 1 to 6 below are the pre-retirement analysis (at `679cea5`), kept as the record of what the legacy binary did. Paths in them no longer exist.

## Dropped legacy features: candidates for future msconvert extensions

Re-added to `msconvert` only if needed. Section 1 has the full legacy behaviour of each.

1. Isolated per-acquisition workers (`--jobs`, `--fail-fast`, `--timeout-seconds`, memory and temp-space limits).
2. Reports (`--report`, `--json`, `--progress-jsonl`, `capabilities`, `doctor`, `inspect`, `validate`, `--dry-run`/`--preflight-full`, recipes).
3. Checkpoints (`--checkpoint`, `--resume`).
4. `--strict` and the loss policies (`--require-field`, `--forbid-loss`, `--require-retention-time`, `--require-mobility`).
5. `--compression-level 0..9`.
6. Thermo `--stored-centroids` (stored centroid arrays via sage-plus-raw).
7. Agilent DynamicMRM (OpenARaw 0.1.7).
8. Bruker `--mobility-collapse` and `--bruker-frames` (timsrust 0.6.6 processing).
9. Aliases `--output-dir`, `--mzml`, `--no-zlib`, and the legacy filter grammar (seconds, fractional thresholds, `peakPicking native-local-max`).

## Advisories after retirement

Every RUSTSEC advisory in section 4 reached the workspace only through `msconvert-rs-core → timsrust 0.6.6` and `vendor/filemanager`. `cargo audit` on `clone/retire-legacy` (advisory DB of 2026-12-16): **0 vulnerabilities**. rusqlite/libsqlite3-sys (RUSTSEC-2026-0459), url (RUSTSEC-2026-0592), arrow-data and parquet (RUSTSEC-2026-0442, -0595) and humantime are gone from Cargo.lock. Remaining warnings: chrono unmaintained (RUSTSEC-2026-0543, via msc-ms12 and sage-plus-tdf's turso_core) and five yanked crates (pin-project-lite 0.2.17, serde/serde_core/serde_derive 1.0.229, yoke-derive 0.8.3), so the CI `cargo audit --deny warnings` job still fails on warnings until those are bumped.

## Pre-retirement analysis (679cea5)

Scope checked on `clone/integration` at `679cea5`:

- `crates/core` (package `msconvert-rs-core`, library)
- `crates/cli` (package and binary `msconvert-rs`, plus hidden `__worker` mode)
- `vendor/timsrust-tdf`, `vendor/filemanager`, `vendor/mzdata` (patched crates.io sources used only by the legacy stack)
- `fuzz/` (fuzz targets for `msconvert-rs-core`)

Decision D3 as it stood then: the drop-in binary is `msconvert`; the extras binary `msconvert-rs` keeps reports, workers and `--strict`. The constraint for this unit at the time: no `msconvert-rs` flag may be removed or renamed, and its outputs must not silently change. The user lifted it on 2026-12-16.

## 1. Inventory of the `msconvert-rs` command line

Source: `crates/cli/src/main.rs` (clap), `crates/cli/src/config.rs` (`-c` key=value), `crates/core/src/filters.rs` (filter grammar), README.

Classes:

- **Name match**: an msconvert option of the same name exists in the new stack, but behaviour differs (details in the Notes column). None is identical.
- **Extra**: msconvert-rs only. Keep (D3).
- **Legacy-only**: depends on code that exists only in the legacy crates (mzdata model and writers, timsrust processing, OpenARaw, OpenWRaw, legacy filter grammar).

### Inputs, outputs, formats

| Flag | Legacy behaviour | Class | Notes vs `msconvert` |
| --- | --- | --- | --- |
| `INPUT...` | Files or directories, converted in isolated workers | Name match | msconvert treats inputs as pwiz path masks and converts in-process |
| `-f`, `--filelist FILE` | Paths relative to the list file | Name match | msconvert follows pwiz filelist semantics |
| `-c`, `--config FILE` | Strict key=value allowlist, paths relative to the config; conflicts with `--recipe` | Name match | msconvert config is the boost program_options format with all options |
| `-o`, `--outdir` (alias `--output-dir`), default `.` | Staging dir, publish on success | Name match | `--output-dir` alias is legacy-only |
| `--outfile NAME` | Single-acquisition output name | Name match | |
| `--mzML` (alias `--mzml`), default | Indexed mzML through patched mzdata writer, compact XML, zlib level 6, 64-bit arrays kept, generated TIC/BPC | Name match | msconvert writes pwiz-style mzML (32-bit intensity, no generated chromatograms for peak-list input); `--mzml` alias is legacy-only |
| `--mgf` | MS2 centroid only, rejects ambiguity | Name match | Different TITLE/SCANS/field order and precision (section 3) |
| `--ms2` | MS2 centroid only, MH+ charge, rejects negative charge | Name match | msconvert writes H header lines, index nativeIDs, 4-decimal values |
| `--ms1` | MS1 only; fails with "No spectra selected" when none | Name match | msconvert writes an empty/headers-only file and exits 0 |
| `-z`, `--zlib` / `--no-zlib` | zlib on unless `--no-zlib` | Name match / Extra | `--no-zlib` is legacy-only; msconvert `--zlib` takes an optional boolean value |
| `--compression-level 0..9` | zlib and gzip effort, default 6 | Extra | |
| `-g`, `--gzip` | Gzip the whole output | Name match | |
| `--noindex` | Plain mzML | Name match | |
| `--32` `--64` `--mz32` `--mz64` `--inten32` `--inten64` | Explicit precision, reduction reported, out-of-range fails; default keeps source precision | Name match | msconvert default is mz 64 / intensity 32 |
| `--overwrite` | Required to replace outputs | Extra | msconvert has no such flag |

### Vendor and representation

| Flag | Legacy behaviour | Class |
| --- | --- | --- |
| `--stored-centroids` | Thermo stored centroid arrays (sage-plus-raw 0.2.0) | Legacy-only |
| `--allow-experimental` | Gates Bruker, Agilent DynamicMRM (OpenARaw 0.1.7), native-local-max centroiding | Legacy-only |
| `--allow-approximate-calibration` | Requires `--allow-experimental`; approximate Bruker calibration | Legacy-only |
| `--mobility-collapse` | Bruker precursor-associated MS2 via timsrust 0.6.6 processing | Legacy-only |
| `--bruker-frames` | Bruker MS1 + quadrupole-segmented MS2 with per-peak mobility, TOF and scan index arrays (timsrust converters) | Legacy-only |
| `--require-retention-time`, `--require-mobility` | Preservation gates | Extra |
| `--forbid-loss NAME` (repeat), `--require-field NAME` (repeat) | Loss policy (core `policy.rs`) | Extra |

### Filters (`--filter`, repeatable, legacy grammar in core `filters.rs`)

| Filter | Legacy semantics | Class |
| --- | --- | --- |
| `msLevel`, `index`, `scanNumber`, `chargeState` | Integer sets; `scanNumber` needs a `scan=` token; missing charge excluded | Name match, semantics differ |
| `scanTime [a,b]` | Seconds; missing time is an error | Name match, error policy differs |
| `mzWindow`, `precursorMz`, `isolationWindow` | Inclusive ranges | Name match |
| `polarity`, `activation`, `minPeakCount` | Explicit CV only | Name match / Legacy-only (`minPeakCount`) |
| `threshold absolute|count|count-after-ties|bpi-relative|tic-relative|tic-cutoff` | Relative values are fractions in [0,1] | Name match, grammar differs |
| `titleMaker` | Tokens NativeID, Index, ScanNumber, ChargeState, PrecursorMZ | Name match |
| `peakPicking native-local-max [MIN]` | Experimental 3-point log-parabola centroider | Legacy-only (algorithm not in new stack) |
| `--help-filter NAME|all` | JSON filter registry | Extra (msconvert `--help-filter` prints pwiz text) |

### Batch, automation, resources

| Flag or subcommand | Legacy behaviour | Class |
| --- | --- | --- |
| `--recipe FILE` | Versioned JSON recipe, rejects conflicting CLI options | Extra |
| `--dry-run`, `--preflight-full` | Capability/loss report and reusable recipe, no outputs | Extra |
| `--report FILE`, `--json` | Versioned batch report on file/stdout | Extra |
| `--jobs 1..64`, `--fail-fast` | Parallel isolated workers | Extra |
| `--progress-jsonl` | JSONL progress on stderr | Extra |
| `--checkpoint FILE`, `--resume` | Durable batch manifest, verified reuse | Extra |
| `--timeout-seconds`, `--max-memory-mb`, `--max-temp-bytes`, `--max-decompressed-bytes`, `--max-peaks-per-spectrum` | Worker limits | Extra |
| `capabilities [--json]` | Core capability JSON | Extra |
| `doctor [--json]` | Environment JSON | Extra |
| `inspect INPUT [--json --allow-experimental --allow-approximate-calibration --mobility-collapse --bruker-frames + limits]` | Metadata-only probe through legacy readers | Extra, reader-dependent |
| `validate INPUT [--json + limits]` | Decodes and checks mzML/MGF/MS1/MS2 through legacy readers | Extra, reader-dependent |
| `__worker` (hidden) | Child-process entry | Internal |
| Exit codes 0/1/2/3/130 | Documented in README | Extra |

`-c` config keys accepted: `filter input filelist forbid-loss require-field outfile compression-level outdir` plus booleans `mzML mgf ms2 ms1 32 64 mz32 mz64 inten32 inten64 gzip noindex overwrite stored-centroids allow-experimental allow-approximate-calibration mobility-collapse bruker-frames require-retention-time require-mobility zlib`.

## 2. Classification summary

- **Identical to an msconvert flag (could be served by the new stack unchanged): none.** Every name match differs in defaults, output layout, nativeIDs, precision or error policy.
- **Extras (keep):** reports, workers, limits, checkpoint/resume, recipe, dry-run, loss policy, capabilities, doctor, inspect, validate, compression level, overwrite.
- **Legacy-only:** Bruker `--mobility-collapse`/`--bruker-frames` (timsrust processing), `--stored-centroids`, Agilent DynamicMRM via OpenARaw, `peakPicking native-local-max`, the legacy filter grammar and the mzdata-based writers.

## 3. Old versus new output on the repository fixtures

Both binaries were built from `679cea5` and run on `tests/fixtures/two.mgf` and `crates/cli/tests/fixtures/negative-chromatogram.mzML` with the same flags (`msconvert-rs IN FLAGS -o old/`, `msconvert IN FLAGS -o new/`).

| Input | Flags | Legacy | New | Result |
| --- | --- | --- | --- | --- |
| two.mgf | `--mzML` | exit 0, 8,921 B | exit 0, 8,662 B | differ: nativeIDs `sample scan 1` vs `index=0`, software/processing metadata, intensity 64-bit vs 32-bit, legacy TIC/BPC chromatograms vs none |
| two.mgf | `--mzML --64` | exit 0, 8,917 B | exit 0, 8,666 B | differ (as above) |
| two.mgf | `--mgf` | exit 0, 218 B | exit 0, 208 B | differ: legacy adds SCANS, tab separators, full input precision (`100.123456789`); new writes `100.1234568 200.0` |
| two.mgf | `--ms2` | exit 0, 257 B | exit 0, 317 B | differ: new adds H header lines, `S 0 0 0`, nativeID `index=0`, 4-decimal values, BPI/TIC lines |
| two.mgf | `--ms1` | exit 1 "No spectra selected" | exit 0, header-only file | behaviour differs |
| negative-chromatogram.mzML | `--mzML`, `--mzML --64` | exit 1 "Invalid chromatogram arrays" | exit 0 | legacy fails closed, new converts |
| negative-chromatogram.mzML | `--mgf` | exit 0, 73 B | exit 0, 69 B | differ |
| negative-chromatogram.mzML | `--ms2` | exit 0, 87 B | exit 0, 179 B | differ |
| negative-chromatogram.mzML | `--ms1` | exit 1 | exit 0 | behaviour differs |

`msc-msdiff old/two.mzML new/two.mzML` reports differences in source files, software, instrument configuration, data processing and every spectrum's nativeID and params.

The legacy integration tests (`crates/cli/tests/*.rs`, `crates/core/tests/*.rs`) assert these legacy outputs, for example exact MGF precision, fail-closed chromatogram validation and empty-selection failure. Running them against the new stack would fail by design; they are kept and pass against the legacy code.

## 4. Dependencies and `cargo audit`

`cargo audit` (advisory DB as of 2026-12-16) on `679cea5`: **2 vulnerabilities, 9 warnings.**

| Advisory | Crate | Path into the workspace |
| --- | --- | --- |
| RUSTSEC-2026-0459 (vulnerability) | libsqlite3-sys 0.33.0 | rusqlite 0.35.0 ← vendor/filemanager ← timsrust-core ← timsrust 0.6.6 ← msconvert-rs-core; also core dev-dependency `rusqlite = "=0.35.0"` |
| RUSTSEC-2026-0592 (vulnerability) | url 2.5.8 | vendor/filemanager (feature `cloud`) |
| RUSTSEC-2026-0442, -0595 | arrow-data 59.3, parquet 59.2 | vendor/filemanager (feature `parquet`) |
| RUSTSEC-2026-0543, -0542 (unmaintained) | chrono, humantime | arrow / object_store ← vendor/filemanager |

Every one of these reaches the workspace only through `msconvert-rs-core → timsrust 0.6.6`. The new stack (`msconvert`, reader-bruker on sage-plus-tdf) does not depend on any of them. `yoke-derive` (warning) is shared with the new stack and is not affected by retirement.

**Why vendor/timsrust-tdf and vendor/filemanager cannot go yet.** The legacy Bruker paths (`--mobility-collapse`, `--bruker-frames`, `inspect` on `.d`) use timsrust 0.6.6 for DDA/DIA spectrum processing, smoothing, centroiding, window splitting and the m/z and mobility converters. vendor/timsrust-tdf is only the I/O adapter onto sage-plus-tdf; the processing comes from timsrust itself, and timsrust-core enables filemanager with default features (`json parquet sql cloud`). timsrust-minitdf and timsrust-parquet-spectra call filemanager's parquet reader at compile time, so the features cannot be trimmed without forking timsrust. Removing timsrust means removing or replacing those two Bruker representations, which changes output.

## 5. What was migrated, removed and kept

- **Migrated:** nothing. No `msconvert-rs` flag can be served by the new stack without changing its output (section 3).
- **Removed:** nothing.
- **Kept, and why:**
  - `crates/core`, `crates/cli`: they implement every `msconvert-rs` flag in section 1. CI (`.github/workflows/ci.yml`) builds `-p msconvert-rs` and runs `capabilities --json`. Spectarr uses the native converter as a backend (README).
  - `vendor/timsrust-tdf`, `vendor/filemanager`: required by the legacy Bruker paths (section 4).
  - `vendor/mzdata`: the legacy data model and mzML/MGF writers with the local corrections in vendor/PATCHES.md.
  - `fuzz/`: fuzzes the legacy filter parser and open-format readers.

## 6. Questions for the user (answered 2026-12-16: retire everything, one binary)

1. **Bruker legacy representations.** Retire `--mobility-collapse` and `--bruker-frames` (timsrust processing) in favour of `msconvert`'s reader-bruker output? This removes vendor/timsrust-tdf, vendor/filemanager, rusqlite 0.35, and both RUSTSEC vulnerabilities plus the arrow/parquet advisories. The flags would have to fail with a pointer to `msconvert`, or map to a different representation; both change behaviour.
2. **Output engine for `msconvert-rs`.** Should `msconvert-rs` conversions switch to the new writers (pwiz-style mzML, MGF, MS1, MS2) while keeping its worker, report, policy and checkpoint layer? Visible changes: nativeIDs for peak-list inputs, MGF/MS2 layout and precision, intensity precision default, generated chromatograms, and inputs the legacy stack rejects (negative chromatogram arrays, empty MS1 selection) would convert.
3. **Filter grammar.** Keep the legacy filter grammar (seconds, fractional thresholds, fail on missing retention time, `native-local-max`), or adopt the pwiz grammar from msc-filters for `msconvert-rs`?
4. **Legacy-only inputs.** Thermo `--stored-centroids` (sage-plus-raw) and Agilent DynamicMRM (OpenARaw 0.1.7) exist only in the legacy stack; the new readers cover Thermo and Agilent differently. Retire them, or keep them in `msconvert-rs`?
5. **Aliases.** Keep the legacy-only aliases `--output-dir`, `--mzml` and `--no-zlib` if `msconvert-rs` moves to the new parser?

Interim, behaviour-preserving option if answer 1 is "not yet": bump the core dev-dependency `rusqlite` only after timsrust moves to a rusqlite that pulls libsqlite3-sys 0.39 or later (two copies of libsqlite3-sys cannot link in one build).
