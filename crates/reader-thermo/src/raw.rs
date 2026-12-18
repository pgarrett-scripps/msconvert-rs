// Original work for msconvert-rs (Apache-2.0). Plays the role of pwiz's vendor_api `RawFile`
// (which wraps Thermo's RawFileReader and is not opened by this project) on top of the open
// sage-plus-raw reader. Every layout fact used here beyond the sage-plus-raw API comes from
// black-box study of RAW files against oracle output; each is noted where it is used.

//! Per-file and per-scan access to a Thermo RAW file, shaped like the vendor API pwiz calls.

use crate::detail::{
    InstrumentModelType, IonizationType, MassAnalyzerType, PolarityType, ScanType, activation,
    is_ft_icr_family, is_lcq_family, parse_instrument_model_type,
};
use msc_io::{Error, Result};
use rawbridge_thermo::scan_event::ScanEvent;
use rawbridge_thermo::scan_index::ScanIndexEntry;
use rawbridge_thermo::{OpenOptions, RawFileReader, ScanParams};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// pwiz vendor_api `ControllerType`, numbered as in the RAW controller table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControllerType {
    /// Mass spectrometer (table type 0).
    Ms,
    /// Table type 2: pump pressure controllers in the qehf-dda and lumos-dda fixtures, for
    /// which the oracle writes "Pump Pressure n" chromatograms.
    Type2,
    /// Table type 4: pump controllers in the hcdot-phospho fixture, for which the oracle writes
    /// no spectra and no chromatograms.
    Type4,
    /// Table type 5: Thermo `Device.Other` (RawFileReader numbering MS 0, MSAnalog 1, Analog 2,
    /// UV 3, Pda 4, Other 5; pwiz's 64-bit `Controller_Other`). Seen last-but-one in the
    /// PXD028735 Q Exactive HF-X and deephela Exploris 480 files ([2, 2, 5, 0]). pwiz's
    /// ChromatogramList_Thermo has no case for `Controller_Other`, so it writes nothing for it.
    Other,
}

/// One entry of the RAW controller table.
#[derive(Clone, Debug)]
pub struct Controller {
    /// Device type.
    pub type_: ControllerType,
    /// Run header address.
    pub addr: u64,
}

/// pwiz vendor_api `InstrumentData` (the fields Reader_Thermo uses).
#[derive(Clone, Debug, Default)]
pub struct InstrumentData {
    /// Instrument name.
    pub name: String,
    /// Instrument model string.
    pub model: String,
    /// Serial number.
    pub serial_number: String,
    /// Acquisition software version.
    pub software_version: String,
}

/// An open RAW file shared by the spectrum and chromatogram lists (pwiz `RawFilePtr`).
pub struct RawFile {
    /// The sage-plus-raw reader (scan index, events, trailers).
    pub raw: RawFileReader,
    path: PathBuf,
    pool: Mutex<Vec<BufReader<File>>>,
    /// InstID block of the MS controller.
    pub instrument_data: InstrumentData,
    /// Parsed instrument model.
    pub model: InstrumentModelType,
    /// Decimal places of masses in filter strings.
    pub filter_mass_precision: usize,
    /// Controller table, in file order.
    pub controllers: Vec<Controller>,
    method_text: std::sync::OnceLock<Option<String>>,
}

/// Size of a version 64+ RunHeader: SampleInfo (592), 13 file names (13 x 520) with two
/// doubles before the seventh (16), ten u32 (40), seven u64 addresses (56), two u32 (8), the
/// own address (8) and 96 unread bytes. Matches sage-plus-raw's RunHeader reader.
const RUN_HEADER_SIZE_V64: u64 = 592 + 13 * 520 + 16 + 40 + 56 + 8 + 8 + 96;
/// Offset in the RunHeader of the u32 holding the filter mass precision (the tenth u32 after
/// the file names). Observed: 2 or 4, matching the decimals of every oracle filter string.
const FILTER_PRECISION_OFFSET: u64 = 592 + 13 * 520 + 16 + 9 * 4;

fn malformed(msg: impl Into<String>) -> Error {
    Error::Malformed(msg.into())
}

fn raw_error(context: &str, e: rawbridge_thermo::Error) -> Error {
    Error::Malformed(format!("[Reader_Thermo] {context}: {e}"))
}

