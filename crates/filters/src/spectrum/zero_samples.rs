//! `zeroSamples` (size M): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `zeroSamples` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! SpectrumList_ZeroSamplesFilter.cpp, pwiz/analysis/common/ZeroSampleFiller.cpp. See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "zeroSamples",
    usage: "<mode> [<MS_levels>]",
    details: "This filter deals with zero values in spectra - either removing them, or adding them where they are missing.\n  <mode> is either removeExtra or addMissing[=<flankingZeroCount>] .\n  <MS_levels> is optional, when provided (as an int_set) the filter is applied only to spectra with those MS levels.\nWhen <mode> is \"removeExtra\", consecutive zero intensity peaks are removed from spectra.  For example, a peak list\n  \"100.1,1000 100.2,0 100.3,0 100.4,0 100.5,0 100.6,1030\"\nwould become \n  \"100.1,1000 100.2,0 100.5,0 100.6,1030\"\nand a peak list \n  \"100.1,0 100.2,0 100.3,0 100.4,0 100.5,0 100.6,1030 100.7,0 100.8,1020 100.9,0 101.0,0\"\nwould become \n  \"100.5,0 100.6,1030 100.7,0 100.8,1020 100.9,0\"\nWhen <mode> is \"addMissing\", each spectrum's sample rate is automatically determined (the rate can change but only gradually) and flanking zeros are inserted around non-zero data points.  The optional [=<flankingZeroCount>] value can be used to limit the number of flanking zeros, otherwise the spectrum is completely populated between nonzero points. For example, to make sure spectra have at least 5 flanking zeros around runs on nonzero points, use filter \"addMissing=5\".",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
