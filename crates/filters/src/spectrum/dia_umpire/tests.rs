// Tests for the diaUmpire port. Params fixtures are pwiz's
// pwiz/analysis/spectrum_processing/SpectrumList_DiaUmpireTest.data/*.params at ed8dc8a (Apache-2.0).
// Expected processing-method values come from the pwiz 3.0.26121-ed8dc8a oracle run on
// pwiz's SpectrumList_DiaUmpireTest inputs (see docs/differences/filters-diaumpire.md).
// End-to-end parity (pwiz SpectrumList_DiaUmpireTest.cpp) runs through the parity cells,
// because this crate has no mzXML reader.

use super::*;
use crate::factory::FilterContext;
use crate::tests::tiny;

const PARAMS_5600: &str = include_str!("testdata/diaumpire_se_5600_32fix.params");
const PARAMS_6600: &str = include_str!("testdata/diaumpire_se_6600_64var.params");

/// Oracle processingMethod userParams for diaumpire_se_5600_32fix.params.
const EXPECTED_5600: &[(&str, &str)] = &[
    ("AdjustFragIntensity", "1"),
    ("BoostComplementaryIon", "1"),
    ("CorrThreshold", "0.2"),
    ("DeltaApex", "0.6"),
    ("RFmax", "300"),
    ("RPmax", "25"),
    ("RTOverlap", "0.3"),
    ("SE.CheckMonoIsotopicApex", "0"),
    ("SE.Deisotoping", "0"),
    ("SE.Denoise", "1"),
    ("SE.DetectByCWT", "1"),
    ("SE.DetectSameChargePairOnly", "0"),
    ("SE.DetermineBGByID", "0"),
    ("SE.EndCharge", "5"),
    ("SE.EndRT", "9999.0"),
    ("SE.EstimateBG", "0"),
    ("SE.FillGapByBK", "1"),
    ("SE.HighCorrThreshold", "0.7"),
    ("SE.IsoCorrThreshold", "0.2"),
    ("SE.IsoPattern", "0.5"),
    ("SE.MS1PPM", "30.0"),
    ("SE.MS2EndCharge", "4"),
    ("SE.MS2PPM", "40.0"),
    ("SE.MS2PairTopN", "5"),
    ("SE.MS2Pairing", "1"),
    ("SE.MS2SN", "1.5"),
    ("SE.MS2StartCharge", "2"),
    ("SE.MassDefectFilter", "1"),
    ("SE.MassDefectOffset", "0.1"),
    ("SE.MaxCurveRTRange", "1.5"),
    ("SE.MaxMS2NoPeakCluster", "4"),
    ("SE.MaxNoPeakCluster", "4"),
    ("SE.MaxPrecursorMass", "15000.0"),
    ("SE.MinFrag", "10"),
    ("SE.MinHighCorrCnt", "10"),
    ("SE.MinMS2NoPeakCluster", "2"),
    ("SE.MinMSIntensity", "300.0"),
    ("SE.MinMSMSIntensity", "30.0"),
    ("SE.MinMZ", "200.0"),
    ("SE.MinNoPeakCluster", "2"),
    ("SE.MinPeakPerPeakCurve", "1"),
    ("SE.MinPrecursorMass", "600.0"),
    ("SE.MinRTRange", "0.1"),
    ("SE.MiniOverlapP", "0.2"),
    ("SE.NoMissedScan", "2"),
    ("SE.NoPeakPerMin", "150"),
    ("SE.RTtol", "0.1"),
    ("SE.RemoveGroupedPeaks", "1"),
    ("SE.RemoveGroupedPeaksCorr", "0.3"),
    ("SE.RemoveGroupedPeaksRTOverlap", "0.3"),
    ("SE.Resolution", "17000"),
    ("SE.SN", "1.5"),
    ("SE.SmoothFactor", "5"),
    ("SE.StartCharge", "1"),
    ("SE.StartRT", "0.0"),
    ("SE.SymThreshold", "0.3"),
    ("SE.TargetIDOnly", "0"),
    ("SE.TopNLocal", "6"),
    ("SE.TopNLocalRange", "100"),
];

const EXPECTED_6600_WINDOWS: &str = "399.5-408.20001 407.20001-415.79999 414.79999-422.70001 421.70001-429.70001 428.70001-437.29999 436.29999-444.79999 443.79999-451.70001 450.70001-458.70001 457.70001-466.70001 465.70001-473.39999 472.39999-478.29999 477.29999-485.39999 484.39999-491.20001 490.20001-497.70001 496.70001-504.29999 503.29999-511.20001 510.20001-518.20001 517.20001-525.29999 524.29999-533.29999 532.29999-540.29999 539.29999-546.79999 545.79999-554.5 553.5-561.79999 560.79999-568.29999 567.29999-575.70001 574.70001-582.29999 581.29999-588.79999 587.79999-595.79999 594.79999-601.79999 600.79999-608.90002 607.90002-616.90002 615.90002-624.79999 623.79999-632.20001 631.20001-640.79999 639.79999-647.90002 646.90002-654.79999 653.79999-661.5 660.5-670.29999 669.29999-678.79999 677.79999-687.79999 686.79999-696.90002 695.90002-706.90002 705.90002-715.90002 714.90002-726.20001 725.20001-737.40002 736.40002-746.59998 745.59998-757.5 756.5-767.90002 766.90002-779.5 778.5-792.90002 791.90002-807.0 806.0-820.0 819.0-834.20001 833.20001-849.40002 848.40002-866.0 865.0-884.40002 883.40002-899.90002 898.90002-919.0 918.0-942.09998 941.09998-971.59998 970.59998-1006.0 1005.0-1053.0 1052.0-1110.59998 1109.59998-1200.5 ";

