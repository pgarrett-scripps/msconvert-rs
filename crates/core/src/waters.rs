use super::{arrays, cv};
use crate::Spectrum;
use anyhow::{Context, Result, bail, ensure};
use mzdata::{
    params::{Param, Unit},
    spectrum::*,
};
use openwraw::{
    DecodedSpectrum,
    raw::extern_inf::{FunctionMode, Polarity},
};
use std::path::Path;

pub struct Waters {
    reader: openwraw::Reader,
    function: usize,
    scan: usize,
    index: usize,
}
impl Waters {
    pub fn new(path: &Path) -> Result<Self> {
        let table =
            openwraw::raw::functions_inf::FunctionTable::from_path(&path.join("_FUNCTNS.INF"))?;
        ensure!(
            !table.functions.is_empty(),
            "Waters bundle has no acquisition functions"
        );
        for function in &table.functions {
            for extension in ["IDX", "DAT"] {
                ensure!(
                    path.join(format!("_FUNC{:03}.{extension}", function.index))
                        .is_file(),
                    "Incomplete Waters function {}: missing {extension}",
                    function.index
                );
            }
        }
        let reader = openwraw::Reader::open(path)?;
        ensure!(
            reader.functions.len() == table.functions.len(),
            "Incomplete Waters function inventory"
        );
        for function in &reader.functions {
            ensure!(
                encoding_is_qualified(function.encoding),
                "Unsupported Waters decoding: independent vendor comparisons found incorrect peaks in Encoding A and incorrect profile/IMS classification in Encoding B. Encoding C is unqualified. Experimental opt-in cannot enable known incorrect decoding"
            );
            let mode = reader
                .extern_inf
                .functions
                .get(&function.index)
                .context("Waters function acquisition mode is absent")?
                .mode;
            ensure!(
                matches!(
                    mode,
                    FunctionMode::Ms
                        | FunctionMode::Reference
                        | FunctionMode::Msms
                        | FunctionMode::Daughter
                ),
                "Waters MSe and unknown function modes are not qualified, refusing guessed MS level"
            );
        }
        Ok(Self {
            reader,
            function: 0,
            scan: 0,
            index: 0,
        })
    }
    pub fn count(&self) -> usize {
        self.reader.functions.iter().map(|f| f.scan_count()).sum()
    }
    pub fn instrument(&self) -> Option<&str> {
        self.reader.header.instrument.as_deref()
    }
    pub fn next_spectrum(&mut self) -> Result<Option<Spectrum>> {
        while self.function < self.reader.functions.len()
            && self.scan == self.reader.functions[self.function].scan_count()
        {
            self.function += 1;
            self.scan = 0;
        }
        let Some(function) = self.reader.functions.get(self.function) else {
            return Ok(None);
        };
        let settings = self
            .reader
            .extern_inf
            .functions
            .get(&function.index)
            .context("Missing Waters mode")?;
        let record = self.reader.decode_scan(function.index, self.scan)?;
        let (mz, intensity, mobility) = match record.spectrum {
            DecodedSpectrum::Plain(s) => (s.mz, s.intensity, None),
            DecodedSpectrum::Ims(s) => (s.mz, s.intensity, Some(s.drift_time_ms)),
        };
        ensure!(
            mz.len() == intensity.len(),
            "Waters peak array length mismatch"
        );
        ensure!(
            mz.iter().all(|x| x.is_finite() && *x > 0.0)
                && intensity.iter().all(|x| x.is_finite() && *x >= 0.0),
            "Invalid Waters peak values"
        );
        let mut order: Vec<_> = (0..mz.len()).collect();
        order.sort_by(|a, b| mz[*a].total_cmp(&mz[*b]));
        let mut data = arrays(
            &order.iter().map(|i| mz[*i]).collect::<Vec<_>>(),
            &order.iter().map(|i| intensity[*i]).collect::<Vec<_>>(),
        )?;
        if let Some(mobility) = mobility {
            ensure!(
                mobility.len() == mz.len() && mobility.iter().all(|x| x.is_finite() && *x >= 0.0),
                "Invalid Waters drift time array"
            );
            let mut array = DataArray::from_name_and_type(
                &ArrayType::RawDriftTimeArray,
                BinaryDataArrayType::Float64,
            );
            array.unit = Unit::Millisecond;
            for i in &order {
                array.push(mobility[*i])?;
            }
            data.add(array);
        }
        let ms_level = match settings.mode {
            FunctionMode::Ms | FunctionMode::Reference => 1,
            FunctionMode::Msms | FunctionMode::Daughter => 2,
            _ => bail!("Unsupported Waters function mode"),
        };
        let mut description = SpectrumDescription {
            id: format!(
                "function={} process=0 scan={}",
                function.index,
                self.scan + 1
            ),
            index: self.index,
            ms_level,
            polarity: match self.reader.extern_inf.polarity {
                Some(Polarity::Positive) => ScanPolarity::Positive,
                Some(Polarity::Negative) => ScanPolarity::Negative,
                None => ScanPolarity::Unknown,
            },
            signal_continuity: SignalContinuity::Unknown,
            ..Default::default()
        };
        description.params.push(Param::new_key_value(
            "Waters function mode",
            format!("{:?}", settings.mode),
        ));
        description.params.push(Param::new_key_value(
            "Waters source encoding",
            format!("{:?}", function.encoding),
        ));
        description.params.push(Param::new_key_value(
            "Waters continuity policy",
            "unknown, decoder does not expose source profile/centroid flag",
        ));
        ensure!(
            record.retention_time_min.is_finite() && record.retention_time_min >= 0.0,
            "Invalid Waters retention time"
        );
        description.acquisition.scans.push(ScanEvent {
            start_time: record.retention_time_min as f64,
            ..Default::default()
        });
        if ms_level == 2 {
            let mut precursor = Precursor::default();
            if let Some(mz) = settings.set_mass_da {
                ensure!(mz.is_finite() && mz > 0.0, "Invalid Waters set mass");
                precursor.ions.push(SelectedIon {
                    mz,
                    ..Default::default()
                });
            }
            if let Some(energy) = record.collision_energy_ev {
                ensure!(
                    energy.is_finite() && energy >= 0.0,
                    "Invalid Waters collision energy"
                );
                precursor.activation.params.push(cv(
                    1000045,
                    "collision energy",
                    energy,
                    Unit::Electronvolt,
                ));
            }
            description.precursor.push(precursor);
        }
        self.scan += 1;
        self.index += 1;
        Ok(Some(Spectrum::from_arrays_and_description(
            data,
            description,
        )))
    }
}

fn encoding_is_qualified(encoding: openwraw::Encoding) -> bool {
    match encoding {
        openwraw::Encoding::A | openwraw::Encoding::B | openwraw::Encoding::C => false,
    }
}
