#[path = "agilent.rs"]
mod agilent;
#[path = "bruker_frames.rs"]
mod bruker_frames;
#[path = "thermo_events.rs"]
mod thermo_events;
#[path = "waters.rs"]
mod waters;
use crate::{Format, Inspection, Options, Spectrum};
use anyhow::{Context, Result, bail, ensure};
use mzdata::{
    MzMLReader,
    meta::FileMetadataConfig,
    params::{ControlledVocabulary, Param, Unit},
    prelude::*,
    spectrum::*,
};
use opentfraw::RawFileReader;
use std::{
    fs::File,
    io::{BufReader, Read, Seek, Write},
    path::Path,
};

pub enum Source {
    Thermo {
        raw: Box<RawFileReader>,
        input: BufReader<File>,
        index: u32,
        profile: bool,
    },
    Mzml {
        reader: Box<MzMLReader<File>>,
        remaining: usize,
    },
    Mgf(Box<crate::mgf::MgfReader>),
    MsText(Box<crate::ms_text::MsTextReader>),
    Waters(Box<waters::Waters>),
    Agilent(Box<agilent::Agilent>),
    BrukerFrames(Box<bruker_frames::BrukerFrames>),
    Bruker {
        reader: Box<timsrust::SpectrumReader>,
        index: usize,
        precursor_mz: std::collections::HashMap<usize, (f64, bool)>,
    },
}
pub struct Reader {
    pub source: Source,
    pub metadata: FileMetadataConfig,
    pub inspection: Inspection,
    _spool: Option<tempfile::NamedTempFile>,
}
impl Reader {
    pub fn open(path: &Path, options: &Options) -> Result<Self> {
        let mut metadata = FileMetadataConfig::default();
        let mut warnings = Vec::new();
        let mut spool = None;
        let (source, backend, expected) = if path.is_dir()
            && path.join("AcqData/MSScan.bin").is_file()
        {
            ensure!(
                options.allow_experimental,
                "Agilent conversion requires --allow-experimental"
            );
            ensure!(
                options.format == Format::Mzml,
                "Agilent MRM export requires mzML to preserve targeted transition metadata"
            );
            let reader = agilent::Agilent::new(path)?;
            let count = reader.count();
            metadata
                .file_description_mut()
                .source_files
                .push(mzdata::meta::SourceFile {
                    id: "source".into(),
                    name: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    location: format!(
                        "file://{}",
                        path.parent().unwrap_or(Path::new(".")).display()
                    ),
                    file_format: Some(cv(1002846, "Agilent MassHunter format", "", Unit::Unknown)),
                    id_format: Some(cv(
                        1002848,
                        "Agilent MassHunter nativeID format",
                        "",
                        Unit::Unknown,
                    )),
                    ..Default::default()
                });
            metadata
                .file_description_mut()
                .contents
                .push(Param::new_key_value(
                    "source acquisition mode",
                    "Agilent QQQ MRM",
                ));
            warnings.push("Experimental Agilent QQQ DynamicMRM export preserves stored format-3 peak arrays, scan IDs, retention times, source channel IDs, method Q1/Q3 targets, polarity, collision energy and reconstructed transition chromatograms. Method targets are checked against stride-196 scan records. Numeric isolation widths, vendor-calibrated Q3 targets and non-MS chromatograms are unavailable. QTOF, profile, triggered MRM and ambiguous methods are rejected".into());
            if !options.filters.is_empty() {
                warnings.push("Filtering omits original Agilent transition chromatograms and regenerates TIC/BPC".into());
            }
            (
                Source::Agilent(Box::new(reader)),
                "openaraw 0.1.7 stored MRM",
                Some(count),
            )
        } else if path.is_dir() && path.join("_FUNCTNS.INF").is_file() {
            ensure!(
                options.allow_experimental,
                "Waters conversion requires --allow-experimental"
            );
            let reader = waters::Waters::new(path)?;
            let count = reader.count();
            metadata
                .file_description_mut()
                .source_files
                .push(mzdata::meta::SourceFile {
                    id: "source".into(),
                    name: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    location: format!(
                        "file://{}",
                        path.parent().unwrap_or(Path::new(".")).display()
                    ),
                    file_format: Some(cv(1000526, "Waters raw format", "", Unit::Unknown)),
                    id_format: Some(cv(1000769, "Waters nativeID format", "", Unit::Unknown)),
                    ..Default::default()
                });
            if let Some(model) = reader.instrument() {
                metadata
                    .file_description_mut()
                    .contents
                    .push(Param::new_key_value("source instrument model", model));
            }
            warnings.push("Experimental Waters export using OpenWRaw. Source continuity is unknown. Calibration and drift time are not independently qualified. MSe and unknown modes are rejected. All acquisition functions including reference functions are retained. Source chromatograms and methods are not exported".into());
            (
                Source::Waters(Box::new(reader)),
                "openwraw 1.2.9",
                Some(count),
            )
        } else if path.is_dir() {
            ensure!(
                options.allow_experimental && (options.mobility_collapse || options.bruker_frames),
                "Bruker conversion requires --allow-experimental and either --mobility-collapse or --bruker-frames"
            );
            ensure!(
                path.join("analysis.tdf").is_file() && path.join("analysis.tdf_bin").is_file(),
                "Unsupported acquisition directory"
            );
            let dia = validate_tdf_acquisition(path)?;
            ensure!(
                !dia || options.bruker_frames,
                "DIA-PASEF requires mobility-preserving --bruker-frames mzML export"
            );
            metadata
                .file_description_mut()
                .contents
                .push(Param::new_key_value(
                    "source acquisition mode",
                    if dia { "DIA-PASEF" } else { "DDA-PASEF" },
                ));
            let p = timsrust::TimsTofPath::new(path.to_str().context("Non-UTF8 TDF path")?)?;
            ensure!(
                matches!(
                    p.frame_reader()?.get_acquisition(),
                    timsrust::core::AcquisitionType::DDAPASEF
                        | timsrust::core::AcquisitionType::DIAPASEF
                ),
                "Only experimental DDA-PASEF and DIA-PASEF export is supported"
            );
            ensure!(
                !(options.mobility_collapse && options.bruker_frames),
                "Choose one Bruker representation"
            );
            if options.bruker_frames {
                ensure!(
                    options.format == Format::Mzml,
                    "Mobility-preserving Bruker frame export requires mzML"
                );
                warnings.push("Experimental TDF frame export preserves MS1/MS2 ions and per-peak mobility, split at quadrupole boundaries. Pure Rust m/z and mobility calibration are not qualified against vendor calibration. Raw integer intensities are not accumulation-time corrected. Polarity and isolation metadata are read directly from TDF SQLite tables".into());
                if dia {
                    warnings.push("Experimental DIA-PASEF export preserves frame/window-group identity, isolation windows and raw mobility scans. No discrete precursor or charge is inferred. Source inventory and window schedules are checked on synthetic and one real DIA fixture. Supported source-coefficient models are independently checked on a real DIA fixture. Unsupported models retain explicitly labeled approximate calibration. See CALIBRATION-2026-09-25.md".into());
                }
                let reader =
                    bruker_frames::BrukerFrames::new(&p, options.allow_approximate_calibration)?;
                let count = reader.spectrum_count()?;
                (
                    Source::BrukerFrames(Box::new(reader)),
                    "timsrust 0.6.6 frame ions",
                    Some(count),
                )
            } else {
                let reader = p.spectrum_reader()?;
                let count = reader.len();
                let precursor_mz = dda_precursor_masses(path)?;
                let average_count = precursor_mz.values().filter(|v| v.1).count();
                if average_count > 0 {
                    warnings.push(format!("{average_count} TDF precursors have no monoisotopic m/z, using their explicitly recorded average m/z"));
                }
                ensure!(
                    options.allow_approximate_calibration,
                    "Unsupported approximate Bruker precursor calibration. Use --allow-experimental --allow-approximate-calibration only for investigation"
                );
                warnings.push("Experimental TDF export: precursor-associated MS2 spectra only, mobility collapsed, MS1 frames omitted, pure Rust calibration not qualified against vendor calibration".into());
                (
                    Source::Bruker {
                        reader: Box::new(reader),
                        index: 0,
                        precursor_mz,
                    },
                    "timsrust 0.6.6",
                    Some(count),
                )
            }
        } else {
            let lower = path
                .file_name()
                .context("Missing input filename")?
                .to_string_lossy()
                .to_lowercase();
            let mut file =
                File::open(path).with_context(|| format!("Cannot read {}", path.display()))?;
            let extension = if lower.ends_with(".gz") {
                let mut tmp = tempfile::NamedTempFile::new()?;
                let mut decoder = flate2::read::MultiGzDecoder::new(file);
                if options.max_decompressed_bytes > 0 {
                    let cap = options.max_decompressed_bytes;
                    let copied = std::io::copy(
                        &mut Read::by_ref(&mut decoder).take(cap.saturating_add(1)),
                        &mut tmp,
                    )
                    .context("Invalid or incomplete gzip input")?;
                    ensure!(
                        copied <= cap,
                        "Decompressed input exceeds configured byte limit"
                    );
                } else {
                    std::io::copy(&mut decoder, &mut tmp)
                        .context("Invalid or incomplete gzip input")?;
                }
                tmp.flush()?;
                file = tmp.reopen()?;
                spool = Some(tmp);
                lower.trim_end_matches(".gz").to_owned()
            } else {
                lower
            };
            if extension.ends_with(".raw") {
                ensure!(
                    spool.is_none(),
                    "Compressed Thermo RAW input is unsupported"
                );
                let mut raw = RawFileReader::open(file.try_clone()?)
                    .context("OpenTFRaw could not open this RAW revision")?;
                if thermo_events::repair_v66_events(&mut raw, &mut file)? {
                    warnings.push("Thermo v66 scan events decoded with the qualified variable-length Orbitrap layout".into());
                }
                ensure!(
                    !raw.flat_peaks,
                    "SRM/flat-peak RAW is not yet qualified, refusing synthesized metadata"
                );
                ensure!(
                    raw.scan_index.len() == raw.num_scans as usize,
                    "Incomplete RAW scan index"
                );
                ensure!(
                    raw.scan_events.len() == raw.num_scans as usize,
                    "Incomplete RAW scan-event metadata"
                );
                let fixed_isolation_ms2 =
                    thermo_events::qualified_fixed_isolation_ms2(&raw, &mut file)?;
                validate_thermo_acquisition(&raw, fixed_isolation_ms2)?;
                warnings.push("Thermo export preserves scan data exposed by OpenTFRaw. Method text, audit logs, extra controllers and non-MS chromatograms are not exported".into());
                warnings.push("mzdata stores isolation bounds and injection time as f32. Peak m/z values retain f64 precision".into());
                if !options.stored_centroids {
                    warnings.push("Profile export contains stored samples only. Synthetic zero padding between signal chunks is not reconstructed, which can affect downstream centroiding".into());
                }
                if options.stored_centroids {
                    warnings.push("Stored centroid arrays selected explicitly. No peak-picking algorithm was run".into());
                }
                let count = raw.num_scans as usize;
                if let Some(model) = raw.instrument_model {
                    metadata
                        .file_description_mut()
                        .contents
                        .push(Param::new_key_value("source instrument model", model));
                }
                (
                    Source::Thermo {
                        raw: Box::new(raw),
                        input: BufReader::new(file),
                        index: 0,
                        profile: !options.stored_centroids,
                    },
                    "opentfraw 1.6.0",
                    Some(count),
                )
            } else if extension.ends_with(".mzml") {
                let inventory = crate::validation::xml_inventory(&mut file)?;
                let count = inventory.spectra;
                file.rewind()?;
                let mut reader = MzMLReader::new(file);
                for (id, offset) in inventory.chromatograms {
                    reader.chromatogram_index.insert(id, offset);
                }
                metadata.copy_metadata_from(&reader);
                if !options.filters.is_empty() {
                    warnings.push(
                        "Filtering regenerates TIC/BPC and omits original chromatograms".into(),
                    );
                }
                (
                    Source::Mzml {
                        reader: Box::new(reader),
                        remaining: count,
                    },
                    "mzdata 0.67.1",
                    Some(count),
                )
            } else if extension.ends_with(".ms2") || extension.ends_with(".ms1") {
                let level = if extension.ends_with(".ms1") { 1 } else { 2 };
                (
                    Source::MsText(Box::new(crate::ms_text::MsTextReader::new(file, level))),
                    "msconvert-rs MS text f64",
                    None,
                )
            } else if extension.ends_with(".mgf") {
                let count = crate::validation::mgf_structure(&mut file)?;
                file.rewind()?;
                let reader = crate::mgf::MgfReader::new(file);
                (
                    Source::Mgf(Box::new(reader)),
                    "msconvert-rs MGF f64",
                    Some(count),
                )
            } else {
                bail!("Unsupported input format: {}", path.display())
            }
        };
        Ok(Self {
            source,
            metadata,
            inspection: Inspection {
                input: path.to_owned(),
                reader: backend.into(),
                expected_spectra: expected,
                warnings,
            },
            _spool: spool,
        })
    }
    pub fn next_spectrum(&mut self) -> Result<Option<Spectrum>> {
        match &mut self.source {
            Source::Thermo {
                raw,
                input,
                index,
                profile,
            } => {
                if *index >= raw.num_scans {
                    return Ok(None);
                }
                let mut record = opentfraw::mzml::scan_metadata(raw, *index)
                    .context("Missing RAW scan metadata")?;
                let event = raw
                    .scan_events
                    .get(*index as usize)
                    .context("Missing RAW scan event")?;
                // An isolation offset is not an absolute center. The event reaction
                // records the instrument isolation target separately from monoisotopic m/z.
                if let Some(precursor) = record.precursor.as_mut()
                    && let Some(reaction) = event.reactions.first()
                    && reaction.precursor_mz.is_finite()
                    && reaction.precursor_mz > 0.0
                {
                    precursor.target_mz = Some(reaction.precursor_mz);
                }
                if raw
                    .scan_params(record.scan_number)
                    .and_then(|p| p.faims_voltage_on())
                    == Some(false)
                {
                    record.faims_cv = None;
                }
                ensure!(
                    event.preamble.ms_power().is_some_and(|v| v as u32 > 0),
                    "Unknown RAW MS level at scan {}",
                    record.scan_number
                );
                let (mz, intensity, mode) = if *profile {
                    let packet = raw
                        .read_scan(input, record.scan_number)
                        .context("Cannot decode RAW scan packet")?;
                    if let Some(profile) = packet.profile {
                        let pairs = profile.to_mz_intensity(&event.coefficients);
                        (
                            pairs.iter().map(|v| v.0).collect::<Vec<_>>(),
                            pairs.iter().map(|v| v.1).collect::<Vec<_>>(),
                            opentfraw::ScanMode::Profile,
                        )
                    } else {
                        (
                            packet.peaks.iter().map(|p| p.mz).collect(),
                            packet
                                .peaks
                                .iter()
                                .map(|p| f64::from(p.abundance))
                                .collect(),
                            opentfraw::ScanMode::Centroid,
                        )
                    }
                } else {
                    let peaks = raw
                        .read_peaks_only(input, record.scan_number)
                        .context("Cannot decode stored centroid peaks")?;
                    ensure!(
                        !peaks.is_empty() || record.total_ion_current == 0.0,
                        "No stored centroid peaks in a nonempty RAW scan"
                    );
                    (
                        peaks.iter().map(|p| p.mz).collect(),
                        peaks.iter().map(|p| f64::from(p.abundance)).collect(),
                        opentfraw::ScanMode::Centroid,
                    )
                };
                ensure!(
                    !mz.is_empty() || record.total_ion_current == 0.0,
                    "No decoded peaks in nonempty RAW scan {}",
                    record.scan_number
                );
                let first = raw.run_header.sample_info.first_scan_number;
                if let Some(master) = raw
                    .scan_params(record.scan_number)
                    .and_then(|p| p.master_scan_number())
                    && master > 0
                {
                    ensure!(
                        master < record.scan_number as i32,
                        "Invalid RAW precursor reference"
                    );
                    let parent_index = (master as u32)
                        .checked_sub(first)
                        .context("RAW precursor predates first scan")?;
                    let parent = raw
                        .scan_events
                        .get(parent_index as usize)
                        .and_then(|e| e.preamble.ms_power())
                        .context("Missing RAW precursor event")?;
                    ensure!(
                        record.ms_level == parent as u32 + 1,
                        "RAW scan-event/trailer disagreement at scan {}. Refusing unverified metadata repair",
                        record.scan_number
                    );
                }
                *index += 1;
                Ok(Some(thermo_spectrum(record, &mz, &intensity, mode)?))
            }
            Source::Mzml { reader, remaining } => {
                if *remaining == 0 {
                    return Ok(None);
                }
                let mut spectrum = Spectrum::default();
                reader
                    .read_into(&mut spectrum)
                    .context("mzML spectrum decoding failed")?;
                *remaining -= 1;
                Ok(Some(spectrum))
            }
            Source::Mgf(reader) => reader.next_spectrum(),
            Source::MsText(reader) => reader.next_spectrum(),
            Source::Waters(reader) => reader.next_spectrum(),
            Source::Agilent(reader) => reader.next_spectrum(),
            Source::BrukerFrames(reader) => reader.next_spectrum(),
            Source::Bruker {
                reader,
                index,
                precursor_mz,
            } => {
                if *index >= reader.len() {
                    return Ok(None);
                }
                let record = reader.get(*index)?;
                let precursor = record
                    .precursor()
                    .as_ref()
                    .context("TDF spectrum lacks a DDA precursor")?;
                let mz: Vec<f64> = record.mz_values().iter().map(|v| f64::from(*v)).collect();
                let mut description = SpectrumDescription {
                    id: format!(
                        "frame={} precursor={}",
                        precursor.frame_index(),
                        precursor.index()
                    ),
                    index: *index,
                    ms_level: 2,
                    signal_continuity: SignalContinuity::Centroid,
                    ..Default::default()
                };
                description.params.push(Param::new_key_value(
                    "TDF calibration qualification",
                    "experimental approximate m/z, source model not qualified, mobility collapsed",
                ));
                let mut scan = ScanEvent {
                    start_time: f64::from(precursor.rt()) / 60.0,
                    ..Default::default()
                };
                scan.add_param(cv(
                    1002815,
                    "inverse reduced ion mobility",
                    f64::from(precursor.im()),
                    Unit::VoltSecondPerSquareCentimeter,
                ));
                description.acquisition.scans.push(scan);
                let mut p = Precursor::default();
                let &(selected_mz, used_average) = precursor_mz
                    .get(&precursor.index())
                    .context("Missing source TDF precursor mass")?;
                if used_average {
                    description.params.push(Param::new_key_value(
                        "TDF selected ion m/z source",
                        "average m/z, monoisotopic m/z absent",
                    ));
                }
                p.ions.push(SelectedIon {
                    mz: selected_mz,
                    charge: precursor.charge().map(i32::from),
                    ..Default::default()
                });
                let window = record.isolation_window();
                p.isolation_window = IsolationWindow::new(
                    f64::from(window.center()) as f32,
                    f64::from(window.lower()) as f32,
                    f64::from(window.upper()) as f32,
                    IsolationWindowState::Complete,
                );
                p.activation.params.push(cv(
                    1000045,
                    "collision energy",
                    window.collision_energy(),
                    Unit::Electronvolt,
                ));
                description.precursor.push(p);
                *index += 1;
                Ok(Some(Spectrum::from_arrays_and_description(
                    arrays64(&mz, record.intensities())?,
                    description,
                )))
            }
        }
    }
}

