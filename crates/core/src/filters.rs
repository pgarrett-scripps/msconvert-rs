use crate::Spectrum;
use anyhow::{Result, bail, ensure};
use mzdata::{
    params::Param,
    prelude::*,
    spectrum::{ArrayType, IsolationWindowState, ScanPolarity},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntegerSet(pub Vec<(i64, i64)>);
impl IntegerSet {
    pub fn parse(value: &str, minimum: i64) -> Result<Self> {
        let mut ranges = Vec::new();
        let bracket = value.starts_with('[');
        if bracket {
            ensure!(value.ends_with(']'), "Unclosed integer range");
            let inner = &value[1..value.len() - 1];
            let (a, b) = inner
                .split_once(',')
                .ok_or_else(|| anyhow::anyhow!("Integer ranges use [MIN,MAX]"))?;
            let a = if a.trim().is_empty() {
                minimum
            } else {
                a.trim().parse()?
            };
            let b = if b.trim().is_empty() {
                i64::MAX
            } else {
                b.trim().parse()?
            };
            ensure!(a >= minimum && b >= a, "Invalid integer range");
            ranges.push((a, b));
        } else {
            for part in value.split(',') {
                let delimiter = part
                    .char_indices()
                    .skip(1)
                    .find(|(_, c)| *c == '-')
                    .map(|(i, _)| i);
                let (a, b) = if let Some(i) = delimiter {
                    let a = part[..i].parse::<i64>()?;
                    let b = if part[i + 1..].is_empty() {
                        i64::MAX
                    } else {
                        part[i + 1..].parse()?
                    };
                    (a, b)
                } else {
                    let n = part.parse::<i64>()?;
                    (n, n)
                };
                ensure!(a >= minimum && b >= a, "Invalid integer set");
                ranges.push((a, b));
            }
        }
        ensure!(!ranges.is_empty(), "Empty integer set");
        Ok(Self(ranges))
    }
    pub fn contains(&self, value: i64) -> bool {
        self.0.iter().any(|(a, b)| (*a..=*b).contains(&value))
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegerField {
    MsLevel,
    Index,
    ScanNumber,
    ChargeState,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThresholdMode {
    Count,
    CountAfterTies,
    BpiRelative,
    TicRelative,
    TicCutoff,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Filter {
    MsLevel {
        min: u8,
        max: u8,
    },
    IntegerSelection {
        field: IntegerField,
        values: IntegerSet,
    },
    ScanTime {
        min_seconds: f64,
        max_seconds: f64,
    },
    MzWindow {
        min: f64,
        max: f64,
    },
    Threshold {
        minimum: f64,
    },
    RelativeThreshold {
        mode: ThresholdMode,
        value: f64,
    },
    Polarity {
        value: i8,
    },
    Activation {
        accession: u32,
    },
    PrecursorMz {
        min: f64,
        max: f64,
    },
    IsolationWindow {
        min: f64,
        max: f64,
    },
    MinPeakCount {
        minimum: usize,
    },
    TitleMaker {
        template: String,
    },
    NativeCentroid {
        minimum_intensity: f64,
    },
}
impl Filter {
    pub fn requires_experimental(&self) -> bool {
        matches!(self, Self::NativeCentroid { .. })
    }
    pub fn registry() -> serde_json::Value {
        serde_json::json!([
            {"name":"msLevel","syntax":"msLevel 1,2-3 or msLevel [1,3]","policy":"inclusive integer set"},
            {"name":"index","syntax":"index 0,2-5","policy":"zero-based input index"},
            {"name":"scanNumber","syntax":"scanNumber 1-100","policy":"native scan= token required, never substitutes index"},
            {"name":"chargeState","syntax":"chargeState 2-4","policy":"any selected ion, missing charge excluded"},
            {"name":"scanTime","syntax":"scanTime [60,120]","policy":"seconds, missing time is an error"},
            {"name":"mzWindow","syntax":"mzWindow [100,1000]","policy":"inclusive peak m/z range"},
            {"name":"polarity","syntax":"polarity positive|negative|unknown"},
            {"name":"activation","syntax":"activation CID|HCD|ETD|ECD|PQD|UVPD","policy":"known explicit CV methods only"},
            {"name":"precursorMz","syntax":"precursorMz [400,800]","policy":"any selected ion, missing precursor excluded"},
            {"name":"isolationWindow","syntax":"isolationWindow [400,800]","policy":"closed overlap with known isolation window"},
            {"name":"minPeakCount","syntax":"minPeakCount 10","policy":"current decoded peak count"},
            {"name":"threshold","syntax":"threshold absolute|count|count-after-ties|bpi-relative|tic-relative|tic-cutoff VALUE [most-intense]","policy":"relative values are fractions in [0,1], exact count ties use original peak order"},
            {"name":"titleMaker","syntax":"titleMaker <NativeID>.<Index>.<ChargeState>","policy":"MGF output title only, native ID preserved. Tokens: NativeID, Index, ScanNumber, ChargeState, PrecursorMZ"},
            {"name":"peakPicking","syntax":"peakPicking native-local-max [MIN_INTENSITY]","status":"experimental","algorithm":"native-local-max-v1","policy":"observed profile samples, three-point log parabola, no vendor or CWT equivalence"}
        ])
    }
    pub fn parse(value: &str) -> Result<Self> {
        let (name, rest) = value
            .trim()
            .split_once(char::is_whitespace)
            .ok_or_else(|| anyhow::anyhow!("Filter requires arguments"))?;
        let rest = rest.trim();
        let words: Vec<_> = rest.split_whitespace().collect();
        match name {
            "msLevel" | "index" | "scanNumber" | "chargeState" => {
                let (field, minimum) = match name {
                    "msLevel" => (IntegerField::MsLevel, 1),
                    "index" => (IntegerField::Index, 0),
                    "scanNumber" => (IntegerField::ScanNumber, 1),
                    _ => (IntegerField::ChargeState, i32::MIN as i64),
                };
                Ok(Self::IntegerSelection {
                    field,
                    values: IntegerSet::parse(rest, minimum)?,
                })
            }
            "scanTime" | "mzWindow" | "precursorMz" | "isolationWindow" => {
                let (min, max) = float_range(rest)?;
                Ok(match name {
                    "scanTime" => Self::ScanTime {
                        min_seconds: min,
                        max_seconds: max,
                    },
                    "mzWindow" => Self::MzWindow { min, max },
                    "precursorMz" => Self::PrecursorMz { min, max },
                    _ => Self::IsolationWindow { min, max },
                })
            }
            "polarity" => Ok(Self::Polarity {
                value: match rest {
                    "positive" | "+" => 1,
                    "negative" | "-" => -1,
                    "unknown" => 0,
                    _ => bail!("Unknown polarity"),
                },
            }),
            "activation" => Ok(Self::Activation {
                accession: match rest.to_ascii_uppercase().as_str() {
                    "CID" => 1000133,
                    "HCD" => 1000422,
                    "ETD" => 1000598,
                    "ECD" => 1000250,
                    "PQD" => 1000599,
                    "UVPD" => 1003246,
                    _ => bail!("Unsupported activation selector"),
                },
            }),
            "minPeakCount" => Ok(Self::MinPeakCount {
                minimum: rest.parse()?,
            }),
            "titleMaker" => {
                validate_template(rest)?;
                Ok(Self::TitleMaker {
                    template: rest.into(),
                })
            }
            "threshold" => {
                ensure!(
                    words.len() == 2 || (words.len() == 3 && words[2] == "most-intense"),
                    "Use threshold MODE VALUE [most-intense]"
                );
                let value = words[1].parse::<f64>()?;
                ensure!(
                    value.is_finite() && value >= 0.0,
                    "Invalid intensity threshold"
                );
                if words[0] == "absolute" {
                    return Ok(Self::Threshold { minimum: value });
                }
                let mode = match words[0] {
                    "count" | "topN" => ThresholdMode::Count,
                    "count-after-ties" => ThresholdMode::CountAfterTies,
                    "bpi-relative" => ThresholdMode::BpiRelative,
                    "tic-relative" => ThresholdMode::TicRelative,
                    "tic-cutoff" => ThresholdMode::TicCutoff,
                    _ => bail!("Unsupported threshold mode"),
                };
                match mode {
                    ThresholdMode::Count | ThresholdMode::CountAfterTies => ensure!(
                        value.fract() == 0.0 && value < usize::MAX as f64,
                        "Peak count must be an integer"
                    ),
                    _ => ensure!(
                        value <= 1.0,
                        "Relative threshold must be a fraction in [0,1]"
                    ),
                }
                Ok(Self::RelativeThreshold { mode, value })
            }
            "peakPicking" => {
                ensure!(
                    words.first() == Some(&"native-local-max"),
                    "Vendor and CWT peak picking are unsupported. Use explicit experimental peakPicking native-local-max or --stored-centroids for stored Thermo peaks"
                );
                ensure!(
                    words.len() <= 2,
                    "Use peakPicking native-local-max [MIN_INTENSITY]"
                );
                let minimum_intensity = words
                    .get(1)
                    .map(|v| v.parse::<f64>())
                    .transpose()?
                    .unwrap_or(0.0);
                ensure!(
                    minimum_intensity.is_finite() && minimum_intensity >= 0.0,
                    "Invalid centroid intensity threshold"
                );
                Ok(Self::NativeCentroid { minimum_intensity })
            }
            _ => bail!("Unsupported filter: {value}. See filter-help for supported grammar"),
        }
    }
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::MsLevel { min, max } => ensure!(*min > 0 && max >= min, "Invalid MS-level range"),
            Self::IntegerSelection { field, values } => {
                ensure!(!values.0.is_empty(), "Empty integer set");
                let minimum = match field {
                    IntegerField::MsLevel | IntegerField::ScanNumber => 1,
                    IntegerField::Index => 0,
                    IntegerField::ChargeState => i32::MIN as i64,
                };
                ensure!(
                    values.0.iter().all(|(a, b)| *a >= minimum && b >= a),
                    "Invalid integer set"
                );
            }
            Self::ScanTime {
                min_seconds: min,
                max_seconds: max,
            }
            | Self::MzWindow { min, max }
            | Self::PrecursorMz { min, max }
            | Self::IsolationWindow { min, max } => ensure!(
                min.is_finite() && max.is_finite() && *min >= 0.0 && max >= min,
                "Invalid filter range"
            ),
            Self::Threshold { minimum }
            | Self::NativeCentroid {
                minimum_intensity: minimum,
            } => ensure!(
                minimum.is_finite() && *minimum >= 0.0,
                "Invalid intensity threshold"
            ),
            Self::RelativeThreshold { mode, value } => {
                ensure!(value.is_finite() && *value >= 0.0, "Invalid threshold");
                match mode {
                    ThresholdMode::Count | ThresholdMode::CountAfterTies => ensure!(
                        value.fract() == 0.0 && *value < usize::MAX as f64,
                        "Invalid peak count"
                    ),
                    _ => ensure!(
                        *value <= 1.0,
                        "Relative threshold must be a fraction in [0,1]"
                    ),
                }
            }
            Self::Polarity { value } => ensure!((-1..=1).contains(value), "Invalid polarity"),
            Self::TitleMaker { template } => validate_template(template)?,
            _ => {}
        }
        Ok(())
    }
    pub fn apply(&self, spectrum: &mut Spectrum) -> Result<bool> {
        self.validate()?;
        match self {
            Self::MsLevel { min, max } => Ok((*min..=*max).contains(&spectrum.ms_level())),
            Self::IntegerSelection { field, values } => Ok(match field {
                IntegerField::MsLevel => values.contains(spectrum.ms_level() as i64),
                IntegerField::Index => values.contains(spectrum.index() as i64),
                IntegerField::ScanNumber => {
                    native_scan_number(spectrum.id()).is_some_and(|n| values.contains(n))
                }
                IntegerField::ChargeState => spectrum
                    .description
                    .precursor
                    .iter()
                    .flat_map(|p| &p.ions)
                    .any(|i| i.charge.is_some_and(|c| values.contains(c as i64))),
            }),
            Self::ScanTime {
                min_seconds,
                max_seconds,
            } => {
                let scan = spectrum
                    .description
                    .acquisition
                    .scans
                    .first()
                    .ok_or_else(|| anyhow::anyhow!("scanTime requires known retention time"))?;
                ensure!(
                    !scan
                        .params()
                        .iter()
                        .any(|p| p.name == "msconvert-rs retention time absent"),
                    "scanTime requires known retention time in {}",
                    spectrum.id()
                );
                Ok((*min_seconds..=*max_seconds).contains(&(scan.start_time * 60.0)))
            }
            Self::Polarity { value } => Ok(match spectrum.polarity() {
                ScanPolarity::Positive => *value == 1,
                ScanPolarity::Negative => *value == -1,
                ScanPolarity::Unknown => *value == 0,
            }),
            Self::Activation { accession } => Ok(spectrum.description.precursor.iter().any(|p| {
                p.activation
                    .params
                    .iter()
                    .any(|p| p.accession == Some(*accession))
                    || p.activation.methods().iter().any(|method| {
                        let param: Param = (*method).into();
                        param.accession == Some(*accession)
                    })
            })),
            Self::PrecursorMz { min, max } => Ok(spectrum
                .description
                .precursor
                .iter()
                .flat_map(|p| &p.ions)
                .any(|i| (*min..=*max).contains(&i.mz))),
            Self::IsolationWindow { min, max } => {
                Ok(spectrum.description.precursor.iter().any(|p| {
                    let w = &p.isolation_window;
                    matches!(
                        w.flags,
                        IsolationWindowState::Complete | IsolationWindowState::Explicit
                    ) && f64::from(w.lower_bound) <= *max
                        && f64::from(w.upper_bound) >= *min
                }))
            }
            Self::MinPeakCount { minimum } => Ok(spectrum
                .raw_arrays()
                .ok_or_else(|| anyhow::anyhow!("Peak count requires arrays"))?
                .mzs()?
                .len()
                >= *minimum),
            Self::TitleMaker { template } => {
                let title = render_title(template, spectrum)?;
                spectrum
                    .description
                    .params
                    .retain(|p| p.name != "msconvert-rs output title");
                spectrum
                    .description
                    .params
                    .push(Param::new_key_value("msconvert-rs output title", title));
                Ok(true)
            }
            Self::NativeCentroid { minimum_intensity } => {
                crate::centroid::apply(spectrum, *minimum_intensity)?;
                Ok(true)
            }
            Self::MzWindow { .. } | Self::Threshold { .. } | Self::RelativeThreshold { .. } => {
                let arrays = spectrum
                    .raw_arrays()
                    .ok_or_else(|| anyhow::anyhow!("Filtering requires decoded arrays"))?;
                ensure!(
                    arrays.len() == 2,
                    "Peak filtering of spectra with additional arrays is not supported"
                );
                let mz = arrays.mzs()?.to_vec();
                let intensity = arrays
                    .get(&ArrayType::IntensityArray)
                    .ok_or_else(|| anyhow::anyhow!("Missing intensities"))?
                    .to_f64()?
                    .to_vec();
                ensure!(
                    mz.len() == intensity.len(),
                    "Peak arrays have different lengths"
                );
                ensure!(
                    intensity.iter().all(|v| v.is_finite()),
                    "Nonfinite intensity in peak filter"
                );
                let keep = match self {
                    Self::MzWindow { min, max } => {
                        mz.iter().map(|v| (*min..=*max).contains(v)).collect()
                    }
                    Self::Threshold { minimum } => {
                        intensity.iter().map(|v| *v >= *minimum).collect()
                    }
                    Self::RelativeThreshold { mode, value } => {
                        threshold_mask(&intensity, *mode, *value)?
                    }
                    _ => unreachable!(),
                };
                let selected: Vec<_> = mz
                    .into_iter()
                    .zip(intensity)
                    .zip(keep)
                    .filter_map(|(pair, keep)| keep.then_some(pair))
                    .collect();
                let (m, y): (Vec<_>, Vec<_>) = selected.into_iter().unzip();
                replace_arrays(spectrum, &m, &y)?;
                Ok(true)
            }
        }
    }
}

pub(crate) fn replace_arrays(spectrum: &mut Spectrum, mz: &[f64], intensity: &[f64]) -> Result<()> {
    spectrum.arrays = Some(crate::readers::arrays64(mz, intensity)?);
    spectrum.peaks = None;
    spectrum.deconvoluted_peaks = None;
    spectrum
        .description
        .params
        .retain(|p| !matches!(p.accession, Some(1000285 | 1000504 | 1000505)));
    Ok(())
}
fn threshold_mask(intensity: &[f64], mode: ThresholdMode, value: f64) -> Result<Vec<bool>> {
    ensure!(
        intensity.iter().all(|v| *v >= 0.0),
        "Relative/count intensity thresholds require nonnegative intensities"
    );
    let mut keep = vec![false; intensity.len()];
    let maximum = intensity.iter().copied().fold(0.0_f64, f64::max);
    let scaled: Vec<_> = intensity
        .iter()
        .map(|v| if maximum > 0.0 { v / maximum } else { 0.0 })
        .collect();
    let total: f64 = scaled.iter().sum();
    match mode {
        ThresholdMode::BpiRelative => keep
            .iter_mut()
            .zip(&scaled)
            .for_each(|(k, v)| *k = maximum == 0.0 || *v >= value),
        ThresholdMode::TicRelative => keep
            .iter_mut()
            .zip(&scaled)
            .for_each(|(k, v)| *k = *v >= total * value),
        _ => {
            let mut order: Vec<_> = (0..intensity.len()).collect();
            order.sort_by(|a, b| intensity[*b].total_cmp(&intensity[*a]).then(a.cmp(b)));
            let count = match mode {
                ThresholdMode::Count | ThresholdMode::CountAfterTies => {
                    (value as usize).min(order.len())
                }
                ThresholdMode::TicCutoff => {
                    let mut count = 0;
                    let mut cumulative = 0.0;
                    while count < order.len() && cumulative < total * value {
                        cumulative += scaled[order[count]];
                        count += 1;
                    }
                    count
                }
                _ => unreachable!(),
            };
            for i in order.iter().take(count) {
                keep[*i] = true;
            }
            if matches!(mode, ThresholdMode::CountAfterTies) && count > 0 {
                let boundary = intensity[order[count - 1]];
                for i in order
                    .iter()
                    .skip(count)
                    .take_while(|i| intensity[**i] == boundary)
                {
                    keep[*i] = true;
                }
            }
        }
    }
    Ok(keep)
}
fn float_range(value: &str) -> Result<(f64, f64)> {
    let parts: Vec<_> = if value.starts_with('[') {
        ensure!(value.ends_with(']'), "Unclosed range");
        value[1..value.len() - 1]
            .split(',')
            .map(str::trim)
            .collect()
    } else {
        value.split_whitespace().collect()
    };
    ensure!(parts.len() == 2, "Use [MIN,MAX] or MIN MAX");
    let a = parts[0].parse::<f64>()?;
    let b = parts[1].parse::<f64>()?;
    ensure!(
        a.is_finite() && b.is_finite() && a >= 0.0 && b >= a,
        "Invalid range"
    );
    Ok((a, b))
}
fn native_scan_number(id: &str) -> Option<i64> {
    let mut values = id
        .split_whitespace()
        .filter_map(|token| token.strip_prefix("scan="))
        .map(str::parse::<i64>);
    let value = values.next()?.ok()?;
    if values.next().is_some() || value <= 0 {
        None
    } else {
        Some(value)
    }
}
fn validate_template(template: &str) -> Result<()> {
    ensure!(
        !template.is_empty() && !template.contains(['\n', '\r']),
        "Invalid title template"
    );
    let mut remaining = template;
    while let Some((prefix, rest)) = remaining.split_once('<') {
        ensure!(!prefix.contains('>'), "Malformed title token");
        let (token, tail) = rest
            .split_once('>')
            .ok_or_else(|| anyhow::anyhow!("Unclosed title token"))?;
        ensure!(
            matches!(
                token,
                "NativeID" | "Index" | "ScanNumber" | "ChargeState" | "PrecursorMZ"
            ),
            "Unsupported title token: {token}"
        );
        remaining = tail;
    }
    ensure!(!remaining.contains('>'), "Malformed title token");
    Ok(())
}
fn render_title(template: &str, spectrum: &Spectrum) -> Result<String> {
    let mut output = String::new();
    let mut remaining = template;
    while let Some((prefix, rest)) = remaining.split_once('<') {
        output.push_str(prefix);
        let (token, tail) = rest
            .split_once('>')
            .ok_or_else(|| anyhow::anyhow!("Malformed title token"))?;
        let ion = spectrum
            .description
            .precursor
            .first()
            .and_then(|p| p.ions.first());
        let replacement = match token {
            "NativeID" => spectrum.id().to_owned(),
            "Index" => spectrum.index().to_string(),
            "ScanNumber" => native_scan_number(spectrum.id())
                .ok_or_else(|| anyhow::anyhow!("Title needs native scan number"))?
                .to_string(),
            "ChargeState" => ion
                .and_then(|i| i.charge)
                .ok_or_else(|| anyhow::anyhow!("Title needs known charge"))?
                .to_string(),
            "PrecursorMZ" => ion
                .ok_or_else(|| anyhow::anyhow!("Title needs precursor"))?
                .mz
                .to_string(),
            _ => bail!("Unsupported title token"),
        };
        output.push_str(&replacement);
        remaining = tail;
    }
    output.push_str(remaining);
    ensure!(
        !output.contains(['\n', '\r']),
        "Title contains a line break"
    );
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mzdata::spectrum::{ScanEvent, SignalContinuity, SpectrumDescription};
    fn spectrum() -> Spectrum {
        Spectrum::from_arrays_and_description(
            crate::readers::arrays64(&[100., 200., 300., 400.], &[10., 30., 30., 0.]).unwrap(),
            SpectrumDescription {
                id: "controllerType=0 scan=42".into(),
                index: 7,
                ms_level: 2,
                signal_continuity: SignalContinuity::Centroid,
                ..Default::default()
            },
        )
    }
    fn intensities(s: &Spectrum) -> Vec<f64> {
        s.raw_arrays()
            .unwrap()
            .get(&ArrayType::IntensityArray)
            .unwrap()
            .to_f64()
            .unwrap()
            .to_vec()
    }
    #[test]
    fn inclusive_integer_sets_and_brackets() {
        let set = IntegerSet::parse("1,3-5,8-", 0).unwrap();
        assert!(set.contains(1) && set.contains(5) && set.contains(200));
        assert!(!set.contains(2) && !set.contains(7));
        assert!(IntegerSet::parse("[2, 4]", 0).unwrap().contains(4));
        assert!(
            IntegerSet::parse("-3--1", i32::MIN as i64)
                .unwrap()
                .contains(-2)
        );
        assert!(IntegerSet::parse("3-1", 0).is_err());
        assert!(Filter::parse("msLevel 0").is_err());
    }
    #[test]
    fn selection_uses_native_identity() {
        let mut s = spectrum();
        assert!(
            Filter::parse("scanNumber 42")
                .unwrap()
                .apply(&mut s)
                .unwrap()
        );
        assert!(
            !Filter::parse("scanNumber 8")
                .unwrap()
                .apply(&mut s)
                .unwrap()
        );
        assert!(Filter::parse("index [7,7]").unwrap().apply(&mut s).unwrap());
        assert!(
            !Filter::parse("chargeState 2")
                .unwrap()
                .apply(&mut s)
                .unwrap()
        );
        assert!(
            !Filter::parse("precursorMz [1,1000]")
                .unwrap()
                .apply(&mut s)
                .unwrap()
        );
    }
    #[test]
    fn missing_time_is_not_zero() {
        let mut s = spectrum();
        assert!(
            Filter::parse("scanTime [0,10]")
                .unwrap()
                .apply(&mut s)
                .is_err()
        );
        let mut scan = ScanEvent::default();
        scan.params_mut().push(Param::new_key_value(
            "msconvert-rs retention time absent",
            "true",
        ));
        s.description.acquisition.scans.push(scan);
        assert!(
            Filter::parse("scanTime 0 10")
                .unwrap()
                .apply(&mut s)
                .is_err()
        );
    }
    #[test]
    fn count_ties_are_stable_and_keep_mz_order() {
        let mut s = spectrum();
        Filter::parse("threshold count 1 most-intense")
            .unwrap()
            .apply(&mut s)
            .unwrap();
        assert_eq!(s.raw_arrays().unwrap().mzs().unwrap().as_ref(), &[200.]);
        let mut s = spectrum();
        Filter::parse("threshold count-after-ties 1")
            .unwrap()
            .apply(&mut s)
            .unwrap();
        assert_eq!(intensities(&s), vec![30., 30.]);
    }
    #[test]
    fn relative_thresholds_and_overflow_safe_tic() {
        assert_eq!(
            threshold_mask(&[f64::MAX, f64::MAX, 1.], ThresholdMode::TicRelative, 0.4).unwrap(),
            vec![true, true, false]
        );
        assert_eq!(
            threshold_mask(&[10., 30., 30., 0.], ThresholdMode::TicCutoff, 0.5).unwrap(),
            vec![false, true, true, false]
        );
        assert!(Filter::parse("threshold bpi-relative 1.1").is_err());
    }
    #[test]
    fn title_preserves_native_identity() {
        let mut s = spectrum();
        Filter::parse("titleMaker scan-<ScanNumber>-<Index>")
            .unwrap()
            .apply(&mut s)
            .unwrap();
        assert_eq!(s.id(), "controllerType=0 scan=42");
        assert_eq!(
            s.description.params.last().unwrap().value.to_string(),
            "scan-42-7"
        );
        assert!(Filter::parse("titleMaker <NotAToken>").is_err());
    }
    #[test]
    fn explicit_metadata_selection() {
        let mut s = spectrum();
        s.description.polarity = ScanPolarity::Negative;
        assert!(
            Filter::parse("polarity negative")
                .unwrap()
                .apply(&mut s)
                .unwrap()
        );
        assert!(
            !Filter::parse("polarity positive")
                .unwrap()
                .apply(&mut s)
                .unwrap()
        );
        let mut p = mzdata::spectrum::Precursor {
            ions: vec![mzdata::spectrum::SelectedIon {
                mz: 500.,
                charge: Some(-2),
                ..Default::default()
            }],
            isolation_window: mzdata::spectrum::IsolationWindow::around(500., 1.),
            ..Default::default()
        };
        p.activation.params.push(Param {
            accession: Some(1000422),
            controlled_vocabulary: Some(mzdata::params::ControlledVocabulary::MS),
            ..Default::default()
        });
        p.activation._extract_methods_from_params();
        s.description.precursor.push(p);
        for filter in [
            "chargeState -3--1",
            "precursorMz [500,501]",
            "isolationWindow [501,502]",
            "activation HCD",
        ] {
            assert!(
                Filter::parse(filter).unwrap().apply(&mut s).unwrap(),
                "{filter}"
            );
        }
        assert!(
            !Filter::parse("isolationWindow [502,503]")
                .unwrap()
                .apply(&mut s)
                .unwrap()
        );
        assert!(
            !Filter::parse("activation CID")
                .unwrap()
                .apply(&mut s)
                .unwrap()
        );
    }
    #[test]
    fn typed_recipe_cannot_bypass_validation() {
        let mut s = spectrum();
        assert!(
            Filter::RelativeThreshold {
                mode: ThresholdMode::Count,
                value: -1.
            }
            .apply(&mut s)
            .is_err()
        );
        assert!(
            Filter::TitleMaker {
                template: "<bad>".into()
            }
            .apply(&mut s)
            .is_err()
        );
        assert!(Filter::parse("peakPicking vendor").is_err());
        assert!(
            Filter::parse("peakPicking native-local-max")
                .unwrap()
                .requires_experimental()
        );
    }
    #[test]
    fn bracket_peak_window() {
        let mut s = spectrum();
        Filter::parse("mzWindow [200, 300]")
            .unwrap()
            .apply(&mut s)
            .unwrap();
        assert_eq!(intensities(&s), vec![30., 30.]);
    }
}
