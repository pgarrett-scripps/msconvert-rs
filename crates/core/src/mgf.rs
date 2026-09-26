use crate::Spectrum;
use anyhow::{Context, Result, ensure};
use mzdata::{params::Param, prelude::*, spectrum::*};
use std::{
    fs::File,
    io::{BufRead, BufReader},
};

pub struct MgfReader {
    source: BufReader<File>,
    index: usize,
}
impl MgfReader {
    pub fn new(file: File) -> Self {
        Self {
            source: BufReader::new(file),
            index: 0,
        }
    }
    pub fn next_spectrum(&mut self) -> Result<Option<Spectrum>> {
        let mut active = false;
        let mut mz = Vec::new();
        let mut intensity = Vec::new();
        let mut d = SpectrumDescription {
            index: self.index,
            id: format!("index={}", self.index),
            ms_level: 2,
            signal_continuity: SignalContinuity::Centroid,
            ..Default::default()
        };
        let mut ion = SelectedIon::default();
        ion.add_param(Param::new_key_value(
            "msconvert-rs precursor intensity absent",
            "true",
        ));
        let mut scan = ScanEvent::default();
        scan.add_param(Param::new_key_value(
            "msconvert-rs retention time absent",
            "true",
        ));
        scan.add_param(Param::new_key_value(
            "msconvert-rs injection time absent",
            "true",
        ));
        let mut precursor_seen = false;
        let mut keys = std::collections::HashSet::new();
        let mut line = String::new();
        loop {
            line.clear();
            if self.source.read_line(&mut line)? == 0 {
                ensure!(!active, "Truncated MGF spectrum");
                return Ok(None);
            }
            let text = line.trim();
            if text.is_empty() || text.starts_with(['#', '!', ';']) {
                continue;
            }
            if text == "BEGIN IONS" {
                ensure!(!active, "Nested MGF spectrum");
                active = true;
                continue;
            }
            if text == "END IONS" {
                ensure!(active, "Unexpected MGF terminator");
                ensure!(precursor_seen, "MGF spectrum has no PEPMASS");
                d.acquisition.scans.push(scan);
                d.precursor.push(Precursor {
                    ions: vec![ion],
                    ..Default::default()
                });
                self.index += 1;
                return Ok(Some(Spectrum::from_arrays_and_description(
                    crate::readers::arrays64(&mz, &intensity)?,
                    d,
                )));
            }
            if !active {
                anyhow::bail!(
                    "Global MGF parameters are unsupported. Put metadata inside each BEGIN IONS block"
                )
            }
            if let Some((key, value)) = text.split_once('=') {
                let key = key.trim().to_ascii_uppercase();
                let value = value.trim();
                ensure!(keys.insert(key.clone()), "Repeated MGF field: {key}");
                match key.as_str() {
                    "TITLE" => d.id = value.into(),
                    "RTINSECONDS" => {
                        scan.start_time = value.parse::<f64>()? / 60.0;
                        scan.params_mut()
                            .retain(|p| p.name != "msconvert-rs retention time absent");
                    }
                    "PEPMASS" => {
                        let fields: Vec<_> = value.split_whitespace().collect();
                        ensure!(!fields.is_empty() && fields.len() <= 2, "Invalid PEPMASS");
                        ion.mz = fields[0].parse()?;
                        ensure!(ion.mz.is_finite() && ion.mz > 0.0, "Invalid PEPMASS");
                        if fields.len() == 2 {
                            ion.params_mut()
                                .retain(|p| p.name != "msconvert-rs precursor intensity absent");
                            let abundance = fields[1].parse::<f64>()?;
                            ensure!(abundance.is_finite(), "Invalid precursor intensity");
                            ensure!(
                                (abundance as f32).is_finite(),
                                "Precursor intensity exceeds metadata range"
                            );
                            ion.intensity = abundance as f32;
                            ion.params_mut().push(Param::new_key_value(
                                "source precursor intensity f64",
                                abundance,
                            ));
                        }
                        precursor_seen = true;
                    }
                    "CHARGE" => {
                        let negative = value.ends_with('-');
                        let digits = value.trim_end_matches(['+', '-']);
                        let charge = digits
                            .parse::<i32>()
                            .context("Multiple or malformed MGF charges are unsupported")?;
                        ensure!(charge > 0, "Invalid MGF charge");
                        ion.charge = Some(if negative { -charge } else { charge });
                        d.polarity = if negative {
                            ScanPolarity::Negative
                        } else {
                            ScanPolarity::Positive
                        };
                    }
                    _ => d
                        .params
                        .push(Param::new_key_value(format!("MGF {key}"), value)),
                }
            } else {
                let fields: Vec<_> = text.split_whitespace().collect();
                ensure!(fields.len() == 2, "MGF peak annotations are unsupported");
                mz.push(fields[0].parse::<f64>()?);
                intensity.push(fields[1].parse::<f64>()?);
            }
        }
    }
}
