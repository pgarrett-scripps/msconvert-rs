// The MassHunter Data Access (MHDAC) calls that pwiz's Agilent reader makes through
// pwiz_aux/msrc/utility/vendor_api/Agilent (`MassHunterData`), answered from the open decoder
// openreadout-agilent-ms 0.4.0 (https://github.com/openreadout/openreadout, MIT OR Apache-2.0).
// Neither MHDAC nor pwiz's vendor_api wrapper was consulted: what MHDAC reports beyond the decoder's
// values was reconstructed from oracle output (ProteoWizard msconvert 3.0.26121 at ed8dc8a) of the
// pwiz Agilent test data, and every rule is gated to the conditions verified there. The provenance of
// each rule is in docs/differences/reader-agilent.md. The quadrupole profile m/z grid
// (`quad_profile`) follows `AgilentDataset::quad_profile` of openreadout-agilent-ms 0.4.0
// (src/dataset.rs, MIT OR Apache-2.0, Copyright the OpenReadout contributors).

//! `MassHunterData`: the vendor-API view of a MassHunter `.d` directory.

use crate::detail::*;
use msc_io::{Error, Result};
use openreadout_agilent_ms::AgilentDataset;
use openreadout_agilent_ms::dataset::{devices, tag_text};
use openreadout_agilent_ms::layout::{
    DadRecord, FORMAT_PEAK, FORMAT_PROFILE, FORMAT_QUAD_PEAK, ScanRecord, SignalDef, dad_values,
    decode_quad_profile, parse_dad_index, scan_file_header, signal_block, signal_directory,
};
use openreadout_core::reader::{Dataset, SpectrumView};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Offset subtracted from a stored MRM product m/z to give the transition's Q3, as MHDAC reports
/// it (observed on GFb_4Scan_TimeSegs_1530_100ng.d, MRM Neg C5.d and Thyrxox 5 TS Diff Scan B.d).
const MRM_Q3_OFFSET: f64 = 0.004;

fn unsupported(msg: impl Into<String>) -> Error {
    Error::Unsupported(format!("[Reader_Agilent] {}", msg.into()))
}

fn runtime(msg: impl Into<String>) -> msc_model::Error {
    msc_model::Error::runtime(msg.into())
}

/// A file or directory of `dir` by name, matched case-insensitively (Windows semantics).
pub(crate) fn find_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let direct = dir.join(name);
    if direct.exists() {
        return Some(direct);
    }
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name))
        })
}

fn read_text(acq: &Path, name: &str) -> Option<String> {
    let p = find_ci(acq, name)?;
    let b = std::fs::read(p).ok()?;
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&b);
    Some(String::from_utf8_lossy(b).into_owned())
}

/// How MHDAC returns a scan's spectrum (`getProfileSpectrumByRow` / `getPeakSpectrumByRow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlockKind {
    /// Triple-quadrupole profile in MSProfile.bin (spectrum format 2, f32 start, f32 step, i32
    /// counts): MSStorageMode_ProfileSpectrum.
    QuadProfile,
    /// Triple-quadrupole point list in MSPeak.bin (format 3, or format 1 of 8 bytes per point):
    /// MSStorageMode_PeakDetectedSpectrum.
    QuadPoints,
    /// Time-of-flight scan whose profile is declared in MSScan.bin but whose MSProfile.bin is not in
    /// the directory: MHDAC returns the MSPeak.bin centroids for both calls.
    TofPeaksNoProfile,
}

/// One MSScan.bin row with the vendor enumerations resolved.
#[derive(Clone, Debug)]
pub(crate) struct Row {
    pub rec: ScanRecord,
    pub scan_type: MSScanType,
    pub polarity: IonPolarity,
    pub block: BlockKind,
}

/// An SRM transition as MHDAC's `getTransitions()` reports it (MRM only; SIM fails closed).
#[derive(Clone, Debug)]
pub(crate) struct Transition {
    pub q1: f64,
    pub q3: f64,
    pub polarity: IonPolarity,
    pub collision_energy: f64,
    pub start: f64,
    pub end: f64,
    /// Chromatogram (time, intensity) of the transition.
    pub times: Vec<f64>,
    pub intensities: Vec<f32>,
}

