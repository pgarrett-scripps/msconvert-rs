use msconvert_rs_core::{Options, readers::Reader};
use std::path::PathBuf;

#[test]
#[ignore = "requires pinned real DIA calibration fixture"]
fn supported_source_calibration_does_not_require_approximation_opt_in() {
    let path = PathBuf::from(std::env::var("MSCONVERT_CALIBRATION_DIA_FIXTURE").unwrap());
    let options = Options {
        bruker_frames: true,
        allow_experimental: true,
        ..Default::default()
    };
    let mut reader = Reader::open(&path, &options).unwrap();
    let spectrum = reader.next_spectrum().unwrap().unwrap();
    assert!(
        spectrum
            .description
            .params
            .iter()
            .any(|p| p.name == "TDF m/z calibration"
                && p.value.to_string().starts_with("source MzCalibration"))
    );
    drop(reader);
    let modified = tempfile::tempdir().unwrap();
    for name in ["analysis.tdf", "analysis.tdf_bin"] {
        std::fs::copy(path.join(name), modified.path().join(name)).unwrap();
    }
    let db = rusqlite::Connection::open(modified.path().join("analysis.tdf")).unwrap();
    db.execute("UPDATE TimsCalibration SET ModelType=99", [])
        .unwrap();
    drop(db);
    let error = match Reader::open(modified.path(), &options) {
        Ok(_) => panic!("Unsupported mobility calibration bypassed approximation opt-in"),
        Err(error) => error,
    };
    assert!(
        error.to_string().contains("allow-approximate-calibration"),
        "{error:#}"
    );
}

#[test]
#[ignore = "requires pinned older DDA calibration fixture"]
fn unsupported_calibration_requires_separate_explicit_opt_in() {
    let path = PathBuf::from(std::env::var("MSCONVERT_INSTRUMENT_FIXTURES").unwrap())
        .join("example-dda.d");
    let mut options = Options {
        bruker_frames: true,
        allow_experimental: true,
        ..Default::default()
    };
    let error = match Reader::open(&path, &options) {
        Ok(_) => panic!("Unsupported source m/z model was accepted without opt-in"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("allow-approximate-calibration"));
    options.allow_approximate_calibration = true;
    let mut reader = Reader::open(&path, &options).unwrap();
    let spectrum = reader.next_spectrum().unwrap().unwrap();
    assert!(
        spectrum
            .description
            .params
            .iter()
            .any(|p| p.name == "TDF m/z calibration"
                && p.value.to_string().contains("approximation"))
    );
    options.bruker_frames = false;
    options.mobility_collapse = true;
    let mut reader = Reader::open(&path, &options).unwrap();
    let spectrum = reader.next_spectrum().unwrap().unwrap();
    assert!(
        spectrum
            .description
            .params
            .iter()
            .any(|p| p.name == "TDF calibration qualification")
    );
}
