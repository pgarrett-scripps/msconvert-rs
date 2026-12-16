// Consumer-side reconstruction of the pwiz `WiffFile` vendor-API answers on top of the open
// OpenReadout `openreadout-sciex` 0.4.0 decoder (https://github.com/openreadout/openreadout,
// MIT OR Apache-2.0, used as a crates.io dependency). The stream layouts come from that crate's
// `layout` module and `openreadout-core`'s compound-file reader; how pwiz's vendor API turns them
// into targets, chromatograms and spectra is reconstructed from black-box comparison with
// msconvert 3.0.26121 output. Every rule below cites the fixture it was observed on; see
// docs/differences/reader-sciex.md. No vendor library was used, linked or consulted.

//! The WIFF file as the pwiz reader sees it: samples, experiments, MRM transitions, scan index,
//! MRM cycle values and LC device (ADC) traces. Anything outside the verified acquisitions is
//! refused when the file is opened.

use crate::detail::InstrumentModel;
use msc_io::{Error, Result};
use openreadout_core::bytes::{le_u16, le_u32};
use openreadout_core::cfb::Cfb;
use openreadout_sciex::layout::{
    IndexRecord, MassRange, SAMPLE_BLOCK_HEADER, SAMPLE_BLOCK_MAGIC, SCAN_FILE_HEADER,
    SCAN_TYPE_MRM, STREAM_PREAMBLE, expand_zero_runs, index_trailing, parse_device_channels,
    parse_device_data, parse_experiment_header, parse_index, parse_mass_ranges, sample_strings,
    utf16_runs,
};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const FORMAT: &str = "sciex-wiff";
const MAX_STREAM: u64 = 1 << 30;
const METHOD: &str = "MethodSubtree/Method1/DeviceMethod0";

fn unsupported(what: impl Into<String>) -> Error {
    Error::Unsupported(format!("[Reader_ABI] {}", what.into()))
}

fn malformed(what: impl Into<String>) -> Error {
    Error::Malformed(format!("[Reader_ABI] {}", what.into()))
}

fn decoder_err(e: openreadout_core::Error) -> Error {
    Error::Malformed(format!("[Reader_ABI] {e}"))
}

/// Which method stream holds the transitions; the two layouts map the record's fourth value to
/// different target fields (docs/differences/reader-sciex.md, "MRM targets").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    /// `MassRange` (Analyst 1.4.2, observed on pwiz-sciex-enolase-srm): one value per transition
    /// per cycle.
    MassRange,
    /// `MassRangeEx` (Analyst 1.7.0, observed on pwiz-sciex-pressuretrace-srm): 2n values per
    /// cycle, the first n zero.
    MassRangeEx,
}

/// pwiz `vendor_api::ABI::Target` for one MRM transition.
#[derive(Clone, Debug)]
pub(crate) struct Target {
    pub q1: f64,
    pub q3: f64,
    pub dwell_time: f64,
    pub collision_energy: f64,
    pub start_time: f64,
    pub end_time: f64,
    pub compound_id: String,
}

/// One experiment of period 1.
#[derive(Clone, Debug)]
pub(crate) struct Experiment {
    /// 1-based (`getExperimentNumber`).
    pub number: i32,
    pub targets: Vec<Target>,
}

/// One LC device channel (pwiz `getADCTraceName` / `getADCTrace`).
#[derive(Clone, Debug)]
pub(crate) struct AdcTrace {
    pub name: String,
    pub rate_hz: f64,
    pub values: Vec<f64>,
}

/// One sample (a run).
#[derive(Debug)]
pub(crate) struct Sample {
    /// 1-based.
    pub number: u32,
    pub name: String,
    pub index: Vec<IndexRecord>,
    /// Acquisition start: local clock as seconds since 1970 (SampleTable).
    pub start_time: u32,
    pub adc: Vec<AdcTrace>,
    scan_base: u64,
    rows: OnceLock<std::result::Result<Vec<Vec<f32>>, String>>,
}

/// An open `.wiff` with its `.wiff.scan`.
#[derive(Debug)]
pub(crate) struct WiffFile {
    pub scan_path: PathBuf,
    pub layout: Layout,
    pub experiment: Experiment,
    pub samples: Vec<Sample>,
    pub instrument_model: InstrumentModel,
    pub serial_number: String,
}

