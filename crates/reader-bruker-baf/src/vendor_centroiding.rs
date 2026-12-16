// Ported from ProteoWizard pwiz/analysis/spectrum_processing/SpectrumList_PeakPicker.cpp
// (vendor list dynamic_cast) at ed8dc8a (Apache-2.0). See NOTICE.

//! `peakPicking vendor` wiring: registers [`SpectrumListBrukerBaf`] as pwiz's
//! `SpectrumList_PeakPicker` vendor list (mode 2).

use crate::SpectrumListBrukerBaf;
use msc_filters::IntegerSet;
use msc_filters::spectrum::peak_picking::{VendorCentroiding, VendorCentroidingKind};
use msc_model::{DetailLevel, SpectrumPtr};

impl VendorCentroiding for SpectrumListBrukerBaf {
    fn spectrum_centroided(
        &self,
        index: usize,
        detail_level: DetailLevel,
        ms_levels_to_centroid: &IntegerSet,
    ) -> msc_model::Result<SpectrumPtr> {
        SpectrumListBrukerBaf::spectrum_centroided(self, index, detail_level, &|ms_level| {
            ms_levels_to_centroid.contains(ms_level)
        })
    }
}

/// Registers this reader's list for `peakPicking vendor` (pwiz's
/// `dynamic_cast` in `SpectrumList_PeakPicker`). Call once at start-up;
/// later calls are no-ops returning `false`.
pub fn register_vendor_centroiding() -> bool {
    use msc_filters::spectrum::peak_picking::register_vendor_centroiding as register;
    register::<SpectrumListBrukerBaf>(VendorCentroidingKind::Bruker)
}
