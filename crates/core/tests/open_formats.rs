use msconvert_rs_core::{Format, Options, Spectrum, convert, readers::Reader};
use mzdata::{
    prelude::*,
    spectrum::{ArrayType, ScanPolarity, SignalContinuity},
};
use std::{fs, sync::atomic::AtomicBool};

fn collect(path: &std::path::Path) -> Vec<Spectrum> {
    let mut reader = Reader::open(path, &Options::default()).unwrap();
    let mut spectra = Vec::new();
    while let Some(s) = reader.next_spectrum().unwrap() {
        spectra.push(s)
    }
    spectra
}
fn run(input: &std::path::Path, output: &std::path::Path, format: Format) {
    convert::convert(
        input,
        output,
        &Options {
            format,
            ..Default::default()
        },
        &AtomicBool::new(false),
    )
    .unwrap();
}
#[test]
fn ms2_roundtrip_retains_charge_hypotheses_native_id_and_f64() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.ms2");
    fs::write(&input, "H\tExtractor\tindependent fixture\nS\t7\t9\t500.2\nI\tNativeID\tcontrollerType=0 controllerNumber=1 scan=7\nI\tRTime\t2.25\nZ\t2\t999.392723533379\nD\tScore\t12.25\nZ\t3\t1498.585447066758\n100.1234567890123\t100000000.12345679\n200.5\t0\n").unwrap();
    let source = collect(&input);
    assert_eq!(source[0].description.precursor[0].ions.len(), 2);
    assert_eq!(source[0].polarity(), ScanPolarity::Positive);
    let mzml = dir.path().join("result.mzML");
    run(&input, &mzml, Format::Mzml);
    let output = dir.path().join("roundtrip.ms2");
    run(&mzml, &output, Format::Ms2);
    let result = collect(&output);
    let s = &result[0];
    assert_eq!(s.id(), source[0].id());
    assert_eq!(s.start_time(), 2.25);
    assert_eq!(s.raw_arrays().unwrap().mzs().unwrap()[0], 100.1234567890123);
    assert_eq!(
        s.raw_arrays()
            .unwrap()
            .get(&ArrayType::IntensityArray)
            .unwrap()
            .to_f64()
            .unwrap()[0],
        100000000.12345679
    );
    assert_eq!(
        s.description.precursor[0]
            .ions
            .iter()
            .map(|v| v.charge)
            .collect::<Vec<_>>(),
        vec![Some(2), Some(3)]
    );
    let text = fs::read_to_string(output).unwrap();
    assert!(text.contains("S\t7\t9\t500.2"));
    assert!(text.contains("Z\t2\t999.392723533379"));
    assert!(text.contains("D\tScore\t12.25"));
    let err = convert::convert(
        &input,
        &dir.path().join("lossy.mgf"),
        &Options {
            format: Format::Mgf,
            ..Default::default()
        },
        &AtomicBool::new(false),
    )
    .unwrap_err();
    assert!(err.to_string().contains("multiple MS2 charge"));
    assert!(!dir.path().join("lossy.mgf").exists());
}
#[test]
fn ms2_unknown_charge_and_absent_time_remain_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("unknown.ms2");
    fs::write(&input, "S 1 1 500.2\n100.0 2.0\n").unwrap();
    let output = dir.path().join("unknown.mzML");
    run(&input, &output, Format::Mzml);
    let result = collect(&output);
    assert_eq!(result[0].description.precursor[0].ions[0].charge, None);
    assert_eq!(result[0].polarity(), ScanPolarity::Unknown);
    assert!(!msconvert_rs_core::validation::has_retention_time(
        &result[0]
    ));
    assert!(
        !fs::read_to_string(output)
            .unwrap()
            .contains("scan start time")
    );
}
#[test]
fn ms1_preserves_profile_unknown_and_centroid_without_precursors() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("all.ms1");
    fs::write(&input, "S\t1\t1\nI\tRepresentation\tprofile\nI\tPolarity\tnegative\nI\tRTime\t0\n100\t10\n101\t20\nS\t2\t2\nI\tRepresentation\tcentroid\n100\t7\nS\t3\t3\n100\t9\n").unwrap();
    let mzml = dir.path().join("all.mzML");
    run(&input, &mzml, Format::Mzml);
    let output = dir.path().join("roundtrip.ms1");
    run(&mzml, &output, Format::Ms1);
    let result = collect(&output);
    assert_eq!(
        result
            .iter()
            .map(|s| s.signal_continuity())
            .collect::<Vec<_>>(),
        vec![
            SignalContinuity::Profile,
            SignalContinuity::Centroid,
            SignalContinuity::Unknown
        ]
    );
    assert_eq!(result[0].polarity(), ScanPolarity::Negative);
    assert!(msconvert_rs_core::validation::has_retention_time(
        &result[0]
    ));
    assert_eq!(result[0].start_time(), 0.0);
    assert!(result.iter().all(|s| s.description.precursor.is_empty()));
    assert_eq!(
        convert::validate_file(&output, &Options::default()).unwrap()["spectra"],
        3
    );
}
#[test]
fn malformed_text_records_fail_without_output() {
    for body in [
        "S 1 1 NaN\n100 1\n",
        "S 1 1 500\nZ 0 500\n100 1\n",
        "S 1 1 500\nZ 2 999\nZ 2 999\n100 1\n",
        "S 1 1 500\nI RTime -1\n100 1\n",
        "S 1 1 500\nI Polarity negative\nZ 2 999\n100 1\n",
        "S 1 1 500\n100 inf\n",
        "S 1 1 500\nD Score 1\n100 1\n",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("bad.ms2");
        fs::write(&input, body).unwrap();
        let output = dir.path().join("bad.mzML");
        assert!(
            convert::convert(
                &input,
                &output,
                &Options::default(),
                &AtomicBool::new(false)
            )
            .is_err(),
            "accepted {body}"
        );
        assert!(!output.exists());
    }
}
#[test]
fn gzip_ms2_converts_and_respects_decompression_limit() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.ms2.gz");
    let mut encoder = flate2::write::GzEncoder::new(
        fs::File::create(&input).unwrap(),
        flate2::Compression::default(),
    );
    encoder
        .write_all(b"S 1 1 500\nI RTime 1.25\n100.25 500\n")
        .unwrap();
    encoder.finish().unwrap();
    let output = dir.path().join("result.mzML");
    run(&input, &output, Format::Mzml);
    assert_eq!(collect(&output)[0].start_time(), 1.25);
    assert!(
        convert::validate_file(
            &input,
            &Options {
                max_decompressed_bytes: 10,
                ..Default::default()
            }
        )
        .is_err()
    );
}