impl RawFile {
    /// Opens `path` (pwiz `RawFile::create`).
    pub fn open(path: &Path) -> Result<RawFile> {
        let file = File::open(path)?;
        let raw = RawFileReader::open_with(
            BufReader::new(file),
            OpenOptions::default().with_scan_parameters(),
        )
        .map_err(|e| raw_error("cannot open RAW file", e))?;
        if !(64..=66).contains(&raw.version) {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] Thermo RAW file format version {} is not supported: only versions 64 to 66 have been qualified against ProteoWizard",
                raw.version
            )));
        }
        if raw.flat_peaks {
            return Err(Error::Unsupported(
                "[Reader_Thermo] Thermo SRM/flat-peak scan data (TSQ triple quadrupole) is not supported: its scan metadata cannot be read faithfully".into(),
            ));
        }
        if raw.scan_index.len() != raw.num_scans as usize
            || raw.scan_events.len() != raw.num_scans as usize
        {
            return Err(malformed(
                "[Reader_Thermo] incomplete RAW scan index or scan events",
            ));
        }
        let mut f = BufReader::new(File::open(path)?);
        let own = raw.run_header.own_addr;
        let filter_mass_precision = read_u32_at(&mut f, own + FILTER_PRECISION_OFFSET)?;
        if !(0..=10).contains(&filter_mass_precision) {
            return Err(malformed(format!(
                "[Reader_Thermo] implausible filter mass precision {filter_mass_precision}"
            )));
        }
        let instrument_data = read_inst_id(&mut f, own + RUN_HEADER_SIZE_V64)?;
        let controllers = read_controller_table(&mut f, &raw)?;
        // pwiz RawFile.cpp (ed8dc8a): "HACK: disambiguate LTQ Velos/Orbitrap Velos, and
        // LTQ/LTQ-FT" parses the InstID name in place of these two model strings. pwiz's second
        // hack (an "LTQ Orbitrap" model with an empty name takes "Model" from the tune data, for
        // some broken Exactive files) is not ported: this reader does not read tune data.
        let model_string = match instrument_data.model.as_str() {
            "LTQ Velos" | "LTQ" => instrument_data.name.as_str(),
            m => m,
        };
        let mut model = parse_instrument_model_type(model_string);
        if model == InstrumentModelType::Unknown {
            model = parse_instrument_model_type(&instrument_data.name);
        }
        Ok(RawFile {
            raw,
            path: path.to_path_buf(),
            pool: Mutex::new(vec![f]),
            instrument_data,
            model,
            filter_mass_precision: filter_mass_precision as usize,
            controllers,
            method_text: std::sync::OnceLock::new(),
        })
    }

    /// The embedded instrument method text, if any.
    pub fn instrument_method_text(&self) -> Option<&str> {
        self.method_text
            .get_or_init(|| {
                self.with_source(|src| Ok(self.raw.instrument_method_text(src)))
                    .ok()
                    .flatten()
            })
            .as_deref()
    }

    /// pwiz `getIsolationWidth(scanSegment, scanEvent)`: the "Isolation Width:" of a scan event
    /// in the method's "Segment N Information" / "Scan Event Details:" listing (LTQ-style
    /// method text), 0 when not found.
    pub fn isolation_width_from_method(&self, segment: i32, event: i32) -> f64 {
        self.instrument_method_text()
            .and_then(|m| method_isolation_width(m, segment, event))
            .unwrap_or(0.0)
    }

    /// Runs `f` with a file handle from the pool (one per concurrent caller).
    pub fn with_source<T>(&self, f: impl FnOnce(&mut BufReader<File>) -> Result<T>) -> Result<T> {
        let taken = self.pool.lock().unwrap_or_else(|e| e.into_inner()).pop();
        let mut src = match taken {
            Some(s) => s,
            None => BufReader::new(File::open(&self.path)?),
        };
        let result = f(&mut src);
        self.pool
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(src);
        result
    }

    /// Number of controllers of a type (pwiz `getNumberOfControllersOfType`).
    pub fn number_of_controllers_of_type(&self, t: ControllerType) -> usize {
        self.controllers.iter().filter(|c| c.type_ == t).count()
    }

    /// First scan number.
    pub fn first_scan(&self) -> u32 {
        self.raw.run_header.sample_info.first_scan_number
    }

    /// Last scan number (pwiz `getLastScanNumber` for the MS controller).
    pub fn last_scan(&self) -> u32 {
        self.raw.run_header.sample_info.last_scan_number
    }

    /// Zero-based scan index of a scan number.
    pub fn idx(&self, scan: u32) -> Result<usize> {
        scan.checked_sub(self.first_scan())
            .map(|i| i as usize)
            .filter(|&i| i < self.raw.scan_index.len())
            .ok_or_else(|| malformed(format!("[Reader_Thermo] scan {scan} out of range")))
    }

    /// File creation time (pwiz `getCreationDate`): the FileHeader audit-start time, a
    /// local wall-clock time stored as a FILETIME. Observed to equal the oracle's
    /// startTimeStamp (truncated to seconds) on every fixture.
    pub fn creation_time(&self) -> f64 {
        self.raw.header.audit_start.time
    }

    /// Sample ID (pwiz `getSampleID`): the sequence row ID.
    pub fn sample_id(&self) -> &str {
        &self.raw.seq_row.id
    }

    /// Scan event for a scan number.
    pub fn event(&self, scan: u32) -> Result<&ScanEvent> {
        Ok(&self.raw.scan_events[self.idx(scan)?])
    }

    /// Scan index entry for a scan number.
    pub fn index_entry(&self, scan: u32) -> Result<&ScanIndexEntry> {
        Ok(&self.raw.scan_index[self.idx(scan)?])
    }

    /// Retention time in minutes (pwiz `rt`).
    pub fn rt(&self, scan: u32) -> Result<f64> {
        Ok(self.index_entry(scan)?.start_time)
    }

    /// MS order of a scan (pwiz `getMSOrder`).
    pub fn ms_order(&self, scan: u32) -> Result<i32> {
        ms_order(self.event(scan)?, scan)
    }

    /// Scan type of a scan (pwiz `getScanType`).
    pub fn scan_type(&self, scan: u32) -> Result<ScanType> {
        scan_type(self.event(scan)?, scan)
    }

    /// Trailer record of a scan, `None` when the file has none for it.
    pub fn trailer(&self, scan: u32) -> Result<Option<ScanParams<'_>>> {
        match self.raw.scan_params(scan) {
            Ok(p) => Ok(Some(p)),
            Err(rawbridge_thermo::Error::InvalidScanNumber(_)) => Ok(None),
            Err(e) => Err(raw_error(&format!("scan {scan} trailer"), e)),
        }
    }

    /// pwiz `getTrailerExtraValueLong(scan, label, default)`.
    pub fn trailer_long(&self, scan: u32, label: &str, default: i64) -> Result<i64> {
        Ok(self
            .trailer(scan)?
            .and_then(|t| t.0.get(label).and_then(|v| v.as_f64()))
            .map(|v| v as i64)
            .unwrap_or(default))
    }

    /// The analyzer of a scan as pwiz's vendor API reports it.
    pub fn mass_analyzer(&self, event: &ScanEvent) -> MassAnalyzerType {
        use rawbridge_thermo::Analyzer as A;
        match event.preamble.analyzer() {
            Some(A::ITMS) if is_lcq_family(self.model) => MassAnalyzerType::QuadrupoleIonTrap,
            Some(A::ITMS) => MassAnalyzerType::LinearIonTrap,
            Some(A::FTMS) if is_ft_icr_family(self.model) => MassAnalyzerType::Fticr,
            Some(A::FTMS) => MassAnalyzerType::Orbitrap,
            Some(A::TQMS) => MassAnalyzerType::TripleQuadrupole,
            Some(A::SQMS) => MassAnalyzerType::SingleQuadrupole,
            Some(A::TOFMS) => MassAnalyzerType::Tof,
            Some(A::Sector) => MassAnalyzerType::MagneticSector,
            // Code 7, the Orbitrap Astral's analyzer (pwiz reports ASTMS, MS:1003379).
            Some(A::ASTMS) => MassAnalyzerType::Astral,
            // A code sage-plus-raw names after 0.3.0 is refused by `check_named_codes`
            // before any scan metadata is built.
            None | Some(_) => MassAnalyzerType::Unknown,
        }
    }

    /// pwiz `getMassList(scan, "", Cutoff_None, 0, 0, centroid)`: the scan's peaks.
    ///
    /// Centroid scans, and profile scans when `centroid` is set, give the stored centroid
    /// list. Profile scans otherwise give the stored profile signal with the zero-intensity
    /// points RawFileReader adds around it (see [`pad_profile`]).
    pub fn mass_list(&self, scan: u32, centroid: bool) -> Result<(Vec<f64>, Vec<f64>)> {
        let idx = self.idx(scan)? as u32;
        let event = self.event(scan)?;
        let profile_scan = match event.preamble.scan_mode() {
            Some(rawbridge_thermo::ScanMode::Profile) => true,
            Some(rawbridge_thermo::ScanMode::Centroid) => false,
            None => {
                return Err(Error::Unsupported(format!(
                    "[Reader_Thermo] scan {scan}: unreadable profile/centroid byte in the scan event"
                )));
            }
            Some(m) => {
                return Err(Error::Unsupported(format!(
                    "[Reader_Thermo] scan {scan}: scan mode {m:?} (preamble byte 5 = {}) is not verified against ProteoWizard",
                    event.preamble.bytes.get(5).copied().unwrap_or(0)
                )));
            }
        };
        self.with_source(|src| {
            if profile_scan {
                let packet = self
                    .raw
                    .read_scan(src, scan)
                    .map_err(|e| raw_error(&format!("scan {scan}"), e))?;
                let Some(profile) = &packet.profile else {
                    return Err(Error::Unsupported(format!(
                        "[Reader_Thermo] scan {scan}: profile scan without a decoded profile packet"
                    )));
                };
                {
                    if !centroid {
                        return pad_profile(profile, &event.coefficients, scan);
                    }
                    // Vendor centroiding returns the stored centroid list (verified against
                    // pwiz's -centroid.mzML references for FT scans). Ion-trap profile scans
                    // store none: RawFileReader centroids them itself, which is not available.
                    let has_signal = profile
                        .chunks
                        .iter()
                        .any(|c| c.signal.iter().any(|&v| v != 0.0));
                    if packet.peaks.is_empty() && has_signal {
                        return Err(Error::Unsupported(format!(
                            "[Reader_Thermo] scan {scan}: vendor centroiding of a profile scan without a stored centroid list (ion trap) is not available"
                        )));
                    }
                }
            }
            let a = rawbridge_thermo::try_extract_spectrum_arrays(&self.raw, src, idx, false)
                .map_err(|e| raw_error(&format!("scan {scan}"), e))?;
            if a.dropped_peaks != 0 {
                return Err(malformed(format!(
                    "[Reader_Thermo] scan {scan}: {} invalid peaks (non-finite or nonpositive m/z or intensity); refusing a spectrum with silently removed peaks",
                    a.dropped_peaks
                )));
            }
            Ok((a.mz, a.intensity))
        })
    }

    /// Builds the [`ScanInfo`] of a scan (pwiz `getScanInfo`).
    pub fn scan_info(&self, scan: u32) -> Result<ScanInfo<'_>> {
        ScanInfo::new(self, scan)
    }
}

