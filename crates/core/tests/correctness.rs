use msconvert_rs_core::{
    Format, Options,
    convert::{convert, convert_with_progress, validate_file},
    filters::Filter,
    readers::Reader,
};
use mzdata::prelude::*;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

fn options() -> Options {
    Options {
        indexed: false,
        ..Options::default()
    }
}
fn run(
    input: &Path,
    output: &Path,
    options: &Options,
) -> anyhow::Result<msconvert_rs_core::Report> {
    convert(input, output, options, &AtomicBool::new(false))
}
fn fixture(text: &str) -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("source.mgf");
    fs::write(&input, text).unwrap();
    (temp, input)
}
fn seed() -> (tempfile::TempDir, PathBuf) {
    let (temp, input) = fixture(
        "BEGIN IONS\nTITLE=scan=1\nPEPMASS=500\nRTINSECONDS=60\n100 20\n200 40\nEND IONS\nBEGIN IONS\nTITLE=scan=2\nPEPMASS=600\nRTINSECONDS=120\n150 30\n250 50\nEND IONS\n",
    );
    let output = temp.path().join("seed.mzML");
    run(&input, &output, &options()).unwrap();
    (temp, output)
}
fn cv(accession: &str, name: &str, value: &str, unit: &str) -> String {
    format!(
        "<cvParam cvRef=\"MS\" accession=\"{accession}\" name=\"{name}\" value=\"{value}\" {unit}/>"
    )
}
fn edit(temp: &tempfile::TempDir, source: &Path, f: impl FnOnce(String) -> String) -> PathBuf {
    let path = temp.path().join("edited.mzML");
    fs::write(&path, f(fs::read_to_string(source).unwrap())).unwrap();
    path
}
fn remove_cv(mut xml: String, accession: &str) -> String {
    while let Some(start) = xml.find(&format!("accession=\"{accession}\"")) {
        let begin = xml[..start].rfind('<').unwrap();
        let end = start + xml[start..].find('>').unwrap() + 1;
        xml.replace_range(begin..end, "");
    }
    xml
}
#[test]
fn unknown_polarity_and_representation_are_not_invented() {
    let (temp, source) = seed();
    let xml = fs::read_to_string(&source).unwrap();
    assert!(!xml.contains("accession=\"MS:1000130\""));
    let input = edit(&temp, &source, |xml| remove_cv(xml, "MS:1000127"));
    let output = temp.path().join("roundtrip.mzML");
    run(&input, &output, &options()).unwrap();
    assert!(
        !fs::read_to_string(output)
            .unwrap()
            .contains("accession=\"MS:1000127\"")
    );
}
#[test]
fn signed_mgf_charge_maps_to_polarity() {
    for (charge, accession) in [("2-", "MS:1000129"), ("2+", "MS:1000130")] {
        let (temp, input) = fixture(&format!(
            "BEGIN IONS\nTITLE=s\nPEPMASS=500\nCHARGE={charge}\n100 20\nEND IONS\n"
        ));
        let output = temp.path().join("signed.mzML");
        run(&input, &output, &options()).unwrap();
        assert!(
            fs::read_to_string(output)
                .unwrap()
                .contains(&format!("accession=\"{accession}\""))
        );
    }
}
#[test]
fn injection_time_preserves_units_and_explicit_zero() {
    for (value, unit, expected) in [
        ("0.025", "UO:0000010", 25.0),
        ("25", "UO:0000028", 25.0),
        ("0", "UO:0000028", 0.0),
    ] {
        let (temp, source) = seed();
        let term = cv(
            "MS:1000927",
            "ion injection time",
            value,
            &format!("unitCvRef=\"UO\" unitAccession=\"{unit}\" unitName=\"time\""),
        );
        let input = edit(&temp, &source, |xml| {
            xml.replace("</scan>", &(term.clone() + "</scan>"))
        });
        let output = temp.path().join("roundtrip.mzML");
        run(&input, &output, &options()).unwrap();
        let mut reader = Reader::open(&output, &options()).unwrap();
        let spectrum = reader.next_spectrum().unwrap().unwrap();
        assert_eq!(
            spectrum.description.acquisition.scans[0].injection_time,
            expected
        );
        let xml = fs::read_to_string(output).unwrap();
        assert_eq!(xml.matches("accession=\"MS:1000927\"").count(), 2);
        assert!(xml.contains(&format!("unitAccession=\"{unit}\"")));
    }
}
#[test]
fn absent_injection_time_is_omitted_and_unknown_units_fail() {
    let (temp, source) = seed();
    assert!(
        !fs::read_to_string(&source)
            .unwrap()
            .contains("accession=\"MS:1000927\"")
    );
    let term = cv(
        "MS:1000927",
        "ion injection time",
        "1",
        "unitCvRef=\"UO\" unitAccession=\"UO:0000221\" unitName=\"dalton\"",
    );
    let input = edit(&temp, &source, |xml| {
        xml.replace("</scan>", &(term + "</scan>"))
    });
    assert!(validate_file(&input, &options()).is_err());
    let output = temp.path().join("invalid.mzML");
    assert!(run(&input, &output, &options()).is_err());
    assert!(!output.exists());
}
#[test]
fn activation_presence_zero_type_and_units_survive() {
    for (accession, name, value, unit) in [
        ("MS:1000045", "collision energy", "0", "UO:0000266"),
        ("MS:1000045", "collision energy", "25", "UO:0000266"),
        (
            "MS:1000138",
            "normalized collision energy",
            "0",
            "UO:0000187",
        ),
    ] {
        let (temp, source) = seed();
        let term = cv(
            accession,
            name,
            value,
            &format!("unitCvRef=\"UO\" unitAccession=\"{unit}\" unitName=\"energy\""),
        );
        let input = edit(&temp, &source, |xml| {
            xml.replace("</activation>", &(term + "</activation>"))
        });
        let output = temp.path().join("energy.mzML");
        run(&input, &output, &options()).unwrap();
        let xml = fs::read_to_string(output).unwrap();
        assert_eq!(
            xml.matches(&format!("accession=\"{accession}\"")).count(),
            2
        );
        assert!(xml.contains(&format!("unitAccession=\"{unit}\"")));
    }
}
#[test]
fn malformed_chromatograms_and_declared_lengths_fail_validation() {
    let (temp, source) = seed();
    for corruption in [0, 1] {
        let input = edit(&temp, &source, |mut xml| {
            let start = xml.find("<chromatogram ").unwrap();
            if corruption == 0 {
                let binary = start + xml[start..].find("<binary>").unwrap() + 8;
                xml.replace_range(binary..binary + 1, "!");
            } else {
                let count = start + xml[start..].find("defaultArrayLength=\"2\"").unwrap();
                xml.replace_range(
                    count..count + "defaultArrayLength=\"2\"".len(),
                    "defaultArrayLength=\"3\"",
                );
            }
            xml
        });
        assert!(validate_file(&input, &options()).is_err());
        assert!(run(&input, &temp.path().join("bad.mzML"), &options()).is_err());
    }
}
#[test]
fn nonfinite_precursor_and_invalid_energy_are_rejected() {
    let (temp, source) = seed();
    let input = edit(&temp, &source, |xml| {
        xml.replace(
            "name=\"selected ion m/z\" value=\"500\"",
            "name=\"selected ion m/z\" value=\"NaN\"",
        )
    });
    assert!(validate_file(&input, &options()).is_err());
    let term = cv(
        "MS:1000045",
        "collision energy",
        "NaN",
        "unitCvRef=\"UO\" unitAccession=\"UO:0000266\" unitName=\"electronvolt\"",
    );
    let input = edit(&temp, &source, |xml| {
        xml.replace("</activation>", &(term + "</activation>"))
    });
    assert!(validate_file(&input, &options()).is_err());
}
#[test]
fn filtered_scan_reference_becomes_provenance_and_dangling_source_fails() {
    let (temp, source) = seed();
    let input = edit(&temp, &source, |mut xml| {
        let second = xml.find("id=\"scan=2\"").unwrap();
        let scan = second + xml[second..].find("<scan ").unwrap() + 5;
        xml.insert_str(scan, " spectrumRef=\"scan=1\"");
        xml
    });
    let opts = Options {
        filters: vec![Filter::parse("scanTime 100 130").unwrap()],
        ..options()
    };
    let output = temp.path().join("filtered.mzML");
    run(&input, &output, &opts).unwrap();
    let xml = fs::read_to_string(output).unwrap();
    assert!(!xml.contains("spectrumRef=\"scan=1\""));
    assert!(xml.contains("source scan spectrum omitted from output"));
    let input = edit(&temp, &source, |xml| {
        xml.replacen("<scan ", "<scan spectrumRef=\"missing\" ", 1)
    });
    assert!(validate_file(&input, &options()).is_err());
}
#[test]
fn missing_retention_time_is_distinct_from_measured_zero() {
    let (temp, input) = fixture("BEGIN IONS\nTITLE=unknown\nPEPMASS=500\n100 20\nEND IONS\n");
    let output = temp.path().join("no-time.mgf");
    let opts = Options {
        format: Format::Mgf,
        ..options()
    };
    let report = run(&input, &output, &opts).unwrap();
    assert!(!fs::read_to_string(output).unwrap().contains("RTINSECONDS"));
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w.contains("no retention time"))
    );
    let opts = Options {
        filters: vec![Filter::parse("scanTime 0 1").unwrap()],
        ..opts
    };
    assert!(run(&input, &temp.path().join("selected.mgf"), &opts).is_err());
    let opts = Options {
        require_retention_time: true,
        ..options()
    };
    assert!(run(&input, &temp.path().join("required.mzML"), &opts).is_err());
}
#[test]
fn f64_summary_chromatograms_preserve_large_finite_intensities() {
    let (temp, input) = fixture(
        "BEGIN IONS\nTITLE=large\nPEPMASS=500\nRTINSECONDS=1\n100 1e40\n200 1e40\nEND IONS\n",
    );
    let output = temp.path().join("large.mzML");
    run(&input, &output, &options()).unwrap();
    let mut reader = Reader::open(&output, &options()).unwrap();
    if let msconvert_rs_core::readers::Source::Mzml { reader, .. } = &mut reader.source {
        let tic = reader.get_chromatogram_by_index(0).unwrap();
        let values = tic
            .arrays
            .get(&mzdata::spectrum::ArrayType::IntensityArray)
            .unwrap()
            .to_f64()
            .unwrap();
        assert_eq!(values.as_ref(), &[2e40]);
        let bpc = reader.get_chromatogram_by_index(1).unwrap();
        assert_eq!(
            bpc.arrays
                .get(&mzdata::spectrum::ArrayType::IntensityArray)
                .unwrap()
                .to_f64()
                .unwrap()
                .as_ref(),
            &[1e40]
        );
    } else {
        panic!("Expected mzML")
    }
    assert!(validate_file(&output, &options()).is_ok());
    let opts = Options {
        intensity_precision: Some(32),
        ..options()
    };
    let invalid = temp.path().join("overflow.mzML");
    assert!(run(&input, &invalid, &opts).is_err());
    assert!(!invalid.exists());
}
#[test]
fn bounded_peak_count_precision_and_progress_are_explicit() {
    let (temp, input) = fixture(
        "BEGIN IONS\nTITLE=peaks\nPEPMASS=500\nRTINSECONDS=0\n100.123456789 20.123456789\n200 40\nEND IONS\n",
    );
    let opts = Options {
        max_peaks_per_spectrum: 1,
        ..options()
    };
    assert!(run(&input, &temp.path().join("limited.mzML"), &opts).is_err());
    let opts = Options {
        mz_precision: Some(32),
        intensity_precision: Some(64),
        require_retention_time: true,
        ..options()
    };
    let output = temp.path().join("precision.mzML");
    let mut progress = Vec::new();
    convert_with_progress(
        &input,
        &output,
        &opts,
        &AtomicBool::new(false),
        &mut |event| progress.push(event),
    )
    .unwrap();
    let stages: Vec<_> = progress
        .iter()
        .map(|v| v["stage"].as_str().unwrap())
        .collect();
    assert_eq!(stages, ["hashing", "validating", "writing", "verifying"]);
    let mut reader = Reader::open(&output, &options()).unwrap();
    let spectrum = reader.next_spectrum().unwrap().unwrap();
    assert_eq!(
        spectrum.raw_arrays().unwrap().mzs().unwrap()[0],
        f64::from(100.123456789_f64 as f32)
    );
}

