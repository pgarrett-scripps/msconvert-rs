//! Chromatogram `lockmassRefiner` (size L): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_lockmassRefiner` in pwiz/analysis/chromatogram_processing/ChromatogramListFactory.cpp
//! and ChromatogramList_LockmassRefiner.cpp (Waters only). It parses arguments with the older
//! [`crate::args::parse_key_value_pair_chromatogram`]. See docs/clone/FILTERS-HOWTO.md.

use crate::factory::{ChromatogramFilterEntry, FilterInfo};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "lockmassRefiner",
    usage: "mz=<real> mzNegIons=<real (mz)> tol=<real (1.0 Daltons)>",
    details: "For Waters data, adjusts m/z values according to the specified lockmass m/z and tolerance. Distinct m/z value for negative ions is optional and defaults to the given mz value. For other data, currently does nothing.",
};

/// Registry entry: `None` until ported (unknown chromatogram filters are ignored with a warning).
pub const ENTRY: Option<ChromatogramFilterEntry> = None;
