//! `scanSumming` (size L): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `scanSumming` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! SpectrumList_ScanSummer.cpp. See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "scanSumming",
    usage: "[precursorTol=<precursor tolerance>] [scanTimeTol=<scan time tolerance in seconds>] [ionMobilityTol=<ion mobility tolerance>]",
    details: "This filter sums MS2 sub-scans whose precursors are within <precursor tolerance> (default: 0.05 m/z), <scan time tolerance> (default: 10 s), and for ion mobility data, <ion mobility tolerance> (default 0.01 ms or vs/cm^2). It is intended for some Waters DDA data and Bruker PASEF data, where sub-scans should be summed together to increase the SNR.",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
