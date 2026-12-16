// Ported from ProteoWizard pwiz_tools/commandline/msconvert.cpp,
// pwiz/data/msdata/MSDataFile.{hpp,cpp}, pwiz/data/msdata/BinaryDataEncoder.{hpp,cpp} and
// pwiz/data/msdata/Reader.{hpp,cpp} at ed8dc8a (Apache-2.0). See NOTICE.
//! The parsed msconvert configuration (`struct Config : public Reader::Config` with its
//! `MSDataFile::WriteConfig`) and the console dump `go()` prints (`operator<<(ostream&, Config)`).

use crate::integer_set::IntegerSet;
use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

/// `MSDataFile::Format`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Text,
    MzML,
    MzXML,
    Mgf,
    Ms1,
    Cms1,
    Ms2,
    Cms2,
    Mz5,
    MzMLb,
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Format::Text => "Text",
            Format::MzML => "mzML",
            Format::MzXML => "mzXML",
            Format::Mgf => "MGF",
            Format::Ms1 => "MS1",
            Format::Cms1 => "CMS1",
            Format::Ms2 => "MS2",
            Format::Cms2 => "CMS2",
            Format::Mz5 => "mz5",
            Format::MzMLb => "mzMLb",
        })
    }
}

/// The binary data array types msconvert sets encoder overrides for (the CVIDs used as map
/// keys in `BinaryDataEncoder::Config`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ArrayType {
    /// m/z array
    MzArray,
    /// intensity array
    IntensityArray,
    /// time array
    TimeArray,
    /// ion mobility array
    IonMobilityArray,
    /// raw ion mobility drift time array
    RawIonMobilityDriftTimeArray,
    /// mean inverse reduced ion mobility array
    MeanInverseReducedIonMobilityArray,
    /// mean ion mobility drift time array
    MeanIonMobilityDriftTimeArray,
    /// deconvoluted ion mobility drift time array
    DeconvolutedIonMobilityDriftTimeArray,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precision {
    P32,
    P64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByteOrder {
    LittleEndian,
    BigEndian,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compression {
    None,
    Zlib,
    Zstd,
    ByteShuffleZstd,
    DictZstd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Numpress {
    None,
    Linear,
    Pic,
    Slof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prediction {
    None,
    Delta,
    Linear,
}

/// `BinaryDataEncoder::Config` (the fields the command line can set; `format` and `type` are
/// writer-internal and left to the writers).
#[derive(Clone, Debug, PartialEq)]
pub struct BinaryEncoderConfig {
    pub precision: Precision,
    pub byte_order: ByteOrder,
    pub compression: Compression,
    pub numpress: Numpress,
    pub numpress_fixed_point: f64,
    pub numpress_linear_error_tolerance: f64,
    pub numpress_slof_error_tolerance: f64,
    pub numpress_linear_abs_mass_acc: f64,
    pub prediction: Prediction,
    pub truncation: i32,
    pub compression_overrides: BTreeMap<ArrayType, Compression>,
    pub precision_overrides: BTreeMap<ArrayType, Precision>,
    pub numpress_overrides: BTreeMap<ArrayType, Numpress>,
    pub prediction_overrides: BTreeMap<ArrayType, Prediction>,
    pub truncation_overrides: BTreeMap<ArrayType, i32>,
}

impl Default for BinaryEncoderConfig {
    fn default() -> Self {
        BinaryEncoderConfig {
            precision: Precision::P64,
            byte_order: ByteOrder::LittleEndian,
            compression: Compression::None,
            numpress: Numpress::None,
            numpress_fixed_point: 0.0,
            numpress_linear_error_tolerance: crate::options::NUMPRESS_LINEAR_DEFAULT_TOLERANCE,
            numpress_slof_error_tolerance: crate::options::NUMPRESS_SLOF_DEFAULT_TOLERANCE,
            numpress_linear_abs_mass_acc: -1.0,
            prediction: Prediction::None,
            truncation: 0,
            compression_overrides: BTreeMap::new(),
            precision_overrides: BTreeMap::new(),
            numpress_overrides: BTreeMap::new(),
            prediction_overrides: BTreeMap::new(),
            truncation_overrides: BTreeMap::new(),
        }
    }
}

impl BinaryEncoderConfig {
    /// `writeConfig(ostream&, const BinaryDataEncoder::Config&, CVID)` (BinaryDataEncoder.cpp).
    fn write_array(&self, out: &mut String, array: ArrayType) {
        let c = self
            .numpress_overrides
            .get(&array)
            .copied()
            .unwrap_or(self.numpress);
        let commaspace = if self.compression == Compression::Zlib {
            ", "
        } else {
            " "
        };
        match c {
            Numpress::Linear => {
                out.push_str("Compression-Numpress-Linear");
                out.push_str(commaspace);
            }
            Numpress::Pic => {
                out.push_str("Compression-Numpress-Pic");
                out.push_str(commaspace);
            }
            Numpress::Slof => {
                out.push_str("Compression-Numpress-Slof");
                out.push_str(commaspace);
            }
            Numpress::None => {}
        }
        let z = self
            .compression_overrides
            .get(&array)
            .copied()
            .unwrap_or(self.compression);
        match z {
            Compression::Zlib => out.push_str("Compression-Zlib"),
            Compression::Zstd => out.push_str("Compression-Zstd"),
            Compression::ByteShuffleZstd => out.push_str("Compression-ByteShuffleZstd"),
            Compression::DictZstd => out.push_str("Compression-DictZstd"),
            Compression::None => {
                if c == Numpress::None {
                    out.push_str("Compression-None");
                }
            }
        }
        let p = self
            .precision_overrides
            .get(&array)
            .copied()
            .unwrap_or(self.precision);
        out.push_str(match p {
            Precision::P64 => ", 64-bit",
            Precision::P32 => ", 32-bit",
        });
    }
}

impl fmt::Display for BinaryEncoderConfig {
    /// `operator<<(ostream&, const BinaryDataEncoder::Config&)`
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = String::new();
        s.push_str("\n    m/z: ");
        self.write_array(&mut s, ArrayType::MzArray);
        s.push_str("\n    intensity: ");
        self.write_array(&mut s, ArrayType::IntensityArray);
        s.push_str("\n    rt: ");
        self.write_array(&mut s, ArrayType::TimeArray);
        s.push('\n');
        s.push_str(match self.byte_order {
            ByteOrder::LittleEndian => "ByteOrder_LittleEndian",
            ByteOrder::BigEndian => "ByteOrder_BigEndian",
        });
        s.push('\n');
        f.write_str(&s)
    }
}

/// `MSDataFile::WriteConfig`
#[derive(Clone, Debug, PartialEq)]
pub struct WriteConfig {
    pub format: Format,
    pub binary_encoder: BinaryEncoderConfig,
    pub indexed: bool,
    pub gzipped: bool,
    /// Decided per run in `processFile` from `Config::single_threaded`.
    pub use_worker_threads: bool,
    pub mzmlb_compression_level: i32,
    pub mzmlb_chunk_size: i32,
    pub continue_on_error: bool,
}

impl Default for WriteConfig {
    fn default() -> Self {
        WriteConfig {
            format: Format::MzML,
            binary_encoder: BinaryEncoderConfig::default(),
            indexed: true,
            gzipped: false,
            use_worker_threads: true,
            mzmlb_compression_level: 4,
            mzmlb_chunk_size: 1048576,
            continue_on_error: false,
        }
    }
}

impl fmt::Display for WriteConfig {
    /// `operator<<(ostream&, const MSDataFile::WriteConfig&)`
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.format)?;
        match self.format {
            Format::MzML | Format::MzXML => {
                write!(f, " {} indexed=\"{}\"", self.binary_encoder, self.indexed)
            }
            Format::Mz5 | Format::MzMLb => write!(f, " {}", self.binary_encoder),
            _ => Ok(()),
        }
    }
}

/// `Reader::Config` (pwiz/data/msdata/Reader.hpp). Fields msconvert does not set keep the
/// pwiz defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct ReaderConfig {
    pub sim_as_spectra: bool,
    pub srm_as_spectra: bool,
    pub accept_zero_length_spectra: bool,
    pub ignore_zero_intensity_points: bool,
    pub combine_ion_mobility_spectra: bool,
    pub pass_entire_dia_pasef_frame: bool,
    pub include_isolation_arrays: bool,
    pub ignore_calibration_scans: bool,
    pub report_sonar_bins: bool,
    pub unknown_instrument_is_error: bool,
    pub adjust_unknown_time_zones_to_host_time_zone: bool,
    pub prefer_only_ms_level: i32,
    pub allow_ms_ms_without_precursor: bool,
    pub sort_and_jitter: bool,
    pub global_chromatograms_are_ms1_only: bool,
    pub dda_processing: bool,
}

