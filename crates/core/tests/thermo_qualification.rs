use msconvert_rs_core::{Options, readers::Reader};

#[test]
#[ignore = "requires the six checksum-pinned public ProteoWizard Thermo fixtures"]
fn unsupported_public_thermo_modes_fail_before_metadata_loss() {
    let root = std::path::PathBuf::from(std::env::var("MSCONVERT_PUBLIC_THERMO_FIXTURES").unwrap());
    for (name, message) in [
        ("FT-HCD-MSX", "nondependent MS2"),
        ("IT-HCD-SPS", "SPS acquisition"),
        ("BSA-FT-ETD", "parent scan 3163 is absent"),
        ("BSA-FT-HCD", "parent scan 3163 is absent"),
        (
            "IsolationMzOffset-ReportedMassOffset",
            "parent scan 1416 is absent",
        ),
        ("source_cid_test_3scans", "nondependent MS2"),
    ] {
        let result = Reader::open(&root.join(format!("{name}.raw")), &Options::default());
        let error = match result {
            Ok(_) => panic!("Accepted unsupported fixture {name}"),
            Err(error) => error,
        };
        assert!(error.to_string().contains(message), "{name}: {error:#}");
    }
    let msx = std::fs::read_to_string(root.join("FT-HCD-MSX.mzML")).unwrap();
    assert!(msx.contains("<precursorList count=\"4\">"));
    for target in ["522.987607", "698.072872", "502.976863", "768.097374"] {
        // Reference targets are rounded independently of our reader.
        assert!(
            msx.contains(&target[..5]),
            "Missing reference target {target}"
        );
    }
}

#[test]
#[ignore = "requires qualified fixed-isolation Thermo source and independent vendor reference"]
fn fixed_isolation_ms2_matches_reference_and_rejects_window_cycling() {
    use mzdata::{prelude::*, spectrum::ArrayType};
    let source = std::path::PathBuf::from(std::env::var("MSCONVERT_ANGIOTENSIN_FIXTURE").unwrap());
    let reference =
        std::path::PathBuf::from(std::env::var("MSCONVERT_ANGIOTENSIN_REFERENCE").unwrap());
    let mut actual = Reader::open(&source, &Options::default()).unwrap();
    let mut expected = Reader::open(&reference, &Options::default()).unwrap();
    let mut count = 0;
    while let Some(spectrum) = actual.next_spectrum().unwrap() {
        let reference = expected.next_spectrum().unwrap().unwrap();
        assert_eq!(spectrum.id(), reference.id());
        assert_eq!(spectrum.ms_level(), 2);
        assert_eq!(spectrum.ms_level(), reference.ms_level());
        assert!((spectrum.start_time() - reference.start_time()).abs() < 1e-9);
        let nonzero = |s: &msconvert_rs_core::Spectrum| {
            let arrays = s.raw_arrays().unwrap();
            arrays
                .mzs()
                .unwrap()
                .iter()
                .copied()
                .zip(
                    arrays
                        .get(&ArrayType::IntensityArray)
                        .unwrap()
                        .to_f64()
                        .unwrap()
                        .iter()
                        .copied(),
                )
                .filter(|(_, intensity)| *intensity != 0.0)
                .collect::<Vec<_>>()
        };
        assert_eq!(nonzero(&spectrum), nonzero(&reference));
        let isolation = &spectrum.description.precursor[0].isolation_window;
        let expected_isolation = &reference.description.precursor[0].isolation_window;
        assert_eq!(isolation.target, expected_isolation.target);
        assert_eq!(isolation.lower_bound, expected_isolation.lower_bound);
        assert_eq!(isolation.upper_bound, expected_isolation.upper_bound);
        count += 1;
    }
    assert_eq!(count, 10);
    assert!(expected.next_spectrum().unwrap().is_none());

    let raw = sage_plus_raw::RawFileReader::open_path(&source).unwrap();
    let mut bytes = std::fs::read(&source).unwrap();
    let second_reaction = (raw.run_header.scan_trailer_addr + 4 + 288 + 136 + 4) as usize;
    let changed_mz = raw.scan_events[1].reactions[0].precursor_mz + 1.0;
    bytes[second_reaction..second_reaction + 8].copy_from_slice(&changed_mz.to_le_bytes());
    let directory = tempfile::tempdir().unwrap();
    let cycling = directory.path().join("cycling.raw");
    std::fs::write(&cycling, bytes).unwrap();
    let error = match Reader::open(&cycling, &Options::default()) {
        Ok(_) => panic!("Cycling isolation windows bypassed the qualification gate"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("nondependent MS2"), "{error:#}");
}
