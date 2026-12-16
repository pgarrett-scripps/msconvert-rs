// Ported from ProteoWizard pwiz/data/vendor_readers/Thermo/ChromatogramList_Thermo.cpp and
// ChromatogramList_Thermo.hpp at ed8dc8a (Apache-2.0). See NOTICE.
//
// The RawFileReader chromatogram calls are mapped to sums over the MS controller's scans.
// Chromatograms of non-MS controllers (UV, CAD, pump pressure) are not readable with
// sage-plus-raw and are not produced (docs/differences/reader-thermo.md).

//! Chromatogram list over a Thermo RAW file.

use crate::detail::{ScanType, translate_polarity};
use crate::raw::RawFile;
use msc_io::ReaderConfig;
use msc_model::*;
use std::collections::HashMap;
use std::sync::Arc;

/// pwiz `ChromatogramList_Thermo::IndexEntry`.
#[derive(Clone, Debug)]
struct IndexEntry {
    identity: ChromatogramIdentity,
    chromatogram_type: CVID,
    /// MS1 full scans only (pwiz filter "Full ms"), for the TIC.
    ms1_only: bool,
    q1: f64,
    q3_offset: f64,
    polarity_type: CVID,
}

/// pwiz `ChromatogramList_Thermo`.
pub struct ChromatogramListThermo {
    base: ChromatogramListBase,
    raw: Arc<RawFile>,
    index: Vec<IndexEntry>,
    id_map: HashMap<String, usize>,
}

fn runtime(msg: impl Into<String>) -> Error {
    Error::runtime(msg.into())
}

/// `format("%.10g")` for the ids pwiz builds.
pub(crate) fn format_g10(v: f64) -> String {
    msc_model::lexical::format_g(v, 10)
}

impl ChromatogramListThermo {
    pub(crate) fn new(raw: Arc<RawFile>, config: &ReaderConfig) -> msc_io::Result<Self> {
        let mut list = ChromatogramListThermo {
            base: ChromatogramListBase::default(),
            raw,
            index: Vec::new(),
            id_map: HashMap::new(),
        };
        list.create_index(config)?;
        Ok(list)
    }

    pub(crate) fn set_data_processing_ptr(&mut self, dp: DataProcessingPtr) {
        self.base.dp = Some(dp);
    }

    fn add_chromatogram(&mut self, id: String, chromatogram_type: CVID) -> &mut IndexEntry {
        let index = self.index.len();
        self.id_map.insert(id.clone(), index);
        self.index.push(IndexEntry {
            identity: ChromatogramIdentity {
                index,
                id,
                ..Default::default()
            },
            chromatogram_type,
            ms1_only: false,
            q1: 0.0,
            q3_offset: 0.0,
            polarity_type: CVID_Unknown,
        });
        self.index.last_mut().expect("just pushed")
    }