pub fn cv(
    accession: u32,
    name: &str,
    value: impl Into<mzdata::params::Value>,
    unit: Unit,
) -> Param {
    Param {
        name: name.into(),
        accession: Some(accession),
        controlled_vocabulary: Some(ControlledVocabulary::MS),
        value: value.into(),
        unit,
    }
}
pub fn arrays(mz: &[f64], intensity: &[f32]) -> Result<BinaryArrayMap> {
    let mut x = DataArray::from_name_and_type(&ArrayType::MZArray, BinaryDataArrayType::Float64);
    let mut y =
        DataArray::from_name_and_type(&ArrayType::IntensityArray, BinaryDataArrayType::Float32);
    for v in mz {
        x.push(*v)?;
    }
    for v in intensity {
        y.push(*v)?;
    }
    let mut map = BinaryArrayMap::new();
    map.add(x);
    map.add(y);
    Ok(map)
}
pub fn arrays64(mz: &[f64], intensity: &[f64]) -> Result<BinaryArrayMap> {
    let mut x = DataArray::from_name_and_type(&ArrayType::MZArray, BinaryDataArrayType::Float64);
    let mut y =
        DataArray::from_name_and_type(&ArrayType::IntensityArray, BinaryDataArrayType::Float64);
    for v in mz {
        x.push(*v)?;
    }
    for v in intensity {
        y.push(*v)?;
    }
    let mut map = BinaryArrayMap::new();
    map.add(x);
    map.add(y);
    Ok(map)
}
fn thermo_spectrum(
    r: opentfraw::mzml::ScanMetadata,
    mz: &[f64],
    intensity: &[f64],
    mode: opentfraw::ScanMode,
) -> Result<Spectrum> {
    let mut d = SpectrumDescription {
        id: format!("controllerType=0 controllerNumber=1 scan={}", r.scan_number),
        index: r.index,
        ms_level: u8::try_from(r.ms_level)?,
        ..Default::default()
    };
    d.signal_continuity = match mode {
        opentfraw::ScanMode::Profile => SignalContinuity::Profile,
        opentfraw::ScanMode::Centroid => SignalContinuity::Centroid,
    };
    if matches!(mode, opentfraw::ScanMode::Profile) {
        d.params.push(Param::new_key_value(
            "Thermo profile representation",
            "stored samples only, synthetic zero padding not reconstructed",
        ));
    }
    d.polarity = match r.polarity {
        Some(opentfraw::Polarity::Positive) => ScanPolarity::Positive,
        Some(opentfraw::Polarity::Negative) => ScanPolarity::Negative,
        None => ScanPolarity::Unknown,
    };
    let mut scan = ScanEvent {
        start_time: r.retention_time_min,
        injection_time: r.ion_injection_time_ms.unwrap_or(0.0) as f32,
        ..Default::default()
    };
    if let Some(filter) = r.filter {
        scan.add_param(cv(1000512, "filter string", filter, Unit::Unknown));
    }
    if let Some(faims) = r.faims_cv {
        scan.add_param(cv(1001581, "FAIMS compensation voltage", faims, Unit::Volt));
    }
    d.acquisition.scans.push(scan);
    d.params.push(cv(
        1000285,
        "total ion current",
        r.total_ion_current,
        Unit::Unknown,
    ));
    if let Some(p) = r.precursor {
        let mut out = Precursor::default();
        if let Some(mz) = p.selected_mz.or(p.target_mz) {
            out.ions.push(SelectedIon {
                mz,
                charge: p.charge,
                ..Default::default()
            });
        }
        if let Some(target) = p.target_mz {
            if let Some(width) = p.isolation_width {
                ensure!(width.is_finite() && width >= 0.0, "Invalid isolation width");
                out.isolation_window = IsolationWindow::around(target as f32, width as f32 / 2.0);
            } else {
                d.params
                    .push(Param::new_key_value("source isolation target m/z", target));
            }
        }
        out.precursor_id = p
            .master_scan_number
            .map(|v| format!("controllerType=0 controllerNumber=1 scan={v}"));
        if let Some(energy) = p.collision_energy {
            out.activation.params.push(if p.ce_is_nce {
                cv(
                    1000138,
                    "normalized collision energy",
                    energy,
                    Unit::Percent,
                )
            } else {
                cv(1000045, "collision energy", energy, Unit::Electronvolt)
            });
        }
        if let Some(activation) = p.activation {
            let (id, name) = match activation {
                opentfraw::Activation::HCD => (1000422, "beam-type collision-induced dissociation"),
                opentfraw::Activation::CID if p.analyzer == Some(opentfraw::Analyzer::FTMS) => {
                    (1000422, "beam-type collision-induced dissociation")
                }
                opentfraw::Activation::CID => (1000133, "collision-induced dissociation"),
                opentfraw::Activation::ETD => (1000598, "electron transfer dissociation"),
                opentfraw::Activation::ECD => (1000250, "electron capture dissociation"),
                other => {
                    out.activation.params.push(Param::new_key_value(
                        "OpenTFRaw activation",
                        format!("{other:?}"),
                    ));
                    (1000044, "dissociation method")
                }
            };
            out.activation.params.push(cv(id, name, "", Unit::Unknown));
        }
        d.precursor.push(out);
    }
    Ok(Spectrum::from_arrays_and_description(
        arrays64(mz, intensity)?,
        d,
    ))
}