/// Isolation width of `event` in `segment` from LTQ-style method text.
pub fn method_isolation_width(method: &str, segment: i32, event: i32) -> Option<f64> {
    let seg_header = format!("Segment {segment} Information");
    let seg_start = method.find(&seg_header)?;
    let rest = &method[seg_start + seg_header.len()..];
    let rest = match rest.find("Segment ") {
        Some(end) if rest[end..].contains(" Information") => {
            let next = rest[end..]
                .find(" Information")
                .map(|i| end + i)
                .unwrap_or(rest.len());
            &rest[..next]
        }
        _ => rest,
    };
    let details = rest.find("Scan Event Details:")?;
    let mut in_event = false;
    for line in rest[details..].lines().skip(1) {
        let t = line.trim();
        if let Some((n, _)) = t.split_once(':')
            && !n.is_empty()
            && n.chars().all(|c| c.is_ascii_digit())
        {
            in_event = n.parse::<i32>().ok() == Some(event);
            continue;
        }
        if in_event && let Some(v) = t.strip_prefix("Isolation Width:") {
            return v.trim().parse().ok();
        }
    }
    None
}

fn read_u32_at(f: &mut BufReader<File>, pos: u64) -> Result<u32> {
    let mut b = [0u8; 4];
    f.seek(SeekFrom::Start(pos))?;
    f.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_pascal(f: &mut BufReader<File>) -> Result<String> {
    let mut b = [0u8; 4];
    f.read_exact(&mut b)?;
    let n = u32::from_le_bytes(b) as usize;
    if n > 4096 {
        return Err(malformed(
            "[Reader_Thermo] implausible string length in the InstID block",
        ));
    }
    let mut raw = vec![0u8; n * 2];
    f.read_exact(&mut raw)?;
    let units: Vec<u16> = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16(&units[..end])
        .map_err(|_| malformed("[Reader_Thermo] invalid UTF-16 in the InstID block"))
}

/// The InstID block that follows the MS RunHeader: three u32, then the pascal strings
/// name, model, serial number and software version (layout of the first two shared with
/// sage-plus-raw; the next two observed to equal the oracle's serial number and Xcalibur
/// version on every fixture).
fn read_inst_id(f: &mut BufReader<File>, pos: u64) -> Result<InstrumentData> {
    f.seek(SeekFrom::Start(pos + 12))?;
    Ok(InstrumentData {
        name: read_pascal(f)?,
        model: read_pascal(f)?,
        serial_number: read_pascal(f)?,
        software_version: read_pascal(f)?,
    })
}

/// The controller table in RawFileInfo: 16-byte entries (u32 device type, u32 controller
/// index, u64 run header address) whose addresses sage-plus-raw reads as `run_header_addrs`.
/// Located by matching those addresses in the file head (consumer-side parse pending an
/// upstream API). See [`ControllerType`] for the accepted types.
fn read_controller_table(f: &mut BufReader<File>, raw: &RawFileReader) -> Result<Vec<Controller>> {
    let addrs: Vec<u64> = raw
        .raw_file_info
        .preamble
        .run_header_addrs
        .iter()
        .copied()
        .take(raw.raw_file_info.preamble.controller_count.max(1) as usize)
        .collect();
    if addrs.is_empty() || addrs.contains(&0) {
        return Err(malformed("[Reader_Thermo] empty controller table"));
    }
    let head_len = raw.data_addr.min(1 << 20) as usize;
    let mut head = vec![0u8; head_len];
    f.seek(SeekFrom::Start(0))?;
    f.read_exact(&mut head)?;
    let needle = addrs[0].to_le_bytes();
    let u32_at = |p: usize| u32::from_le_bytes(head[p..p + 4].try_into().expect("4 bytes"));
    let u64_at = |p: usize| u64::from_le_bytes(head[p..p + 8].try_into().expect("8 bytes"));
    let mut found = None;
    // Device types are RawFileReader `Device` values 0-5 (see [`ControllerType`]).
    let mut p = 8;
    while p + 16 * addrs.len() <= head.len() {
        if head[p..p + 8] == needle
            && (0..addrs.len()).all(|k| {
                let e = p + 16 * k;
                u64_at(e) == addrs[k] && u32_at(e - 4) == k as u32 && u32_at(e - 8) <= 5
            })
        {
            found = Some(p);
            break;
        }
        p += 1;
    }
    let p = found.ok_or_else(|| malformed("[Reader_Thermo] cannot locate the controller table"))?;
    // Only the table types seen in oracle fixtures are accepted: the type numbering differs
    // between pwiz's ControllerType and Thermo's Device enumerations for UV and PDA.
    let mut out = Vec::with_capacity(addrs.len());
    for (k, &addr) in addrs.iter().enumerate() {
        let type_ = match u32_at(p + 16 * k - 8) {
            0 => ControllerType::Ms,
            2 => ControllerType::Type2,
            4 => ControllerType::Type4,
            5 => ControllerType::Other,
            t => {
                return Err(Error::Unsupported(format!(
                    "[Reader_Thermo] controller {k} has device type {t}, which no verified fixture has (only 0, 2, 4 and 5 are read)"
                )));
            }
        };
        out.push(Controller { type_, addr });
    }
    let ms: Vec<&Controller> = out
        .iter()
        .filter(|c| c.type_ == ControllerType::Ms)
        .collect();
    if ms.len() != 1 || ms[0].addr != raw.run_header.own_addr {
        return Err(Error::Unsupported(format!(
            "[Reader_Thermo] {} MS controllers, or sage-plus-raw chose a run header (0x{:x}) other than the MS controller's; only files with one MS controller are read",
            ms.len(),
            raw.run_header.own_addr
        )));
    }
    Ok(out)
}

/// Profile signal as RawFileReader returns it: every stored bin, plus zero-intensity bins
/// around each signal chunk. Observed against the oracle:
///
/// - Signal bins: the m/z sage-plus-raw gives them (`Profile::to_mz_intensity`). Since 0.3.0
///   an ion-trap profile (no calibration coefficients) puts bin `q` at
///   `first_value + (q + 1) * step`, which is where the oracle and the instrument's own
///   scan-header base peak put it; an FT bin `q` is at `freq_to_mz(first_value + q * step)`
///   plus the chunk's m/z correction ("fudge").
/// - Zero bins: four before and four after every chunk (fewer where chunks are closer), and
///   `q` 1-4 and `nbins-3..=nbins` at the ends of the scan range, all where there is no signal,
///   placed with the same rule as the signal bins.
/// - A zero bin takes the fudge of the next chunk at or after it, or of the last chunk past
///   the end.
pub fn pad_profile(
    profile: &rawbridge_thermo::scan_data::Profile,
    coefficients: &[f64],
    scan: u32,
) -> Result<(Vec<f64>, Vec<f64>)> {
    use std::collections::BTreeMap;
    let chunks = &profile.chunks;
    if chunks.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    // sage-plus-raw's bin placement: one step up on the m/z axis of an ion-trap profile.
    let shift: i64 = if coefficients.is_empty() { 1 } else { 0 };
    let position = |q: i64, ci: usize| {
        rawbridge_thermo::scan_data::freq_to_mz(
            profile.first_value + q as f64 * profile.step,
            coefficients,
        ) + chunks[ci].fudge.unwrap_or(0.0) as f64
    };
    let signal = profile.to_mz_intensity(coefficients);
    // q -> (m/z, intensity)
    let mut bins: BTreeMap<i64, (f64, f64)> = BTreeMap::new();
    let mut k = 0;
    for (ci, c) in chunks.iter().enumerate() {
        for i in 0..c.signal.len() {
            let q = c.first_bin as i64 + i as i64 + shift;
            let (m, v) = signal[k];
            k += 1;
            // Guard: the zero bins below are placed by the same rule.
            if m.to_bits() != position(q, ci).to_bits() {
                return Err(malformed(format!(
                    "[Reader_Thermo] scan {scan}: profile bin {q} m/z {m} is not on the bin grid ({})",
                    position(q, ci)
                )));
            }
            bins.insert(q, (m, v));
        }
    }
    let nbins = profile.nbins as i64;
    let mut zeros: Vec<i64> = Vec::new();
    zeros.extend(1..=4);
    zeros.extend(nbins - 3..=nbins);
    let starts: Vec<i64> = chunks.iter().map(|c| c.first_bin as i64 + shift).collect();
    for (c, &first) in chunks.iter().zip(&starts) {
        let last = first + c.signal.len() as i64 - 1;
        zeros.extend(first - 4..first);
        zeros.extend(last + 1..=last + 4);
    }
    for q in zeros {
        if q < 1 || q > nbins || bins.contains_key(&q) {
            continue;
        }
        let next = starts.partition_point(|&s| s < q);
        bins.insert(q, (position(q, next.min(chunks.len() - 1)), 0.0));
    }
    let mut mz = Vec::with_capacity(bins.len());
    let mut intensity = Vec::with_capacity(bins.len());
    for (m, v) in bins.into_values() {
        if !m.is_finite() || !v.is_finite() {
            return Err(malformed(format!(
                "[Reader_Thermo] scan {scan}: profile point with non-finite m/z or intensity"
            )));
        }
        mz.push(m);
        intensity.push(v);
    }
    Ok((mz, intensity))
}

/// MS order from a scan event (pwiz `MSOrder`; only MS1..MS8 are readable).
pub fn ms_order(event: &ScanEvent, scan: u32) -> Result<i32> {
    use rawbridge_thermo::MsPower as P;
    Ok(match event.preamble.ms_power() {
        Some(P::Ms1) => 1,
        Some(P::Ms2) => 2,
        Some(P::Ms3) => 3,
        Some(P::Ms4) => 4,
        Some(P::Ms5) => 5,
        Some(P::Ms6) => 6,
        Some(P::Ms7) => 7,
        Some(P::Ms8) => 8,
        _ => {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] scan {scan}: unknown MS order in the scan event (neutral loss, neutral gain and parent scans cannot be read)"
            )));
        }
    })
}

