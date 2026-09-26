//! File-specific conversion planning with explicit inspection coverage.
use crate::{Format, Options, readers::Reader, validation};
use anyhow::Result;
use mzdata::{params::ParamDescribed, prelude::*};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

pub fn input_kind(path: &Path) -> &'static str {
    if path.is_dir() {
        if path.join("analysis.tdf").is_file() {
            "bruker_tdf"
        } else if path.join("AcqData/MSScan.bin").is_file() {
            "agilent_masshunter"
        } else if path.join("_HEADER.TXT").is_file() || path.join("_FUNCTNS.INF").is_file() {
            "waters_masslynx"
        } else {
            "unknown_directory"
        }
    } else {
        let name = path.to_string_lossy().to_ascii_lowercase();
        let name = name.strip_suffix(".gz").unwrap_or(&name);
        if name.ends_with(".mzml") {
            "mzml"
        } else if name.ends_with(".mgf") {
            "mgf"
        } else if name.ends_with(".ms2") {
            "ms2"
        } else if name.ends_with(".ms1") {
            "ms1"
        } else if name.ends_with(".raw") {
            "thermo_raw"
        } else {
            "unknown"
        }
    }
}

fn acquisition_mode(path: &Path, kind: &str) -> &'static str {
    if kind != "bruker_tdf" {
        return "unknown";
    }
    let modes = (|| -> rusqlite::Result<Vec<i64>> {
        let db = rusqlite::Connection::open_with_flags(
            path.join("analysis.tdf"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let mut query = db.prepare("SELECT DISTINCT MsMsType FROM Frames ORDER BY MsMsType")?;
        query.query_map([], |row| row.get(0))?.collect()
    })();
    match modes {
        Ok(values) if values.contains(&9) && values.iter().all(|n| matches!(n, 0 | 9)) => {
            "dia_pasef"
        }
        Ok(values) if values.contains(&8) && values.iter().all(|n| matches!(n, 0 | 8)) => {
            "dda_pasef"
        }
        _ => "unknown",
    }
}

fn issue(code: &str, message: impl Into<String>, action: &str) -> Value {
    json!({"code":code,"message":message.into(),"suggested_action":action})
}
fn add_unique(items: &mut Vec<Value>, value: Value) {
    if !items.iter().any(|item| item["code"] == value["code"]) {
        items.push(value);
    }
}

/// A sampled result is never a guarantee that unobserved spectra are convertible.
pub fn plan(path: &Path, options: &Options, full: bool) -> Result<Value> {
    options.validate()?;
    anyhow::ensure!(
        path.is_file() || path.is_dir(),
        "Input must be a regular file or acquisition directory"
    );
    let kind = input_kind(path);
    let acquisition = acquisition_mode(path, kind);
    let mut blockers = Vec::new();
    let mut losses = Vec::new();
    let mut recommendations = Vec::new();
    let experimental = matches!(
        kind,
        "bruker_tdf" | "waters_masslynx" | "agilent_masshunter"
    ) || options
        .filters
        .iter()
        .any(crate::filters::Filter::requires_experimental);
    let qualification = json!({
        "status":if experimental {"experimental"} else {"limited_fixture_coverage"},
        "file_identity_qualified":false,
        "meaning":"Successful inspection does not qualify this file against an independent reference"
    });
    if options.format != Format::Mzml {
        losses.push(issue("REDUCED_TEXT_METADATA", "Text output omits chromatograms, instrument configuration, activation, isolation windows, mobility and most arbitrary annotations", "Use mzML when these fields must be retained"));
        losses.push(issue(
            "MS_LEVEL_SELECTION",
            if options.format == Format::Ms1 {
                "Only MS1 spectra are written"
            } else {
                "Only MS2 spectra are written"
            },
            "Use mzML to retain other MS levels",
        ));
    }
    if kind == "agilent_masshunter" {
        losses.push(issue("INCOMPLETE_TRANSITION_CALIBRATION", "Agilent MRM export preserves stored peaks, retention times, polarity, collision energy, nominal transition targets and transition chromatograms. Numeric isolation widths, calibrated product targets and non-MS chromatograms are not decoded", "Use a vendor-backed converter when complete transition metadata is required"));
    }
    if options.mobility_collapse {
        losses.push(issue(
            "MOBILITY_COLLAPSE",
            "Precursor-associated MS2 output collapses per-ion mobility and omits MS1 frames",
            "Use experimental --bruker-frames with mzML for frame ions",
        ));
    }
    if options.mz_precision == Some(32) || options.intensity_precision == Some(32) {
        losses.push(issue(
            "PRECISION_REDUCTION",
            "Requested 32-bit arrays may round values. Out-of-range values fail conversion",
            "Keep default precision when exact decoded values are required",
        ));
    }
    if !options.filters.is_empty() {
        losses.push(issue("PROCESSING_REQUESTED", "Ordered filters can select spectra or change peak arrays. Conversion records the recipe and may regenerate chromatograms", "Review the ordered filter recipe before conversion"));
    }
    let mut reader = match Reader::open(path, options) {
        Ok(reader) => reader,
        Err(error) => {
            let message = format!("{error:#}");
            let action = if kind == "bruker_tdf" && !options.allow_experimental {
                "Opt into experimental frame export with --allow-experimental --bruker-frames, or choose a qualified external converter"
            } else if kind == "waters_masslynx" {
                "Use a qualified external converter. Available Waters encodings failed independent qualification"
            } else {
                "Check the input bundle, supported acquisition modes and reported reader error"
            };
            blockers.push(issue("READER_PREFLIGHT_FAILED", message, action));
            return Ok(
                json!({"schema_version":1,"input":path,"input_kind":kind,"acquisition_mode":acquisition,"status":"blocked","can_attempt_conversion":false,"requested_output":options.format,"qualification":qualification,"inspection":{"complete":false,"spectra_examined":0},"losses":losses,"blockers":blockers}),
            );
        }
    };
    let acquisition = if kind == "agilent_masshunter" {
        "mrm"
    } else {
        acquisition
    };
    if let Err(error) = crate::policy::check_reader(&reader, options) {
        blockers.push(issue(
            "LOSS_POLICY_VIOLATION",
            format!("{error:#}"),
            "Choose a qualified reader or explicitly revise the loss policy",
        ));
    }
    let instrument_models: Vec<_> = reader
        .metadata
        .file_description()
        .contents
        .iter()
        .filter(|p| p.name.to_ascii_lowercase().contains("instrument"))
        .map(|p| json!({"name":p.name,"value":p.value.to_string()}))
        .collect();
    let warnings = reader.inspection.warnings.clone();
    let backend = reader.inspection.reader.clone();
    let expected = reader.inspection.expected_spectra;
    let mut levels = BTreeMap::<u8, usize>::new();
    let mut representations = BTreeMap::<String, usize>::new();
    let mut count = 0usize;
    let mut selected = 0usize;
    let mut peaks = 0usize;
    let mut missing_rt = 0usize;
    let mut complete = false;
    let mut identities = std::collections::HashSet::new();
    let mut references = Vec::new();
    while full || count < 32 {
        let mut spectrum = match reader.next_spectrum() {
            Ok(Some(s)) => s,
            Ok(None) => {
                complete = true;
                break;
            }
            Err(error) => {
                blockers.push(issue(
                    "SPECTRUM_DECODE_FAILED",
                    format!("{error:#}"),
                    "Do not publish a partial conversion. Inspect or replace this acquisition",
                ));
                break;
            }
        };
        count += 1;
        if !identities.insert(spectrum.id().to_owned()) {
            add_unique(
                &mut blockers,
                issue(
                    "DUPLICATE_NATIVE_ID",
                    format!("Repeated native spectrum identity: {}", spectrum.id()),
                    "Resolve duplicate source identities before conversion",
                ),
            );
        }
        references.extend(
            spectrum
                .description
                .precursor
                .iter()
                .filter_map(|p| p.precursor_id.clone()),
        );
        references.extend(
            spectrum
                .description
                .acquisition
                .scans
                .iter()
                .filter_map(|s| s.spectrum_reference.as_ref().map(|v| v.to_string())),
        );
        if let Err(error) = crate::convert::normalize(&mut spectrum) {
            blockers.push(issue(
                "INVALID_SPECTRUM",
                format!("{error:#}"),
                "Resolve invalid source values before conversion",
            ));
            break;
        }
        let points = match validation::spectrum(&spectrum) {
            Ok(n) => n,
            Err(error) => {
                blockers.push(issue(
                    "INVALID_SPECTRUM",
                    format!("{}: {error:#}", spectrum.id()),
                    "Resolve invalid source values before conversion",
                ));
                break;
            }
        };
        peaks += points;
        *levels.entry(spectrum.ms_level()).or_default() += 1;
        *representations
            .entry(format!("{:?}", spectrum.signal_continuity()).to_lowercase())
            .or_default() += 1;
        if options.max_peaks_per_spectrum > 0 && points > options.max_peaks_per_spectrum {
            add_unique(
                &mut blockers,
                issue(
                    "PEAK_BUDGET_EXCEEDED",
                    "An observed spectrum exceeds the configured peak budget",
                    "Increase the explicit resource budget only if appropriate",
                ),
            );
        }
        if !validation::has_retention_time(&spectrum) {
            missing_rt += 1;
            if options.require_retention_time {
                add_unique(
                    &mut blockers,
                    issue(
                        "REQUIRED_RETENTION_TIME_ABSENT",
                        "An observed spectrum lacks measured retention time",
                        "Use a source with retention times or remove the preservation requirement explicitly",
                    ),
                );
            }
        }
        let mobility = spectrum.description.acquisition.scans.iter().any(|scan| {
            scan.params()
                .iter()
                .any(|p| matches!(p.accession, Some(1002476 | 1002815 | 1001581 | 1003371)))
        }) || spectrum
            .raw_arrays()
            .is_some_and(|arrays| arrays.iter().any(|(kind, _)| kind.is_ion_mobility()));
        if options.require_mobility && !mobility {
            add_unique(
                &mut blockers,
                issue(
                    "REQUIRED_MOBILITY_ABSENT",
                    "An observed spectrum lacks an ion mobility annotation or array",
                    "Review the input representation and mobility requirement",
                ),
            );
        }
        let mut keep = true;
        for filter in &options.filters {
            match filter.apply(&mut spectrum) {
                Ok(true) => {}
                Ok(false) => {
                    keep = false;
                    break;
                }
                Err(error) => {
                    add_unique(
                        &mut blockers,
                        issue(
                            "FILTER_INCOMPATIBLE",
                            format!("{error:#}"),
                            "Adjust the filter to the source representation",
                        ),
                    );
                    keep = false;
                    break;
                }
            }
        }
        keep &= match options.format {
            Format::Mzml => true,
            Format::Ms1 => spectrum.ms_level() == 1,
            _ => spectrum.ms_level() == 2,
        };
        if !keep {
            continue;
        }
        selected += 1;
        if let Err(error) = crate::policy::check_spectrum(&spectrum, options) {
            add_unique(
                &mut blockers,
                issue(
                    "LOSS_POLICY_VIOLATION",
                    format!("{error:#}"),
                    "Use input with the required metadata or explicitly revise the loss policy",
                ),
            );
        }
        if options.format != Format::Mzml {
            if let Err(error) = crate::writers::validate_text_spectrum(options.format, &spectrum) {
                add_unique(
                    &mut blockers,
                    issue(
                        "TEXT_REPRESENTATION_INCOMPATIBLE",
                        format!("{error:#}"),
                        "Retain mzML or explicitly choose compatible centroid and precursor policies",
                    ),
                );
            }
        } else if let Err(error) = crate::writers::apply_precision(&mut spectrum, options) {
            add_unique(
                &mut blockers,
                issue(
                    "PRECISION_INCOMPATIBLE",
                    format!("{error:#}"),
                    "Retain 64-bit arrays for values outside the 32-bit range",
                ),
            );
        }
    }
    if complete {
        if expected.is_some_and(|expected| expected != count) {
            add_unique(
                &mut blockers,
                issue(
                    "SOURCE_COUNT_MISMATCH",
                    "Decoded spectrum count differs from the source inventory",
                    "Inspect the source for incomplete or inconsistent metadata",
                ),
            );
        }
        for reference in references {
            if !identities.contains(&reference) {
                add_unique(
                    &mut blockers,
                    issue(
                        "DANGLING_REFERENCE",
                        format!("Missing source spectrum reference: {reference}"),
                        "Use a complete acquisition with resolvable source identities",
                    ),
                );
            }
        }
    }
    let mut chromatograms_examined = 0;
    let mut chromatograms_expected = 0;
    let mut chromatograms_complete = true;
    if options.format == Format::Mzml
        && options.filters.is_empty()
        && let crate::readers::Source::Mzml { reader, .. } = &mut reader.source
    {
        chromatograms_expected = reader.chromatogram_index.len();
        chromatograms_complete = chromatograms_expected == 0;
        if full {
            for index in 0..chromatograms_expected {
                let result = reader
                    .get_chromatogram_by_index(index)
                    .ok_or_else(|| anyhow::anyhow!("Cannot decode source chromatogram"))
                    .and_then(|chrom| validation::chromatogram(&chrom));
                chromatograms_examined += 1;
                if let Err(error) = result {
                    add_unique(
                        &mut blockers,
                        issue(
                            "INVALID_CHROMATOGRAM",
                            format!("{error:#}"),
                            "Resolve invalid source chromatograms before copying them to mzML",
                        ),
                    );
                    break;
                }
            }
            chromatograms_complete = chromatograms_examined == chromatograms_expected;
        }
    }
    if options.format == Format::Mzml
        && options.filters.is_empty()
        && let crate::readers::Source::Agilent(reader) = &mut reader.source
    {
        if full {
            match reader.chromatograms() {
                Ok(chromatograms) => {
                    chromatograms_expected = chromatograms.len();
                    for chrom in &chromatograms {
                        chromatograms_examined += 1;
                        if let Err(error) = validation::chromatogram(chrom) {
                            add_unique(
                                &mut blockers,
                                issue(
                                    "INVALID_CHROMATOGRAM",
                                    format!("{error:#}"),
                                    "Repair invalid transition traces before conversion",
                                ),
                            );
                        }
                    }
                    chromatograms_complete = true;
                }
                Err(error) => {
                    chromatograms_complete = false;
                    add_unique(
                        &mut blockers,
                        issue(
                            "INVALID_CHROMATOGRAM",
                            format!("{error:#}"),
                            "Repair invalid source transition records",
                        ),
                    );
                }
            }
        } else {
            chromatograms_complete = false;
        }
    }
    if complete && selected == 0 {
        add_unique(
            &mut blockers,
            issue(
                "NO_SPECTRA_SELECTED",
                "No spectra satisfy this output and filter recipe",
                "Change the output format or selection filters",
            ),
        );
    }
    if missing_rt > 0 {
        recommendations.push(issue(
            "MISSING_RETENTION_TIME",
            format!("{missing_rt} examined spectra have no retention time"),
            "Keep absence explicit. Do not infer a zero retention time",
        ));
    }
    if !complete {
        recommendations.push(issue(
            "PARTIAL_INSPECTION",
            "Only a prefix of the acquisition was examined",
            "Use --preflight-full for all spectra. Conversion still performs final validation",
        ));
    }
    Ok(json!({
        "schema_version":1,"input":path,"input_kind":kind,"acquisition_mode":acquisition,"status":if blockers.is_empty(){"ready_with_caveats"}else{"blocked"},
        "can_attempt_conversion":blockers.is_empty(),"reader":backend,"instrument_metadata":instrument_models,
        "requested_output":options.format,"qualification":qualification,
        "inspection":{"complete":complete,"mode":if full{"full"}else{"up_to_32_spectra"},"spectra_expected":expected,"chromatograms_expected":chromatograms_expected,"chromatograms_examined":chromatograms_examined,"chromatograms_complete":chromatograms_complete,"spectra_examined":count,"peaks_examined":peaks,"selected_spectra_examined":selected,"ms_levels":levels,"representations":representations,"missing_retention_times":missing_rt},
        "losses":losses,"warnings":warnings,"blockers":blockers,"recommendations":recommendations,
        "conversion_guaranteed":false,"reference_comparison_performed":false
    }))
}