/// A device signal (`*.cd`/`*.cg`) that pwiz writes as a chromatogram.
#[derive(Clone, Debug)]
pub(crate) struct Signal {
    /// `deviceName + " " + signalName [+ ": " + signalDescription]`.
    pub id: String,
    pub times: Vec<f64>,
    pub values: Vec<f32>,
}

/// The DAD spectra of `DADn.sd`/`DADn.sp`.
#[derive(Debug)]
pub(crate) struct DadSpectra {
    pub sp: PathBuf,
    pub records: Vec<DadRecord>,
}

/// pwiz `MassHunterData` for one `.d` directory.
pub(crate) struct MassHunterData {
    ds: Mutex<AgilentDataset>,
    profile_path: Option<PathBuf>,
    pub rows: Vec<Row>,
    pub device_type: DeviceType,
    pub device_name: String,
    pub serial_number: String,
    pub ion_modes: Vec<IonizationMode>,
    pub scan_types: u32,
    pub spectra_format: MSStorageMode,
    pub acquisition_time: String,
    pub transitions: Vec<Transition>,
    pub signals: Vec<Signal>,
    pub dad: Option<DadSpectra>,
}

impl MassHunterData {
    /// `MassHunterData::create(path)`, with every gate checked up front.
    pub fn open(dir: &Path) -> Result<Self> {
        let acq = find_ci(dir, "AcqData")
            .filter(|p| p.is_dir())
            .ok_or_else(|| unsupported(format!("{} has no AcqData directory", dir.display())))?;
        if find_ci(&acq, "IMSFrame.bin").is_some() {
            return Err(unsupported(
                "ion-mobility data (AcqData/IMSFrame.bin, Agilent 6560) is not supported",
            ));
        }
        let scan_path = find_ci(&acq, "MSScan.bin")
            .ok_or_else(|| unsupported("AcqData/MSScan.bin is missing"))?;
        let head = std::fs::read(&scan_path)?;
        let header = scan_file_header(&head)
            .map_err(|e| Error::Malformed(format!("[Reader_Agilent] MSScan.bin: {e}")))?;
        drop(head);

        let ds = AgilentDataset::open(dir)
            .map_err(|e| Error::Malformed(format!("[Reader_Agilent] {e}")))?;
        let (layout, _) = ds.layout();
        if layout.ims {
            return Err(unsupported("ion-mobility MSScan layout is not supported"));
        }

        // Devices.xml: the mass spectrometer and the other modules
        let devices_xml = read_text(&acq, "Devices.xml")
            .ok_or_else(|| unsupported("AcqData/Devices.xml is missing"))?;
        let devs = devices(&devices_xml);
        let mut ms_devices = Vec::new();
        for d in &devs {
            let code = d.device_type.unwrap_or(-1);
            if let Some(t) = DeviceType::from_code(code) {
                ms_devices.push((t, d));
            } else if !matches!(code, 14 | 40) {
                // 14 = diode array detector, 40 = column compartment (the verified non-MS modules)
                return Err(unsupported(format!(
                    "Devices.xml device \"{}\" has type code {code}, which is not verified (verified: 4 TOF, 5 triple quadrupole, 14 DAD, 40 TCC)",
                    d.name
                )));
            }
        }
        let (device_type, ms_device) = match ms_devices.as_slice() {
            [one] => *one,
            [] => return Err(unsupported("Devices.xml names no mass spectrometer")),
            _ => {
                return Err(unsupported(
                    "[createInstrumentConfigurations] Mixed device types not supported.",
                ));
            }
        };
        let expected_layout = match device_type {
            DeviceType::TimeOfFlight => 4,
            DeviceType::TandemQuadrupole => 5,
        };
        if header.layout_version != expected_layout || header.block_count < 1 {
            return Err(unsupported(format!(
                "MSScan.bin layout {} with {} spectrum blocks for device type {device_type:?} is not verified",
                header.layout_version, header.block_count
            )));
        }

        let profile_path = find_ci(&acq, "MSProfile.bin")
            .filter(|p| std::fs::metadata(p).is_ok_and(|m| m.len() > 0));
        let peak_path = find_ci(&acq, "MSPeak.bin");

        // MSScan.bin rows
        let mut rows = Vec::with_capacity(ds.records().len());
        let mut ion_modes = Vec::new();
        for r in ds.records() {
            rows.push(classify(
                r,
                device_type,
                profile_path.is_some(),
                peak_path.is_some(),
                &mut ion_modes,
            )?);
        }
        if ion_modes.len() > 1 {
            return Err(unsupported(format!(
                "several ionization modes in one acquisition ({ion_modes:?}) are not verified"
            )));
        }
        let mut scan_types = 0u32;
        let (mut has_profile, mut has_peak) = (false, false);
        for row in &rows {
            scan_types |= row.scan_type.bit();
            match row.block {
                BlockKind::QuadProfile => has_profile = true,
                BlockKind::QuadPoints => has_peak = true,
                BlockKind::TofPeaksNoProfile => {
                    has_profile = true;
                    has_peak = true;
                }
            }
        }
        let spectra_format = match (has_profile, has_peak) {
            (true, true) => MSStorageMode::Mixed,
            (true, false) => MSStorageMode::ProfileSpectrum,
            (false, true) => MSStorageMode::PeakDetectedSpectrum,
            (false, false) => MSStorageMode::Unspecified,
        };
        if scan_types & MSScanType::SelectedIon.bit() != 0 {
            return Err(unsupported(
                "SIM scans: the Q1 of MassHunter's SIM transitions is not reproducible from the stored values (unverified)",
            ));
        }

        // Contents.xml AcquiredTime, written as-is with "Z" (pwiz getAcquisitionTime(false))
        let contents = read_text(&acq, "Contents.xml")
            .ok_or_else(|| unsupported("AcqData/Contents.xml is missing"))?;
        let acquired = tag_text(&contents, "AcquiredTime").unwrap_or_default();
        let acquisition_time = start_time_stamp(&acquired)?;

        // sample_info.xml "Sample Name" (pwiz writes a Sample; unverified)
        if let Some(info) = read_text(&acq, "sample_info.xml") {
            let fields = openreadout_agilent_ms::dataset::sample_fields(&info);
            if fields
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case("Sample Name") && !v.trim().is_empty())
            {
                return Err(unsupported(
                    "sample_info.xml names a sample: the sampleList pwiz writes for it is unverified",
                ));
            }
        }