fn validate_tdf_acquisition(path: &Path) -> Result<bool> {
    let db = rusqlite::Connection::open_with_flags(
        path.join("analysis.tdf"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let mut stmt = db.prepare("SELECT DISTINCT MsMsType FROM Frames")?;
    let types = stmt
        .query_map([], |row| row.get::<_, u8>(0))?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    ensure!(
        (types.contains(&8) && types.iter().all(|v| matches!(v, 0 | 8)))
            || (types.contains(&9) && types.iter().all(|v| matches!(v, 0 | 9))),
        "Only unmixed experimental DDA-PASEF or DIA-PASEF acquisition is supported"
    );
    Ok(types.contains(&9))
}

#[cfg(test)]
mod acquisition_tests {
    use super::*;
    #[test]
    fn tdf_gate_accepts_dda_and_dia_but_rejects_unknown_modes() {
        for (kind, valid) in [(8, true), (9, true), (2, false)] {
            let dir = tempfile::tempdir().unwrap();
            let db = rusqlite::Connection::open(dir.path().join("analysis.tdf")).unwrap();
            db.execute("CREATE TABLE Frames (MsMsType INTEGER)", [])
                .unwrap();
            db.execute("INSERT INTO Frames VALUES (0), (?1)", [kind])
                .unwrap();
            assert_eq!(validate_tdf_acquisition(dir.path()).is_ok(), valid);
        }
    }
}

fn source_precursor_mass(monoisotopic: Option<f64>, average: f64) -> Result<(f64, bool)> {
    let value = monoisotopic.unwrap_or(average);
    ensure!(
        value.is_finite() && value > 0.0,
        "Invalid source TDF precursor m/z"
    );
    Ok((value, monoisotopic.is_none()))
}
fn dda_precursor_masses(path: &Path) -> Result<std::collections::HashMap<usize, (f64, bool)>> {
    let db = rusqlite::Connection::open_with_flags(
        path.join("analysis.tdf"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let mut stmt = db.prepare("SELECT Id,MonoisotopicMz,AverageMz FROM Precursors")?;
    let mut masses = std::collections::HashMap::new();
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, usize>(0)?,
            r.get::<_, Option<f64>>(1)?,
            r.get::<_, f64>(2)?,
        ))
    })? {
        let (id, mono, average) = row?;
        masses.insert(id, source_precursor_mass(mono, average)?);
    }
    Ok(masses)
}
#[cfg(test)]
mod precursor_tests {
    use super::*;
    #[test]
    fn missing_monoisotopic_mass_preserves_recorded_average() {
        assert_eq!(
            source_precursor_mass(None, 417.2319904630604).unwrap(),
            (417.2319904630604, true)
        );
        assert_eq!(
            source_precursor_mass(Some(416.2), 417.2).unwrap(),
            (416.2, false)
        );
        assert!(source_precursor_mass(Some(0.0), 417.2).is_err());
        assert!(source_precursor_mass(None, f64::NAN).is_err());
    }
}

