use super::arrays;
use crate::Spectrum;
use anyhow::{Context, Result, bail, ensure};
use mzdata::{
    params::{Param, Unit},
    spectrum::*,
};
use openaraw::raw::{
    mspeak::decode_peak_block,
    msscan::{MSScan, ScanRecord},
    read_bytes,
};
use quick_xml::{Reader as XmlReader, events::Event};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone)]
struct Transition {
    channel: u32,
    q1: f64,
    q3: f64,
    energy: f64,
    polarity: ScanPolarity,
}
impl Transition {
    fn precursor(&self) -> Precursor {
        let mut precursor = Precursor {
            isolation_window: IsolationWindow::new(
                self.q1 as f32,
                0.0,
                0.0,
                IsolationWindowState::Complete,
            ),
            ..Default::default()
        };
        precursor.ions.push(SelectedIon {
            mz: self.q1,
            params: Some(Box::new(vec![Param::new_key_value(
                "msconvert-rs precursor intensity absent",
                "true",
            )])),
            ..Default::default()
        });
        precursor.activation.energy = self.energy as f32;
        precursor.activation.params.push(super::cv(
            1000045,
            "collision energy",
            self.energy,
            Unit::Electronvolt,
        ));
        precursor.activation.params.push(super::cv(
            1000133,
            "collision-induced dissociation",
            "",
            Unit::Unknown,
        ));
        precursor
    }
}

#[derive(Default)]
struct Node {
    name: String,
    text: String,
    children: Vec<Node>,
}
impl Node {
    fn child(&self, name: &str) -> Result<&Self> {
        let mut children = self.children.iter().filter(|node| node.name == name);
        let node = children
            .next()
            .with_context(|| format!("Agilent method is missing {name}"))?;
        ensure!(
            children.next().is_none(),
            "Agilent method has ambiguous {name}"
        );
        Ok(node)
    }
    fn value(&self, name: &str) -> Result<&str> {
        Ok(self.child(name)?.text.trim())
    }
    fn number(&self, name: &str) -> Result<f64> {
        let value: f64 = self
            .value(name)?
            .parse()
            .with_context(|| format!("Invalid Agilent {name}"))?;
        ensure!(value.is_finite() && value >= 0.0, "Invalid Agilent {name}");
        Ok(value)
    }
}
fn method_transitions(xml: &str) -> Result<BTreeMap<u32, Transition>> {
    ensure!(
        xml.len() <= 8 * 1024 * 1024,
        "Agilent method exceeds 8 MiB metadata limit"
    );
    let mut reader = XmlReader::from_str(xml);
    let mut stack = vec![Node::default()];
    let mut nodes = 0;
    loop {
        match reader.read_event()? {
            Event::Start(e) => {
                nodes += 1;
                ensure!(
                    stack.len() < 64 && nodes <= 100_000,
                    "Agilent method XML exceeds structural limits"
                );
                stack.push(Node {
                    name: std::str::from_utf8(e.name().as_ref())?.into(),
                    ..Default::default()
                });
            }
            Event::Empty(e) => {
                nodes += 1;
                ensure!(
                    nodes <= 100_000,
                    "Agilent method XML exceeds structural limits"
                );
                stack.last_mut().unwrap().children.push(Node {
                    name: std::str::from_utf8(e.name().as_ref())?.into(),
                    ..Default::default()
                });
            }
            Event::Text(text) => stack
                .last_mut()
                .unwrap()
                .text
                .push_str(&text.xml_content(quick_xml::XmlVersion::Implicit1_0)?),
            Event::CData(text) => stack.last_mut().unwrap().text.push_str(&text.decode()?),
            Event::End(_) => {
                ensure!(stack.len() > 1, "Invalid Agilent method XML nesting");
                let node = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(node);
            }
            Event::DocType(_) | Event::GeneralRef(_) => {
                bail!("Agilent method XML DTD and entity references are not supported")
            }
            Event::Eof => break,
            _ => {}
        }
    }
    ensure!(stack.len() == 1, "Incomplete Agilent method XML");
    let root = stack.pop().unwrap();
    let method = root.child("AcqMethod")?.child("MSAcqMethod")?;
    ensure!(
        method.value("msInstrument")? == "QQQ",
        "Only qualified Agilent QQQ methods are enabled"
    );
    let segment = method.child("timeSegments")?.child("timeSegment")?;
    ensure!(
        segment.value("index")? == "1",
        "Agilent method time segment must be 1"
    );
    let segments = segment.child("scanSegments")?;
    let mut transitions = BTreeMap::new();
    for scan in segments.children.iter().filter(|n| n.name == "scanSegment") {
        ensure!(
            scan.value("scanType")? == "DynamicMRM",
            "Only qualified Agilent DynamicMRM methods are enabled"
        );
        ensure!(
            scan.value("isTriggeredMRM")? == "false",
            "Triggered Agilent MRM is not qualified"
        );
        let channel: u32 = scan.value("index")?.parse()?;
        ensure!(channel > 0, "Invalid Agilent channel index");
        let polarity = match scan.value("ionPolarity")? {
            "Positive" => ScanPolarity::Positive,
            "Negative" => ScanPolarity::Negative,
            _ => bail!("Unknown Agilent method polarity"),
        };
        let element = scan.child("scanElements")?.child("scanElement")?;
        ensure!(
            element.value("index")? == "1",
            "Only one Agilent scan element per channel is qualified"
        );
        let transition = Transition {
            channel,
            q1: element.number("ms1LowMz")?,
            q3: element.number("ms2LowMz")?,
            energy: element.number("collisionEnergy")?,
            polarity,
        };
        ensure!(
            transition.q1 > 0.0
                && transition.q3 > 0.0
                && (transition.q1 as f32).is_finite()
                && (transition.q3 as f32).is_finite()
                && (transition.energy as f32).is_finite(),
            "Invalid Agilent transition metadata"
        );
        ensure!(
            transitions.insert(channel, transition).is_none(),
            "Duplicate Agilent method channel {channel}"
        );
    }
    ensure!(
        !transitions.is_empty(),
        "Agilent method contains no transitions"
    );
    Ok(transitions)
}

