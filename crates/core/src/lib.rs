pub mod centroid;
pub mod convert;
pub mod filters;
pub mod limits;
pub mod mgf;
pub mod ms_text;
pub mod policy;
pub mod preflight;
pub mod readers;
pub mod validation;
pub mod writers;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub type Spectrum = mzdata::spectrum::MultiLayerSpectrum;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Mzml,
    Mgf,
    Ms2,
    Ms1,
}
impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mzml => "mzML",
            Self::Mgf => "mgf",
            Self::Ms2 => "ms2",
            Self::Ms1 => "ms1",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub format: Format,
    pub filters: Vec<filters::Filter>,
    pub indexed: bool,
    pub zlib: bool,
    pub gzip: bool,
    pub compression_level: u32,
    pub overwrite: bool,
    pub stored_centroids: bool,
    pub allow_experimental: bool,
    pub allow_approximate_calibration: bool,
    pub mobility_collapse: bool,
    pub bruker_frames: bool,
    pub mz_precision: Option<u8>,
    pub intensity_precision: Option<u8>,
    pub max_decompressed_bytes: u64,
    pub max_peaks_per_spectrum: usize,
    pub require_retention_time: bool,
    pub require_mobility: bool,
    pub loss_policy: policy::LossPolicy,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            format: Format::Mzml,
            filters: vec![],
            indexed: true,
            zlib: true,
            gzip: false,
            compression_level: 6,
            overwrite: false,
            stored_centroids: false,
            allow_experimental: false,
            allow_approximate_calibration: false,
            mobility_collapse: false,
            bruker_frames: false,
            mz_precision: None,
            intensity_precision: None,
            max_decompressed_bytes: 0,
            max_peaks_per_spectrum: 0,
            require_retention_time: false,
            require_mobility: false,
            loss_policy: Default::default(),
        }
    }
}

