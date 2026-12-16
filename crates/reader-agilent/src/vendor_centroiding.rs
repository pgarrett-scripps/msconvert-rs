// Ported from ProteoWizard pwiz/analysis/spectrum_processing/SpectrumList_PeakPicker.cpp
// (vendor list dynamic_cast) at ed8dc8a (Apache-2.0). See NOTICE.

//! `peakPicking vendor` wiring: registers [`SpectrumListAgilent`] as pwiz's
//! `SpectrumList_PeakPicker` vendor list (mode 4).
//!
//! What MHDAC's vendor centroiding returns is verified on the oracle fixtures: centroid-only TOF
//! data gives the stored MSPeak.bin centroids (TOFsulfas...-NoProfile.d), and triple-quadrupole
//! data comes back as profile, so the peak picker falls back to its algorithm with pwiz's warning
//! (the six 6410 fixtures). TOF data with an MSProfile.bin, whose centroiding is unverified,
//! already fails closed when the file is opened.

use crate::SpectrumListAgilent;
use msc_filters::IntegerSet;
use msc_filters::spectrum::peak_picking::{VendorCentroiding, VendorCentroidingKind};
use msc_model::{DetailLevel, SpectrumPtr};

impl VendorCentroiding for SpectrumListAgilent {
    fn spectrum_centroided(
        &self,
        index: usize,
        detail_level: DetailLevel,
        ms_levels_to_centroid: &IntegerSet,
    ) -> msc_model::Result<SpectrumPtr> {
        SpectrumListAgilent::spectrum_centroided(self, index, detail_level, &|ms_level| {
            ms_levels_to_centroid.contains(ms_level)
        })
    }
}

/// Registers this reader's list for `peakPicking vendor` (pwiz's
/// `dynamic_cast` in `SpectrumList_PeakPicker`). Call once at start-up;
/// later calls are no-ops returning `false`.
pub fn register_vendor_centroiding() -> bool {
    use msc_filters::spectrum::peak_picking::register_vendor_centroiding as register;
    register::<SpectrumListAgilent>(VendorCentroidingKind::Agilent)
}