#[test]
fn explicit_unknown_polarity_and_absent_precursor_intensity_survive_mzml() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("unknown.ms2");
    fs::write(
        &input,
        "S 1 1 500\nI Polarity unknown\nZ 2 998.992723533379\n100 50\n",
    )
    .unwrap();
    let mzml = dir.path().join("unknown.mzML");
    run(&input, &mzml, Format::Mzml);
    let result = collect(&mzml);
    assert_eq!(result[0].polarity(), ScanPolarity::Unknown);
    assert!(
        !fs::read_to_string(&mzml)
            .unwrap()
            .contains("name=\"peak intensity\"")
    );
    let output = dir.path().join("roundtrip.ms2");
    run(&mzml, &output, Format::Ms2);
    assert_eq!(collect(&output)[0].polarity(), ScanPolarity::Unknown);

    let second_mzml = dir.path().join("second.mzML");
    run(&mzml, &second_mzml, Format::Mzml);
    assert!(
        !fs::read_to_string(second_mzml)
            .unwrap()
            .contains("name=\"peak intensity\"")
    );
    let absent = dir.path().join("absent.mgf");
    fs::write(
        &absent,
        "BEGIN IONS\nTITLE=absent\nPEPMASS=500\n100 50\nEND IONS\n",
    )
    .unwrap();
    let absent_output = dir.path().join("absent.mzML");
    run(&absent, &absent_output, Format::Mzml);
    assert!(
        !fs::read_to_string(absent_output)
            .unwrap()
            .contains("name=\"peak intensity\"")
    );

    let measured = dir.path().join("zero.mgf");
    fs::write(
        &measured,
        "BEGIN IONS\nTITLE=zero\nPEPMASS=500 0\n100 50\nEND IONS\n",
    )
    .unwrap();
    let output = dir.path().join("zero.mzML");
    run(&measured, &output, Format::Mzml);
    assert!(
        fs::read_to_string(&output)
            .unwrap()
            .contains("name=\"peak intensity\" value=\"0\"")
    );
    let second_zero = dir.path().join("second-zero.mzML");
    run(&output, &second_zero, Format::Mzml);
    assert!(
        fs::read_to_string(second_zero)
            .unwrap()
            .contains("name=\"peak intensity\" value=\"0\"")
    );
}

#[test]
fn stale_ms2_source_annotations_cannot_replace_current_precursor_values() {
    let dir = tempfile::tempdir().unwrap();
    for (name, charge) in [("known", "Z 2 998.992723533379\n"), ("unknown", "")] {
        let input = dir.path().join(format!("{name}.ms2"));
        fs::write(&input, format!("S 1 1 500\n{charge}100 50\n")).unwrap();
        let mzml = dir.path().join(format!("{name}.mzML"));
        run(&input, &mzml, Format::Mzml);
        let content = fs::read_to_string(&mzml).unwrap();
        let changed = content.replace(
            "name=\"selected ion m/z\" value=\"500\"",
            "name=\"selected ion m/z\" value=\"600\"",
        );
        assert_ne!(changed, content);
        fs::write(&mzml, changed).unwrap();
        let output = dir.path().join(format!("{name}-result.ms2"));
        let error = convert::convert(
            &mzml,
            &output,
            &Options {
                format: Format::Ms2,
                ..Default::default()
            },
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("conflicts with current"),
            "{error:#}"
        );
        assert!(!output.exists());
    }
}

#[test]
fn shared_ms2_preflight_rejects_positive_charge_with_negative_polarity() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.ms2");
    fs::write(&input, "S 1 1 500\nZ 2 998.992723533379\n100 50\n").unwrap();
    let mut spectrum = collect(&input).remove(0);
    spectrum.description.polarity = ScanPolarity::Negative;
    let error =
        msconvert_rs_core::writers::validate_text_spectrum(Format::Ms2, &spectrum).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Positive MS2 Z charges conflict with negative polarity")
    );
    spectrum.description.polarity = ScanPolarity::Unknown;
    msconvert_rs_core::writers::validate_text_spectrum(Format::Ms2, &spectrum).unwrap();
}