    /// pwiz `createIndex` for the MS controller.
    fn create_index(&mut self, config: &ReaderConfig) -> msc_io::Result<()> {
        let raw = self.raw.clone();
        // skip this controller if it has no spectra
        if raw.raw.num_scans == 0 {
            return Ok(());
        }
        // support file-level TIC for all file types
        let ms1_only = config.global_chromatograms_are_ms1_only;
        self.add_chromatogram("TIC".into(), MS_TIC_chromatogram)
            .ms1_only = ms1_only;

        // for certain filter types, support additional chromatograms (pwiz getFilters():
        // the distinct filter strings, here in order of first use)
        let mut seen = std::collections::HashSet::new();
        for scan in raw.first_scan()..=raw.last_scan() {
            let info = raw.scan_info(scan)?;
            let filter = info.filter()?;
            if !seen.insert(filter) {
                continue;
            }
            match info.scan_type {
                ScanType::Srm => {
                    if config.srm_as_spectra {
                        continue;
                    }
                    return Err(msc_io::Error::Unsupported(format!(
                        "[ChromatogramList_Thermo] scan {scan}: SRM chromatograms are not supported"
                    )));
                }
                ScanType::Sim => {
                    // produce spectra rather than a chromatogram
                    if config.sim_as_spectra {
                        continue;
                    }
                    let polarity_type = translate_polarity(info.polarity_type());
                    let polarity = polarity_string_for_filter(polarity_type);
                    for (lo, hi) in info.scan_ranges() {
                        let q1 = (lo + hi) / 2.0;
                        let id = format!("{polarity}SIM SIC {}", format_g10(q1));
                        let ci = self.add_chromatogram(id, MS_SIM_chromatogram);
                        ci.q1 = q1;
                        ci.polarity_type = polarity_type;
                        // this should be q1Offset
                        ci.q3_offset = (hi - lo) / 2.0;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// TIC data: (time, TIC, MS order) of every MS scan (or every MS1 full scan).
    fn tic(&self, ms1_only: bool) -> Result<(Vec<f64>, Vec<f64>, Vec<i64>)> {
        let raw = &*self.raw;
        let mut t = Vec::new();
        let mut v = Vec::new();
        let mut l = Vec::new();
        for (i, entry) in raw.raw.scan_index.iter().enumerate() {
            let scan = raw.first_scan() + i as u32;
            let event = &raw.raw.scan_events[i];
            let ms_order = crate::raw::ms_order(event, scan).map_err(|e| runtime(e.to_string()))?;
            if ms1_only {
                let st = crate::raw::scan_type(event, scan).map_err(|e| runtime(e.to_string()))?;
                if ms_order != 1 || st != ScanType::Full {
                    continue;
                }
            }
            t.push(entry.start_time);
            v.push(entry.total_current);
            l.push(ms_order as i64);
        }
        Ok((t, v, l))
    }

    /// SIM data: summed intensity in `[q1 - offset, q1 + offset]` of each SIM scan that
    /// acquired that range.
    fn sim(&self, q1: f64, offset: f64) -> Result<(Vec<f64>, Vec<f64>)> {
        let raw = &*self.raw;
        let (lo, hi) = (q1 - offset, q1 + offset);
        let mut t = Vec::new();
        let mut v = Vec::new();
        for scan in raw.first_scan()..=raw.last_scan() {
            let info = raw.scan_info(scan).map_err(|e| runtime(e.to_string()))?;
            if info.scan_type != ScanType::Sim || info.ms_order != 1 {
                continue;
            }
            if !info
                .scan_ranges()
                .iter()
                .any(|&(a, b)| (a - lo).abs() < 1e-6 && (b - hi).abs() < 1e-6)
            {
                continue;
            }
            let (mz, intensity) = raw
                .mass_list(scan, false)
                .map_err(|e| runtime(e.to_string()))?;
            let sum: f64 = mz
                .iter()
                .zip(&intensity)
                .filter(|(m, _)| **m >= lo && **m <= hi)
                .map(|(_, i)| *i)
                .sum();
            t.push(info.entry.start_time);
            v.push(sum);
        }
        Ok((t, v))
    }
}

/// pwiz vendor_api `polarityStringForFilter`: no prefix for positive (observed: "SIM SIC 433"),
/// "- " for negative (not observed).
fn polarity_string_for_filter(polarity: CVID) -> &'static str {
    if polarity == MS_negative_scan {
        "- "
    } else {
        ""
    }
}

impl ChromatogramList for ChromatogramListThermo {
    fn size(&self) -> usize {
        self.index.len()
    }

    fn chromatogram_identity(&self, index: usize) -> Result<&ChromatogramIdentity> {
        self.index.get(index).map(|e| &e.identity).ok_or_else(|| {
            runtime(format!(
                "[ChromatogramList_Thermo::chromatogramIdentity()] Bad index: {index}"
            ))
        })
    }

    fn find(&self, id: &str) -> usize {
        self.id_map.get(id).copied().unwrap_or(self.index.len())
    }

    fn chromatogram(&self, index: usize, get_binary_data: bool) -> Result<ChromatogramPtr> {
        self.chromatogram_with_detail(
            index,
            if get_binary_data {
                DetailLevel::FullData
            } else {
                DetailLevel::FullMetadata
            },
        )
    }

    fn chromatogram_with_detail(
        &self,
        index: usize,
        detail_level: DetailLevel,
    ) -> Result<ChromatogramPtr> {
        let ci = self.index.get(index).ok_or_else(|| {
            runtime(format!(
                "[ChromatogramList_Thermo::chromatogram()] Bad index: {index}"
            ))
        })?;
        let mut result = Chromatogram::default();
        result.identity.index = ci.identity.index;
        result.identity.id = ci.identity.id.clone();
        result.set_cv(ci.chromatogram_type);
        if ci.polarity_type != CVID_Unknown {
            result.set_cv(ci.polarity_type);
        }
        let get_binary_data = detail_level == DetailLevel::FullData;
        let wrap = |e: Error| {
            runtime(format!(
                "[ChromatogramList_Thermo::chromatogram()] Error retrieving chromatogram \"{}\": {e}",
                ci.identity.id
            ))
        };

        if ci.chromatogram_type == MS_TIC_chromatogram {
            if detail_level < DetailLevel::FullMetadata {
                return Ok(Arc::new(result));
            }
            let (t, v, levels) = self.tic(ci.ms1_only).map_err(wrap)?;
            if get_binary_data {
                result
                    .set_time_intensity_arrays(&t, &v, UO_minute, MS_number_of_detector_counts)
                    .map_err(wrap)?;
                let mut ms_level_array = IntegerDataArray::default();
                ms_level_array.set(
                    MS_non_standard_data_array,
                    "ms level",
                    UO_dimensionless_unit,
                );
                ms_level_array.data = levels;
                result
                    .integer_data_array_ptrs
                    .push(Arc::new(ms_level_array));
            } else {
                result.default_array_length = t.len();
            }
        } else if ci.chromatogram_type == MS_SIM_chromatogram {
            result
                .precursor
                .isolation_window
                .set(MS_isolation_window_target_m_z, ci.q1, MS_m_z);
            result.precursor.isolation_window.set(
                MS_isolation_window_lower_offset,
                ci.q3_offset,
                MS_m_z,
            );
            result.precursor.isolation_window.set(
                MS_isolation_window_upper_offset,
                ci.q3_offset,
                MS_m_z,
            );
            if detail_level < DetailLevel::FullMetadata {
                return Ok(Arc::new(result));
            }
            let (t, v) = self.sim(ci.q1, ci.q3_offset).map_err(wrap)?;
            if get_binary_data {
                result
                    .set_time_intensity_arrays(&t, &v, UO_minute, MS_number_of_detector_counts)
                    .map_err(wrap)?;
            } else {
                result.default_array_length = t.len();
            }
        }
        Ok(Arc::new(result))
    }

    fn data_processing_ptr(&self) -> Option<DataProcessingPtr> {
        self.base.data_processing_ptr()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids_use_ten_significant_digits() {
        assert_eq!(super::format_g10(433.0), "433");
        assert_eq!(super::format_g10(649.0), "649");
        assert_eq!(super::format_g10(522.987_607), "522.987607");
    }
}
