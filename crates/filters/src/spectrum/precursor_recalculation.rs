//! `precursorRecalculation` (size XL): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `precursorRecalculation` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! SpectrumList_PrecursorRecalculator.cpp, PrecursorRecalculatorDefault.cpp. See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "precursorRecalculation",
    usage: "",
    details: "This filter recalculates the precursor m/z and charge for MS2 spectra. It looks at the prior MS1 scan to better infer the parent mass.  However, it only works on orbitrap and FT data,although it does not use any 3rd party (vendor DLL) code.  Since the time the code was written, Thermo has since fixed up its own estimation in response, so it's less critical than it used to be (though can still be useful).",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
