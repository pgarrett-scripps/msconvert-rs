// Ported from ProteoWizard pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp
// (filterCreator_sortScanTime) and SpectrumList_Sorter.cpp (SpectrumList_SorterPredicate_ScanStartTime)
// at ed8dc8a (Apache-2.0). See NOTICE.

//! `sortByScanTime`: reorder spectra by ascending first-scan start time.

use crate::error::{FilterError, Result};
use crate::factory::SpectrumFilterEntry;
use crate::spectrum_list_filter::Tribool;
use crate::spectrum_list_sorter::{SorterPredicate, SpectrumListSorter};
use msc_model::{MS_scan_start_time, MSData, Spectrum, SpectrumListPtr};
use std::sync::Arc;

/// pwiz `SpectrumList_SorterPredicate_ScanStartTime`. The key is the first
/// scan's start time in seconds, `None` when the scan list or time is missing.
pub struct ScanStartTimePredicate;

impl SorterPredicate for ScanStartTimePredicate {
    type Key = Option<f64>;

    fn key(&self, spectrum: &Spectrum) -> Result<Option<f64>> {
        if spectrum.scan_list.empty() {
            return Ok(None);
        }
        let Some(scan) = spectrum.scan_list.scans.first() else {
            // pwiz indexes scans[0] of a non-empty scanList; a list with only
            // params and no scans is treated as missing here
            return Ok(None);
        };
        let time = scan.cv_param(MS_scan_start_time);
        if time.empty() {
            return Ok(None);
        }
        Ok(Some(time.time_in_seconds().map_err(FilterError::from)?))
    }

    fn less(&self, lhs: &Option<f64>, rhs: &Option<f64>) -> Tribool {
        match (lhs, rhs) {
            (Some(l), Some(r)) => Some(l < r),
            _ => None,
        }
    }
}

fn create(_msd: &MSData, inner: SpectrumListPtr, _arg: &str) -> Result<SpectrumListPtr> {
    Ok(Arc::new(SpectrumListSorter::new(
        inner,
        &ScanStartTimePredicate,
    )?))
}

/// Registry entry.
pub const ENTRY: SpectrumFilterEntry = SpectrumFilterEntry {
    name: "sortByScanTime",
    usage: "",
    details: "This filter reorders spectra, sorting them by ascending scan start time.",
    create,
};

#[cfg(test)]
mod tests {
    // Ported from SpectrumListFactoryTest.cpp testWrapSortScanTime.
    use crate::factory::wrap;
    use crate::spectrum_list_filter::test_support::ids;
    use crate::tests::{edit_tiny_spectrum, tiny};
    use msc_model::*;

    #[test]
    fn wrap_sort_scan_time() {
        let mut msd = tiny();
        assert_eq!(msd.run.spectrum_list_ptr.as_ref().unwrap().size(), 5);
        edit_tiny_spectrum(&mut msd, 0, |s| {
            s.scan_list.scans[0].set(MS_scan_start_time, 35, UO_second)
        });
        edit_tiny_spectrum(&mut msd, 2, |s| {
            s.scan_list.scans[0].set(MS_scan_start_time, 0.5, UO_minute)
        });
        wrap(&mut msd, "sortByScanTime").unwrap();
        let sl = msd.run.spectrum_list_ptr.clone().unwrap();
        assert_eq!(sl.size(), 5);
        let ids = ids(&*sl);
        assert_eq!(ids[0], "scan=21");
        assert_eq!(ids[1], "scan=19");
        assert_eq!(ids[2], "sample=1 period=1 cycle=23 experiment=1");
        // spectra are re-indexed
        assert_eq!(sl.spectrum(1, false).unwrap().identity.index, 1);
        assert_eq!(sl.spectrum(1, false).unwrap().identity.id, "scan=19");
    }
}
