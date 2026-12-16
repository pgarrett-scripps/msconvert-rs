// Ported from ProteoWizard pwiz/data/vendor_readers/Waters/ChromatogramList_Waters.cpp and
// ChromatogramList_Waters.hpp at ed8dc8a (Apache-2.0). See NOTICE.
//
// Only the file-level TIC is produced. MRM (SRM), SIR (SIM) and analog-channel chromatograms
// are not reconstructed: acquisitions that have them fail at read time
// (docs/differences/reader-waters.md).

//! Chromatogram list over a Waters `.raw` directory.

use crate::detail::translate_function_type;
use crate::raw::{RawData, unsupported};
use msc_io::ReaderConfig;
use msc_model::*;
use std::collections::HashMap;
use std::sync::Arc;

/// pwiz `ChromatogramList_Waters`.
pub struct ChromatogramListWaters {
    base: ChromatogramListBase,
    raw: Arc<RawData>,
    config: ReaderConfig,
    index: Vec<ChromatogramIdentity>,
    id_map: HashMap<String, usize>,
}

fn runtime(msg: impl Into<String>) -> Error {
    Error::runtime(msg.into())
}

fn io_err(e: msc_io::Error) -> Error {
    runtime(e.to_string())
}

impl ChromatogramListWaters {
    pub(crate) fn new(raw: Arc<RawData>, config: &ReaderConfig) -> msc_io::Result<Self> {
        let mut list = ChromatogramListWaters {
            base: ChromatogramListBase::default(),
            raw,
            config: config.clone(),
            index: Vec::new(),
            id_map: HashMap::new(),
        };
        list.create_index()?;
        Ok(list)
    }

    pub(crate) fn set_data_processing_ptr(&mut self, dp: DataProcessingPtr) {
        self.base.dp = Some(dp);
    }

    /// pwiz `createIndex`: the TIC, then one chromatogram per MRM transition or SIR mass, then
    /// one per analog channel. Everything after the TIC fails closed.
    fn create_index(&mut self) -> msc_io::Result<()> {
        self.index.push(ChromatogramIdentity {
            index: 0,
            id: "TIC".into(),
            ..Default::default()
        });
        self.id_map.insert("TIC".into(), 0);

        for f in &self.raw.functions {
            let (_, spectrum_type) = translate_function_type(f.function_type(), f.number)?;
            if spectrum_type != MS_SRM_spectrum && spectrum_type != MS_SIM_spectrum {
                continue;
            }
            if spectrum_type == MS_SRM_spectrum && self.config.srm_as_spectra {
                continue;
            }
            return Err(unsupported(format!(
                "[ChromatogramList_Waters] function {}: {} chromatograms are not supported",
                f.number,
                if spectrum_type == MS_SRM_spectrum {
                    "MRM (SRM)"
                } else {
                    "SIR (SIM)"
                }
            )));
        }
        if self.raw.has_analog_channels() {
            return Err(unsupported(
                "[ChromatogramList_Waters] analog-channel chromatograms (_CHROnnn.DAT) are not supported",
            ));
        }
        Ok(())
    }

    /// The file-level TIC: (time, intensity, function number) of every scan, by time.
    fn tic(&self) -> msc_io::Result<Vec<(f32, f32, i64)>> {
        let raw = &*self.raw;
        let mut full_file_tic: Vec<(f32, f32, i64)> = Vec::new();
        for f in &raw.functions {
            let function = f.number as i32 - 1;
            if self.config.global_chromatograms_are_ms1_only {
                let (_, spectrum_type) = translate_function_type(f.function_type(), f.number)?;
                if spectrum_type != MS_MS1_spectrum {
                    continue;
                }
                // heuristic to detect high-energy MSe function
                if function == 1 {
                    let collision_energy = raw.sts_stat(1, 0, "Collision Energy")?.unwrap_or(0.0);
                    // pwiz never parses the function-1 value, so it stays 0
                    let collision_energy_function1 = 0.0;
                    if collision_energy > collision_energy_function1 {
                        // MSe high energy is pseudo-MS2, exclude from MS1-only TIC
                        continue;
                    }
                }
            }
            let (times, intensities) = raw.times_and_tics(function)?;
            full_file_tic.extend(
                times
                    .iter()
                    .zip(&intensities)
                    .map(|(&t, &i)| (t, i, i64::from(f.number))),
            );
        }
        // multimap<double, ...> keyed by time: stable by insertion for equal times
        full_file_tic.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(full_file_tic)
    }
}

impl ChromatogramList for ChromatogramListWaters {
    fn size(&self) -> usize {
        self.index.len()
    }

    fn chromatogram_identity(&self, index: usize) -> Result<&ChromatogramIdentity> {
        self.index.get(index).ok_or_else(|| {
            runtime(format!(
                "[ChromatogramList_Waters::chromatogramIdentity()] Bad index: {index}"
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
                "[ChromatogramList_Waters::chromatogram()] Bad index: {index}"
            ))
        })?;
        let mut result = Chromatogram::default();
        result.identity.index = index;
        result.identity.id = ci.id.clone();
        result.set_cv(MS_TIC_chromatogram);
        if detail_level < DetailLevel::FullMetadata {
            return Ok(Arc::new(result));
        }
        let tic = self.tic().map_err(io_err)?;
        result.set_time_intensity_arrays(&[], &[], UO_minute, MS_number_of_detector_counts)?;
        if detail_level == DetailLevel::FullData {
            let t: Vec<f64> = tic.iter().map(|p| f64::from(p.0)).collect();
            let v: Vec<f64> = tic.iter().map(|p| f64::from(p.1)).collect();
            result.set_time_intensity_arrays(&t, &v, UO_minute, MS_number_of_detector_counts)?;
            let mut function_array = IntegerDataArray::default();
            function_array.set(
                MS_non_standard_data_array,
                "function",
                UO_dimensionless_unit,
            );
            function_array.data = tic.iter().map(|p| p.2).collect();
            result
                .integer_data_array_ptrs
                .push(Arc::new(function_array));
        }
        result.default_array_length = tic.len();
        Ok(Arc::new(result))
    }

    fn data_processing_ptr(&self) -> Option<DataProcessingPtr> {
        self.base.data_processing_ptr()
    }
}
