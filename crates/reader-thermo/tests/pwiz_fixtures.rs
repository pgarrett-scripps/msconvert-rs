//! Reads the pwiz Reader_Thermo test RAW files (when the pwiz checkout is present) and checks
//! values taken from the oracle's conversion of the same files.

use msc_io::{Reader, ReaderConfig};
use msc_model::*;
use msc_reader_thermo::ReaderThermo;
use std::path::PathBuf;

fn fixture(name: &str) -> Option<String> {
    let home = std::env::var_os("HOME")?;
    let p = PathBuf::from(home).join(format!(
        ".cache/msconvert-rs/pwiz/pwiz/data/vendor_readers/Thermo/Reader_Thermo_Test.data/{name}"
    ));
    p.exists().then(|| p.to_string_lossy().into_owned())
}

#[test]
fn bsa_ft_hcd_matches_oracle() {
    let Some(path) = fixture("BSA-FT-HCD.raw") else {
        return;
    };
    let msd = ReaderThermo
        .read(&path, &[], 0, &ReaderConfig::default())
        .unwrap();
    assert_eq!(msd.run.id, "BSA-FT-HCD");
    assert_eq!(msd.run.start_time_stamp, "2019-11-07T13:33:43Z");
    assert!(msd.param_group_ptrs[0].has_cv_param(MS_Thermo_Electron_instrument_model));
    let sl = msd.run.spectrum_list_ptr.clone().unwrap();
    assert_eq!(sl.size(), 1);
    let s = sl.spectrum(0, true).unwrap();
    assert_eq!(s.identity.id, "controllerType=0 controllerNumber=1 scan=1");
    assert_eq!(s.default_array_length, 1077);
    let scan = &s.scan_list.scans[0];
    assert_eq!(
        scan.cv_param(MS_filter_string).value,
        "FTMS + p NSI d Full ms2 722.32@hcd30.00 [120.00-1455.00]"
    );
    let p = &s.precursors[0];
    assert_eq!(
        p.isolation_window
            .cv_param(MS_isolation_window_lower_offset)
            .value_as::<f64>()
            .unwrap(),
        0.5
    );
    assert!(p.activation.has_cv_param(MS_HCD));
    assert_eq!(p.selected_ions[0].cv_param(MS_charge_state).value, "2");
    let cl = msd.run.chromatogram_list_ptr.clone().unwrap();
    assert_eq!(cl.size(), 1);
    assert_eq!(cl.chromatogram(0, true).unwrap().identity.id, "TIC");
}

#[test]
fn sps_ms3_precursors() {
    let Some(path) = fixture("IT-HCD-SPS.raw") else {
        return;
    };
    let msd = ReaderThermo
        .read(&path, &[], 0, &ReaderConfig::default())
        .unwrap();
    let s = msd
        .run
        .spectrum_list_ptr
        .clone()
        .unwrap()
        .spectrum(0, true)
        .unwrap();
    let targets: Vec<String> = s
        .precursors
        .iter()
        .map(|p| {
            p.isolation_window
                .cv_param(MS_isolation_window_target_m_z)
                .value
        })
        .collect();
    assert_eq!(
        targets,
        [
            "996.46",
            "833.4",
            "734.33",
            "677.309997558594",
            "599.765014648438"
        ]
    );
    assert_eq!(s.default_array_length, 3984);
}

#[test]
fn source_cid_fails_closed() {
    let Some(path) = fixture("source_cid_test_3scans.raw") else {
        return;
    };
    let err = ReaderThermo
        .read(&path, &[], 0, &ReaderConfig::default())
        .unwrap_err();
    assert!(err.to_string().contains("source CID"), "{err}");
}
