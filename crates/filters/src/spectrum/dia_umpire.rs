//! `diaUmpire` (size XL): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `diaUmpire` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! SpectrumList_DiaUmpire.cpp and pwiz/analysis/dia_umpire. See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "diaUmpire",
    usage: "params=<filepath to DiaUmpire .params file>",
    details: "Separates DIA spectra into pseudo-DDA spectra using the DIA Umpire algorithm.",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