fn read_stream(cfb: &Cfb, f: &mut std::fs::File, path: &Path, name: &str) -> Option<Vec<u8>> {
    let e = cfb.stream(name)?;
    cfb.read(f, path, e, MAX_STREAM).ok()
}

fn has_entry(cfb: &Cfb, path: &str) -> bool {
    cfb.entries
        .iter()
        .any(|e| e.path.eq_ignore_ascii_case(path))
}

/// The shortest decimal form of a method f32, as the vendor API reports Q1/Q3 (580.31, not
/// 580.3099975585938; observed on both fixtures' isolation window targets and SRM m/z arrays).
pub(crate) fn decimal(x: f32) -> f64 {
    x.to_string().parse().unwrap_or(f64::from(x))
}

/// The `.wiff.scan` beside `wiff` whose name matches case-insensitively (the pwiz corpus pairs
/// `Enolase_repeats_AQv1.4.2.wiff` with `Enolase_repeats_aqv1.4.2.wiff.scan`).
pub(crate) fn find_scan_file(wiff: &Path) -> Option<PathBuf> {
    let want = format!("{}.scan", wiff.file_name()?.to_string_lossy());
    let dir = match wiff.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let exact = dir.join(&want);
    if exact.is_file() {
        return Some(exact);
    }
    std::fs::read_dir(&dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| {
            p.is_file()
                && p.file_name()
                    .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&want))
        })
}

/// `Component ID` of the mass spectrometer's configuration line in a sample `Log` → model. Only
/// the identifiers seen in oracle fixtures are mapped.
fn instrument_model_from_component_id(id: &str) -> Option<InstrumentModel> {
    match id {
        // pwiz-sciex-enolase-srm: "4000 QTRAP"
        "4000 Q TRAP" => Some(InstrumentModel::API4000QTrap),
        // pwiz-sciex-pressuretrace-srm: "QTRAP 6500"
        "QTRAP 6500" => Some(InstrumentModel::API6500QTrap),
        _ => None,
    }
}

/// (Component ID, Serial Number) of the mass spectrometer configuration line of a sample log.
fn log_instrument(log: &[String]) -> Option<(String, String)> {
    for line in log {
        if !line.contains("Component ID:") {
            continue;
        }
        let field = |key: &str| {
            line.split(',')
                .filter_map(|p| p.split_once(':'))
                .find(|(k, _)| k.trim() == key)
                .map(|(_, v)| v.trim().to_string())
        };
        return Some((
            field("Component ID")?,
            field("Serial Number").unwrap_or_default(),
        ));
    }
    None
}

/// Child storages and streams of `SampleSubtree/SampleN` seen in the verified fixtures. A sample
/// holding anything else (DAD data, scheduled-MRM windows, ...) is refused.
const SAMPLE_CHILDREN: &[&str] = &[
    "Devices",
    "Idx",
    "Log",
    "PeakFinder",
    "RealTimeSettings",
    "Rsrc",
    "SampleDABE",
    "SampleDAMEx",
    "TDCStatistics",
    "TOFCalibrationData",
];

