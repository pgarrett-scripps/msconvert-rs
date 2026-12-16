//! `mzShift` (size S): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `mzShift` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! MzShiftFilter.cpp via SpectrumListPeakFilter. See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "mzShift",
    usage: "<m/z shift as number and units (e.g. 10ppm or 1Da)> [msLevels=int_set (1-)]",
    details: "Shifts all m/z values by the specified amount if a spectrum's ms level is in the msLevels set.\nBoth metadata (e.g. scan window, base peak m/z) and binary data (m/z array) are shifted.\nPrecursor metadata is only shifted if the spectrum's precursor ms level (ms level - 1) is in the msLevels set.\nThis allows applying different shifts for different ms levels.",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
