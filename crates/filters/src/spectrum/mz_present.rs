//! `mzPresent` (size M): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `mzPresent` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! SpectrumList_Filter.cpp (SpectrumList_FilterPredicate_MzPresent), needs ThresholdFilter. See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "mzPresent",
    usage: "<mz_list> [mzTol=<tolerance> (0.5 mz)] [type=<type> (count)] [threshold=<threshold> (10000)] [orientation=<orientation> (most-intense)] [mode=<include|exclude (include)>]",
    details: "This filter includes or excludes spectra depending on whether the specified peaks are present.\n   <mz_list> is a list of mz values of the form [mz1,mz2, ... mzn] (for example, \"[100, 300, 405.6]\"). Spectra which contain peaks within <tolerance> of any of these values will be kept.\n   <tolerance> is specified as a number and units (PPM or MZ). For example, \"5 PPM\" or \"2.1 MZ\".\n   <type>, <threshold>, and <orientation> operate as in the \"threshold\" filter (see above).\n   <include|exclude> is optional and has value \"include\" (the default) or \"exclude\".  If \"exclude\" is used the filter drops spectra that match the various criteria instead of keeping them.",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