/// Scan type from a scan event (pwiz `ScanType`).
pub fn scan_type(event: &ScanEvent, scan: u32) -> Result<ScanType> {
    use rawbridge_thermo::ScanType as S;
    Ok(match event.preamble.scan_type() {
        Some(S::Full) => ScanType::Full,
        Some(S::Zoom) => ScanType::Zoom,
        Some(S::Sim) => ScanType::Sim,
        Some(S::Srm) => ScanType::Srm,
        Some(S::Crm) => ScanType::Crm,
        Some(S::Q1) => ScanType::Q1,
        Some(S::Q3) => ScanType::Q3,
        _ => {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] scan {scan}: unknown scan type in the scan event"
            )));
        }
    })
}

/// Activation of a reaction word (consumer-side parse pending an upstream API). Only the
/// words verified against oracle fixtures are read: 1 CID (LTQ Velos, IT-HCD-SPS), 9 ETD
/// (BSA-FT-ETD), 11 HCD (BSA-FT-HCD and others).
fn reaction_activation(word: u32, scan: u32) -> Result<(u32, &'static str)> {
    Ok(match word {
        1 => (activation::CID, "cid"),
        9 => (activation::ETD, "etd"),
        11 => (activation::HCD, "hcd"),
        w => {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] scan {scan}: reaction activation word {w} is not supported (only the verified words 1 CID, 9 ETD and 11 HCD are read)"
            )));
        }
    })
}

