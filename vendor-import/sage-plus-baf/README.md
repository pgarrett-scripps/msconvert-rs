# sage-plus-baf

[![CI](https://github.com/pgarrett-scripps/sage-plus-baf/actions/workflows/ci.yml/badge.svg)](https://github.com/pgarrett-scripps/sage-plus-baf/actions/workflows/ci.yml)

Fork of the Bruker BAF decoder of [OpenReadout](https://github.com/openreadout/openreadout) by The
OpenReadout Authors; not affiliated with OpenReadout or Bruker.

Native Rust reading of Bruker BAF acquisitions (`analysis.baf` in a `.d` directory: maXis, impact,
micrOTOF, solariX and apex instruments) for [Sage Plus](https://github.com/pgarrett-scripps/sage-plus),
without a vendor library or native dependency. The package is `sage-plus-baf` and the library is
`sage_plus_baf`. timsTOF `.d` directories (TDF/TSF) are read by
[sage-plus-tdf](https://github.com/pgarrett-scripps/sage-plus-tdf), not by this crate.

The minimum supported Rust version is 1.88.

## Source and licence

Forked from OpenReadout tag `v0.5.0` (commit `f529b57`): the module `baf` of
`openreadout-bruker-tims`, and from `openreadout-core` the pieces that module uses (byte
helpers, the error type, the file-source abstraction, provenance tags and the spectrum model,
trimmed to the types BAF fills in). Their git history is kept. OpenReadout's other readers, its
command-line tool and its `FormatReader`/`Dataset` traits are not carried: `BafDataset` offers the
trait's methods as its own.

Licensed, as upstream, under either of the MIT licence ([LICENSE-MIT](LICENSE-MIT)) or the Apache
License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)), at your option. Upstream's
[NOTICE](NOTICE) is kept unchanged; it lists sources for all of OpenReadout, most of which this
crate does not contain.

## Usage

```rust,no_run
use std::path::Path;

use sage_plus_baf::{BrukerBafReader, SpectrumView};

fn main() -> Result<(), sage_plus_baf::Error> {
    let mut run = BrukerBafReader.open(Path::new("acquisition.d"))?;
    let n = run.info()?.spectra[0].scan_count;
    for k in 0..n {
        let s = run.read_spectrum_view(0, k, SpectrumView::Centroid)?;
        println!("scan {} MS{}: {} peaks", s.scan_number, s.ms_level, s.mz.len());
    }
    Ok(())
}
```

## Format notes

`docs/formats/bruker-baf.md` (layout, vocabulary) and `docs/provenance/bruker-baf.md` (how each
field was established), both from upstream. `KNOWN_GAPS` lists what the reader does not do.

## Tests

`cargo test` runs the synthetic fixture (`tests/fixtures/baf-synthetic.d`, written by
`scripts/make_baf_fixtures.py`, our own writer, byte for byte reproducible) and the fuzz
regression fixtures. Tests against public vendor acquisitions download them at a pinned revision
and check their SHA-256; no vendor file is committed.