#[test]
fn mzml_parameter_order_and_empty_optional_lists_match_schema() {
    use mzdata::{
        meta::FileMetadataConfig,
        params::{ControlledVocabulary, Param},
    };
    let (temp, input) =
        fixture("BEGIN IONS\nTITLE=fragment\nPEPMASS=500\nRTINSECONDS=1\n100 20\nEND IONS\n");
    let mut reader = Reader::open(&input, &options()).unwrap();
    let mut spectrum = reader.next_spectrum().unwrap().unwrap();
    spectrum.description.precursor.clear();
    spectrum
        .description
        .params
        .push(Param::new_key_value("profile sample policy", "stored"));
    spectrum
        .description
        .params
        .push(ControlledVocabulary::MS.param_val("MS:1000285", "total ion current", 20.0));
    let output = temp.path().join("schema.mzML");
    let mut writer = msconvert_rs_core::writers::Writer::new(
        fs::File::create(&output).unwrap(),
        &input,
        &FileMetadataConfig::default(),
        1,
        &options(),
    )
    .unwrap();
    writer.write(&spectrum).unwrap();
    writer.close().unwrap();
    let xml = fs::read_to_string(output).unwrap();
    assert!(!xml.contains("<precursorList"));
    let tic = xml.find("accession=\"MS:1000285\"").unwrap();
    let user = xml.find("name=\"profile sample policy\"").unwrap();
    assert!(tic < user);
}