/// Reject acquisition structures whose upstream metadata is not losslessly exposed.
fn validate_thermo_acquisition(raw: &RawFileReader, fixed_isolation_ms2: bool) -> Result<()> {
    let first = raw.run_header.sample_info.first_scan_number;
    let last = raw.run_header.sample_info.last_scan_number;
    for (index, event) in raw.scan_events.iter().enumerate() {
        let scan = first
            .checked_add(u32::try_from(index)?)
            .context("RAW scan number overflow")?;
        let level = event
            .preamble
            .ms_power()
            .context("Unsupported RAW scan-event layout: unknown MS level")?
            as u32;
        let params = raw.scan_params(scan);
        let sps = params.as_ref().is_some_and(|params| {
            ["SPS Masses:", "SPS Masses Continued:"].iter().any(|name| {
                params
                    .0
                    .get_string(name)
                    .is_some_and(|value| !value.trim().is_empty())
            }) || params.sps_mass(0).is_some_and(|mass| mass > 0.0)
        });
        ensure!(
            !sps,
            "Unsupported Thermo SPS acquisition at scan {scan}: upstream metadata does not preserve every precursor isolation window"
        );
        ensure!(
            level <= 2,
            "Unsupported Thermo MS3+ acquisition at scan {scan}: precursor-chain metadata is not qualified"
        );
        ensure!(
            level <= 1 || event.preamble.is_dependent() || fixed_isolation_ms2,
            "Unsupported Thermo nondependent MS2 acquisition at scan {scan}: only the fully validated fixed-isolation v66 MS2 layout is qualified. Multiplexed and cycling DIA windows are unsupported"
        );
        ensure!(
            event.reactions.len() <= 1,
            "Unsupported Thermo multiple-reaction acquisition at scan {scan}: precursor isolation windows are not qualified"
        );
        if let Some(parent) = params
            .as_ref()
            .and_then(|p| p.master_scan_number())
            .filter(|&v| v > 0)
        {
            ensure!(
                (first..=last).contains(&(parent as u32)),
                "Unsupported Thermo source precursor reference at scan {scan}: parent scan {parent} is absent from acquisition range {first}..{last}. Trimmed acquisition references cannot be remapped without verified source identities"
            );
        }
    }
    Ok(())
}