impl WiffFile {
    /// `WiffFile::create`: open the `.wiff` and check that every sample is a verified acquisition.
    pub(crate) fn open(path: &Path) -> Result<WiffFile> {
        let scan_path = find_scan_file(path).ok_or_else(|| {
            unsupported(format!(
                "{} has no .wiff.scan companion beside it; WIFF files whose scans live inside the .wiff are not supported",
                path.display()
            ))
        })?;
        let mut f = std::fs::File::open(path)?;
        let cfb = Cfb::open(&mut f, path, FORMAT).map_err(decoder_err)?;
        if !cfb.problems.is_empty() {
            return Err(malformed(format!(
                "compound file problems: {}",
                cfb.problems.join("; ")
            )));
        }

        // Method: one period, one MRM experiment.
        let periods = cfb
            .entries
            .iter()
            .filter(|e| !e.is_stream)
            .filter_map(|e| e.path.strip_prefix(&format!("{METHOD}/Period")))
            .filter(|rest| !rest.contains('/'))
            .count();
        if periods != 1 {
            return Err(unsupported(format!(
                "methods with {periods} periods are not supported (only single-period methods are verified)"
            )));
        }
        let exp_dir = |n: u32| format!("{METHOD}/Period0/Experiment{n}");
        let experiments = (0..4096u32)
            .take_while(|&n| has_entry(&cfb, &exp_dir(n)))
            .count();
        if experiments != 1 {
            return Err(unsupported(format!(
                "methods with {experiments} experiments are not supported (only single-experiment MRM methods are verified)"
            )));
        }
        let dir = exp_dir(0);
        let header = read_stream(&cfb, &mut f, path, &format!("{dir}/ExperimentHeader"))
            .and_then(|b| parse_experiment_header(&b))
            .ok_or_else(|| malformed("experiment 1 has no ExperimentHeader"))?;
        if header.scan_type != SCAN_TYPE_MRM {
            return Err(unsupported(format!(
                "experiment scan type {} is not supported (only MRM experiments are verified; TOF, Q1/Q3, EMS/EPI, precursor, neutral loss and SIM scans are not)",
                header.scan_type
            )));
        }
        if header.polarity != 0 {
            return Err(unsupported(format!(
                "experiment polarity code {} is not supported (only positive MRM is verified)",
                header.polarity
            )));
        }
        // Scheduled MRM: sMRM flag (u32 at 0x24) or DynaMRM flag (u32 at 0x20) set.
        if let Some(b) = read_stream(&cfb, &mut f, path, &format!("{dir}/sMRM"))
            && le_u32(&b, 0x24) != Some(0)
        {
            return Err(unsupported(
                "scheduled MRM (sMRM) acquisitions are not supported",
            ));
        }
        if let Some(b) = read_stream(&cfb, &mut f, path, &format!("{dir}/DynaMRM"))
            && le_u32(&b, 0x20) != Some(0)
        {
            return Err(unsupported(
                "scheduled MRM (DynaMRM) acquisitions are not supported",
            ));
        }
        let expected = header.range_count as usize;
        let (layout, ranges) = match read_stream(
            &cfb,
            &mut f,
            path,
            &format!("{dir}/MassRangeEx/MassRangeEx"),
        ) {
            Some(b) => (Layout::MassRangeEx, parse_mass_ranges(&b, expected)),
            None => match read_stream(&cfb, &mut f, path, &format!("{dir}/MassRange/MassRange")) {
                Some(b) => (Layout::MassRange, parse_mass_ranges(&b, expected)),
                None => return Err(malformed("experiment 1 has no MassRange stream")),
            },
        };
        if ranges.len() != expected || expected == 0 {
            return Err(malformed(format!(
                "experiment 1: {} of {expected} transitions parsed",
                ranges.len()
            )));
        }
        let targets = ranges
            .iter()
            .map(|r| target(layout, r))
            .collect::<Result<Vec<_>>>()?;
        let experiment = Experiment { number: 1, targets };

        // Samples.
        let sample_count = (1..=4096u32)
            .take_while(|&n| has_entry(&cfb, &format!("SampleSubtree/Sample{n}")))
            .count();
        if sample_count == 0 {
            return Err(malformed(
                "no SampleSubtree/Sample1 storage: not a WIFF data file",
            ));
        }
        let table = read_stream(&cfb, &mut f, path, "SampleSubtree/SampleTable")
            .ok_or_else(|| malformed("no SampleTable"))?;
        let mut samples = Vec::with_capacity(sample_count);
        let mut instrument: Option<(String, String)> = None;
        for n in 1..=sample_count as u32 {
            let sdir = format!("SampleSubtree/Sample{n}");
            for e in &cfb.entries {
                let Some(rest) = e.path.strip_prefix(&format!("{sdir}/")) else {
                    continue;
                };
                let child = rest.split('/').next().unwrap_or("");
                if !SAMPLE_CHILDREN
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(child))
                {
                    return Err(unsupported(format!(
                        "sample {n} holds {sdir}/{child}, which is not part of a verified acquisition (e.g. DAD data or scheduled-MRM windows)"
                    )));
                }
            }
            let idx = read_stream(&cfb, &mut f, path, &format!("{sdir}/Idx"))
                .ok_or_else(|| malformed(format!("sample {n} has no scan index")))?;
            if index_trailing(idx.len()) != 0 {
                return Err(malformed(format!(
                    "sample {n}: the scan index ends part-way through a record (truncated)"
                )));
            }
            let index = parse_index(&idx);
            if index.iter().any(|r| r.byte_len == 0) {
                return Err(unsupported(format!(
                    "sample {n}: MRM cycles without data are not supported"
                )));
            }
            let name = read_stream(&cfb, &mut f, path, &format!("{sdir}/SampleDABE/DATA"))
                .map(|b| sample_strings(&b))
                .and_then(|s| s.into_iter().next())
                .ok_or_else(|| malformed(format!("sample {n} has no sample name")))?;
            let log: Vec<String> = read_stream(&cfb, &mut f, path, &format!("{sdir}/Log"))
                .map(|b| utf16_runs(&b, 2))
                .unwrap_or_default();
            let inst = log_instrument(&log).ok_or_else(|| {
                unsupported(format!(
                    "sample {n}: no mass spectrometer Component ID in the sample log; the instrument model cannot be determined"
                ))
            })?;
            match &instrument {
                None => instrument = Some(inst),
                Some(first) if *first != inst => {
                    return Err(unsupported(format!(
                        "sample {n} names instrument {:?} (serial {:?}), sample 1 {:?} (serial {:?}); files mixing instruments are not supported",
                        inst.0, inst.1, first.0, first.1
                    )));
                }
                Some(_) => {}
            }
            let start_time = sample_table_time(&table, n, sample_count)?;
            let adc = read_adc(&cfb, &mut f, path, &sdir)?;
            samples.push(Sample {
                number: n,
                name,
                index,
                start_time,
                adc,
                scan_base: 0,
                rows: OnceLock::new(),
            });
        }
        let (component_id, serial_number) = instrument.expect("at least one sample");
        let instrument_model =
            instrument_model_from_component_id(&component_id).ok_or_else(|| {
                unsupported(format!(
                    "instrument Component ID {component_id:?} has no verified instrument model mapping"
                ))
            })?;