pub struct Agilent {
    records: Vec<ScanRecord>,
    transitions: BTreeMap<u32, Transition>,
    peak_path: PathBuf,
    index: usize,
}
impl Agilent {
    pub fn new(path: &Path) -> Result<Self> {
        let scan_bytes = std::fs::read(path.join("AcqData/MSScan.bin"))?;
        let scan = MSScan::from_bytes(&scan_bytes)?;
        ensure!(
            !scan.records.is_empty(),
            "Agilent acquisition contains no scan records"
        );
        for record in &scan.records {
            let params = record
                .centroid_params
                .as_ref()
                .context("Unsupported Agilent acquisition without stored peak arrays")?;
            ensure!(
                params.format_id == 3
                    && record.ms_level == 2
                    && record.mrm_channel_id.is_some()
                    && record.profile_params.is_none(),
                "Unsupported Agilent acquisition: only qualified QQQ MRM stored peak format 3 is enabled. QTOF calibration and profile decoding are not qualified"
            );
            ensure!(
                params.byte_count as u64 == params.point_count as u64 * 12
                    && params.point_count == 1,
                "Only single-point Agilent MRM peak blocks are qualified"
            );
        }
        ensure!(
            scan.stride == 196,
            "Agilent MRM metadata is qualified only for scan stride 196"
        );
        let method_path = path.join("AcqData/acqmethod.xml");
        ensure!(
            std::fs::metadata(&method_path)
                .context("Agilent targeted metadata requires AcqData/acqmethod.xml")?
                .len()
                <= 8 * 1024 * 1024,
            "Agilent method exceeds 8 MiB metadata limit"
        );
        let transitions = method_transitions(&std::fs::read_to_string(method_path)?)?;
        for (index, record) in scan.records.iter().enumerate() {
            let channel = record.mrm_channel_id.unwrap();
            let transition = transitions.get(&channel).with_context(|| {
                format!("Agilent channel {channel} is absent from acquisition method")
            })?;
            let offset = scan.global_header_size as usize + index * 196;
            let value = |field: usize| {
                f64::from_le_bytes(
                    scan_bytes[offset + field..offset + field + 8]
                        .try_into()
                        .unwrap(),
                )
            };
            ensure!(
                (value(84) - transition.q1).abs() <= 1e-8
                    && (value(76) - transition.energy).abs() <= 1e-8
                    && (value(100) - transition.q3).abs() <= 1e-8
                    && (value(108) - transition.q3).abs() <= 1e-8,
                "Agilent scan {} and method transition metadata disagree",
                record.scan_id
            );
            ensure!(
                record.retention_time_min.is_finite() && record.retention_time_min >= 0.0,
                "Invalid Agilent retention time"
            );
        }
        Ok(Self {
            records: scan.records,
            transitions,
            peak_path: path.join("AcqData/MSPeak.bin"),
            index: 0,
        })
    }
    pub fn count(&self) -> usize {
        self.records.len()
    }
    /// The supported method Q1/Q3, polarity and collision energy fields are present.
    /// This does not imply that numeric widths or vendor Q3 calibration are known.
    pub fn metadata_complete(&self) -> bool {
        true
    }
    fn peaks(&self, record: &ScanRecord) -> Result<(Vec<f64>, Vec<f32>)> {
        let params = record
            .centroid_params
            .as_ref()
            .context("Missing Agilent peak parameters")?;
        let bytes = read_bytes(&self.peak_path, params.offset, params.byte_count as usize)?;
        let decoded = decode_peak_block(&bytes, params)?;
        ensure!(
            decoded.mz.len() == 1 && decoded.intensity.len() == 1,
            "Agilent peak count mismatch"
        );
        let transition = &self.transitions[&record.mrm_channel_id.unwrap()];
        ensure!(
            decoded.mz[0].is_finite()
                && (decoded.mz[0] - transition.q3).abs() <= 0.0001
                && decoded.intensity[0].is_finite()
                && decoded.intensity[0] >= 0.0,
            "Agilent stored MRM point contradicts its transition metadata"
        );
        Ok((decoded.mz, decoded.intensity))
    }
    pub fn next_spectrum(&mut self) -> Result<Option<Spectrum>> {
        let Some(record) = self.records.get(self.index) else {
            return Ok(None);
        };
        let (mz, intensity) = self.peaks(record)?;
        let transition = &self.transitions[&record.mrm_channel_id.unwrap()];
        let mut description = SpectrumDescription {
            id: format!("scanId={}", record.scan_id),
            index: self.index,
            ms_level: 2,
            polarity: transition.polarity,
            signal_continuity: SignalContinuity::Centroid,
            precursor: vec![transition.precursor()],
            ..Default::default()
        };
        description.acquisition.scans.push(ScanEvent {
            start_time: record.retention_time_min,
            ..Default::default()
        });
        description.params.push(Param::new_key_value(
            "Agilent MRM channel",
            transition.channel as i64,
        ));
        description.params.push(Param::new_key_value(
            "Agilent method Q3 target m/z",
            transition.q3,
        ));
        description.params.push(Param::new_key_value(
            "Agilent transition metadata source",
            "AcqData/acqmethod.xml checked against MSScan.bin",
        ));
        description
            .params
            .push(super::cv(1000583, "SRM spectrum", "", Unit::Unknown));
        self.index += 1;
        Ok(Some(Spectrum::from_arrays_and_description(
            arrays(&mz, &intensity)?,
            description,
        )))
    }
    /// Reconstruct transition traces from unfiltered stored MRM points in acquisition order.
    /// Memory is proportional to the number of acquired points, with two f64 arrays per trace.
    pub fn chromatograms(&self) -> Result<Vec<Chromatogram>> {
        let mut traces: BTreeMap<u32, (Vec<f64>, Vec<f64>)> = BTreeMap::new();
        for record in &self.records {
            let (_, intensity) = self.peaks(record)?;
            let trace = traces.entry(record.mrm_channel_id.unwrap()).or_default();
            ensure!(
                trace
                    .0
                    .last()
                    .is_none_or(|last| *last <= record.retention_time_min),
                "Agilent transition retention times are not ordered"
            );
            trace.0.push(record.retention_time_min);
            trace.1.push(intensity[0] as f64);
        }
        traces
            .into_iter()
            .enumerate()
            .map(|(index, (channel, (time, intensity)))| {
                let transition = &self.transitions[&channel];
                let product = Product::new(IsolationWindow::new(
                    transition.q3 as f32,
                    0.0,
                    0.0,
                    IsolationWindowState::Complete,
                ));
                let description = ChromatogramDescription {
                    id: format!("Agilent MRM channel={channel}"),
                    index,
                    ms_level: Some(2),
                    polarity: transition.polarity,
                    chromatogram_type: ChromatogramType::SelectedReactionMonitoringChromatogram,
                    precursor: vec![transition.precursor()],
                    products: vec![product],
                    params: vec![
                        super::cv(
                            1001473,
                            "selected reaction monitoring chromatogram",
                            "",
                            Unit::Unknown,
                        ),
                        super::cv(
                            if transition.polarity == ScanPolarity::Positive {
                                1000130
                            } else {
                                1000129
                            },
                            if transition.polarity == ScanPolarity::Positive {
                                "positive scan"
                            } else {
                                "negative scan"
                            },
                            "",
                            Unit::Unknown,
                        ),
                        Param::new_key_value("Agilent MRM channel", channel as i64),
                        Param::new_key_value(
                            "Agilent chromatogram derivation",
                            "unfiltered stored MRM points, method nominal Q1/Q3 targets",
                        ),
                    ],
                };
                let mut arrays = BinaryArrayMap::default();
                let mut times = DataArray::wrap(
                    &ArrayType::TimeArray,
                    BinaryDataArrayType::Float64,
                    time.iter().flat_map(|v| v.to_le_bytes()).collect(),
                );
                times.unit = Unit::Minute;
                arrays.add(times);
                let mut intensities = DataArray::wrap(
                    &ArrayType::IntensityArray,
                    BinaryDataArrayType::Float64,
                    intensity.iter().flat_map(|v| v.to_le_bytes()).collect(),
                );
                intensities.unit = Unit::DetectorCounts;
                arrays.add(intensities);
                Ok(Chromatogram::new(description, arrays))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn method() -> String {
        "<AcqMethod><MSAcqMethod><msInstrument>QQQ</msInstrument><timeSegments><timeSegment><index>1</index><scanSegments><scanSegment><index>7</index><scanType>DynamicMRM</scanType><isTriggeredMRM>false</isTriggeredMRM><ionPolarity>Negative</ionPolarity><scanElements><scanElement><index>1</index><ms1LowMz>500.2</ms1LowMz><ms2LowMz>300.1</ms2LowMz><collisionEnergy>0</collisionEnergy></scanElement></scanElements></scanSegment></scanSegments></timeSegment></timeSegments></MSAcqMethod></AcqMethod>".into()
    }
    #[test]
    fn explicit_method_metadata_includes_negative_polarity_and_zero_energy() {
        let transitions = method_transitions(&method()).unwrap();
        let t = &transitions[&7];
        assert_eq!(t.q1, 500.2);
        assert_eq!(t.q3, 300.1);
        assert_eq!(t.polarity, ScanPolarity::Negative);
        assert_eq!(t.energy, 0.0);
        let precursor = t.precursor();
        assert_eq!(precursor.isolation_window.lower_bound, 0.0);
        assert_eq!(precursor.isolation_window.upper_bound, 0.0);
        assert!(precursor.precursor_id.is_none());
        assert!(precursor.ions[0].charge.is_none());
        assert!(
            precursor
                .activation
                .params
                .iter()
                .any(|p| p.accession == Some(1000045))
        );
    }
    #[test]
    fn ambiguous_missing_nonfinite_and_triggered_methods_are_rejected() {
        let xml = method();
        for bad in [
            xml.replace("<index>7</index>", "<index>7</index><index>8</index>"),
            xml.replace("<ionPolarity>Negative</ionPolarity>", ""),
            xml.replace("<ms1LowMz>500.2</ms1LowMz>", "<ms1LowMz>NaN</ms1LowMz>"),
            xml.replace("<isTriggeredMRM>false", "<isTriggeredMRM>true"),
            xml.replace("<scanType>DynamicMRM", "<scanType>Scan"),
            xml.replace(
                "</scanElements>",
                "<scanElement><index>2</index></scanElement></scanElements>",
            ),
            format!("<!DOCTYPE AcqMethod SYSTEM 'file:///etc/passwd'>{xml}"),
            xml.replace("500.2", "&unknown;"),
        ] {
            assert!(method_transitions(&bad).is_err(), "{bad}");
        }
    }
}