/// pwiz vendor_api `PrecursorInfo`.
#[derive(Clone, Debug)]
pub struct PrecursorInfo {
    /// MS level of the scan the precursor was isolated from.
    pub ms_level: i32,
    /// Isolation m/z.
    pub isolation_mz: f64,
    /// Full isolation width.
    pub isolation_width: f64,
    /// Activation flags.
    pub activation_type: u32,
    /// Activation energy.
    pub activation_energy: f64,
    /// Charge state, 0 when unknown.
    pub charge_state: i64,
    /// Monoisotopic m/z, 0 when unknown.
    pub monoisotopic_mz: f64,
    /// Filter-string token of the activation.
    pub activation_token: &'static str,
}

impl PrecursorInfo {
    /// Filter-string activation token of a reaction word (validated when the scan's
    /// precursors were built).
    pub fn token(word: u32) -> &'static str {
        reaction_activation(word, 0).map(|(_, t)| t).unwrap_or("")
    }
}

/// pwiz vendor_api `ScanInfo`: the metadata of one scan.
pub struct ScanInfo<'a> {
    raw: &'a RawFile,
    /// Scan number.
    pub scan: u32,
    /// Scan event.
    pub event: &'a ScanEvent,
    /// Scan index entry.
    pub entry: &'a ScanIndexEntry,
    trailer: Option<ScanParams<'a>>,
    /// MS order.
    pub ms_order: i32,
    /// Scan type.
    pub scan_type: ScanType,
    /// Precursors, lowest MS level first.
    pub precursors: Vec<PrecursorInfo>,
    /// SPS MS3 (pwiz `isSPS`).
    pub is_sps: bool,
    /// Multiplexed (MSX) MS2.
    pub is_msx: bool,
    /// pwiz `supplementalActivationType`: HCD for EThcD, CID for ETciD, else unknown.
    pub supplemental_activation_type: u32,
    /// pwiz `supplementalActivationEnergy`: the supplemental reaction's energy.
    pub supplemental_activation_energy: f64,
}

/// The supplemental step of an EThcD or ETciD MS2 event, as (pwiz activation type, energy).
///
/// Observed (Peng2021 Herceptin lysC/chymo, format 66, filter
/// `... d sa Full ms2 449.3022@etd150.00 449.3022@hcd27.00 [...]`): the event has two
/// reactions with the same precursor m/z, ETD (word 9) first and the supplemental HCD
/// (word 11) second, and the electron-transfer flag set. The oracle writes one precursor with
/// ETD + beam-type CID + supplemental beam-type CID, the ETD reaction's energy as collision
/// energy and the HCD reaction's as supplemental collision energy. ETciD (word 1 second) takes
/// the same pwiz path. Any other shape is not a supplemental activation.
pub fn supplemental_reaction(
    reactions: &[rawbridge_thermo::scan_event::Reaction],
    ms_order: i32,
    electron_transfer: bool,
) -> Option<(u32, f64)> {
    let [primary, supplemental] = reactions else {
        return None;
    };
    if ms_order != 2
        || !electron_transfer
        || primary.unknown_long1 != 9
        || primary.unknown_long2 != 0
        || supplemental.unknown_long2 != 0
        || primary.precursor_mz.to_bits() != supplemental.precursor_mz.to_bits()
    {
        return None;
    }
    let kind = match supplemental.unknown_long1 {
        11 => activation::HCD,
        1 => activation::CID,
        _ => return None,
    };
    Some((kind, supplemental.energy))
}

/// Whether sage-plus-raw's qualified activation `q` agrees with the activation read from the
/// reaction words (`mine`, plus the supplemental activation type, if any). sage-plus-raw only
/// calls an event EThcD when the supplemental reaction has no precursor m/z; with the
/// supplemental reaction carrying the precursor m/z (as observed) it reports ETD, so both
/// are accepted for EThcD. ETciD has no sage-plus-raw variant and must read ETD.
pub fn qualified_activation_agrees(
    mine: rawbridge_thermo::Activation,
    supplemental: u32,
    q: rawbridge_thermo::Activation,
) -> bool {
    use rawbridge_thermo::Activation as A;
    if supplemental == activation::HCD {
        mine == A::ETD && matches!(q, A::ETD | A::EThcD)
    } else if supplemental == activation::CID {
        mine == A::ETD && q == A::ETD
    } else {
        q == mine
    }
}

