//! `threshold` (size M): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `threshold` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! ThresholdFilter.cpp via SpectrumListPeakFilter. See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "threshold",
    usage: "<type> <threshold> <orientation> [<mslevels>]",
    details: "This filter keeps data whose values meet various threshold criteria.\n   <type> must be one of:\n      count - keep the n=<threshold> [most|least] intense data points, where n is an integer.  Any data points with the same intensity as the nth [most|least] intense data point are removed.\n      count-after-ties - like \"count\", except that any data points with the same intensity as the nth [most|least] data point are retained.\n      absolute - keep data whose absolute intensity is [more|less] than <threshold>\n      bpi-relative - keep data whose intensity is [more|less] than <threshold> percent of the base peak intensity.  Percentage is expressed as a number between 0 and 1, for example 75 percent is \"0.75\".\n      tic-relative - keep data whose individual intensities are [more|less] than <threshold> percent of the total ion current for the scan. Again, precentage is expressed as a number between 0 and 1.\n      tic-cutoff - keep the [most|least] intense data points up to <threshold> percent of the total ion current.  That is, the TIC of the retained points is <threshold> percent (expressed as a number between 0 and 1) of the original TIC.\n   <orientation> must be one of:\n      most-intense (keep m/z-intensity pairs above the threshold)\n      least-intense (keep m/z-intensity pairs below the threshold)\n   <mslevels> is an optional int_set of MS levels - if provided, only scans with those MS levels will be filtered, and others left untouched.",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
