//! The parts of OpenReadout's normalized metadata model that the BAF reader fills in
//! (`openreadout-core` 0.5.0 `model.rs` and `reader.rs`, trimmed to these types; field names and
//! meanings unchanged).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The instrument and software that produced the file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InstrumentInfo {
    /// Instrument manufacturer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    /// Instrument model (e.g. microscope stand or mass spectrometer).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Acquisition software.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub software: Option<String>,
    /// Version of the acquisition software.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub software_version: Option<String>,
    /// Detector (camera or photomultiplier) name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detector: Option<String>,
}

/// Output of `info` (and the `file` part of `info --view full`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileInfo {
    /// The path as given by the caller.
    pub path: String,
    /// Size in bytes (for directory formats such as Bruker `.d`, the files that were read).
    pub size_bytes: u64,
    /// Format id of the reader (`bruker-baf`).
    pub format: String,
    /// Version of the container format as written in the file, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format_version: Option<String>,
    /// Mass-spectrometry runs. Empty for other formats.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectra: Vec<SpectraInfo>,
    /// Notes the reader wants the caller to see (e.g. "pyramid levels skipped").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

/// One row of `info --view structure`: a structural element of the container.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LsEntry {
    /// `image`, `plane`, `segment`, `chunk`, `block`, `attachment`, `metadata`, `pyramid-level`, ...
    pub kind: String,
    /// Element name (an id, a chunk name or a path inside the container).
    pub name: String,
    /// Byte offset of the element in the file, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
    /// Size of the element in bytes, when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Which image this element belongs to, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<u32>,
    /// Format-specific details (JSON), omitted when empty.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub details: serde_json::Value,
}

/// Severity of a `check` finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Severity {
    /// Worth knowing; the file is fine.
    Info,
    /// Something unusual that does not stop the file from being read.
    Warning,
    /// The file is damaged or inconsistent; some data may be unreadable.
    Error,
}

impl Severity {
    /// The lowercase name used in JSON (`info`, `warning`, `error`).
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }
}

/// One `check` finding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    /// How serious the finding is.
    pub severity: Severity,
    /// Stable code, e.g. `truncated`, `bad_offset`, `missing_planes`, `directory_mismatch`.
    pub code: String,
    /// Plain-English description.
    pub message: String,
    /// Byte offset the finding refers to, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<u64>,
}

impl Finding {
    /// A finding of severity `error` with a stable `code`.
    pub fn error(code: &str, message: impl Into<String>) -> Self {
        Finding {
            severity: Severity::Error,
            code: code.into(),
            message: message.into(),
            offset: None,
        }
    }
    /// A finding of severity `warning` with a stable `code`.
    pub fn warning(code: &str, message: impl Into<String>) -> Self {
        Finding {
            severity: Severity::Warning,
            code: code.into(),
            message: message.into(),
            offset: None,
        }
    }
    /// A finding of severity `info` with a stable `code`.
    pub fn info(code: &str, message: impl Into<String>) -> Self {
        Finding {
            severity: Severity::Info,
            code: code.into(),
            message: message.into(),
            offset: None,
        }
    }
    /// Attach the byte offset the finding refers to.
    pub fn at(mut self, offset: u64) -> Self {
        self.offset = Some(offset);
        self
    }
}

/// Output of `check`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckReport {
    /// The input file.
    pub path: String,
    /// Format id of the input file.
    pub format: String,
    /// True when no finding has severity `error`.
    pub ok: bool,
    /// What was verified, in plain words, so the caller knows what "ok" covers.
    pub checks_performed: Vec<String>,
    /// Everything found, in the order checked.
    pub findings: Vec<Finding>,
}

