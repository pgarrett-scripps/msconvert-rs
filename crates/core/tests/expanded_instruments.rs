use msconvert_rs_core::{Options, readers::Reader};
use mzdata::{prelude::*, spectrum::ArrayType};
use std::path::PathBuf;

#[test]
#[ignore = "requires checksum-pinned upstream DIA fixture"]
fn dia_windows_and_raw_ions_match_sqlite_inventory() {
    let path = PathBuf::from(std::env::var("MSCONVERT_DIA_FIXTURE").unwrap());
    let db = rusqlite::Connection::open_with_flags(
        path.join("analysis.tdf"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let options = Options {
        bruker_frames: true,
        allow_approximate_calibration: true,
        allow_experimental: true,
        ..Default::default()
    };
    let mut reader = Reader::open(&path, &options).unwrap();
    let expected: usize = db
        .query_row("SELECT SUM(NumPeaks) FROM Frames", [], |r| r.get(0))
        .unwrap();
    let _source_corrected_intensity: f64 = db
        .query_row("SELECT SUM(SummedIntensities) FROM Frames", [], |r| {
            r.get(0)
        })
        .unwrap();
    let mut count = 0usize;
    let mut intensity_sum = 0f64;
    let mut windows = 0;
    let mut spectra = 0;
    while let Some(s) = reader.next_spectrum().unwrap() {
        let parts: Vec<usize> = s
            .id()
            .split_whitespace()
            .map(|v| v.split_once('=').unwrap().1.parse().unwrap())
            .collect();
        let arrays = s.arrays.as_ref().unwrap();
        count += arrays.mzs().unwrap().len();
        intensity_sum += arrays
            .get(&ArrayType::IntensityArray)
            .unwrap()
            .to_f64()
            .unwrap()
            .iter()
            .sum::<f64>();
        assert_eq!(
            arrays
                .get(&ArrayType::RawInverseReducedIonMobilityArray)
                .unwrap()
                .data_len()
                .unwrap(),
            arrays.mzs().unwrap().len()
        );
        let mut stmt = db.prepare("SELECT w.IsolationMz,w.IsolationWidth,w.CollisionEnergy FROM DiaFrameMsMsInfo i JOIN DiaFrameMsMsWindows w USING(WindowGroup) WHERE i.Frame=?1 AND w.ScanNumBegin=?2 AND w.ScanNumEnd=?3").unwrap();
        let rows: Vec<(f64, f64, f64)> = stmt
            .query_map([parts[0], parts[1], parts[2]], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        if let Some((mz, width, _energy)) = rows.first() {
            let p = s.description.precursor.first().unwrap();
            assert!(p.ions.is_empty(), "DIA must not invent selected ions");
            assert!(p.precursor_id.is_none(), "DIA must not invent DDA parents");
            assert_eq!(p.isolation_window.target as f64, *mz);
            assert_eq!(p.isolation_window.lower_bound as f64, mz - width / 2.0);
            assert_eq!(p.isolation_window.upper_bound as f64, mz + width / 2.0);
            windows += 1;
        } else {
            assert!(s.description.precursor.is_empty());
        }
        spectra += 1;
    }
    assert_eq!(count, expected);
    let raw = timsrust::TimsTofPath::new(path.to_str().unwrap())
        .unwrap()
        .frame_reader()
        .unwrap();
    let expected_raw: f64 = raw
        .iter_indices()
        .map(|id| {
            raw.get_frame(id)
                .unwrap()
                .ions()
                .intensities()
                .iter()
                .map(|v| u32::from(*v) as f64)
                .sum::<f64>()
        })
        .sum();
    assert_eq!(intensity_sum, expected_raw);
    let expected_windows: usize = db
        .query_row(
            "SELECT COUNT(*) FROM DiaFrameMsMsInfo JOIN DiaFrameMsMsWindows USING(WindowGroup)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(windows, expected_windows);
    assert_eq!(reader.inspection.expected_spectra, Some(spectra));
}

#[test]
#[ignore = "requires public PRIDE Waters fixture"]
fn waters_known_incorrect_decoding_is_rejected_even_with_experimental_opt_in() {
    let path = PathBuf::from(std::env::var("MSCONVERT_WATERS_FIXTURE").unwrap());
    let options = Options {
        allow_experimental: true,
        ..Default::default()
    };
    let error = match Reader::open(&path, &options) {
        Ok(_) => panic!("Known incorrect Waters decoding was enabled"),
        Err(error) => error,
    };
    assert!(
        error.to_string().contains("Unsupported Waters decoding"),
        "{error:#}"
    );
}

#[test]
fn upstream_sqlite_lookup_respects_identifier_case_rules() {
    #[derive(serde::Deserialize)]
    struct Item {
        value: i64,
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("case.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute("CREATE TABLE GlobalMetaData (value INTEGER)", [])
        .unwrap();
    db.execute("INSERT INTO GlobalMetaData VALUES (42)", [])
        .unwrap();
    db.execute(
        "CREATE VIEW MixedView AS SELECT value FROM GlobalMetaData",
        [],
    )
    .unwrap();
    drop(db);
    let reader = timsrust::core::io::formats::sql::SqlReader::from(&path).unwrap();
    assert_eq!(
        reader
            .from_table::<Item>("GlobalMetadata")
            .unwrap()
            .read_all()
            .unwrap()[0]
            .value,
        42
    );
    assert_eq!(
        reader
            .from_table::<Item>("mixedview")
            .unwrap()
            .read_all()
            .unwrap()[0]
            .value,
        42
    );
    assert!(reader.from_table::<Item>("Absent").is_err());
}

#[test]
#[ignore = "requires public Agilent QQQ MRM fixture"]
fn agilent_mrm_preserves_stored_arrays_and_source_metadata() {
    let path = PathBuf::from(std::env::var("MSCONVERT_AGILENT_FIXTURE").unwrap());
    let before = msconvert_rs_core::convert::input_digest(&path).unwrap();
    let options = Options {
        allow_experimental: true,
        ..Default::default()
    };
    let mut reader = Reader::open(&path, &options).unwrap();
    assert_eq!(
        reader.metadata.file_description().source_files[0]
            .file_format
            .as_ref()
            .unwrap()
            .accession,
        Some(1002846)
    );
    let records = openaraw::raw::msscan::MSScan::from_path(&path.join("AcqData/MSScan.bin"))
        .unwrap()
        .records;
    for record in &records {
        let spectrum = reader.next_spectrum().unwrap().unwrap();
        assert_eq!(spectrum.id(), format!("scanId={}", record.scan_id));
        assert_eq!(spectrum.start_time(), record.retention_time_min);
        assert_eq!(spectrum.description.precursor.len(), 1);
        assert_eq!(
            spectrum.description.polarity,
            mzdata::spectrum::ScanPolarity::Positive
        );
        assert!(spectrum.description.precursor[0].ions[0].mz > 0.0);
        assert!(spectrum.description.precursor[0].activation.energy > 0.0);
        assert_eq!(
            spectrum.description.precursor[0]
                .isolation_window
                .lower_bound,
            0.0
        );
        let params = record.centroid_params.as_ref().unwrap();
        let data = openaraw::raw::read_bytes(
            &path.join("AcqData/MSPeak.bin"),
            params.offset,
            params.byte_count as usize,
        )
        .unwrap();
        let raw = openaraw::raw::mspeak::decode_peak_block(&data, params).unwrap();
        let arrays = spectrum.arrays.as_ref().unwrap();
        assert_eq!(arrays.mzs().unwrap().as_ref(), raw.mz);
        assert_eq!(arrays.intensities().unwrap().as_ref(), raw.intensity);
        assert!(
            spectrum
                .description
                .params
                .iter()
                .any(|p| p.name == "Agilent MRM channel"
                    && p.value == record.mrm_channel_id.unwrap() as i64)
        );
    }
    assert!(reader.next_spectrum().unwrap().is_none());
    if let msconvert_rs_core::readers::Source::Agilent(source) = &reader.source {
        assert!(source.metadata_complete());
        let chromatograms = source.chromatograms().unwrap();
        assert_eq!(chromatograms.len(), 30);
        assert_eq!(
            chromatograms
                .iter()
                .map(|chrom| chrom.time().unwrap().len())
                .sum::<usize>(),
            10896
        );
        for chrom in &chromatograms {
            msconvert_rs_core::validation::chromatogram(chrom).unwrap();
        }
    } else {
        panic!("Expected Agilent source");
    }
    assert_eq!(records.len(), 10896);
    assert_eq!(
        before,
        msconvert_rs_core::convert::input_digest(&path).unwrap()
    );
    let damaged = tempfile::tempdir().unwrap();
    std::fs::create_dir(damaged.path().join("AcqData")).unwrap();
    std::fs::copy(
        path.join("AcqData/MSScan.bin"),
        damaged.path().join("AcqData/MSScan.bin"),
    )
    .unwrap();
    std::fs::copy(
        path.join("AcqData/acqmethod.xml"),
        damaged.path().join("AcqData/acqmethod.xml"),
    )
    .unwrap();
    let mut damaged_reader = Reader::open(damaged.path(), &options).unwrap();
    assert!(
        damaged_reader.next_spectrum().is_err(),
        "Missing peak file must not silently yield empty spectra"
    );
    std::fs::write(damaged.path().join("AcqData/MSPeak.bin"), [0u8; 4]).unwrap();
    let mut truncated_reader = Reader::open(damaged.path(), &options).unwrap();
    assert!(
        truncated_reader.next_spectrum().is_err(),
        "Truncated peak blocks must fail"
    );
}

#[test]
#[ignore = "requires negative Agilent QTOF fixture"]
fn agilent_qtof_is_rejected_before_wrong_mass_calibration() {
    let path = PathBuf::from(std::env::var("MSCONVERT_AGILENT_QTOF_FIXTURE").unwrap());
    let result = Reader::open(
        &path,
        &Options {
            allow_experimental: true,
            ..Default::default()
        },
    );
    let error = result
        .err()
        .expect("QTOF must remain unsupported")
        .to_string();
    assert!(error.contains("only qualified QQQ MRM"), "{error}");
}