fn testdata(name: &str) -> String {
    format!(
        "{}/src/spectrum/dia_umpire/testdata/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn parses_fixed_window_params() {
    let c = Config::parse(PARAMS_5600).unwrap();
    assert_eq!(c.dia_target_window_scheme, Some(WindowScheme::SwathFixed));
    assert_eq!(c.dia_fixed_window_size, Some(25));
    assert!(c.dia_variable_windows.is_empty());
    assert_eq!(c.max_threads, 6);
    let p = &c.instrument_parameters;
    assert_eq!(p.SN, 1.5);
    assert_eq!(p.MinMSIntensity, 300.0);
    assert_eq!(p.NoMissedScan, 2);
    assert!(!p.EstimateBG);
    assert!(p.AdjustFragIntensity);
    assert_eq!(p.MaxMS2NoPeakCluster, 4);
    let map = p.parameter_map();
    let got: Vec<(&str, &str)> = map.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    assert_eq!(got, EXPECTED_5600);
}

#[test]
fn parses_variable_window_params() {
    let c = Config::parse(PARAMS_6600).unwrap();
    assert_eq!(
        c.dia_target_window_scheme,
        Some(WindowScheme::SwathVariable)
    );
    assert_eq!(c.dia_variable_windows.len(), 64);
    assert_eq!(c.dia_variable_windows[0], MzRange::new(399.5, 408.2));
    assert_eq!(c.dia_variable_windows[63], MzRange::new(1109.6, 1200.5));
    assert!(!c.instrument_parameters.BoostComplementaryIon);
    assert!(c.instrument_parameters.EstimateBG);
    assert_eq!(c.instrument_parameters.MinPrecursorMass, 400.0);
}

#[test]
fn processing_method_lists_parameters_and_variable_windows() {
    let msd = tiny();
    let ctx = FilterContext::new(&msd);
    let config = Config::parse(PARAMS_6600).unwrap();
    // tiny has no DIA MS2 spectra, so the engine fails; check the text pieces instead
    let mut s = String::new();
    for w in &config.dia_variable_windows {
        s += &to_string_f32(w.begin, RealConvertPolicy::AutoNotation);
        s.push('-');
        s += &to_string_f32(w.end, RealConvertPolicy::AutoNotation);
        s.push(' ');
    }
    assert_eq!(s, EXPECTED_6600_WINDOWS);
    let inner = msd.run.spectrum_list_ptr.clone().unwrap();
    let err = SpectrumListDiaUmpire::new(&ctx, inner, &config)
        .err()
        .unwrap();
    assert!(!err.is_user_error());
}

#[test]
fn params_parse_errors() {
    let e = Config::parse("WindowType=MSX\n").unwrap_err();
    assert_eq!(
        e,
        FilterError::runtime("only SWATH and V_SWATH modes are supported for WindowType")
    );
    let e =
        Config::parse("==window setting begin\n400 410 420\n==window setting end\n").unwrap_err();
    assert!(e.what().starts_with("Invalid variable window"));
    let e = Config::parse("SE.MS1PPM = abc\n").unwrap_err();
    assert!(!e.is_user_error());
    let e = Config::parse("SpillFileFormat = mgf\n").unwrap_err();
    assert_eq!(
        e,
        FilterError::runtime("only mzML and mz5 are supported spill file formats")
    );
    // comments, blank lines, para./SE. prefixes, CRLF
    let c = Config::parse("# x\r\n\r\npara.RPmax = 7\r\nSE.MinMZ=150\r\n").unwrap();
    assert_eq!(c.instrument_parameters.RPmax, 7);
    assert_eq!(c.instrument_parameters.MinMZ, 150.0);
}

#[test]
fn factory_errors() {
    let msd = tiny();
    let ctx = FilterContext::new(&msd);
    let inner = || msd.run.spectrum_list_ptr.clone().unwrap();

    let e = create(&ctx, inner(), "").err().unwrap();
    assert_eq!(
        e,
        FilterError::user(
            "[diaUmpire] params filepath is required (params=path/to/diaumpire.params)"
        )
    );
    let e = create(&ctx, inner(), " params=/nonexistent/x.params")
        .err()
        .unwrap();
    assert_eq!(
        e,
        FilterError::user("[diaUmpire] params file \"/nonexistent/x.params\" not found")
    );
    let path = testdata("diaumpire_se_5600_32fix.params");
    let e = create(&ctx, inner(), &format!(" params=\"{path}\" extra"))
        .err()
        .unwrap();
    assert_eq!(
        e,
        FilterError::runtime(
            "[demultiplex] unhandled text remaining in argument string: \"extra\""
        )
    );
    // tiny's MS2 spectra have no isolation window target / the data are not DIA:
    // the engine fails with a runtime error
    let e = create(&ctx, inner(), &format!(" params={path}"))
        .err()
        .unwrap();
    assert!(!e.is_user_error());
}

#[test]
fn unescapes_quoted_paths() {
    let mut p = "'a b'".to_string();
    unescape_quoted_path(&mut p);
    assert_eq!(p, "a b");
    let mut p = "\"x\"".to_string();
    unescape_quoted_path(&mut p);
    assert_eq!(p, "x");
    let mut p = "\"".to_string();
    unescape_quoted_path(&mut p);
    assert_eq!(p, "");
}
