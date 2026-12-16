//! The filter registries: one line per filter, append-only.
//!
//! Order here does not matter (help output is sorted into pwiz's jump-table
//! order by [`crate::factory`]); add your line at the end of the list to avoid
//! merge conflicts. See docs/clone/FILTERS-HOWTO.md.

use crate::chromatogram;
use crate::factory::{ChromatogramFilterEntry, SpectrumFilterEntry};
use crate::spectrum;

/// Every registered `--filter`.
pub static SPECTRUM_FILTERS: &[SpectrumFilterEntry] = &[
    spectrum::index::ENTRY,
    spectrum::id::ENTRY,
    spectrum::ms_level::ENTRY,
    spectrum::charge_state::ENTRY,
    spectrum::scan_number::ENTRY,
    spectrum::scan_event::ENTRY,
    spectrum::scan_time::ENTRY,
    spectrum::sort_by_scan_time::ENTRY,
    spectrum::strip_it::ENTRY,
    spectrum::metadata_fixer::ENTRY,
    spectrum::mz_precursors::ENTRY,
    spectrum::isolation_windows::ENTRY,
    spectrum::isolation_width::ENTRY,
    spectrum::default_array_length::ENTRY,
    spectrum::thermo_scan_filter::ENTRY,
    spectrum::activation::ENTRY,
    spectrum::collision_energy::ENTRY,
    spectrum::analyzer::ENTRY,
    spectrum::analyzer::ENTRY_ANALYZER_TYPE,
    spectrum::polarity::ENTRY,
];

/// Every registered `--chromatogramFilter`.
pub static CHROMATOGRAM_FILTERS: &[ChromatogramFilterEntry] = &[chromatogram::index::ENTRY];
