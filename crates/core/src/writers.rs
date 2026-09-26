use crate::{Format, Options, Spectrum};
use anyhow::{Context, Result, ensure};
use mzdata::{
    MzMLWriter,
    meta::*,
    params::{Param, Unit},
    prelude::*,
    spectrum::{ArrayType, SignalContinuity, bindata::BinaryCompressionType},
};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

pub enum Writer {
    Mzml(Box<MzMLWriter<File>>),
    Text(BufWriter<File>, Format),
}
impl Writer {
    pub fn new(
        file: File,
        source: &Path,
        metadata: &FileMetadataConfig,
        count: usize,
        options: &Options,
    ) -> Result<Self> {
        if options.format != Format::Mzml {
            return Ok(Self::Text(BufWriter::new(file), options.format));
        }
        let mut w = MzMLWriter::new_with_index_and_compression(
            file,
            options.indexed,
            if options.zlib {
                BinaryCompressionType::Zlib
            } else {
                BinaryCompressionType::NoCompression
            },
        );
        w.set_zlib_level(options.compression_level)?;
        w.copy_metadata_from(metadata);
        w.set_spectrum_count(count as u64);
        if let Some(run) = w.run_description_mut()
            && run
                .id
                .as_ref()
                .is_none_or(|id| id.is_empty() || id.starts_with(|c: char| c.is_ascii_digit()))
        {
            run.id = Some("msconvert-rs-run".into());
        }
        let software_id = Software::find_unique_id("msconvert-rs", w.softwares());
        let mut software = Software {
            id: software_id.clone(),
            version: env!("CARGO_PKG_VERSION").into(),
            ..Default::default()
        };
        software.add_param(custom_software_name("msconvert-rs"));
        w.softwares_mut().push(software);
        let mut method = ProcessingMethod {
            software_reference: software_id.clone(),
            ..Default::default()
        };
        method.add_param(crate::readers::cv(
            1000544,
            "Conversion to mzML",
            "",
            Unit::Unknown,
        ));
        method.add_param(Param::new_key_value(
            "msconvert-rs options",
            serde_json::to_string(options)?,
        ));
        if w.data_processings().is_empty() {
            w.data_processings_mut().push(DataProcessing {
                id: "msconvert-rs-processing".into(),
                methods: vec![method],
            });
        } else {
            for processing in w.data_processings_mut() {
                let mut m = method.clone();
                m.order = processing
                    .highest_order()
                    .checked_add(1)
                    .context("Too many processing steps")?;
                processing.push(m);
            }
        }
        if w.instrument_configurations().is_empty() {
            let mut instrument = InstrumentConfiguration {
                id: 0,
                software_reference: software_id,
                ..Default::default()
            };
            for (kind, name) in [
                (ComponentType::IonSource, "ionization type unavailable"),
                (ComponentType::Analyzer, "analyzer type unavailable"),
                (ComponentType::Detector, "detector type unavailable"),
            ] {
                instrument
                    .new_component(kind)
                    .add_param(Param::new_key_value(name, "unknown"));
            }
            w.instrument_configurations_mut().insert(0, instrument);
        }
        if w.file_description().source_files.is_empty() {
            let is_raw = source
                .extension()
                .is_some_and(|v| v.eq_ignore_ascii_case("raw"));
            w.file_description_mut().source_files.push(SourceFile {
                id: "source".into(),
                name: source
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into(),
                location: format!(
                    "file://{}",
                    source.parent().unwrap_or(Path::new(".")).display()
                ),
                file_format: if is_raw {
                    Some(crate::readers::cv(
                        1000563,
                        "Thermo RAW format",
                        "",
                        Unit::Unknown,
                    ))
                } else {
                    None
                },
                id_format: if is_raw {
                    Some(crate::readers::cv(
                        1000768,
                        "Thermo nativeID format",
                        "",
                        Unit::Unknown,
                    ))
                } else {
                    None
                },
                ..Default::default()
            });
        }
        Ok(Self::Mzml(Box::new(w)))
    }
    pub fn write(&mut self, s: &Spectrum) -> Result<()> {
        match self {
            Self::Mzml(w) => {
                w.write(s)?;
            }
            Self::Text(w, format) => write_text(w, *format, s)?,
        }
        Ok(())
    }
    pub fn copy_chromatograms(
        &mut self,
        reader: &mut crate::readers::Reader,
        options: &Options,
    ) -> Result<usize> {
        if let Self::Mzml(writer) = self {
            if options.filters.is_empty()
                && let crate::readers::Source::Agilent(reader) = &mut reader.source
            {
                let chromatograms = reader.chromatograms()?;
                writer.chromatogram_count = chromatograms.len() as u64;
                writer.wrote_summaries = true;
                for chrom in &chromatograms {
                    crate::validation::chromatogram(chrom)?;
                    writer.write_chromatogram(chrom)?;
                }
                return Ok(chromatograms.len());
            }
            if options.filters.is_empty()
                && let crate::readers::Source::Mzml { reader, .. } = &mut reader.source
            {
                let count = reader.chromatogram_index.len();
                writer.chromatogram_count = count as u64;
                writer.wrote_summaries = true;
                for index in 0..count {
                    let chrom = reader
                        .get_chromatogram_by_index(index)
                        .context("Cannot decode source chromatogram")?;
                    crate::validation::chromatogram(&chrom)?;
                    writer.write_chromatogram(&chrom)?;
                }
                return Ok(count);
            }
            return Ok(2);
        }
        Ok(0)
    }
    pub fn close(&mut self) -> Result<()> {
        match self {
            Self::Mzml(w) => w.close()?,
            Self::Text(w, _) => w.flush()?,
        }
        Ok(())
    }
}

