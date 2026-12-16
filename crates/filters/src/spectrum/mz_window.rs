//! `mzWindow` (size S): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `mzWindow` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! SpectrumList_MZWindow.cpp. See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "mzWindow",
    usage: "<mzrange>",
    details: "keeps mz/intensity pairs whose m/z values fall within the specified range.\n  <mzrange> is formatted as [mzLow,mzHigh].  For example, in msconvert to retain data in the m/z range 100.1 to 307.5, use --filter \"mzWindow [100.1,307.5]\" .",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
