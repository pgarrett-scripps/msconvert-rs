//! Spectrum filters (`--filter`), one module per filter. See docs/clone/FILTERS-HOWTO.md.

pub mod activation;
pub mod analyzer;
pub mod charge_state;
pub mod collision_energy;
pub mod default_array_length;
pub mod id;
pub mod index;
pub mod isolation_width;
pub mod isolation_windows;
pub mod metadata_fixer;
pub mod ms_level;
pub mod mz_precursors;
pub mod polarity;
pub mod scan_event;
pub mod scan_number;
pub mod scan_time;
pub mod sort_by_scan_time;
pub mod strip_it;
pub mod thermo_scan_filter;
