//! `lockmassRefiner` (size L): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `lockmassRefiner` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! SpectrumList_LockmassRefiner.cpp (Waters only). See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "lockmassRefiner",
    usage: "mz=<real> mzNegIons=<real (mz)> tol=<real (1.0 Daltons)>",
    details: "For Waters data, adjusts m/z values according to the specified lockmass m/z and tolerance. Distinct m/z value for negative ions is optional and defaults to the given mz value. For other data, currently does nothing.",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