        // `.wiff.scan`: one block per sample, a 24-byte header (u32 0x11111111, u32, u32 sample
        // number, 12 zero bytes) then the scans its index points to.
        let mut h = std::fs::File::open(&scan_path)?;
        let mut pos = SCAN_FILE_HEADER - SAMPLE_BLOCK_HEADER;
        for s in &mut samples {
            let mut head = [0u8; 12];
            h.seek(SeekFrom::Start(pos))?;
            h.read_exact(&mut head)?;
            if le_u32(&head, 0) != Some(SAMPLE_BLOCK_MAGIC) || le_u32(&head, 8) != Some(s.number) {
                return Err(unsupported(format!(
                    "sample {}: its block in the .wiff.scan is not where the earlier samples' data end",
                    s.number
                )));
            }
            s.scan_base = pos + SAMPLE_BLOCK_HEADER;
            let data = s
                .index
                .iter()
                .map(|r| u64::from(r.offset) + u64::from(r.byte_len))
                .max()
                .unwrap_or(0);
            pos = s.scan_base + data;
        }
        let scan_len = std::fs::metadata(&scan_path)?.len();
        if pos > scan_len {
            return Err(malformed(format!(
                "the scan index points past the end of {} ({scan_len} bytes; truncated)",
                scan_path.display()
            )));
        }

