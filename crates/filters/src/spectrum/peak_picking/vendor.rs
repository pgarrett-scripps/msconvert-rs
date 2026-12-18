// Ported from ProteoWizard pwiz/analysis/spectrum_processing/SpectrumList_PeakPicker.cpp
// (vendor list detection and processing method names) at ed8dc8a (Apache-2.0). See NOTICE.

//! Vendor centroiding hook for `peakPicking vendor`.
//!
//! pwiz `dynamic_cast`s the list directly below `SpectrumList_PeakPicker` to
//! each vendor reader's `SpectrumList` type and, on a match, calls that
//! list's `spectrum(index, detailLevel, msLevelsToCentroid)` overload. Here
//! the reader crates register their list type and vendor (pwiz `mode_`) with
//! [`register_vendor_centroiding`] after implementing
//! [`VendorCentroiding`] for their spectrum list type.

use crate::integer_set::IntegerSet;
use msc_model::{DetailLevel, SpectrumList, SpectrumPtr};
use std::any::TypeId;
use std::sync::RwLock;

/// Vendor reader lists that pwiz `SpectrumList_PeakPicker` detects, with
/// their pwiz `mode_` values. Mode 8 (`SpectrumList_LockmassRefiner`) is not
/// a reader list and is detected inside msc-filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VendorCentroidingKind {
    /// `detail::SpectrumList_Thermo` (mode 1).
    Thermo,
    /// `detail::SpectrumList_Bruker` (mode 2): BAF, YEP, TDF and TSF.
    Bruker,
    /// `detail::SpectrumList_ABI` (mode 3).
    Abi,
    /// `detail::SpectrumList_Agilent` (mode 4).
    Agilent,
    /// `detail::SpectrumList_ABI_T2D` (mode 5).
    AbiT2D,
    /// `detail::SpectrumList_Waters` (mode 6).
    Waters,
    /// `detail::SpectrumList_Shimadzu` (mode 7).
    Shimadzu,
    /// `detail::SpectrumList_UNIFI` with `isWatersConnect()` (mode 9).
    WatersConnect,
}

impl VendorCentroidingKind {
    /// pwiz detection order of the reader lists (mode 8, the lockmass refiner,
    /// sits between `Shimadzu` and `WatersConnect`).
    pub const ALL: [VendorCentroidingKind; 8] = [
        VendorCentroidingKind::Thermo,
        VendorCentroidingKind::Bruker,
        VendorCentroidingKind::Abi,
        VendorCentroidingKind::Agilent,
        VendorCentroidingKind::AbiT2D,
        VendorCentroidingKind::Waters,
        VendorCentroidingKind::Shimadzu,
        VendorCentroidingKind::WatersConnect,
    ];

    /// pwiz `mode_`.
    pub fn mode(self) -> i32 {
        match self {
            VendorCentroidingKind::Thermo => 1,
            VendorCentroidingKind::Bruker => 2,
            VendorCentroidingKind::Abi => 3,
            VendorCentroidingKind::Agilent => 4,
            VendorCentroidingKind::AbiT2D => 5,
            VendorCentroidingKind::Waters => 6,
            VendorCentroidingKind::Shimadzu => 7,
            VendorCentroidingKind::WatersConnect => 9,
        }
    }

    /// userParam pwiz records in the peak picking processing method.
    pub fn processing_method_name(self) -> &'static str {
        match self {
            VendorCentroidingKind::Thermo => "Thermo/Xcalibur peak picking",
            VendorCentroidingKind::Bruker => "Bruker/Agilent/CompassXtract peak picking",
            VendorCentroidingKind::Abi => "ABI/Analyst peak picking",
            VendorCentroidingKind::Agilent => "Agilent/MassHunter peak picking",
            VendorCentroidingKind::AbiT2D => "ABI/DataExplorer peak picking",
            VendorCentroidingKind::Waters => "Waters/MassLynx peak picking",
            VendorCentroidingKind::Shimadzu => "Shimadzu peak picking",
            VendorCentroidingKind::WatersConnect => "waters_connect peak picking",
        }
    }
}

/// Vendor centroiding entry point of a vendor reader's spectrum list (pwiz
/// `spectrum(index, detailLevel, msLevelsToCentroid)`).
pub trait VendorCentroiding: Send + Sync {
    /// Spectrum `index`, vendor-centroided if its MS level is in
    /// `ms_levels_to_centroid`. A list that centroided a profile spectrum
    /// marks it with both "centroid spectrum" and "profile spectrum" (the
    /// peak picker then drops the profile term).
    fn spectrum_centroided(
        &self,
        index: usize,
        detail_level: DetailLevel,
        ms_levels_to_centroid: &IntegerSet,
    ) -> msc_model::Result<SpectrumPtr>;
}

/// pwiz's `dynamic_cast<detail::SpectrumList_X*>`: returns the vendor
/// centroiding interface if `list` is that vendor's reader list.
pub type VendorCentroidingDowncast =
    for<'a> fn(&'a (dyn SpectrumList + 'static)) -> Option<&'a dyn VendorCentroiding>;

struct Registration {
    kind: VendorCentroidingKind,
    type_id: TypeId,
    downcast: VendorCentroidingDowncast,
}

static REGISTRY: RwLock<Vec<Registration>> = RwLock::new(Vec::new());

fn downcast_to<'a, T: SpectrumList + VendorCentroiding + 'static>(
    list: &'a (dyn SpectrumList + 'static),
) -> Option<&'a dyn VendorCentroiding> {
    list.downcast_ref::<T>()
        .map(|l| l as &dyn VendorCentroiding)
}

/// Registers the reader list type `T` as a `kind` vendor list (several types
/// may share a kind: pwiz's `SpectrumList_Bruker` covers BAF, TDF and TSF).
/// Call once at start-up; returns `false` if `T` was already registered.
pub fn register_vendor_centroiding<T: SpectrumList + VendorCentroiding + 'static>(
    kind: VendorCentroidingKind,
) -> bool {
    let type_id = TypeId::of::<T>();
    let mut registry = REGISTRY.write().unwrap_or_else(|e| e.into_inner());
    if registry.iter().any(|r| r.type_id == type_id) {
        return false;
    }
    registry.push(Registration {
        kind,
        type_id,
        downcast: downcast_to::<T>,
    });
    true
}

/// The vendor centroiding interface of `list` if it is a registered reader
/// list of `kind`.
pub fn as_vendor<'a>(
    kind: VendorCentroidingKind,
    list: &'a (dyn SpectrumList + 'static),
) -> Option<&'a dyn VendorCentroiding> {
    let registry = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
    registry
        .iter()
        .filter(|r| r.kind == kind)
        .find_map(|r| (r.downcast)(list))
}

/// pwiz constructor's detection: the last matching kind in pwiz order wins
/// (a list matches at most one kind).
pub(super) fn detect(list: &(dyn SpectrumList + 'static)) -> Option<VendorCentroidingKind> {
    VendorCentroidingKind::ALL
        .into_iter()
        .filter(|&k| as_vendor(k, list).is_some())
        .last()
}