impl<'a> ScanInfo<'a> {
    fn new(raw: &'a RawFile, scan: u32) -> Result<ScanInfo<'a>> {
        let idx = raw.idx(scan)?;
        let event = &raw.raw.scan_events[idx];
        let entry = &raw.raw.scan_index[idx];
        let trailer = raw.trailer(scan)?;
        check_named_codes(event, scan)?;
        let ms_order = ms_order(event, scan)?;
        let scan_type = scan_type(event, scan)?;
        let mut info = ScanInfo {
            raw,
            scan,
            event,
            entry,
            trailer,
            ms_order,
            scan_type,
            precursors: Vec::new(),
            is_sps: false,
            is_msx: false,
            supplemental_activation_type: activation::UNKNOWN,
            supplemental_activation_energy: 0.0,
        };
        // Flags read from one fixture's preamble bytes only: refused until verified more widely.
        if info.source_cid_on() {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] scan {scan}: source CID is on, and its energy is not readable"
            )));
        }
        if info.turbo_scan() {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] scan {scan}: turbo scan rate (preamble byte 9) is inferred from one fixture only and is not supported"
            )));
        }
        if ms_order > 1 {
            info.build_precursors()?;
        }
        Ok(info)
    }

    fn build_precursors(&mut self) -> Result<()> {
        let scan = self.scan;
        let event: &'a ScanEvent = self.event;
        let reactions = &event.reactions;
        if reactions
            .iter()
            .any(|r| r.precursor_mz.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater))
        {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] scan {scan}: supplemental activation (a reaction without precursor m/z, e.g. EThcD or ETciD) is not supported"
            )));
        }
        if reactions.iter().any(|r| r.unknown_long2 != 0) {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] scan {scan}: unqualified reaction flags in the scan event"
            )));
        }
        // EThcD / ETciD: the second reaction is the supplemental step, not a precursor.
        let reactions = match supplemental_reaction(
            reactions,
            self.ms_order,
            self.event.preamble.is_electron_transfer(),
        ) {
            Some((kind, energy)) => {
                self.supplemental_activation_type = kind;
                self.supplemental_activation_energy = energy;
                &reactions[..1]
            }
            None => &reactions[..],
        };
        let sps: Vec<f64> = self.sps_masses()?;
        self.is_sps = !sps.is_empty() && self.ms_order >= 3;
        // MSn chains above MS2 without SPS: verified on the one format-64 fixture (LTQ Velos,
        // MS3 CID chains); no format-65 or format-66 fixture has them.
        if self.ms_order > 2 && !self.is_sps && self.raw.raw.version != 64 {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] scan {scan}: MS{} without SPS is not supported in RAW format {} (only the format-64 LTQ Velos fixture verifies MSn chains above MS2)",
                self.ms_order, self.raw.raw.version
            )));
        }
        self.is_msx = !self.is_sps && reactions.len() > self.ms_order as usize - 1;
        if self.is_msx && self.ms_order != 2 {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] scan {scan}: {} reactions for an MS{} scan (multiplexed MSn above MS2) is not supported",
                reactions.len(),
                self.ms_order
            )));
        }
        if !self.is_msx && reactions.len() != self.ms_order as usize - 1 {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] scan {scan}: {} reactions for an MS{} scan",
                reactions.len(),
                self.ms_order
            )));
        }
        for (i, r) in reactions.iter().enumerate() {
            let (activation_type, activation_token) = reaction_activation(r.unknown_long1, scan)?;
            // cross-check with sage-plus-raw's own activation evidence
            let mine = if activation_type == activation::ETD {
                rawbridge_thermo::Activation::ETD
            } else if activation_type == activation::HCD {
                rawbridge_thermo::Activation::HCD
            } else {
                rawbridge_thermo::Activation::CID
            };
            if let Some(q) = self.event.qualified_activation(self.raw.raw.version)
                && !qualified_activation_agrees(mine, self.supplemental_activation_type, q)
            {
                return Err(Error::Unsupported(format!(
                    "[Reader_Thermo] scan {scan}: reaction word {} ({mine:?}) disagrees with sage-plus-raw's qualified activation {q:?}",
                    r.unknown_long1
                )));
            }
            if self.event.preamble.is_electron_transfer() && mine != rawbridge_thermo::Activation::ETD
            {
                return Err(Error::Unsupported(format!(
                    "[Reader_Thermo] scan {scan}: electron-transfer flag set but reaction word {} is not ETD",
                    r.unknown_long1
                )));
            }
            self.precursors.push(PrecursorInfo {
                ms_level: if self.is_msx { 1 } else { i as i32 + 1 },
                isolation_mz: r.precursor_mz,
                isolation_width: r.unknown_double,
                activation_type: activation_type | self.supplemental_activation_type,
                activation_energy: r.energy,
                charge_state: 0,
                monoisotopic_mz: 0.0,
                activation_token,
            });
        }
        if self.is_sps {
            // The first SPS mass is the MSn-1 reaction itself (observed: the oracle reports
            // the reaction's full-precision m/z for it and the trailer's rounded masses for
            // the rest, all with the MSn-1 reaction's activation and width).
            let last = self.precursors.last().cloned().expect("ms3 has reactions");
            // the trailer writes SPS masses with two decimals
            if (sps[0] - last.isolation_mz).abs() > 0.005 + 1e-9 {
                return Err(Error::Unsupported(format!(
                    "[Reader_Thermo] scan {scan}: first SPS mass {} is not the MS{} reaction m/z {}",
                    sps[0],
                    self.ms_order - 1,
                    last.isolation_mz
                )));
            }
            for &mz in &sps[1..] {
                let mut p = last.clone();
                p.isolation_mz = mz;
                self.precursors.push(p);
            }
        }
        Ok(())
    }

    /// SPS masses from the "SPS Masses:" and "SPS Masses Continued:" trailer values.
    fn sps_masses(&self) -> Result<Vec<f64>> {
        let mut out = Vec::new();
        for label in ["SPS Masses:", "SPS Masses Continued:"] {
            let v = self.trailer_string(label)?;
            for tok in v.split(',') {
                let tok = tok.trim();
                if tok.is_empty() {
                    continue;
                }
                let mz: f64 = tok.parse().map_err(|_| {
                    malformed(format!(
                        "[Reader_Thermo] scan {}: bad SPS mass \"{tok}\"",
                        self.scan
                    ))
                })?;
                out.push(mz);
            }
        }
        Ok(out)
    }

    /// pwiz `trailerExtraValue(label)`: the value as text, empty when absent.
    pub fn trailer_string(&self, label: &str) -> Result<String> {
        use rawbridge_thermo::generic_data::GenericValue as V;
        let Some(t) = &self.trailer else {
            return Ok(String::new());
        };
        Ok(match t.0.get(label) {
            Some(V::String(s)) => s.clone(),
            Some(V::Bool(b)) => if *b { "Yes" } else { "No" }.to_string(),
            Some(V::Int8(v)) => v.to_string(),
            Some(V::UInt8(v)) => v.to_string(),
            Some(V::Int16(v)) => v.to_string(),
            Some(V::UInt16(v)) => v.to_string(),
            Some(V::Int32(v)) => v.to_string(),
            Some(V::UInt32(v)) => v.to_string(),
            Some(V::Float32(v)) => v.to_string(),
            Some(V::Float64(v)) => v.to_string(),
            Some(V::Gap) | None => String::new(),
            Some(v) => {
                return Err(Error::Unsupported(format!(
                    "[Reader_Thermo] scan {}: trailer value \"{label}\" has a type this reader does not know ({v:?})",
                    self.scan
                )));
            }
        })
    }

    /// pwiz `trailerExtraValueDouble(label)`: `None` where pwiz throws (absent or not numeric).
    pub fn trailer_double(&self, label: &str) -> Option<f64> {
        use rawbridge_thermo::generic_data::GenericValue as V;
        let v = self.trailer.as_ref()?.0.get(label)?;
        match v {
            V::String(s) => s.trim().parse().ok(),
            other => other.as_f64(),
        }
    }

    /// pwiz `trailerExtraValueLong(label)`: 0 when absent.
    pub fn trailer_long(&self, label: &str) -> i64 {
        self.trailer_double(label).map(|v| v as i64).unwrap_or(0)
    }

    /// Whether the scan has a trailer field.
    pub fn has_trailer(&self, label: &str) -> bool {
        self.trailer
            .as_ref()
            .is_some_and(|t| t.0.get(label).is_some())
    }

    /// pwiz `isProfileScan`.
    pub fn is_profile_scan(&self) -> bool {
        self.event.preamble.scan_mode() == Some(rawbridge_thermo::ScanMode::Profile)
    }

    /// pwiz `isDependent` (preamble byte 10, observed 1 for every "d" filter token).
    pub fn is_dependent(&self) -> bool {
        self.event.preamble.is_dependent()
    }

    /// pwiz `polarityType`.
    pub fn polarity_type(&self) -> PolarityType {
        match self.event.preamble.polarity() {
            Some(rawbridge_thermo::Polarity::Positive) => PolarityType::Positive,
            Some(rawbridge_thermo::Polarity::Negative) => PolarityType::Negative,
            // Unnamed codes are refused by `check_named_codes`.
            None | Some(_) => PolarityType::Unknown,
        }
    }

    /// pwiz `ionizationType`.
    pub fn ionization_type(&self) -> IonizationType {
        use rawbridge_thermo::Ionization as I;
        match self.event.preamble.ionization() {
            Some(I::EI) => IonizationType::EI,
            Some(I::CI) => IonizationType::CI,
            Some(I::FABI) => IonizationType::FAB,
            Some(I::ESI) => IonizationType::ESI,
            Some(I::APCI) => IonizationType::APCI,
            Some(I::NSI) => IonizationType::NSI,
            Some(I::TSI) => IonizationType::TSP,
            Some(I::FDI) => IonizationType::FD,
            Some(I::MALDI) => IonizationType::MALDI,
            Some(I::GDI) => IonizationType::GD,
            // Unnamed codes are refused by `check_named_codes`.
            None | Some(_) => IonizationType::Unknown,
        }
    }

    /// pwiz `massAnalyzerType`.
    pub fn mass_analyzer_type(&self) -> MassAnalyzerType {
        self.raw.mass_analyzer(self.event)
    }

    /// pwiz `lowMass` (scan index).
    pub fn low_mass(&self) -> f64 {
        self.entry.low_mz
    }
    /// pwiz `highMass` (scan index).
    pub fn high_mass(&self) -> f64 {
        self.entry.high_mz
    }
    /// pwiz `basePeakMass`.
    pub fn base_peak_mass(&self) -> f64 {
        self.entry.base_mz
    }
    /// pwiz `basePeakIntensity`.
    pub fn base_peak_intensity(&self) -> f64 {
        self.entry.base_intensity
    }
    /// pwiz `totalIonCurrent`.
    pub fn total_ion_current(&self) -> f64 {
        self.entry.total_current
    }

    /// pwiz `scanRangeCount` / `scanRange(i)` (the event's mass ranges).
    pub fn scan_ranges(&self) -> Vec<(f64, f64)> {
        self.event
            .fraction_collectors
            .iter()
            .map(|f| (f.low_mz, f.high_mz))
            .collect()
    }

    /// pwiz `hasMultiplePrecursors` (SPS or MSX).
    pub fn has_multiple_precursors(&self) -> bool {
        self.is_sps || self.is_msx
    }

    /// pwiz `precursorMZ(i, preferMonoisotopic)`: the trailer's monoisotopic m/z for the
    /// last precursor when present and positive, else the isolation m/z.
    pub fn precursor_mz(&self, i: usize, prefer_monoisotopic: bool) -> f64 {
        let p = &self.precursors[i];
        if prefer_monoisotopic
            && i + 1 == self.precursors.len()
            && let Some(m) = self.trailer_double("Monoisotopic M/Z:")
            && m > 0.0
        {
            return m;
        }
        p.isolation_mz
    }

    /// pwiz `precursorCharge`: the trailer charge state of an MS2 scan, 0 otherwise (observed:
    /// the oracle reports no charge for SPS MS3 precursors although the trailer has one; other
    /// MSn above MS2 are refused when the scan info is built).
    pub fn precursor_charge(&self) -> i64 {
        if self.ms_order != 2 {
            return 0;
        }
        self.trailer_long("Charge State:")
    }

    /// pwiz `FAIMSOn`.
    pub fn faims_on(&self) -> bool {
        self.trailer.as_ref().is_some_and(|t| {
            matches!(
                t.0.get("FAIMS Voltage On:"),
                Some(rawbridge_thermo::generic_data::GenericValue::Bool(true))
            )
        })
    }

    /// pwiz `compensationVoltage`.
    pub fn compensation_voltage(&self) -> Option<f64> {
        self.trailer_double("FAIMS CV:")
    }

    /// Source CID on (preamble byte 8: 0 for every "sid=" filter token observed, 1 or 2
    /// otherwise).
    pub fn source_cid_on(&self) -> bool {
        self.event.preamble.bytes.get(8) == Some(&0)
    }

    /// pwiz `sourceOffsetVoltage`. Source CID (preamble byte 8 = 0) is refused: its energy is
    /// not exposed by sage-plus-raw and the flag is seen in one fixture only.
    pub fn source_offset_voltage(&self) -> Result<f64> {
        if !self.source_cid_on() {
            return Ok(0.0);
        }
        Err(Error::Unsupported(format!(
            "[Reader_Thermo] scan {}: source CID is on, and its energy is not readable",
            self.scan
        )))
    }

    /// Turbo scan (preamble byte 9: 0 for every "t" filter token observed).
    pub fn turbo_scan(&self) -> bool {
        self.event.preamble.bytes.get(9) == Some(&0)
    }

    /// The scan filter string, rendered as RawFileReader does (see `filter.rs`).
    pub fn filter(&self) -> Result<String> {
        crate::filter::render(self, self.raw.filter_mass_precision)
    }
}

