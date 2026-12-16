//! `peakPicking` (size L): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `peakPicking` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! SpectrumList_PeakPicker.cpp, pwiz/analysis/peakdetect (local maximum, cwt; vendor is S5). See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "peakPicking",
    usage: "[<PickerType> [snr=<minimum signal-to-noise ratio>] [peakSpace=<minimum peak spacing>] [msLevel=<ms_levels>]]",
    details: "This filter performs centroiding on spectrawith the selected <ms_levels>, expressed as an int_set.  The value for <PickerType> must be \"cwt\" or \"vendor\": when <PickerType> = \"vendor\", vendor (Windows DLL) code is used if available.  IMPORTANT NOTE: since this filter operates on the raw data through the vendor DLLs, IT MUST BE THE FIRST FILTER IN ANY LIST OF FILTERS when \"vendor\" is used. The other option for PickerType is \"cwt\", which uses ProteoWizard's wavelet-based algorithm for performing peak-picking with a wavelet-space signal-to-noise ratio of <signal-to-noise ratio>.\nDefaults:\n <PickerType> is a low-quality (non-vendor) local maxima algorithm\n <signal-to-noise ratio> = 1.0\n <minimum peak spacing> = 0.1\n <ms_levels> = 1-\n ",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