impl CheckReport {
    /// An empty report that is `ok` until an error finding is pushed.
    pub fn new(path: impl Into<String>, format: impl Into<String>) -> Self {
        CheckReport {
            path: path.into(),
            format: format.into(),
            ok: true,
            checks_performed: Vec::new(),
            findings: Vec::new(),
        }
    }
    /// Record a check that was carried out (shown under `checks_performed`).
    pub fn performed(&mut self, what: impl Into<String>) {
        self.checks_performed.push(what.into());
    }
    /// Add a finding; an `error` finding makes the report not `ok`.
    pub fn push(&mut self, f: Finding) {
        if f.severity == Severity::Error {
            self.ok = false;
        }
        self.findings.push(f);
    }
}

/// A collection of mass spectra (one acquisition run).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpectraInfo {
    /// Zero-based run index.
    pub index: u32,
    /// Run name, if the file records one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Number of spectra (scans) in the run.
    pub scan_count: u64,
    /// MS levels present (1 = full scans, 2 = MS/MS, ...).
    pub ms_levels: Vec<u32>,
    /// Retention-time range in seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rt_range_s: Option<[f64; 2]>,
    /// Instrument and software, if recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instrument: Option<InstrumentInfo>,
    /// Format-specific run metadata in the reader's documented vocabulary.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, serde_json::Value>,
}

/// One mass spectrum.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Spectrum {
    /// Zero-based spectrum index within its run.
    pub index: u64,
    /// Scan number as the instrument counts it (1-based in most formats).
    pub scan_number: u64,
    /// MS level: 1 for a full scan, 2 for a fragment (MS/MS) scan, and so on.
    pub ms_level: u32,
    /// Retention time in seconds; null when the file states none for this spectrum (never an
    /// invented 0).
    #[serde(default)]
    pub rt_s: Option<f64>,
    /// `positive`, `negative` or `unknown`.
    pub polarity: String,
    /// True when the peaks are centroids (one point per peak) rather than a sampled profile.
    pub centroided: bool,
    /// m/z of the precursor ion that was isolated and fragmented (MS2 and above).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precursor_mz: Option<f64>,
    /// Charge state of the precursor, when the instrument determined it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precursor_charge: Option<i32>,
    /// Instrument scan filter or scan description string (e.g. Thermo `FTMS + p ESI Full ms`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_filter: Option<String>,
    /// Sum of all intensities in the spectrum (TIC).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_ion_current: Option<f64>,
    /// The spectrum's identifier in its file (mzML `id`, e.g. `controllerType=0 controllerNumber=1 scan=17`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_id: Option<String>,
    /// m/z of the most intense peak.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_peak_mz: Option<f64>,
    /// Intensity of the most intense peak.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_peak_intensity: Option<f64>,
    /// Intensity of the selected precursor ion, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub precursor_intensity: Option<f64>,
    /// Precursor isolation window `[lower, upper]` in m/z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation_window_mz: Option<[f64; 2]>,
    /// Dissociation method: `CID`, `HCD`, `ETD`, `ECD`, `ETHCD`, `UVPD`, ... (upper case).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation: Option<String>,
    /// Collision energy as recorded (usually eV, or % normalized for Thermo `@hcd35.00`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collision_energy: Option<f64>,
    /// Ion mobility of the precursor or scan, as inverse reduced mobility 1/K0 in V·s/cm².
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inverse_reduced_mobility: Option<f64>,
    /// Scan (acquisition) window `[lower, upper]` in m/z.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_window_mz: Option<[f64; 2]>,
    /// Format-specific scan metadata in the reader's documented vocabulary.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, serde_json::Value>,
    /// Mass-to-charge ratios of the points, ascending.
    pub mz: Vec<f64>,
    /// Intensity of each point (same length as `mz`).
    pub intensity: Vec<f32>,
}

/// Which representation `read_spectrum_view` returns when a scan stores more than one
/// (Fourier-transform instruments typically keep a profile *and* the instrument's centroid list).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum SpectrumView {
    /// The scan's primary data: the profile when one was recorded, otherwise the centroids.
    #[default]
    Primary,
    /// The centroid list stored by the instrument software, when the scan has one; otherwise
    /// the same as `Primary`.
    Centroid,
}
