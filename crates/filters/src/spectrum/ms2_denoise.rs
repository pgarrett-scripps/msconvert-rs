//! `MS2Denoise` (size M): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `MS2Denoise` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! MS2NoiseFilter.cpp via SpectrumListPeakFilter. See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "MS2Denoise",
    usage: "[<peaks_in_window> [<window_width_Da> [multicharge_fragment_relaxation]]]",
    details: "Noise peak removal for spectra with precursor ions.\n   <peaks_in_window> - the number peaks to select in moving window, default is 6.\n   <window_width_Da> - the width of the window in Da, default is 30.\n   <multicharge_fragment_relaxation> - if \"true\" (the default), allows more data below multiply charged precursors.\nThe filter first removes any m/z values above the precursor mass minus the mass of glycine.\nIt then removes any m/z values within .5 Da of the unfragmented precursor mass.\nFinally it retains only the <peaks_in_window> most intense ions within a sliding window of <window_width_Da>.\nIf <multicharge_fragment_relaxation> is true, allows more peaks at lower mass (i.e. below precursor).\nIf <window_width_Da> is set to 0, the window size defaults to the highest observed mass in the spectrum (this leaving only <peaks_in_window> ions in the output spectrum).\nReference: \"When less can yield more - Computational preprocessing of MS/MS spectra for peptide identification\", Bernhard Y. Renard, Marc Kirchner, Flavio Monigatti, Alexander R. Ivanov, Juri Rappsilber, Dominic Winter, Judith A. J. Steen, Fred A. Hamprecht and Hanno Steen  Proteomics, 9, 4978-4984, 2009.\n",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