        let mut data = MassHunterData {
            ds: Mutex::new(ds),
            profile_path,
            rows,
            device_type,
            device_name: ms_device.name.clone(),
            serial_number: ms_device.serial.clone().unwrap_or_default(),
            ion_modes,
            scan_types,
            spectra_format,
            acquisition_time,
            transitions: Vec::new(),
            signals: Vec::new(),
            dad: None,
        };
        data.transitions = data.mrm_transitions()?;
        data.signals = signals(&acq, &devs)?;
        data.dad = dad_spectra(&acq)?;
        Ok(data)
    }

    /// The MRM transitions: the MRM rows grouped by time segment, scan method, Q1, collision
    /// energy and polarity; every product (point index) of a group gives one transition per
    /// distinct stored m/z, all with the group's whole chromatogram.
    fn mrm_transitions(&self) -> Result<Vec<Transition>> {
        type Key = (i32, i32, u64, u64, bool);
        let mut groups: BTreeMap<Key, Vec<usize>> = BTreeMap::new();
        for (i, row) in self.rows.iter().enumerate() {
            if row.scan_type != MSScanType::MultipleReaction {
                continue;
            }
            let r = &row.rec;
            let key = (
                r.time_segment_id.unwrap_or(0),
                r.scan_method_id.unwrap_or(0),
                r.mz_of_interest.unwrap_or(0.0).to_bits(),
                r.collision_energy.unwrap_or(0.0).abs().to_bits(),
                row.polarity == IonPolarity::Negative,
            );
            groups.entry(key).or_default().push(i);
        }
        let mut out: Vec<Transition> = Vec::new();
        for rows in groups.values() {
            let first = &self.rows[rows[0]];
            let mut points = Vec::with_capacity(rows.len());
            for &i in rows {
                let (x, y) = self.peaks(i).map_err(|e| unsupported(e.to_string()))?;
                points.push((self.rows[i].rec.scan_time_min, x, y));
            }
            let n = points[0].1.len();
            if n == 0 || points.iter().any(|p| p.1.len() != n) {
                return Err(unsupported(format!(
                    "MRM scan method {:?} has scans with different (or no) product counts; unverified",
                    first.rec.scan_method_id
                )));
            }
            let start = points.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
            let end = points.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
            for k in 0..n {
                let mut variants: Vec<f64> = points.iter().map(|p| p.1[k]).collect();
                variants.sort_by(f64::total_cmp);
                variants.dedup();
                for mz in variants {
                    out.push(Transition {
                        q1: first.rec.mz_of_interest.unwrap_or(0.0),
                        q3: mz - MRM_Q3_OFFSET,
                        polarity: first.polarity,
                        collision_energy: first.rec.collision_energy.unwrap_or(0.0).abs(),
                        start,
                        end,
                        times: points.iter().map(|p| p.0).collect(),
                        intensities: points.iter().map(|p| p.2[k]).collect(),
                    });
                }
            }
        }
        // std::set<Transition> order: Q1, then Q3 (observed); ties and mixed polarities are unverified
        out.sort_by(|a, b| a.q1.total_cmp(&b.q1).then(a.q3.total_cmp(&b.q3)));
        for w in out.windows(2) {
            if w[0].q1 == w[1].q1 && w[0].q3 == w[1].q3 {
                return Err(unsupported(format!(
                    "two MRM transitions Q1={} Q3={} in different scan methods or time segments: their order and merging are unverified",
                    w[0].q1, w[0].q3
                )));
            }
        }
        if out.windows(2).any(|w| w[0].polarity != w[1].polarity) {
            return Err(unsupported(
                "MRM transitions of both polarities: their order is unverified",
            ));
        }
        Ok(out)
    }

    /// The stored point list (or time-of-flight centroids) of row `i`, in m/z order.
    pub fn peaks(&self, i: usize) -> msc_model::Result<(Vec<f64>, Vec<f32>)> {
        let mut ds = self.ds.lock().expect("dataset lock");
        let sp = ds
            .read_spectrum_view(0, i as u64, SpectrumView::Centroid)
            .map_err(|e| runtime(format!("[Reader_Agilent] {e}")))?;
        if !sp.centroided {
            return Err(runtime(format!(
                "[Reader_Agilent] scan {}: the decoder returned a profile where centroids were expected",
                self.rows[i].rec.scan_id
            )));
        }
        Ok((sp.mz, sp.intensity))
    }

    /// The whole quadrupole profile of row `i` (every bin, zeros included).
    pub fn quad_profile(&self, i: usize) -> msc_model::Result<(Vec<f64>, Vec<f32>)> {
        let row = &self.rows[i];
        let r = &row.rec;
        let blk = r
            .blocks
            .iter()
            .find(|b| b.format_id == FORMAT_PEAK)
            .ok_or_else(|| runtime("[Reader_Agilent] quadrupole profile block missing"))?;
        let path = self
            .profile_path
            .as_ref()
            .ok_or_else(|| runtime("[Reader_Agilent] MSProfile.bin is missing"))?;
        let n = usize::try_from(blk.point_count)
            .map_err(|_| runtime("[Reader_Agilent] negative point count"))?;
        let bytes = read_block(path, blk.offset, blk.byte_count)?;
        let (first, block_step, counts) = decode_quad_profile(&bytes, n)
            .map_err(|e| runtime(format!("[Reader_Agilent] scan {}: {e}", r.scan_id)))?;
        // The block's own step is stored with a reduced mantissa; the record's SamplingPeriod holds
        // the step as set (openreadout-agilent-ms quad_profile).
        let step = r
            .sampling_period
            .filter(|p| p.is_finite() && *p > 0.0 && (p - block_step).abs() < 1e-3 * block_step)
            .map_or(block_step, |p| {
                format!("{}", p as f32).parse::<f64>().unwrap_or(p)
            });
        // MHDAC returns these m/z values as the f32 grid point converted through 7 significant
        // decimal digits (150.1, not 150.10000610351562), observed on every quadrupole profile of the
        // fixtures, all sampled at 0.1; other sampling steps are unverified
        if step != 0.1 {
            return Err(runtime(format!(
                "[Reader_Agilent] scan {}: quadrupole profile sampled every {step} m/z is not verified (verified: 0.1)",
                r.scan_id
            )));
        }
        let x = (0..n)
            .map(|k| decimal7(step.mul_add(k as f64, first) as f32))
            .collect();
        let y = counts.iter().map(|&c| c as f32).collect();
        Ok((x, y))
    }

    /// `getNonMsSpectrum(row)`: (retention time in minutes, wavelengths, values).
    pub fn non_ms_spectrum(&self, row: usize) -> msc_model::Result<(f64, Vec<f64>, Vec<f32>)> {
        let d = self
            .dad
            .as_ref()
            .ok_or_else(|| runtime("[Reader_Agilent] no DAD spectra"))?;
        let r = d
            .records
            .get(row)
            .ok_or_else(|| runtime(format!("[Reader_Agilent] DAD spectrum {row} out of range")))?;
        let bytes = read_block(&d.sp, i64::from(r.offset), i64::from(r.byte_len))?;
        let values = dad_values(&bytes, r.points)
            .ok_or_else(|| runtime(format!("[Reader_Agilent] DAD spectrum {row} is cut off")))?;
        let wavelengths = (0..r.points)
            .map(|k| r.first_nm + r.step_nm * f64::from(k))
            .collect();
        Ok((
            r.time_min,
            wavelengths,
            values.iter().map(|&v| v as f32).collect(),
        ))
    }

    pub fn non_ms_scan_count(&self) -> usize {
        self.dad.as_ref().map_or(0, |d| d.records.len())
    }
}

