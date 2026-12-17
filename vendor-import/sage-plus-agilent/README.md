# sage-plus-agilent

[![CI](https://github.com/pgarrett-scripps/sage-plus-agilent/actions/workflows/ci.yml/badge.svg)](https://github.com/pgarrett-scripps/sage-plus-agilent/actions/workflows/ci.yml)

Fork of the `openreadout-agilent-ms` crate of [OpenReadout](https://github.com/openreadout/openreadout) by The OpenReadout Authors; not affiliated with OpenReadout or Agilent Technologies.

Pure-Rust reading of Agilent MassHunter `.d` mass spectrometry directories (Q-TOF, TOF, triple quadrupole, 6560 ion mobility) for [Sage Plus](https://github.com/pgarrett-scripps/sage-plus), without vendor libraries. The package is `sage-plus-agilent` and the library is `sage_plus_agilent`. The minimum supported Rust version is 1.91.

Upstream copyright and MIT OR Apache-2.0 licensing are retained. See [LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE), [NOTICE](NOTICE) and [ATTRIBUTION.md](ATTRIBUTION.md).

## Usage

```rust,no_run
use std::path::Path;

use sage_plus_agilent::AgilentMsReader;
use sage_plus_agilent::core::FormatReader;

let mut dataset = AgilentMsReader.open(Path::new("run.d"))?;
let info = dataset.info()?;
println!("{} spectra", info.spectra[0].scan_count);
let spectrum = dataset.read_spectrum(0, 0)?;
println!("MS{}: {} peaks", spectrum.ms_level, spectrum.mz.len());
# Ok::<(), sage_plus_agilent::core::Error>(())
```

## What the fork contains

- `crates/sage-plus-agilent/src/{lib,dataset,layout,assurance}.rs`: `openreadout-agilent-ms` at OpenReadout v0.5.0 (f529b57), history kept.
- `src/core/`: the `openreadout-core` modules the reader needs, history kept; `crate::` paths moved under `crate::core::`.
- `src/lzf.rs`: the LZF decoder copied from `openreadout-codecs`.
- `docs/formats/agilent-masshunter.md`: upstream's format notes.

Fixes made here are listed in [CHANGELOG.md](CHANGELOG.md).

## License

MIT OR Apache-2.0, at your option, as upstream.