        Ok(WiffFile {
            scan_path,
            layout,
            experiment,
            samples,
            instrument_model,
            serial_number,
        })
    }

    /// The MRM values of every cycle of `sample` (1-based): one row per index record, one value
    /// per transition.
    pub(crate) fn rows<'a>(&self, sample: &'a Sample) -> Result<&'a [Vec<f32>]> {
        let n = self.experiment.targets.len();
        let rows = sample
            .rows
            .get_or_init(|| self.read_rows(sample, n).map_err(|e| e.to_string()));
        rows.as_deref().map_err(|e| malformed(e.clone()))
    }

    fn read_rows(&self, sample: &Sample, n: usize) -> Result<Vec<Vec<f32>>> {
        let mut f = std::fs::File::open(&self.scan_path)?;
        let mut out = Vec::with_capacity(sample.index.len());
        for (i, r) in sample.index.iter().enumerate() {
            f.seek(SeekFrom::Start(sample.scan_base + u64::from(r.offset)))?;
            let mut buf = vec![0u8; r.byte_len as usize];
            f.read_exact(&mut buf)?;
            let row = expand_zero_runs(&buf, 2 * n)
                .map_err(|e| malformed(format!("sample {} cycle {}: {e}", sample.number, i + 1)))?;
            let values = match (self.layout, row.len()) {
                (Layout::MassRange, len) if len == n => row,
                (Layout::MassRangeEx, len) if len == 2 * n => {
                    if row[..n].iter().any(|&v| v != 0.0) {
                        return Err(unsupported(format!(
                            "sample {} cycle {}: the leading half of an MRM cycle holds non-zero values, whose meaning is unverified",
                            sample.number,
                            i + 1
                        )));
                    }
                    row[n..].to_vec()
                }
                (layout, len) => {
                    return Err(unsupported(format!(
                        "sample {} cycle {}: an MRM cycle of {len} values for {n} transitions is not verified for the {layout:?} layout",
                        sample.number,
                        i + 1
                    )));
                }
            };
            out.push(values);
        }
        Ok(out)
    }

    /// pwiz `getSampleNames`.
    pub(crate) fn sample_names(&self) -> Vec<String> {
        self.samples.iter().map(|s| s.name.clone()).collect()
    }
}

/// The pwiz `Target` of one method record. The record's fourth value is reported as the start
/// and end time with dwell time -1 in the `MassRange` layout (pwiz-sciex-enolase-srm: "start=100
/// end=100", MS_dwell_time -0.001) and as the dwell time in ms with no start or end in the
/// unscheduled `MassRangeEx` layout (pwiz-sciex-pressuretrace-srm: MS_dwell_time 0.02).
fn target(layout: Layout, r: &MassRange) -> Result<Target> {
    let ce = r.parameter("CE").ok_or_else(|| {
        unsupported(format!(
            "transition {}/{} has no CE parameter",
            r.first_mz, r.second_mz
        ))
    })?;
    let v4 = f64::from(r.expected_rt_min);
    if !v4.is_finite() {
        return Err(malformed("non-finite transition time or dwell value"));
    }
    let q1 = decimal(r.first_mz);
    let q3 = decimal(r.second_mz);
    let (dwell_time, start_time, end_time, compound_id) = match layout {
        // An unnamed transition is reported as "Q1 / Q3" to one decimal ("580.3 / 674.4").
        Layout::MassRange => {
            let name = if r.name.is_empty() {
                format!("{q1:.1} / {q3:.1}")
            } else {
                r.name.clone()
            };
            (-1.0, v4, v4, name)
        }
        Layout::MassRangeEx => {
            if r.name.is_empty() {
                return Err(unsupported(
                    "unnamed transitions in the MassRangeEx layout are not verified",
                ));
            }
            (v4, 0.0, 0.0, r.name.clone())
        }
    };
    Ok(Target {
        q1,
        q3,
        dwell_time,
        collision_energy: f64::from(ce),
        start_time,
        end_time,
        compound_id,
    })
}

/// The acquisition start of sample `n` from `SampleTable`: after the preamble and a u16 sample
/// count at 0x2A, 30-byte records from 0x30, each a u16 sample number and the start (u32, local
/// clock as seconds since 1970) at +0x0E. Observed on both fixtures (all ten samples of
/// pwiz-sciex-enolase-srm).
fn sample_table_time(table: &[u8], n: u32, count: usize) -> Result<u32> {
    const FIRST: usize = 0x30;
    const RECORD: usize = 30;
    if le_u16(table, 0x2A).map(usize::from) != Some(count) {
        return Err(unsupported(format!(
            "SampleTable lists {:?} samples, the file holds {count}",
            le_u16(table, 0x2A)
        )));
    }
    let at = FIRST + (n as usize - 1) * RECORD;
    if le_u16(table, at) != u16::try_from(n).ok() {
        return Err(unsupported(format!(
            "SampleTable record {n} does not name sample {n}"
        )));
    }
    le_u32(table, at + 0x0E).ok_or_else(|| malformed(format!("SampleTable record {n} is cut off")))
}