/// An f32 converted to f64 through its 7-significant-digit decimal form (150.1f32 -> 150.1).
fn decimal7(v: f32) -> f64 {
    format!("{:.6e}", f64::from(v))
        .parse()
        .unwrap_or(f64::from(v))
}

fn read_block(path: &Path, offset: i64, len: i64) -> msc_model::Result<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let (Ok(off), Ok(n)) = (u64::try_from(offset), usize::try_from(len)) else {
        return Err(runtime("[Reader_Agilent] negative block offset or length"));
    };
    let mut f = std::fs::File::open(path)
        .map_err(|e| runtime(format!("[Reader_Agilent] {}: {e}", path.display())))?;
    f.seek(SeekFrom::Start(off))
        .map_err(|e| runtime(format!("[Reader_Agilent] {}: {e}", path.display())))?;
    let mut buf = vec![0u8; n];
    f.read_exact(&mut buf)
        .map_err(|e| runtime(format!("[Reader_Agilent] {}: {e}", path.display())))?;
    Ok(buf)
}

/// Resolve one MSScan.bin record, failing closed on anything outside the verified conditions.
fn classify(
    r: &ScanRecord,
    device_type: DeviceType,
    has_profile_file: bool,
    has_peak_file: bool,
    ion_modes: &mut Vec<IonizationMode>,
) -> Result<Row> {
    let id = r.scan_id;
    let scan_type = MSScanType::from_code(r.scan_type).ok_or_else(|| {
        unsupported(format!(
            "scan {id}: MSScan ScanType {} is not verified (verified: 1 scan, 256 MRM, 512 product ion, 2048 neutral loss)",
            r.scan_type
        ))
    })?;
    let polarity = r
        .ion_polarity
        .and_then(IonPolarity::from_code)
        .ok_or_else(|| {
            unsupported(format!(
                "[translateAsPolarityType] scan {id}: IonPolarity {:?} is not verified",
                r.ion_polarity
            ))
        })?;
    let mode = r
        .ion_mode
        .and_then(IonizationMode::from_code)
        .ok_or_else(|| {
            unsupported(format!(
                "scan {id}: IonMode {:?} is not verified (verified: 1 multimode, 32 APCI, 64 ESI)",
                r.ion_mode
            ))
        })?;
    if !ion_modes.contains(&mode) {
        ion_modes.push(mode);
    }
    let expected_level = match scan_type {
        MSScanType::Scan | MSScanType::SelectedIon => 1,
        _ => 2,
    };
    if r.ms_level != expected_level {
        return Err(unsupported(format!(
            "scan {id}: MS level {} with ScanType {} is not verified",
            r.ms_level, r.scan_type
        )));
    }
    if device_type == DeviceType::TimeOfFlight && scan_type != MSScanType::Scan {
        return Err(unsupported(format!(
            "scan {id}: TOF ScanType {} is not verified",
            r.scan_type
        )));
    }
    let ce = r.collision_energy.unwrap_or(0.0);
    if expected_level == 1 && ce != 0.0 {
        return Err(unsupported(format!(
            "scan {id}: MS1 scan with collision energy {ce} (all-ions MS2) is not verified"
        )));
    }
    if ce < 0.0 && polarity == IonPolarity::Positive {
        return Err(unsupported(format!(
            "scan {id}: negative collision energy in a positive scan is not verified"
        )));
    }
    if expected_level == 2 && r.mz_of_interest.is_none_or(|m| m <= 0.0) {
        return Err(unsupported(format!(
            "scan {id}: MS/MS scan without an m/z of interest is not verified"
        )));
    }
    if r.parent_scan_id.is_some_and(|p| p > 0 && p != id) || r.charge_state.is_some_and(|z| z > 0) {
        return Err(unsupported(format!(
            "scan {id}: parent scan or precursor charge fields are not verified"
        )));
    }
    if r.frame_id.is_some() || r.drift_bin.is_some() {
        return Err(unsupported("ion-mobility scans are not supported"));
    }
    let block = match device_type {
        DeviceType::TandemQuadrupole => {
            let [b] = r.blocks.as_slice() else {
                return Err(unsupported(format!(
                    "scan {id}: {} spectrum blocks in a triple-quadrupole record are not verified",
                    r.blocks.len()
                )));
            };
            let n = b.point_count;
            if n <= 0 {
                return Err(unsupported(format!(
                    "scan {id}: empty spectrum is not verified"
                )));
            }
            if b.format_id == FORMAT_PEAK
                && has_profile_file
                && n.checked_mul(4).and_then(|v| v.checked_add(8)) == Some(b.byte_count)
            {
                BlockKind::QuadProfile
            } else if (b.format_id == FORMAT_QUAD_PEAK && b.byte_count == 8 * n
                || b.format_id == FORMAT_PROFILE && b.byte_count == 8 * n)
                && has_peak_file
            {
                BlockKind::QuadPoints
            } else {
                return Err(unsupported(format!(
                    "scan {id}: spectrum format {} with {} bytes for {n} points is not verified",
                    b.format_id, b.byte_count
                )));
            }
        }
        DeviceType::TimeOfFlight => {
            let profile = r.blocks.iter().find(|b| b.format_id == FORMAT_PROFILE);
            let peak = r.blocks.iter().find(|b| b.format_id == FORMAT_PEAK);
            match (profile, peak) {
                (Some(p), Some(c)) if p.point_count > 0 && c.point_count > 0 && has_peak_file => {
                    if has_profile_file {
                        // MHDAC's profiles (and its centroid and mass-range answers when a profile
                        // is present) have no oracle fixture
                        return Err(unsupported(
                            "time-of-flight data with an MSProfile.bin is not supported: the profile spectra (m/z calibration, sampling) and MHDAC's answers next to them are unverified; only centroid-only (no MSProfile.bin) TOF data is verified",
                        ));
                    }
                    BlockKind::TofPeaksNoProfile
                }
                _ => {
                    return Err(unsupported(format!(
                        "scan {id}: TOF record without both a profile and a centroid block is not verified"
                    )));
                }
            }
        }
    };
    Ok(Row {
        rec: r.clone(),
        scan_type,
        polarity,
        block,
    })
}

