use crate::{Format, Options, Report, readers::Reader, validation, writers::Writer};
use anyhow::{Context, Result, ensure};
use mzdata::prelude::*;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

pub fn input_digest(path: &Path) -> Result<String> {
    if path.is_dir() {
        let mut files = Vec::new();
        collect_files(path, &mut files)?;
        files.sort();
        let mut hash = Sha256::new();
        for file in files {
            let name = file
                .strip_prefix(path)?
                .to_str()
                .context("Non-UTF8 bundle path")?
                .replace('\\', "/");
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name.as_bytes());
            hash.update(fs::metadata(&file)?.len().to_le_bytes());
            hash.update(input_digest(&file)?.as_bytes());
        }
        Ok(format!("{:x}", hash.finalize()))
    } else {
        ensure!(
            fs::symlink_metadata(path)?.file_type().is_file(),
            "Input must be a regular file"
        );
        let mut file = File::open(path)?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0u8; 1024 * 1024];
        loop {
            let n = file.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        Ok(format!("{:x}", hash.finalize()))
    }
}
fn collect_files(path: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        ensure!(
            !kind.is_symlink(),
            "Symlink in acquisition bundle is not allowed"
        );
        if kind.is_dir() {
            collect_files(&entry.path(), files)?
        } else {
            ensure!(kind.is_file(), "Special file in acquisition bundle");
            files.push(entry.path());
        }
    }
    Ok(())
}
pub fn output_path(input: &Path, dir: &Path, options: &Options) -> Result<PathBuf> {
    let stem = input
        .file_name()
        .context("Missing input filename")?
        .to_str()
        .context("Non-UTF8 input filename")?;
    let stem = stem.strip_suffix(".gz").unwrap_or(stem);
    let stem = Path::new(stem)
        .file_stem()
        .context("Missing input stem")?
        .to_string_lossy();
    Ok(dir.join(format!(
        "{stem}.{}{}",
        options.format.extension(),
        if options.gzip { ".gz" } else { "" }
    )))
}
pub fn resolve_directory(path: &Path) -> Result<PathBuf> {
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()?.join(path)
    };
    if path.exists() {
        return Ok(fs::canonicalize(path)?);
    }
    let parent = path.parent().context("Cannot resolve output directory")?;
    Ok(resolve_directory(parent)?.join(path.file_name().context("Ambiguous output directory")?))
}
pub fn convert(
    input: &Path,
    output: &Path,
    options: &Options,
    cancel: &AtomicBool,
) -> Result<Report> {
    convert_with_progress(input, output, options, cancel, &mut |_| {})
}
pub fn convert_with_progress(
    input: &Path,
    output: &Path,
    options: &Options,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(serde_json::Value),
) -> Result<Report> {
    options.validate()?;
    let start = Instant::now();
    ensure!(
        options.allow_experimental
            || !options
                .filters
                .iter()
                .any(crate::filters::Filter::requires_experimental),
        "Experimental filters require --allow-experimental"
    );
    let input = fs::canonicalize(input).context("Cannot resolve input")?;
    let parent = output.parent().unwrap_or(Path::new("."));
    let parent = resolve_directory(parent)?;
    let output = parent.join(output.file_name().context("Missing output filename")?);
    ensure!(
        !output.starts_with(&input),
        "Output cannot replace or be inside the input acquisition"
    );
    if output.exists() {
        ensure!(
            fs::canonicalize(&output)? != input,
            "Output aliases the source"
        );
    }
    ensure!(
        options.overwrite || !output.exists(),
        "Output already exists: {}",
        output.display()
    );
    ensure!(
        !fs::symlink_metadata(&output).is_ok_and(|m| m.file_type().is_symlink()),
        "Refusing a symlink output"
    );
    fs::create_dir_all(&parent)?;
    progress(serde_json::json!({"schema_version":1,"stage":"hashing","input":input}));
    let before = input_digest(&input)?;
    let mut reader = Reader::open(&input, options)?;
    crate::policy::check_reader(&reader, options)?;
    let mut warnings = reader.inspection.warnings.clone();
    if options.format == Format::Ms1 {
        warnings.push("MS1 export includes only MS1 and omits chromatograms, acquisition metadata and mobility annotations. Profile and centroid labels use explicit I Representation metadata".into());
    } else if options.format != Format::Mzml {
        warnings.push("MGF/MS2 export includes only MS2 and omits chromatograms, acquisition metadata, activation, isolation windows and mobility annotations".into());
    }
    if options
        .filters
        .iter()
        .any(crate::filters::Filter::requires_experimental)
    {
        warnings.push("Experimental native centroiding uses observed samples and has not been qualified as a vendor-equivalent algorithm".into());
    }
    let backend = reader.inspection.reader.clone();
    let expected = reader.inspection.expected_spectra;
    progress(
        serde_json::json!({"schema_version":1,"stage":"validating","input":input,"spectra_processed":0,"spectra_total":expected}),
    );
    if options.mz_precision == Some(32) || options.intensity_precision == Some(32) {
        warnings.push("Explicit 32-bit output precision rounds selected peak values. Out-of-range values are rejected".into());
    }
    if options.require_mobility {
        ensure!(
            options.format == Format::Mzml && !options.mobility_collapse,
            "Requested mobility preservation is incompatible with text output or mobility collapse"
        );
    }
    let mut missing_times = 0usize;
    let mut read = 0usize;
    let mut selected = 0usize;
    let mut retained = std::collections::HashSet::new();
    let mut all_ids = std::collections::HashSet::new();
    while let Some(mut s) = reader.next_spectrum()? {
        ensure!(!cancel.load(Ordering::Relaxed), "Conversion cancelled");
        normalize(&mut s)?;
        let peak_count = validation::spectrum(&s)?;
        ensure!(
            options.max_peaks_per_spectrum == 0 || peak_count <= options.max_peaks_per_spectrum,
            "Spectrum exceeds max-peaks-per-spectrum limit"
        );
        if !validation::has_retention_time(&s) {
            missing_times += 1;
        }
        ensure!(
            !options.require_retention_time || validation::has_retention_time(&s),
            "Required retention time is absent"
        );
        if options.require_mobility {
            ensure!(
                s.description.acquisition.scans.iter().any(|scan| scan
                    .params()
                    .iter()
                    .any(|p| matches!(p.accession, Some(1002476 | 1002815 | 1001581 | 1003371))))
                    || s.raw_arrays().is_some_and(|arrays| arrays
                        .iter()
                        .any(|(kind, _)| kind.is_ion_mobility())),
                "Required ion mobility is absent"
            );
        }
        read += 1;
        if read.is_multiple_of(100) {
            progress(
                serde_json::json!({"schema_version":1,"stage":"validating","input":input,"spectra_processed":read,"spectra_total":expected}),
            );
        }
        ensure!(
            all_ids.insert(s.id().to_owned()),
            "Duplicate native spectrum ID: {}",
            s.id()
        );
        if select(&mut s, options)? {
            crate::policy::check_spectrum(&s, options)?;
            selected += 1;
            retained.insert(s.id().to_owned());
        }
    }
    ensure!(
        expected.is_none_or(|expected| expected == read),
        "Decoded {read} spectra, expected {expected:?}. Refusing partial conversion"
    );
    ensure!(selected > 0, "No spectra selected");
    if missing_times > 0 {
        warnings.push(format!("{missing_times} spectra have no retention time. Missing times are omitted from output metadata and generated chromatograms"));
    }
    progress(
        serde_json::json!({"schema_version":1,"stage":"writing","input":input,"spectra_processed":0,"spectra_total":selected}),
    );
    drop(reader);
    let mut reader = Reader::open(&input, options)?;
    let temporary = tempfile::NamedTempFile::new_in(&parent)?;
    let mut writer = Writer::new(
        temporary.reopen()?,
        &input,
        &reader.metadata,
        selected,
        options,
    )?;
    let mut written = 0usize;
    let mut peaks = 0usize;
    while let Some(mut s) = reader.next_spectrum()? {
        ensure!(!cancel.load(Ordering::Relaxed), "Conversion cancelled");
        normalize(&mut s)?;
        if !select(&mut s, options)? {
            continue;
        }
        crate::policy::check_spectrum(&s, options)?;
        s.description.index = written;
        for precursor in &mut s.description.precursor {
            if precursor
                .precursor_id
                .as_ref()
                .is_some_and(|id| !retained.contains(id))
            {
                let original = precursor.precursor_id.take().unwrap();
                s.description
                    .params
                    .push(mzdata::params::Param::new_key_value(
                        "source precursor spectrum omitted from output",
                        original,
                    ));
            }
        }
        for scan in &mut s.description.acquisition.scans {
            if scan
                .spectrum_reference
                .as_ref()
                .is_some_and(|id| !retained.contains(id.as_ref()))
            {
                let original = scan.spectrum_reference.take().unwrap();
                scan.add_param(mzdata::params::Param::new_key_value(
                    "source scan spectrum omitted from output",
                    original.as_ref(),
                ));
            }
        }
        crate::writers::apply_precision(&mut s, options)?;
        let spectrum_peaks = validation::spectrum(&s)?;
        ensure!(
            options.max_peaks_per_spectrum == 0 || spectrum_peaks <= options.max_peaks_per_spectrum,
            "Spectrum exceeds max-peaks-per-spectrum limit"
        );
        peaks += spectrum_peaks;
        writer.write(&s)?;
        written += 1;
        if written.is_multiple_of(100) {
            progress(
                serde_json::json!({"schema_version":1,"stage":"writing","input":input,"spectra_processed":written,"spectra_total":selected}),
            );
        }
    }
    ensure!(
        written == selected,
        "Input changed between conversion passes"
    );
    let chromatograms_written = writer.copy_chromatograms(&mut reader, options)?;
    writer.close()?;
    drop(writer);
    temporary.as_file().sync_all()?;
    progress(
        serde_json::json!({"schema_version":1,"stage":"verifying","input":input,"spectra_processed":written,"spectra_total":selected}),
    );
    if options.format == Format::Mzml {
        let mut file = temporary.reopen()?;
        ensure!(
            validation::xml_structure(&mut file)? == written,
            "Output validation count mismatch"
        );
    }
    if options.format == Format::Mgf {
        let mut reader = crate::mgf::MgfReader::new(temporary.reopen()?);
        let mut count = 0usize;
        while let Some(s) = reader.next_spectrum()? {
            validation::spectrum(&s)?;
            count += 1;
        }
        ensure!(count == written, "Output validation count mismatch");
    }
    if matches!(options.format, Format::Ms1 | Format::Ms2) {
        let mut reader = crate::ms_text::MsTextReader::new(
            temporary.reopen()?,
            if options.format == Format::Ms1 { 1 } else { 2 },
        );
        let mut count = 0;
        while let Some(s) = reader.next_spectrum()? {
            validation::spectrum(&s)?;
            count += 1;
        }
        ensure!(count == written, "Output validation count mismatch");
    }
    ensure!(
        input_digest(&input)? == before,
        "Input changed during conversion, output was not published"
    );
    let final_file = if options.gzip {
        let compressed = tempfile::NamedTempFile::new_in(&parent)?;
        let mut encoder = flate2::write::GzEncoder::new(
            compressed.reopen()?,
            flate2::Compression::new(options.compression_level),
        );
        std::io::copy(&mut temporary.reopen()?, &mut encoder)?;
        encoder.finish()?.sync_all()?;
        compressed
    } else {
        temporary
    };
    ensure!(!cancel.load(Ordering::Relaxed), "Conversion cancelled");
    let output_sha256 = input_digest(final_file.path())?;
    let bytes = final_file.as_file().metadata()?.len();
    if options.overwrite {
        final_file.persist(&output)?;
    } else {
        final_file.persist_noclobber(&output)?;
    }
    #[cfg(unix)]
    File::open(&parent)?.sync_all()?;
    Ok(Report {
        schema_version: 1,
        tool_version: env!("CARGO_PKG_VERSION").into(),
        input,
        output,
        reader: backend,
        input_sha256: before,
        output_sha256,
        spectra_read: read,
        spectra_written: written,
        peaks_written: peaks,
        chromatograms_written,
        output_bytes: bytes,
        elapsed_seconds: start.elapsed().as_secs_f64(),
        options: options.clone(),
        diagnostics: warnings
            .iter()
            .map(|message| crate::Diagnostic::from_warning(message))
            .collect(),
        warnings,
    })
}
pub(crate) fn normalize(s: &mut crate::Spectrum) -> Result<()> {
    if s.arrays.is_none() {
        let p = s
            .peaks
            .as_ref()
            .context("Spectrum has neither arrays nor centroid peaks")?;
        s.arrays = Some(crate::readers::arrays(
            &p.iter().map(|v| v.mz).collect::<Vec<_>>(),
            &p.iter().map(|v| v.intensity).collect::<Vec<_>>(),
        )?);
    }
    s.peaks = None;
    s.deconvoluted_peaks = None;
    Ok(())
}
fn select(s: &mut crate::Spectrum, options: &Options) -> Result<bool> {
    for filter in &options.filters {
        if !filter.apply(s)? {
            return Ok(false);
        }
    }
    Ok(match options.format {
        Format::Mzml => true,
        Format::Ms1 => s.ms_level() == 1,
        Format::Mgf | Format::Ms2 => s.ms_level() == 2,
    })
}
pub fn validate_file(path: &Path, options: &Options) -> Result<serde_json::Value> {
    options.validate()?;
    let mut reader = Reader::open(path, options)?;
    let mut count = 0;
    let mut peaks = 0;
    let mut ids = std::collections::HashSet::new();
    let mut refs = Vec::new();
    while let Some(mut s) = reader.next_spectrum()? {
        normalize(&mut s)?;
        let spectrum_peaks = validation::spectrum(&s)?;
        ensure!(
            options.max_peaks_per_spectrum == 0 || spectrum_peaks <= options.max_peaks_per_spectrum,
            "Spectrum exceeds max-peaks-per-spectrum limit"
        );
        peaks += spectrum_peaks;
        ensure!(ids.insert(s.id().to_owned()), "Duplicate spectrum ID");
        refs.extend(
            s.description
                .precursor
                .iter()
                .filter_map(|p| p.precursor_id.clone()),
        );
        refs.extend(
            s.description
                .acquisition
                .scans
                .iter()
                .filter_map(|s| s.spectrum_reference.as_ref().map(|v| v.to_string())),
        );
        count += 1;
    }
    ensure!(
        reader
            .inspection
            .expected_spectra
            .is_none_or(|expected| expected == count),
        "Input spectrum count mismatch"
    );
    for reference in refs {
        ensure!(
            ids.contains(&reference),
            "Dangling internal spectrum reference: {reference}"
        );
    }
    let mut chromatograms = 0usize;
    if let crate::readers::Source::Mzml { reader, .. } = &mut reader.source {
        chromatograms = reader.chromatogram_index.len();
        for index in 0..chromatograms {
            let chrom = reader
                .get_chromatogram_by_index(index)
                .context("Cannot decode chromatogram")?;
            validation::chromatogram(&chrom)?;
        }
    }
    Ok(
        serde_json::json!({"schema_version":1,"status":"valid","spectra":count,"peaks":peaks,"chromatograms":chromatograms,"checks":{"xml_structure":"when_mzml","binary_integrity":true,"semantic_metadata":true,"internal_references":true,"xsd_schema":false,"full_psi_semantics":false},"reader":reader.inspection.reader,"warnings":reader.inspection.warnings}),
    )
}