/// LC device channels of a sample (`Devices/Device_K/{Channel,DevData}`), in device then channel
/// order, as pwiz numbers its ADC traces. Verified on pwiz-sciex-pressuretrace-srm: channels
/// "Column Pressure" (psi) and "Pump A/B Flowrate" (nL/min) at 2 Hz; the values are reported
/// unscaled at time index/rate. Other units or rates are refused.
fn read_adc(cfb: &Cfb, f: &mut std::fs::File, path: &Path, sdir: &str) -> Result<Vec<AdcTrace>> {
    let mut out = Vec::new();
    for k in 0..64u32 {
        let ddir = format!("{sdir}/Devices/Device_{k}");
        if !has_entry(cfb, &ddir) {
            break;
        }
        let ch = read_stream(cfb, f, path, &format!("{ddir}/Channel"))
            .ok_or_else(|| unsupported(format!("{ddir} has no Channel stream")))?;
        let declared = le_u16(&ch, STREAM_PREAMBLE + 4).unwrap_or(0) as usize;
        let channels = parse_device_channels(&ch);
        if channels.len() != declared || declared == 0 {
            return Err(unsupported(format!(
                "{ddir}: {} of {declared} device channels parsed",
                channels.len()
            )));
        }
        let data = read_stream(cfb, f, path, &format!("{ddir}/DevData"))
            .ok_or_else(|| unsupported(format!("{ddir} has no DevData stream")))?;
        if (data.len().saturating_sub(STREAM_PREAMBLE)) % (8 * declared) != 0 {
            return Err(unsupported(format!(
                "{ddir}: DevData is not whole rows of {declared} values"
            )));
        }
        let values = parse_device_data(&data, declared);
        for (c, v) in channels.into_iter().zip(values) {
            let unit = c.unit.clone().unwrap_or_default();
            let lower = c.name.to_ascii_lowercase();
            let verified_unit = if lower.contains("pressure") {
                unit == "psi"
            } else if lower.contains("flow") {
                unit == "nL/min"
            } else {
                true
            };
            if !verified_unit {
                return Err(unsupported(format!(
                    "{ddir}: device channel {:?} in {unit:?} is not verified (pressure in psi and flow rate in nL/min are)",
                    c.name
                )));
            }
            if c.rate_hz != 2.0 {
                return Err(unsupported(format!(
                    "{ddir}: device channel {:?} sampled at {} Hz is not verified (2 Hz is)",
                    c.name, c.rate_hz
                )));
            }
            out.push(AdcTrace {
                name: c.name,
                rate_hz: c.rate_hz,
                values: v,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_is_shortest_f32_form() {
        assert_eq!(decimal(580.31), 580.31);
        assert_eq!(decimal(487.257), 487.257);
    }

    #[test]
    fn instrument_from_log_line() {
        let log = vec![
            "Mass Spectrometer:4000 Q TRAP:0:,Config Table Version: 10,Component Name: Linear Ion Trap Quadrupole LC/MS/MS Mass Spectrometer,Component ID: 4000 Q TRAP,Manufacturer: AB Sciex Instruments,Model: 1004229-AP, Serial Number: U016980608".to_string(),
        ];
        let (id, serial) = log_instrument(&log).unwrap();
        assert_eq!(id, "4000 Q TRAP");
        assert_eq!(serial, "U016980608");
        assert_eq!(
            instrument_model_from_component_id(&id),
            Some(InstrumentModel::API4000QTrap)
        );
        assert_eq!(instrument_model_from_component_id("TripleTOF 5600"), None);
    }

    #[test]
    fn unnamed_old_layout_transition_is_q1_slash_q3() {
        let r = MassRange {
            first_mz: 643.86,
            second_mz: 561.37,
            expected_rt_min: 100.0,
            name: String::new(),
            parameters: vec![("CE".into(), 30.0)],
        };
        let t = target(Layout::MassRange, &r).unwrap();
        assert_eq!(t.compound_id, "643.9 / 561.4");
        assert_eq!(
            (t.start_time, t.end_time, t.dwell_time),
            (100.0, 100.0, -1.0)
        );
        assert!(target(Layout::MassRangeEx, &r).is_err());
    }
}