/// `encode_xml_datetime(getAcquisitionTime(false))`: Contents.xml `AcquiredTime` written with "Z".
/// Only the zone-less `YYYY-MM-DDTHH:MM:SS` form is verified.
fn start_time_stamp(acquired: &str) -> Result<String> {
    let b = acquired.as_bytes();
    let digits = |r: std::ops::Range<usize>| r.into_iter().all(|i| b[i].is_ascii_digit());
    if b.len() == 19
        && digits(0..4)
        && b[4] == b'-'
        && digits(5..7)
        && b[7] == b'-'
        && digits(8..10)
        && b[10] == b'T'
        && digits(11..13)
        && b[13] == b':'
        && digits(14..16)
        && b[16] == b':'
        && digits(17..19)
    {
        return Ok(format!("{acquired}Z"));
    }
    Err(unsupported(format!(
        "Contents.xml AcquiredTime {acquired:?} is not in the verified zone-less YYYY-MM-DDTHH:MM:SS form"
    )))
}

/// The device signals pwiz writes as chromatograms (`getSignals` + `translateAsChromatogramType`).
fn signals(acq: &Path, _devs: &[openreadout_agilent_ms::Device]) -> Result<Vec<Signal>> {
    let mut cds: Vec<PathBuf> = std::fs::read_dir(acq)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cd")))
        .collect();
    cds.sort();
    let mut out = Vec::new();
    for cd in cds {
        let stem = cd
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let module: String = stem
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_ascii_uppercase();
        let cg = find_ci(acq, &format!("{stem}.cg"))
            .ok_or_else(|| unsupported(format!("{stem}.cd has no {stem}.cg")))?;
        let dir = signal_directory(&std::fs::read(&cd)?)
            .map_err(|e| unsupported(format!("{stem}.cd: {e}")))?;
        match module.as_str() {
            // ThermostattedColumnCompartment: CVID_Unknown, not written
            "TCC" => continue,
            "DAD" => {}
            _ => {
                return Err(unsupported(format!(
                    "device signals of {stem}.cd are not verified (verified: DAD detector signals, TCC readings)"
                )));
            }
        }
        let cg_bytes = std::fs::read(&cg)?;
        for def in &dir.signals {
            out.push(dad_signal(&stem, def, &cg_bytes)?);
        }
    }
    if out.len() > 1 {
        return Err(unsupported(
            "several DAD signals: their chromatogram order is unverified",
        ));
    }
    Ok(out)
}

