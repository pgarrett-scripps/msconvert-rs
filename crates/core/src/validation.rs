use crate::Spectrum;
use anyhow::{Context, Result, ensure};
use base64::Engine;
use mzdata::prelude::*;
use quick_xml::{Reader, events::Event};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
};

pub fn spectrum(s: &Spectrum) -> Result<usize> {
    ensure!(!s.id().is_empty(), "Spectrum has no native ID");
    ensure!(s.ms_level() > 0, "Unknown MS level for {}", s.id());
    for scan in &s.description.acquisition.scans {
        if !scan
            .params()
            .iter()
            .any(|p| p.name == "msconvert-rs retention time absent")
        {
            ensure!(
                scan.start_time.is_finite() && scan.start_time >= 0.0,
                "Invalid retention time or unsupported time unit"
            );
        }
        ensure!(
            scan.injection_time.is_finite() && scan.injection_time >= 0.0,
            "Invalid injection time or unsupported time unit"
        );
        for param in scan.params() {
            if matches!(param.accession, Some(1002476 | 1002815 | 1001581 | 1003371)) {
                ensure!(param.to_f64()?.is_finite(), "Invalid ion mobility metadata");
            }
        }
        for window in &scan.scan_windows {
            ensure!(
                window.lower_bound.is_finite()
                    && window.upper_bound.is_finite()
                    && window.lower_bound >= 0.0
                    && window.lower_bound <= window.upper_bound,
                "Invalid scan window"
            );
        }
    }
    for precursor in &s.description.precursor {
        for ion in &precursor.ions {
            ensure!(
                ion.mz.is_finite() && ion.mz > 0.0 && ion.intensity.is_finite(),
                "Invalid selected precursor ion"
            );
            ensure!(ion.charge != Some(0), "Invalid zero precursor charge");
        }
        let window = &precursor.isolation_window;
        if !matches!(
            window.flags,
            mzdata::spectrum::IsolationWindowState::Unknown
        ) {
            ensure!(
                window.target.is_finite()
                    && window.lower_bound.is_finite()
                    && window.upper_bound.is_finite()
                    && window.target >= 0.0
                    && window.lower_bound >= 0.0
                    && window.lower_bound <= window.upper_bound,
                "Invalid isolation window"
            );
        }
        ensure!(
            precursor.activation.energy.is_finite() && precursor.activation.energy >= 0.0,
            "Invalid activation energy"
        );
        for param in precursor.activation.params() {
            if matches!(
                param.accession,
                Some(1000045 | 1000138 | 1000139 | 1002680 | 1002679)
            ) {
                let value = param.to_f64().context("Invalid activation energy")?;
                ensure!(
                    value.is_finite() && value >= 0.0,
                    "Invalid activation energy"
                );
            }
        }
    }
    let arrays = s.raw_arrays().context("Missing spectrum arrays")?;
    let mz = arrays.mzs()?;
    let y = arrays
        .get(&mzdata::spectrum::ArrayType::IntensityArray)
        .context("Missing intensities")?
        .to_f64()?;
    ensure!(
        mz.len() == y.len(),
        "Peak array lengths differ for {}",
        s.id()
    );
    ensure!(
        mz.iter().all(|v| v.is_finite() && *v >= 0.0),
        "Invalid m/z values"
    );
    ensure!(y.iter().all(|v| v.is_finite()), "Invalid intensity values");
    for array in arrays.iter().map(|(_, array)| array) {
        if matches!(
            array.dtype,
            mzdata::spectrum::BinaryDataArrayType::Float32
                | mzdata::spectrum::BinaryDataArrayType::Float64
        ) {
            ensure!(
                array.to_f64()?.iter().all(|v| v.is_finite()),
                "Nonfinite spectrum auxiliary array"
            );
        }
    }
    Ok(mz.len())
}
pub struct XmlStructure {
    pub spectra: usize,
    pub chromatograms: Vec<(String, u64)>,
}
pub fn xml_structure(file: &mut File) -> Result<usize> {
    Ok(xml_inventory(file)?.spectra)
}
pub fn xml_inventory(file: &mut File) -> Result<XmlStructure> {
    file.seek(SeekFrom::Start(0))?;
    let mut xml = Reader::from_reader(BufReader::new(file));
    xml.config_mut().expand_empty_elements = true;
    let mut buf = Vec::new();
    let mut depth = 0usize;
    let mut count = 0usize;
    let mut declared = None;
    let mut root = false;
    let mut chromatograms = Vec::new();
    let mut declared_chromatograms = None;
    let mut ids = std::collections::HashSet::new();
    let mut references = Vec::new();
    let mut entry_len = None;
    let mut binary: Option<BinaryCheck> = None;
    let mut in_binary = false;
    let mut binary_list = None;
    let mut list_arrays = 0usize;

    loop {
        let offset = xml.buffer_position();
        match xml
            .read_event_into(&mut buf)
            .context("Malformed mzML XML")?
        {
            Event::Start(e) => {
                if depth == 0 {
                    ensure!(!root, "Multiple XML roots");
                    ensure!(
                        matches!(e.local_name().as_ref(), b"mzML" | b"indexedmzML"),
                        "Not an mzML document"
                    );
                    root = true;
                }
                depth += 1;
                let local = e.local_name();
                let local = local.as_ref();
                if matches!(local, b"scan" | b"precursor") {
                    ensure!(
                        e.try_get_attribute("sourceFileRef")?.is_none()
                            && e.try_get_attribute("externalSpectrumID")?.is_none(),
                        "External scoped spectrum references are not supported without loss"
                    );
                    if let Some(reference) = e.try_get_attribute("spectrumRef")? {
                        references.push(
                            reference
                                .decoded_and_normalized_value(
                                    quick_xml::XmlVersion::Implicit1_0,
                                    xml.decoder(),
                                )?
                                .into_owned(),
                        );
                    }
                }
                if matches!(local, b"spectrum" | b"chromatogram") {
                    entry_len = Some(
                        attribute_usize(&e, "defaultArrayLength")?
                            .context("Missing defaultArrayLength")?,
                    );
                    if local == b"spectrum" {
                        let id = e
                            .try_get_attribute("id")?
                            .context("Spectrum without ID")?
                            .decoded_and_normalized_value(
                                quick_xml::XmlVersion::Implicit1_0,
                                xml.decoder(),
                            )?
                            .into_owned();
                        ensure!(
                            !id.is_empty() && ids.insert(id),
                            "Duplicate or empty spectrum ID"
                        );
                    }
                }
                if local == b"binaryDataArrayList" {
                    binary_list =
                        Some(attribute_usize(&e, "count")?.context("Missing binary array count")?);
                    list_arrays = 0;
                }
                if local == b"binaryDataArray" {
                    ensure!(binary.is_none(), "Nested binary array");
                    list_arrays += 1;
                    binary = Some(BinaryCheck {
                        expected: attribute_usize(&e, "arrayLength")?
                            .or(entry_len)
                            .context("Array outside spectrum or chromatogram")?,
                        encoded_len: attribute_usize(&e, "encodedLength")?
                            .context("Missing encodedLength")?,
                        ..Default::default()
                    });
                }
                if local == b"binary" {
                    in_binary = true;
                }
                if local == b"cvParam" {
                    let accession = e
                        .try_get_attribute("accession")?
                        .map(|a| String::from_utf8_lossy(&a.value).into_owned())
                        .unwrap_or_default();
                    if let Some(array) = &mut binary {
                        match accession.as_str() {
                            "MS:1000523" => array.kind = Some((8, true)),
                            "MS:1000521" => array.kind = Some((4, true)),
                            "MS:1000522" => array.kind = Some((8, false)),
                            "MS:1000519" => array.kind = Some((4, false)),
                            "MS:1000574" => array.zlib = Some(true),
                            "MS:1000576" => array.zlib = Some(false),
                            "MS:1002312" | "MS:1002313" | "MS:1002314" | "MS:1002746"
                            | "MS:1002747" | "MS:1002748" => anyhow::bail!(
                                "Numpress arrays are not supported by the integrity validator"
                            ),
                            _ => {}
                        }
                    }
                    if matches!(
                        accession.as_str(),
                        "MS:1000016"
                            | "MS:1000927"
                            | "MS:1000744"
                            | "MS:1000042"
                            | "MS:1000045"
                            | "MS:1000138"
                            | "MS:1000139"
                            | "MS:1002680"
                            | "MS:1002679"
                            | "MS:1000827"
                            | "MS:1000828"
                            | "MS:1000829"
                            | "MS:1000285"
                            | "MS:1000505"
                    ) {
                        let value = e
                            .try_get_attribute("value")?
                            .context("Missing numeric metadata")?;
                        let value: f64 = std::str::from_utf8(&value.value)?
                            .parse()
                            .context("Invalid numeric metadata")?;
                        ensure!(
                            value.is_finite() && value >= 0.0,
                            "Invalid numeric metadata for {accession}"
                        );
                        if matches!(accession.as_str(), "MS:1000016" | "MS:1000927") {
                            let unit = e
                                .try_get_attribute("unitAccession")?
                                .context("Missing time unit")?;
                            ensure!(
                                matches!(
                                    unit.value.as_ref(),
                                    b"UO:0000010" | b"UO:0000031" | b"UO:0000028"
                                ),
                                "Unsupported time unit"
                            );
                        }
                    }
                }

                if e.local_name().as_ref() == b"spectrumList" {
                    for a in e.attributes() {
                        let a = a?;
                        if a.key.as_ref() == b"count" {
                            declared = Some(std::str::from_utf8(&a.value)?.parse::<usize>()?);
                        }
                    }
                }
                if e.local_name().as_ref() == b"spectrum" {
                    count += 1;
                }
                if e.local_name().as_ref() == b"chromatogramList" {
                    for a in e.attributes() {
                        let a = a?;
                        if a.key.as_ref() == b"count" {
                            declared_chromatograms =
                                Some(std::str::from_utf8(&a.value)?.parse::<usize>()?);
                        }
                    }
                }
                if e.local_name().as_ref() == b"chromatogram" {
                    let id = e
                        .try_get_attribute("id")?
                        .context("Chromatogram without ID")?
                        .decoded_and_normalized_value(
                            quick_xml::XmlVersion::Implicit1_0,
                            xml.decoder(),
                        )?
                        .into_owned();
                    ensure!(
                        !chromatograms.iter().any(|(other, _)| other == &id),
                        "Duplicate chromatogram ID"
                    );
                    chromatograms.push((id, offset));
                }
            }
            Event::Text(text) if in_binary => {
                if let Some(array) = &mut binary {
                    array.encoded.extend(
                        text.as_ref()
                            .iter()
                            .copied()
                            .filter(|b| !b.is_ascii_whitespace()),
                    );
                }
            }
            Event::CData(text) if in_binary => {
                if let Some(array) = &mut binary {
                    array.encoded.extend(
                        text.as_ref()
                            .iter()
                            .copied()
                            .filter(|b| !b.is_ascii_whitespace()),
                    );
                }
            }
            Event::End(e) => {
                match e.local_name().as_ref() {
                    b"binary" => in_binary = false,
                    b"binaryDataArray" => {
                        binary.take().context("Missing binary array")?.validate()?
                    }
                    b"binaryDataArrayList" => ensure!(
                        binary_list.take() == Some(list_arrays),
                        "Binary array count mismatch"
                    ),
                    b"spectrum" | b"chromatogram" => entry_len = None,
                    _ => {}
                }
                ensure!(depth > 0, "Unbalanced XML");
                depth -= 1;
            }
            Event::DocType(_) => anyhow::bail!("DTD declarations are not accepted"),
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    ensure!(root && depth == 0, "Truncated mzML document");
    ensure!(
        declared == Some(count),
        "mzML spectrum count mismatch: declared {declared:?}, found {count}"
    );
    ensure!(
        declared_chromatograms.unwrap_or(0) == chromatograms.len(),
        "mzML chromatogram count mismatch"
    );
    for reference in references {
        ensure!(
            ids.contains(&reference),
            "Dangling internal spectrum reference: {reference}"
        );
    }
    Ok(XmlStructure {
        spectra: count,
        chromatograms,
    })
}
fn attribute_usize(e: &quick_xml::events::BytesStart<'_>, name: &str) -> Result<Option<usize>> {
    e.try_get_attribute(name)?
        .map(|a| Ok(std::str::from_utf8(&a.value)?.parse()?))
        .transpose()
}
#[derive(Default)]
struct BinaryCheck {
    expected: usize,
    encoded_len: usize,
    encoded: Vec<u8>,
    kind: Option<(usize, bool)>,
    zlib: Option<bool>,
}
impl BinaryCheck {
    fn validate(self) -> Result<()> {
        ensure!(
            self.encoded.len() == self.encoded_len,
            "Binary encodedLength mismatch"
        );
        let (width, float) = self
            .kind
            .context("Missing or unsupported binary data type")?;
        let expected_bytes = self
            .expected
            .checked_mul(width)
            .context("Array size overflow")?;
        let encoded = base64::engine::general_purpose::STANDARD
            .decode(self.encoded)
            .context("Invalid base64 binary array")?;
        let bytes = if self.zlib.context("Missing binary compression annotation")? {
            let mut decoder =
                flate2::read::ZlibDecoder::new(encoded.as_slice()).take(expected_bytes as u64 + 1);
            let mut bytes = Vec::new();
            decoder
                .read_to_end(&mut bytes)
                .context("Invalid zlib binary array")?;
            bytes
        } else {
            encoded
        };
        ensure!(
            bytes.len() == expected_bytes,
            "Declared binary array length does not match decoded length"
        );
        if float {
            ensure!(
                bytes.chunks_exact(width).all(|chunk| if width == 8 {
                    f64::from_le_bytes(chunk.try_into().unwrap()).is_finite()
                } else {
                    f32::from_le_bytes(chunk.try_into().unwrap()).is_finite()
                }),
                "Nonfinite binary array value"
            );
        }
        Ok(())
    }
}
pub fn has_retention_time(s: &Spectrum) -> bool {
    s.description.acquisition.scans.first().is_some_and(|scan| {
        !scan
            .params()
            .iter()
            .any(|p| p.name == "msconvert-rs retention time absent")
    })
}
pub fn chromatogram(chrom: &mzdata::spectrum::Chromatogram) -> Result<()> {
    use mzdata::spectrum::ArrayType;
    let times = chrom
        .arrays
        .get(&ArrayType::TimeArray)
        .context("Missing chromatogram time array")?
        .to_f64()?;
    let values = chrom
        .arrays
        .get(&ArrayType::IntensityArray)
        .context("Missing chromatogram intensity array")?
        .to_f64()?;
    ensure!(
        times.len() == values.len()
            && times.iter().all(|v| v.is_finite() && *v >= 0.0)
            && values.iter().all(|v| v.is_finite()),
        "Invalid chromatogram arrays"
    );
    Ok(())
}
pub fn mgf_structure(file: &mut File) -> Result<usize> {
    file.seek(SeekFrom::Start(0))?;
    let mut active = false;
    let mut count = 0;
    for line in BufReader::new(file).lines() {
        match line?.trim() {
            "BEGIN IONS" => {
                ensure!(!active, "Nested MGF spectrum");
                active = true;
            }
            "END IONS" => {
                ensure!(active, "Unmatched MGF terminator");
                active = false;
                count += 1;
            }
            _ => {}
        }
    }
    ensure!(!active, "Truncated MGF spectrum");
    ensure!(count > 0, "No MGF spectra found");
    Ok(count)
}

pub fn ms2_structure(source: impl BufRead) -> Result<(usize, usize)> {
    ms2_structure_with_limit(source, 0)
}
pub fn ms2_structure_with_limit(source: impl BufRead, max_peaks: usize) -> Result<(usize, usize)> {
    let mut count = 0usize;
    let mut peaks = 0usize;
    let mut spectrum_peaks = 0usize;
    let mut ids = std::collections::HashSet::new();
    for line in source.lines() {
        let line = line?;
        let fields: Vec<_> = line.split_whitespace().collect();
        if fields.is_empty() || fields[0] == "H" {
            continue;
        }
        match fields[0] {
            "S" => {
                ensure!(fields.len() == 4, "Invalid MS2 spectrum header");
                let first = fields[1].parse::<usize>()?;
                let last = fields[2].parse::<usize>()?;
                let precursor = fields[3].parse::<f64>()?;
                ensure!(
                    first > 0 && first <= last && ids.insert((first, last)),
                    "Invalid or repeated MS2 scan range"
                );
                ensure!(
                    precursor.is_finite() && precursor > 0.0,
                    "Invalid MS2 precursor"
                );
                count += 1;
                spectrum_peaks = 0;
            }
            "I" | "D" => {
                ensure!(count > 0 && fields.len() >= 3, "Invalid MS2 metadata");
                if fields[1] == "RTime" {
                    let rt = fields[2].parse::<f64>()?;
                    ensure!(rt.is_finite() && rt >= 0.0, "Invalid MS2 retention time");
                }
            }
            "Z" => {
                ensure!(count > 0 && fields.len() == 3, "Invalid MS2 charge record");
                let charge = fields[1].parse::<i32>()?;
                let mass = fields[2].parse::<f64>()?;
                ensure!(
                    charge > 0 && mass.is_finite() && mass > 0.0,
                    "Invalid MS2 charge or mass"
                );
            }
            _ => {
                ensure!(count > 0 && fields.len() == 2, "Invalid MS2 peak record");
                let mz = fields[0].parse::<f64>()?;
                let intensity = fields[1].parse::<f64>()?;
                ensure!(
                    mz.is_finite() && mz >= 0.0 && intensity.is_finite(),
                    "Nonfinite or invalid MS2 peak"
                );
                peaks += 1;
                spectrum_peaks += 1;
                ensure!(
                    max_peaks == 0 || spectrum_peaks <= max_peaks,
                    "Spectrum exceeds max-peaks-per-spectrum limit"
                );
            }
        }
    }
    ensure!(count > 0, "No MS2 spectra found");
    Ok((count, peaks))
}