impl Default for ReaderConfig {
    fn default() -> Self {
        ReaderConfig {
            sim_as_spectra: false,
            srm_as_spectra: false,
            accept_zero_length_spectra: false,
            ignore_zero_intensity_points: false,
            combine_ion_mobility_spectra: false,
            pass_entire_dia_pasef_frame: false,
            include_isolation_arrays: true,
            ignore_calibration_scans: false,
            report_sonar_bins: false,
            unknown_instrument_is_error: false,
            adjust_unknown_time_zones_to_host_time_zone: true,
            prefer_only_ms_level: 0,
            allow_ms_ms_without_precursor: true,
            sort_and_jitter: false,
            global_chromatograms_are_ms1_only: false,
            dda_processing: false,
        }
    }
}

/// msconvert's `Config` (msconvert.cpp:54-79).
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub reader: ReaderConfig,
    /// Input files after filemask expansion, then the `--filelist` entries (not expanded).
    pub filenames: Vec<String>,
    /// Spectrum list filters (`--filter`), in order.
    pub filters: Vec<String>,
    /// Chromatogram list filters (`--chromatogramFilter`), in order.
    pub chromatogram_filters: Vec<String>,
    /// `-o`; `-` means write the converted data to stdout.
    pub output_path: String,
    /// `-e`, or the format's default extension (plus `.gz` with `--gzip`).
    pub extension: String,
    /// `--outfile`
    pub output_file: String,
    pub verbose: bool,
    pub write_config: WriteConfig,
    /// `-i`
    pub contact_filename: String,
    pub merge: bool,
    pub run_index_set: IntegerSet,
    pub strip_location_from_source_files: bool,
    pub strip_version_from_software: bool,
    /// `None` is `boost::indeterminate`: let the spectrum list decide.
    pub single_threaded: Option<bool>,
    /// The value written as MS:1001885 "command-line parameters" (msconvert.cpp:1171-1178).
    pub command_line_parameters: String,
    /// Text msconvert printed to stdout while parsing (the configuration file notice), already
    /// emitted by `main` before `run`.
    pub parse_notices: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            reader: ReaderConfig::default(),
            filenames: Vec::new(),
            filters: Vec::new(),
            chromatogram_filters: Vec::new(),
            output_path: ".".to_string(),
            extension: String::new(),
            output_file: String::new(),
            verbose: false,
            write_config: WriteConfig::default(),
            contact_filename: String::new(),
            merge: false,
            run_index_set: IntegerSet::new(),
            strip_location_from_source_files: false,
            strip_version_from_software: false,
            single_threaded: None,
            command_line_parameters: String::new(),
            parse_notices: String::new(),
        }
    }
}

impl Config {
    /// The configuration dump `go()` prints first (`operator<<(ostream&, const Config&)`),
    /// with `\n` line ends.
    pub fn dump(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "format: {}", self.write_config);
        let _ = writeln!(s, "outputPath: {}", self.output_path);
        let _ = writeln!(s, "extension: {}", self.extension);
        let _ = writeln!(s, "contactFilename: {}", self.contact_filename);
        let _ = writeln!(s, "runIndexSet: {}", self.run_index_set);
        s.push('\n');
        s.push_str("spectrum list filters:\n  ");
        for f in &self.filters {
            s.push_str(f);
            s.push_str("\n  ");
        }
        s.push('\n');
        s.push_str("chromatogram list filters:\n  ");
        for f in &self.chromatogram_filters {
            s.push_str(f);
            s.push_str("\n  ");
        }
        s.push('\n');
        s.push_str("filenames:\n  ");
        for f in &self.filenames {
            s.push_str(f);
            s.push_str("\n  ");
        }
        s.push('\n');
        s
    }
}