impl Options {
    pub fn validate(&self) -> anyhow::Result<()> {
        policy::check_recipe(self)?;
        anyhow::ensure!(
            !self.allow_approximate_calibration || self.allow_experimental,
            "Approximate calibration requires --allow-experimental"
        );
        anyhow::ensure!(
            self.compression_level <= 9,
            "Compression level must be 0 through 9"
        );
        anyhow::ensure!(
            self.compression_level == 6 || self.gzip || (self.format == Format::Mzml && self.zlib),
            "Compression level requires zlib arrays or gzip output"
        );
        for filter in &self.filters {
            filter.validate()?;
        }
        for precision in [self.mz_precision, self.intensity_precision]
            .into_iter()
            .flatten()
        {
            anyhow::ensure!(
                matches!(precision, 32 | 64),
                "Binary precision must be 32 or 64"
            );
        }
        anyhow::ensure!(
            self.allow_experimental
                || !self
                    .filters
                    .iter()
                    .any(filters::Filter::requires_experimental),
            "Experimental processing requires --allow-experimental"
        );
        anyhow::ensure!(
            !self.bruker_frames
                || (self.allow_experimental
                    && !self.mobility_collapse
                    && self.format == Format::Mzml),
            "Bruker frame export requires experimental mzML without mobility collapse"
        );
        anyhow::ensure!(
            self.format == Format::Mzml
                || (self.mz_precision.is_none() && self.intensity_precision.is_none()),
            "Binary precision applies only to mzML"
        );
        anyhow::ensure!(
            !self.require_mobility || (self.format == Format::Mzml && !self.mobility_collapse),
            "Mobility preservation requires mzML without mobility collapse"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Inspection {
    pub input: PathBuf,
    pub reader: String,
    pub expected_spectra: Option<usize>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Report {
    pub schema_version: u32,
    pub tool_version: String,
    pub input: PathBuf,
    pub output: PathBuf,
    pub reader: String,
    pub input_sha256: String,
    pub output_sha256: String,
    pub spectra_read: usize,
    pub spectra_written: usize,
    pub peaks_written: usize,
    pub chromatograms_written: usize,
    pub output_bytes: u64,
    pub elapsed_seconds: f64,
    pub options: Options,
    pub warnings: Vec<String>,
    #[serde(default)]
    pub diagnostics: Vec<Diagnostic>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    pub code: String,
    pub severity: String,
    pub message: String,
}
impl Diagnostic {
    pub fn from_warning(message: &str) -> Self {
        let code = if message.starts_with("Explicit 32-bit") {
            "PRECISION_REDUCTION"
        } else if message.starts_with("Profile export contains stored") {
            "PROFILE_STORED_SAMPLES"
        } else if message.starts_with("Experimental native centroiding") {
            "EXPERIMENTAL_CENTROID"
        } else if message.starts_with("Experimental TDF") {
            "EXPERIMENTAL_BRUKER"
        } else if message.contains("spectra have no retention time") {
            "MISSING_RETENTION_TIME"
        } else if message.starts_with("MGF/MS2 export") {
            "REDUCED_TEXT_FORMAT"
        } else if message.starts_with("Filtering regenerates") {
            "CHROMATOGRAMS_REGENERATED"
        } else {
            "READER_NOTICE"
        };
        Self {
            code: code.into(),
            severity: "warning".into(),
            message: message.into(),
        }
    }
}

pub fn capabilities() -> serde_json::Value {
    serde_json::json!({
        "schema_version": 1, "version": env!("CARGO_PKG_VERSION"),
        "readers": [
            {"format": "agilent_masshunter_mrm", "backend": "openaraw", "version": "0.1.7", "status": "experimental", "requires": ["--allow-experimental", "mzML output"], "scope": "stride-196 single-point stored format-3 DynamicMRM with validated method metadata", "qualification": "one public QQQ acquisition, exact scan/peak comparison with pinned ProteoWizard", "missing_metadata": ["numeric isolation widths", "vendor-calibrated Q3 targets", "non-MS chromatograms", "source TIC"], "rejected": ["QTOF calibration", "profile decoding"]},
            {"format": "thermo_raw", "backend": "sage-plus-raw", "version": "0.2.0", "runtime": "native Rust", "status": "limited fixture coverage", "profile_policy": "stored samples without reconstructed zero padding", "event_decoder": "sage-plus-raw self-describing event decoder with legacy fixed-layout fallback; acquisition gates reject unqualified modes", "qualification": "ordinary MS1, dependent MS2 and strictly validated fixed-isolation v66 nondependent MS2 in local fixtures", "unsupported_modes":["SPS","MSX","nondependent MS2 outside the qualified fixed-isolation v66 layout, including cycling DIA","MS3+","trimmed acquisitions with absent parent identity"]},
            {"format": "mzML", "backend": "mzdata", "version": "0.67.1"},
            {"format": "MGF", "backend": "msconvert-rs", "precision": "f64"},
            {"format": "MS1/MS2", "backend": "msconvert-rs", "precision": "f64", "gzip_input":true, "ms2_charge_hypotheses":"preserved"},
            {"format":"waters_masslynx", "backend":"openwraw", "version":"1.2.9", "status":"blocked", "reason":"Independent vendor comparisons found incorrect peak decoding. Experimental consent does not enable conversion", "qualified_encodings":[], "calibration_qualified":false},
            {"format": "bruker_tdf", "backend": "sage-plus-tdf", "version": "0.2.4", "processing": "consumer timsrust-tdf 0.6.6 adapter", "status": "experimental", "requires": ["--allow-experimental"], "representations": {"mobility_collapse":"precursor-associated MS2", "bruker_frames":"MS1 and quadrupole-segmented MS2 with per-peak mobility and raw coordinates"}, "calibration_qualified":false, "acquisition_modes":["DDA-PASEF","DIA-PASEF"], "dia_policy":"discrete nonoverlapping source windows, mzML frame mode only, no assigned selected precursor"}
        ],
        "outputs": ["mzML", "MGF", "MS2", "MS1"],
        "filters": filters::Filter::registry(),
        "recipes": {"schema_version":1,"dry_run":true,"file_specific_preflight":true,"full_preflight":true,"legacy_config":"strict allowlist"},
        "execution": {"worker_isolation":true,"parallel_acquisitions":true,"resumable_checkpoints":true,"jsonl_progress":true,"timeout":true,"memory_limit":"platform dependent", "temporary_limit":"monitored", "decompression_limit":true},
        "preservation": ["require_retention_time","require_mobility"],
        "loss_policy": {"deny":["unqualified-calibration","precision-reduction","mobility-collapse","chromatogram-loss","reduced-text-metadata","experimental-processing"], "require":["polarity","precursor-isolation","precursor-target","collision-energy","precursor-charge"], "enforcement":"every retained applicable spectrum before publication"},
        "precision": {"default":"preserve","explicit_bits":[32,64]},
        "compression":{"algorithms":["zlib","gzip"],"level_range":[0,9],"default_level":6,"lossless":true},
        "unsupported": ["vendor peak picking", "mzXML", "Numpress", "Agilent outside qualified QQQ MRM stored format 3", "SCIEX", "Shimadzu"],
        "dotnet_required": false, "docker_required": false
    })
}
