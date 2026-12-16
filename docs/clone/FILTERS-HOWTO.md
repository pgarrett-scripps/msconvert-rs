# How to add one filter to msc-filters

Crate: `crates/filters` (package `msc-filters`). Reference: ProteoWizard 3.0.26121 at `ed8dc8a`, sources in `~/.cache/msconvert-rs/pwiz/pwiz/analysis/spectrum_processing/` (and `chromatogram_processing/`). Read `docs/clone/CONVENTIONS.md` first.

One filter is one branch, and touches exactly three places:

1. a new module file `crates/filters/src/spectrum/<snake_name>.rs`;
2. one `pub mod <snake_name>;` line in `crates/filters/src/spectrum/mod.rs`;
3. one line at the end of `SPECTRUM_FILTERS` in `crates/filters/src/registry.rs`.

Chromatogram filters do the same under `src/chromatogram/` and `CHROMATOGRAM_FILTERS`.

## 1. The module file

Start with the provenance header, then port the pwiz `filterCreator_<name>` from `SpectrumListFactory.cpp` and the class it builds. Copy an existing module as a template:

- selection filter (keeps or drops whole spectra): `spectrum/ms_level.rs`, or `spectrum/mz_precursors.rs` when it takes `key=value` arguments;
- data filter (rewrites peaks): use `SpectrumListPeakFilter` with a `SpectrumDataFilter` (see `peak_filter.rs`);
- custom wrapper (rewrites metadata, reorders): `spectrum/metadata_fixer.rs`, `spectrum/sort_by_scan_time.rs`.

Every module ends with its registry entry:

```rust
fn create(msd: &MSData, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr> { ... }

/// Registry entry.
pub const ENTRY: SpectrumFilterEntry = SpectrumFilterEntry {
    name: "threshold",        // jump-table name, case-sensitive
    usage: "<type> <threshold> <orientation> [<mslevels>]",  // pwiz usage[0], verbatim
    details: "This filter keeps data whose values meet ...",   // pwiz usage[1], verbatim
    create,
};
```

- `inner` is pwiz's `msd.run.spectrumListPtr`. Use `msd` only where pwiz does (for example `precursorRecalculation`, `mzRefiner`).
- `arg` is everything after the name, including the leading space, exactly as pwiz passes it.
- **Usage text must be byte-identical to pwiz.** Do not retype it. Extract it from the C++ (adjacent string literals concatenated, escapes resolved), for example with `python3 crates/filters/tools/pwiz_usage.py <name>`, and paste the printed Rust literals.

## 2. Errors: user error or runtime error

msconvert treats the two kinds differently, so match pwiz's exception type exactly:

| pwiz throws | return | msconvert effect |
| --- | --- | --- |
| `user_error(...)` | `FilterError::user(msg)` | all errors are printed, run exits 1 |
| `runtime_error`, `bad_lexical_cast`, anything else | `FilterError::runtime(msg)` or `?` on a model error | current file fails, others continue |

Keep pwiz's message text. `IntegerSet::parsed` and `parse_key_value_pair` already return runtime errors with pwiz's text.

## 3. Shared helpers (do not reimplement)