pub fn apply_precision(s: &mut Spectrum, options: &Options) -> Result<()> {
    use mzdata::spectrum::BinaryDataArrayType;
    let arrays = s.arrays.as_mut().context("Missing spectrum arrays")?;
    for (kind, precision) in [
        (ArrayType::MZArray, options.mz_precision),
        (ArrayType::IntensityArray, options.intensity_precision),
    ] {
        if let Some(precision) = precision {
            ensure!(matches!(precision, 32 | 64), "Precision must be 32 or 64");
            let array = arrays
                .get_mut(&kind)
                .context("Missing array for precision conversion")?;
            if precision == 32 {
                ensure!(
                    array
                        .to_f64()?
                        .iter()
                        .all(|value| (*value as f32).is_finite()),
                    "Value exceeds requested 32-bit precision range"
                );
            }
            array.store_as(if precision == 32 {
                BinaryDataArrayType::Float32
            } else {
                BinaryDataArrayType::Float64
            })?;
        }
    }
    Ok(())
}

fn write_text(w: &mut impl Write, format: Format, s: &Spectrum) -> Result<()> {
    ensure!(
        !s.id().contains(['\r', '\n', '\t']),
        "Invalid newline or tab in native ID"
    );
    let scan_range = s
        .description
        .params
        .iter()
        .find(|p| p.name == "MS text scan range")
        .map(|p| p.value.to_string())
        .map(|value| -> Result<(usize, usize)> {
            let fields = value
                .split_whitespace()
                .map(str::parse::<usize>)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            ensure!(
                fields.len() == 2 && fields[0] > 0 && fields[0] <= fields[1],
                "Invalid source MS text scan range"
            );
            Ok((fields[0], fields[1]))
        })
        .transpose()?
        .unwrap_or((s.index() + 1, s.index() + 1));
    if format == Format::Ms1 {
        ensure!(s.ms_level() == 1, "MS1 export requires MS1 selection");
        ensure!(
            s.description.precursor.is_empty(),
            "MS1 cannot preserve precursor metadata"
        );
        writeln!(
            w,
            "S\t{}\t{}\nI\tNativeID\t{}",
            scan_range.0,
            scan_range.1,
            s.id()
        )?;
    } else {
        ensure!(s.ms_level() == 2, "MGF/MS2 export requires MS2 selection");
        ensure!(
            s.signal_continuity() == SignalContinuity::Centroid,
            "Profile or unknown-representation data cannot be written as centroid MS2. For Thermo, explicitly select --stored-centroids"
        );
        ensure!(
            s.description.precursor.len() == 1,
            "MGF/MS2 requires exactly one precursor per spectrum"
        );
        let p = &s.description.precursor[0];
        ensure!(
            !p.ions.is_empty(),
            "MGF/MS2 requires a selected precursor ion"
        );
        let ion = &p.ions[0];
        ensure!(
            ion.mz.is_finite() && ion.mz > 0.0,
            "Missing or invalid precursor m/z"
        );
        if format == Format::Mgf {
            ensure!(
                p.ions.len() == 1,
                "MGF cannot preserve multiple MS2 charge hypotheses"
            );
            let title = s
                .description
                .params
                .iter()
                .find(|p| p.name == "msconvert-rs output title")
                .map(|p| p.value.to_string())
                .unwrap_or_else(|| s.id().to_owned());
            ensure!(
                !title.contains(['\r', '\n']),
                "Invalid newline in output title"
            );
            writeln!(
                w,
                "BEGIN IONS\nTITLE={}\nSCANS={}\nPEPMASS={}",
                title,
                s.index() + 1,
                ion.mz
            )?;
            if crate::validation::has_retention_time(s) {
                writeln!(w, "RTINSECONDS={}", s.start_time() * 60.0)?;
            }
            if let Some(z) = ion.charge {
                ensure!(z != 0, "Invalid zero charge");
                writeln!(
                    w,
                    "CHARGE={}{}",
                    z.unsigned_abs(),
                    if z > 0 { '+' } else { '-' }
                )?;
            }
        } else {
            let source_mz = s
                .description
                .params
                .iter()
                .find(|p| p.name == "MS2 S precursor m/z")
                .map(|p| p.to_f64())
                .transpose()?;
            if let Some(source_mz) = source_mz {
                ensure!(
                    source_mz.is_finite() && source_mz > 0.0,
                    "Invalid source MS2 S precursor m/z"
                );
                ensure!(
                    ion.charge.is_some() || same_precursor_mz(source_mz, ion.mz),
                    "Source MS2 S precursor m/z conflicts with current unknown-charge selected ion"
                );
            }
            ensure!(
                source_mz.is_some() || p.ions.iter().all(|v| v.mz == ion.mz),
                "MS2 cannot represent multiple selected precursor m/z values without a source S record"
            );
            ensure!(
                p.ions.len() == 1 || p.ions.iter().all(|v| v.charge.is_some()),
                "MS2 cannot preserve mixed known and unknown charge hypotheses"
            );
            writeln!(
                w,
                "S\t{}\t{}\t{}\nI\tNativeID\t{}",
                scan_range.0,
                scan_range.1,
                source_mz.unwrap_or(ion.mz),
                s.id()
            )?;
            let mut charges = std::collections::HashSet::new();
            for ion in &p.ions {
                if let Some(z) = ion.charge {
                    ensure!(
                        s.polarity() != mzdata::spectrum::ScanPolarity::Negative,
                        "Positive MS2 Z charges conflict with negative polarity"
                    );
                    ensure!(
                        z > 0 && charges.insert(z),
                        "MS2 supports unique positive charge hypotheses only"
                    );
                    let mh = ion
                        .params()
                        .iter()
                        .find(|p| p.name == "MS2 Z M+H")
                        .map(|p| p.to_f64())
                        .transpose()?
                        .unwrap_or(
                            ion.mz * f64::from(z) - f64::from(z - 1) * crate::ms_text::PROTON,
                        );
                    ensure!(mh.is_finite() && mh > 0.0, "Invalid MS2 M+H mass");
                    let reconstructed_mz =
                        (mh + f64::from(z - 1) * crate::ms_text::PROTON) / f64::from(z);
                    ensure!(
                        same_precursor_mz(reconstructed_mz, ion.mz),
                        "Source MS2 Z M+H conflicts with current selected ion m/z or charge"
                    );
                    writeln!(w, "Z\t{z}\t{mh}")?;
                    for param in ion.params().iter().filter(|p| p.name.starts_with("MS2 D ")) {
                        let name = param.name.strip_prefix("MS2 D ").unwrap();
                        let value = param.value.to_string();
                        ensure!(
                            !name.contains(char::is_whitespace) && !value.contains(['\r', '\n']),
                            "Invalid MS2 D metadata"
                        );
                        writeln!(w, "D\t{name}\t{value}")?;
                    }
                }
            }
        }
    }
    if format != Format::Mgf {
        if crate::validation::has_retention_time(s) {
            writeln!(w, "I\tRTime\t{}", s.start_time())?;
        }
        let representation = match s.signal_continuity() {
            SignalContinuity::Profile => "profile",
            SignalContinuity::Centroid => "centroid",
            SignalContinuity::Unknown => "unknown",
        };
        let polarity = match s.polarity() {
            mzdata::spectrum::ScanPolarity::Positive => "positive",
            mzdata::spectrum::ScanPolarity::Negative => "negative",
            mzdata::spectrum::ScanPolarity::Unknown => "unknown",
        };
        writeln!(
            w,
            "I\tRepresentation\t{representation}\nI\tPolarity\t{polarity}"
        )?;
        for param in s
            .description
            .params
            .iter()
            .filter(|p| p.name.starts_with("MS text I "))
        {
            let name = param.name.strip_prefix("MS text I ").unwrap();
            let value = param.value.to_string();
            ensure!(
                !name.contains(char::is_whitespace) && !value.contains(['\r', '\n']),
                "Invalid MS text metadata"
            );
            writeln!(w, "I\t{name}\t{value}")?;
        }
    }
    let a = s.raw_arrays().context("Missing arrays")?;
    let mz = a.mzs()?;
    let y = a
        .get(&ArrayType::IntensityArray)
        .context("Missing intensities")?
        .to_f64()?;
    for (x, v) in mz.iter().zip(y.iter()) {
        writeln!(w, "{x}\t{v}")?;
    }
    if format == Format::Mgf {
        writeln!(w, "END IONS\n")?;
    }
    Ok(())
}

/// Check reduced text output constraints without publishing any data.
pub fn validate_text_spectrum(format: Format, spectrum: &Spectrum) -> Result<()> {
    ensure!(
        format != Format::Mzml,
        "Text validation requires a text output format"
    );
    write_text(&mut std::io::sink(), format, spectrum)
}

fn same_precursor_mz(left: f64, right: f64) -> bool {
    left.is_finite()
        && right.is_finite()
        && (left - right).abs() <= 8.0 * f64::EPSILON * left.abs().max(right.abs()).max(1.0)
}
