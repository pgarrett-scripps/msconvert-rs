use crate::Spectrum;
use anyhow::{Context, Result, bail, ensure};
use mzdata::{params::Param, prelude::*, spectrum::*};
use std::{
    collections::HashSet,
    fs::File,
    io::{BufRead, BufReader},
};

pub const PROTON: f64 = 1.007276466621;

/// MS1/MS2 text input. RTime is in minutes and Z mass is positive-ion M+H.
pub struct MsTextReader {
    source: BufReader<File>,
    pending: Option<String>,
    index: usize,
    level: u8,
    headers: Vec<(String, String)>,
    ranges: HashSet<(usize, usize)>,
}
impl MsTextReader {
    pub fn new(file: File, level: u8) -> Self {
        Self {
            source: BufReader::new(file),
            pending: None,
            index: 0,
            level,
            headers: Vec::new(),
            ranges: HashSet::new(),
        }
    }
    pub fn next_spectrum(&mut self) -> Result<Option<Spectrum>> {
        ensure!(matches!(self.level, 1 | 2), "Invalid MS text level");
        let mut d = SpectrumDescription {
            index: self.index,
            ms_level: self.level,
            signal_continuity: if self.level == 2 {
                SignalContinuity::Centroid
            } else {
                SignalContinuity::Unknown
            },
            ..Default::default()
        };
        let mut scan = ScanEvent::default();
        scan.add_param(Param::new_key_value(
            "msconvert-rs retention time absent",
            "true",
        ));
        scan.add_param(Param::new_key_value(
            "msconvert-rs injection time absent",
            "true",
        ));
        let mut active = false;
        let mut mz = Vec::new();
        let mut intensity = Vec::new();
        let mut precursor_mz: f64 = 0.0;
        let mut ions = Vec::new();
        let mut charge_seen = HashSet::new();
        let mut keys = HashSet::new();
        loop {
            let line = if let Some(line) = self.pending.take() {
                line
            } else {
                let mut line = String::new();
                if self.source.read_line(&mut line)? == 0 {
                    break;
                }
                line
            };
            let text = line.trim();
            if text.is_empty() || text.starts_with('#') {
                continue;
            }
            let fields: Vec<_> = text.split_whitespace().collect();
            match fields[0] {
                "H" => {
                    ensure!(
                        !active && self.index == 0 && fields.len() >= 3,
                        "MS text headers must precede spectra"
                    );
                    self.headers.push((fields[1].into(), fields[2..].join(" ")));
                }
                "S" => {
                    if active {
                        self.pending = Some(line);
                        break;
                    }
                    ensure!(
                        fields.len() == if self.level == 2 { 4 } else { 3 },
                        "Invalid MS text spectrum header"
                    );
                    let first = fields[1].parse::<usize>()?;
                    let last = fields[2].parse::<usize>()?;
                    ensure!(
                        first > 0 && first <= last && self.ranges.insert((first, last)),
                        "Invalid or repeated MS text scan range"
                    );
                    d.id = if first == last {
                        format!("scan={first}")
                    } else {
                        format!("scan={first} scanEnd={last}")
                    };
                    d.params.push(Param::new_key_value(
                        "MS text scan range",
                        format!("{first} {last}"),
                    ));
                    if self.level == 2 {
                        precursor_mz = fields[3].parse()?;
                        ensure!(
                            precursor_mz.is_finite() && precursor_mz > 0.0,
                            "Invalid MS2 precursor m/z"
                        );
                        d.params
                            .push(Param::new_key_value("MS2 S precursor m/z", precursor_mz));
                    }
                    active = true;
                }
                "I" => {
                    ensure!(active && fields.len() >= 3, "Invalid MS text metadata");
                    let key = fields[1];
                    let remainder = text.strip_prefix("I").unwrap().trim_start();
                    let value = remainder.strip_prefix(key).unwrap().trim_start();
                    ensure!(
                        keys.insert(key.to_owned()),
                        "Repeated MS text metadata: {key}"
                    );
                    match key {
                        "NativeID" => {
                            ensure!(!value.is_empty(), "Empty MS text native ID");
                            d.id = value.into()
                        }
                        "RTime" => {
                            ensure!(fields.len() == 3, "RTime must be a single value in minutes");
                            scan.start_time = fields[2].parse()?;
                            ensure!(
                                scan.start_time.is_finite() && scan.start_time >= 0.0,
                                "Invalid MS text retention time"
                            );
                            scan.params_mut()
                                .retain(|p| p.name != "msconvert-rs retention time absent");
                        }
                        "Representation" => {
                            d.signal_continuity = match value {
                                "profile" => SignalContinuity::Profile,
                                "centroid" => SignalContinuity::Centroid,
                                "unknown" => SignalContinuity::Unknown,
                                _ => bail!("Unsupported MS text representation: {value}"),
                            }
                        }
                        "Polarity" => {
                            d.polarity = match value {
                                "positive" => ScanPolarity::Positive,
                                "negative" => ScanPolarity::Negative,
                                "unknown" => ScanPolarity::Unknown,
                                _ => bail!("Invalid MS text polarity"),
                            }
                        }
                        _ => d
                            .params
                            .push(Param::new_key_value(format!("MS text I {key}"), value)),
                    }
                }
                "Z" => {
                    ensure!(
                        active && self.level == 2 && fields.len() == 3,
                        "Invalid MS2 charge record"
                    );
                    let charge = fields[1].parse::<i32>()?;
                    let mass = fields[2].parse::<f64>()?;
                    ensure!(
                        charge > 0 && charge_seen.insert(charge) && mass.is_finite() && mass > 0.0,
                        "Invalid or repeated MS2 positive charge hypothesis"
                    );
                    let ion_mz = (mass + f64::from(charge - 1) * PROTON) / f64::from(charge);
                    let mut ion = SelectedIon {
                        mz: ion_mz,
                        charge: Some(charge),
                        ..Default::default()
                    };
                    ion.add_param(Param::new_key_value("MS2 Z M+H", mass));
                    ion.add_param(Param::new_key_value("MS2 charge hypothesis", "true"));
                    ions.push(ion);
                }
                "D" => {
                    ensure!(
                        active && self.level == 2 && !ions.is_empty() && fields.len() >= 3,
                        "MS2 D metadata requires a preceding Z record"
                    );
                    ions.last_mut().unwrap().add_param(Param::new_key_value(
                        format!("MS2 D {}", fields[1]),
                        fields[2..].join(" "),
                    ));
                }
                _ => {
                    ensure!(active && fields.len() == 2, "Invalid MS text peak record");
                    let x = fields[0]
                        .parse::<f64>()
                        .context("Invalid MS text peak m/z")?;
                    let y = fields[1]
                        .parse::<f64>()
                        .context("Invalid MS text peak intensity")?;
                    ensure!(
                        x.is_finite() && x >= 0.0 && y.is_finite(),
                        "Nonfinite or invalid MS text peak"
                    );
                    mz.push(x);
                    intensity.push(y);
                }
            }
        }
        if !active {
            return Ok(None);
        }
        for (key, value) in &self.headers {
            d.params.push(Param::new_key_value(
                format!("MS text H {key}"),
                value.as_str(),
            ));
        }
        if self.level == 2 {
            if ions.is_empty() {
                ions.push(SelectedIon {
                    mz: precursor_mz,
                    ..Default::default()
                })
            } else {
                ensure!(
                    d.polarity != ScanPolarity::Negative,
                    "Positive MS2 Z charges conflict with negative polarity"
                );
                if !keys.contains("Polarity") {
                    d.polarity = ScanPolarity::Positive;
                }
            }
            for ion in &mut ions {
                ion.add_param(Param::new_key_value(
                    "msconvert-rs precursor intensity absent",
                    "true",
                ));
            }
            d.precursor.push(Precursor {
                ions,
                ..Default::default()
            });
        }
        d.acquisition.scans.push(scan);
        self.index += 1;
        let s =
            Spectrum::from_arrays_and_description(crate::readers::arrays64(&mz, &intensity)?, d);
        crate::validation::spectrum(&s)?;
        Ok(Some(s))
    }
}
