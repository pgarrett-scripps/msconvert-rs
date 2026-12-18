# sage-plus-waters

[![CI](https://github.com/pgarrett-scripps/sage-plus-waters/actions/workflows/ci.yml/badge.svg)](https://github.com/pgarrett-scripps/sage-plus-waters/actions/workflows/ci.yml)

Fork of the Waters reader of [OpenReadout](https://github.com/openreadout/openreadout) by The OpenReadout Authors; not affiliated with OpenReadout or Waters Corporation.

Native Rust reading of Waters MassLynx `.raw` directories for [Sage Plus](https://github.com/pgarrett-scripps/sage-plus), without vendor libraries: full-scan spectra of TOF instruments (SYNAPT, Xevo, Vion) with the m/z calibration applied, MS/MS precursors, lock-spray reference functions, MRM/SIR intensities, per-scan statistics, PDA and analog channels, and ion-mobility drift bins. The package is `sage-plus-waters` and the library is `sage_plus_waters`. The minimum supported Rust version is 1.91.

Upstream copyright and MIT OR Apache-2.0 licensing are retained. See [LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE), [NOTICE](NOTICE) and [ATTRIBUTION.md](ATTRIBUTION.md).

## Status

Version 0.1.0, unreleased: not on crates.io yet.

## What was taken from OpenReadout

The fork starts at OpenReadout tag `v0.5.0` (commit `f529b57`), with the history of the two
crates it needs kept (`git filter-repo`):

- `openreadout-waters`, now `crates/sage-plus-waters`, otherwise unchanged at import;
- the parts of `openreadout-core` the reader uses, vendored as the public module
  `sage_plus_waters::openreadout_core` (types such as `FormatReader`, `Dataset`, `FileInfo`,
  `Spectrum`, `ScanHeader`, `Error`). The CLI-facing core modules are left out.

`upstream` in this repository points at OpenReadout. Fixes made here are listed in
[CHANGELOG.md](CHANGELOG.md).

## Use

```rust,no_run
use std::path::Path;

use sage_plus_waters::WatersRawReader;
use sage_plus_waters::openreadout_core::FormatReader;

let mut dataset = WatersRawReader.open(Path::new("run.raw"))?;
let info = dataset.info()?; // headers and scan indexes only
if let Some(run) = info.spectra.first() {
    println!("{} spectra, MS levels {:?}", run.scan_count, run.ms_levels);
    let spectrum = dataset.read_spectrum(0, 0)?;
    println!("MS{} at {:?} s: {} peaks", spectrum.ms_level, spectrum.rt_s, spectrum.mz.len());
}
# Ok::<(), sage_plus_waters::openreadout_core::Error>(())
```

## Tests

`cargo test -p sage-plus-waters` runs the unit and synthetic tests. The public ProteoWizard
fixtures are downloaded at a fixed pwiz revision and SHA-256 checked, never committed:

```sh
python scripts/fetch_public_fixtures.py
WATERS_PUBLIC_CORPUS=corpus/public cargo test -p sage-plus-waters --test public_fixtures -- --ignored
```

## License

MIT OR Apache-2.0, at your option, as upstream.