fn dad_signal(stem: &str, def: &SignalDef, cg: &[u8]) -> Result<Signal> {
    if def.kind != 1 {
        return Err(unsupported(format!(
            "{stem} signal {}: kind {} (instrument curve) is not verified",
            def.id, def.kind
        )));
    }
    if def.id.is_empty() {
        return Err(unsupported(format!(
            "{stem} signal without a name is not verified"
        )));
    }
    let (t0, dt, v) = signal_block(cg, def)
        .ok_or_else(|| unsupported(format!("{stem}.cg: signal {} is cut off", def.id)))?;
    let mut id = format!("{stem} {}", def.id);
    let desc = def.description.trim();
    if !desc.is_empty() {
        id.push_str(": ");
        id.push_str(&def.description);
    }
    Ok(Signal {
        id,
        times: (0..v.len()).map(|i| t0 + dt * i as f64).collect(),
        values: v.iter().map(|&x| x as f32).collect(),
    })
}

fn dad_spectra(acq: &Path) -> Result<Option<DadSpectra>> {
    let mut sds: Vec<PathBuf> = std::fs::read_dir(acq)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sd")))
        .collect();
    sds.sort();
    match sds.as_slice() {
        [] => Ok(None),
        [sd] => {
            let stem = sd
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !stem.to_ascii_uppercase().starts_with("DAD") {
                return Err(unsupported(format!(
                    "{stem}.sd spectra are not verified (verified: DAD spectra)"
                )));
            }
            let sp = find_ci(acq, &format!("{stem}.sp"))
                .ok_or_else(|| unsupported(format!("{stem}.sd has no {stem}.sp")))?;
            let records = parse_dad_index(&std::fs::read(sd)?)
                .map_err(|e| unsupported(format!("{stem}.sd: {e}")))?;
            Ok((!records.is_empty()).then_some(DadSpectra { sp, records }))
        }
        _ => Err(unsupported(
            "several DAD spectrum files: their order is unverified",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal7_gives_the_short_decimal() {
        // GFb_4Scan_TimeSegs_1530_100ng.d scanId=1: 150.1, 150.2, 1599.8 in the oracle
        assert_eq!(decimal7(0.1f64.mul_add(1.0, 150.0) as f32), 150.1);
        assert_eq!(decimal7(0.1f64.mul_add(2.0, 150.0) as f32), 150.2);
        assert_eq!(decimal7(0.1f64.mul_add(14498.0, 150.0) as f32), 1599.8);
        assert_eq!(decimal7(1600.0), 1600.0);
    }

    #[test]
    fn acquired_time_forms() {
        assert_eq!(
            start_time_stamp("2007-10-20T20:12:18").unwrap(),
            "2007-10-20T20:12:18Z"
        );
        assert!(start_time_stamp("2005-11-20T5:53:39").is_err());
        assert!(start_time_stamp("2015-01-01T10:00:00+02:00").is_err());
    }
}