| pwiz | msc-filters |
| --- | --- |
| `IntegerSet` (`int_set`), `IntegerSet::positive` | `IntegerSet::parsed(arg)?`, `IntegerSet::positive()`, `Display` prints pwiz's form |
| `parseKeyValuePair<T>(args, "key=", default)` | `args::parse_key_value_pair(&mut arg, "key=", default)?` |
| `parseKeyValuePair<MZTolerance, 2>` | `args::parse_key_value_pair_n(&mut arg, "mzTol=", default, 2)?` |
| `LocaleBool`, `FilterMode` | `args::LocaleBool`, `args::FilterMode` |
| `istringstream >> x`, `peek`, `getlinePortable` | `istream::IStream` (same fail/eof rules) |
| `MZTolerance`, `isWithinTolerance` | `MzTolerance` |
| `SpectrumList_Filter` + `Predicate` | `SpectrumListFilter::create(inner, predicate)` + `Predicate` |
| `SpectrumList_Sorter` | `SpectrumListSorter` + `SorterPredicate` |
| `SpectrumList_PeakFilter` + `SpectrumDataFilter` | `SpectrumListPeakFilter::new(inner, Box::new(f))` |
| processing-method append (`order`, describe, `softwarePtr`) | `append_processing_method(base.dp_mut(), |m| ...)` |
| `bal::trim`, `bal::to_upper` | `args::trim`, `args::to_upper` |
| boost/pwiz `lexical_cast<T>` of text | `msc_model::LexicalCast` (pwiz's prefix-parsing overrides) |

Wrappers embed `msc_model::SpectrumListWrapper` and return it from `wrapper()` (see "Writing a decorator" in `crates/model/src/lists.rs`). A filter that changes spectra calls `Arc::make_mut` on the spectrum and on each array it edits, never mutating the inner list's data. A processing filter appends its method in its constructor; selection filters, the sorter, titleMaker and metadataFixer add none.

## 4. Tests

- Port the filter's pwiz tests: its `*Test.cpp` if one exists, plus its `testWrap*` function in `SpectrumListFactoryTest.cpp`. Put them in a `#[cfg(test)] mod tests` in the module and name the source in a comment.
- Helpers: `crate::tests::tiny()` (`examples::initializeTiny`), `crate::tests::edit_tiny_spectrum` (pwiz tests mutate shared spectra in place), `crate::spectrum_list_filter::test_support::{create_spectrum_list, ids}` (the 11-spectrum list from `SpectrumList_FilterTest.cpp`).
- Test both error kinds for bad arguments.
- `registry_is_consistent` in `src/tests.rs` checks that your name is a pwiz filter and is not registered twice.
- Run through ajs only:

  ```
  ajs submit --cpu 4 --mem 4G -t 20m -T "msc-filters tests" -d "<filter> tests" --meta est=4m -- cargo test -p msc-filters
  ```

  Then `cargo fmt` and `cargo clippy -p msc-filters --all-targets -- -D warnings` (also via ajs).

## 5. Parity cells

Add the filter's cells to the parity manifest on `clone/s0-parity` (`parity/`): mzML-input fixtures × your filter strings × mzML output, with at least one cell per argument form (defaults, each keyword, `mode=exclude`, an error case). The coordinator runs them once the driver and mzML reader/writer have landed. A cell that cannot reach tier A gets a `docs/DIFFERENCES.md` entry with the measured difference and its cause.

## Status

Registered (S1-filters): `index`, `id`, `msLevel`, `chargeState`, `scanNumber`, `scanEvent`, `scanTime`, `sortByScanTime`, `stripIT`, `metadataFixer`, `mzPrecursors`, `isolationWindows`, `isolationWidth`, `defaultArrayLength`, `thermoScanFilter`, `activation`, `collisionEnergy`, `analyzer`, `analyzerType`, `polarity`; chromatogram `index`.

Open (not registered, so they fail as unknown filters until ported):

| Filter | Size | pwiz class / notes |
| --- | --- | --- |
| `threshold` | M | `ThresholdFilter` via `SpectrumListPeakFilter` |
| `mzWindow` | S | `SpectrumList_MZWindow` |
| `mzShift` | S | `MzShiftFilter` via `SpectrumListPeakFilter` |
| `titleMaker` | M | `SpectrumList_TitleMaker` |
| `zeroSamples` | M | `SpectrumList_ZeroSamplesFilter` |
| `mzPresent` | M | selection predicate `MzPresent`, needs `ThresholdFilter` |
| `scanSumming` | L | `SpectrumList_ScanSummer` |
| `MS2Denoise` | M | `MS2NoiseFilter` |
| `MS2Deisotope` | M | `MS2Deisotoper` |
| `ETDFilter` | M | `PrecursorMassFilter` |
| `chargeStatePredictor` | M/XL | `SpectrumList_ChargeStateCalculator` (`makeMS2` needs the libsvm models) |
| `peakPicking` | L | `SpectrumList_PeakPicker` (local maximum, cwt; vendor is S5) |
| `precursorRecalculation` | XL | `SpectrumList_PrecursorRecalculator` |
| `precursorRefine` | XL | `SpectrumList_PrecursorRefine` |
| `turbocharger` | XL | `SpectrumList_ChargeFromIsotope` |
| `mzRefiner` | XL | `SpectrumList_MZRefiner` (needs pepXML/mzIdentML readers) |
| `lockmassRefiner` | L | `SpectrumList_LockmassRefiner` (Waters only); chromatogram `lockmassRefiner` too |
| `demultiplex` | XL | `SpectrumList_Demux` |
| `diaUmpire` | XL | `SpectrumList_DiaUmpire` |

Until every filter is registered, `usage()` lists only the registered ones, so `--help` is not yet verbatim.