/// Refuses a scan event whose analyzer, polarity, scan mode or ionization decodes to a
/// variant sage-plus-raw names after 0.3.0 (its enums are `#[non_exhaustive]`): such a code
/// has no verified mapping to pwiz's vendor API values, so it is never guessed.
pub(crate) fn check_named_codes(event: &ScanEvent, scan: u32) -> Result<()> {
    use rawbridge_thermo::{Analyzer as A, Ionization as I, Polarity as P, ScanMode as M};
    let p = &event.preamble;
    let byte = |i: usize| p.bytes.get(i).copied().unwrap_or(0);
    let unnamed = |what: &str, i: usize| {
        Err(Error::Unsupported(format!(
            "[Reader_Thermo] scan {scan}: {what} code {} (preamble byte {i}) has no verified ProteoWizard equivalent",
            byte(i)
        )))
    };
    match p.analyzer() {
        None | Some(A::ITMS | A::TQMS | A::SQMS | A::TOFMS | A::FTMS | A::Sector | A::ASTMS) => {}
        Some(_) => return unnamed("mass analyzer", 40),
    }
    match p.polarity() {
        None | Some(P::Positive | P::Negative) => {}
        Some(_) => return unnamed("polarity", 4),
    }
    match p.scan_mode() {
        None | Some(M::Centroid | M::Profile) => {}
        Some(_) => return unnamed("scan mode", 5),
    }
    match p.ionization() {
        None
        | Some(
            I::EI
            | I::CI
            | I::FABI
            | I::ESI
            | I::APCI
            | I::NSI
            | I::TSI
            | I::FDI
            | I::MALDI
            | I::GDI,
        ) => {}
        Some(_) => return unnamed("ionization", 11),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rawbridge_thermo::Activation as A;
    use rawbridge_thermo::scan_event::Reaction;

    fn reaction(mz: f64, energy: f64, word: u32) -> Reaction {
        Reaction {
            precursor_mz: mz,
            unknown_double: 3.0,
            energy,
            unknown_long1: word,
            unknown_long2: 0,
        }
    }

    #[test]
    fn ethcd_and_etcid_reactions() {
        // Peng2021_Herceptin_lysC.raw scan 1719: 449.3022@etd150.00 449.3022@hcd27.00
        let ethcd = [
            reaction(449.302185, 150.0, 9),
            reaction(449.302185, 27.0, 11),
        ];
        assert_eq!(
            supplemental_reaction(&ethcd, 2, true),
            Some((activation::HCD, 27.0))
        );
        let etcid = [
            reaction(449.302185, 150.0, 9),
            reaction(449.302185, 35.0, 1),
        ];
        assert_eq!(
            supplemental_reaction(&etcid, 2, true),
            Some((activation::CID, 35.0))
        );
        // not supplemental: no electron-transfer flag, MS3, different m/z (MSX), HCD first
        assert_eq!(supplemental_reaction(&ethcd, 2, false), None);
        assert_eq!(supplemental_reaction(&ethcd, 3, true), None);
        let msx = [reaction(449.30, 150.0, 9), reaction(512.1, 27.0, 11)];
        assert_eq!(supplemental_reaction(&msx, 2, true), None);
        let swapped = [reaction(449.3, 27.0, 11), reaction(449.3, 150.0, 9)];
        assert_eq!(supplemental_reaction(&swapped, 2, true), None);
        assert_eq!(supplemental_reaction(&ethcd[..1], 2, true), None);
    }

    #[test]
    fn qualified_activation_cross_check() {
        let (h, c, u) = (activation::HCD, activation::CID, activation::UNKNOWN);
        // EThcD: sage-plus-raw reads ETD (supplemental reaction carries the m/z) or EThcD
        assert!(qualified_activation_agrees(A::ETD, h, A::ETD));
        assert!(qualified_activation_agrees(A::ETD, h, A::EThcD));
        assert!(!qualified_activation_agrees(A::ETD, h, A::HCD));
        // ETciD has no sage-plus-raw variant: only ETD agrees
        assert!(qualified_activation_agrees(A::ETD, c, A::ETD));
        assert!(!qualified_activation_agrees(A::ETD, c, A::EThcD));
        // plain scans still fail closed on any disagreement
        assert!(qualified_activation_agrees(A::HCD, u, A::HCD));
        assert!(!qualified_activation_agrees(A::HCD, u, A::ETD));
        assert!(!qualified_activation_agrees(A::ETD, u, A::EThcD));
    }
}
