use msconvert_rs_core::{
    Options, convert,
    policy::{Field, Loss},
};
use std::{fs, sync::atomic::AtomicBool};

fn fixture() -> String {
    let xml = include_str!("../../cli/tests/fixtures/negative-chromatogram.mzML");
    let (before, rest) = xml.split_once("<chromatogramList").unwrap();
    let (_, after) = rest.split_once("</chromatogramList>").unwrap();
    format!("{before}{after}")
}
#[test]
fn partial_isolation_mzml_does_not_satisfy_required_boundaries() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("partial.mzML");
    let output = temp.path().join("result.mzML");
    let target = r#"<cvParam cvRef="MS" accession="MS:1000827" name="isolation window target m/z" value="500"/>"#;
    let upper = r#"<cvParam cvRef="MS" accession="MS:1000829" name="isolation window upper offset" value="1"/>"#;
    let mut options = Options::default();
    options.loss_policy.require.push(Field::PrecursorIsolation);
    for params in [format!("{target}{upper}"), format!("{upper}{target}")] {
        fs::write(
            &input,
            fixture().replace(
                "<precursor>",
                &format!("<precursor><isolationWindow>{params}</isolationWindow>"),
            ),
        )
        .unwrap();
        let result =
            convert::convert(&input, &output, &options, &AtomicBool::new(false)).unwrap_err();
        assert!(
            result.to_string().contains("required precursor-isolation"),
            "{result:#}"
        );
        assert!(!output.exists());
    }
}
#[test]
fn calibration_provenance_survives_mzml_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("source.mzML");
    let middle = temp.path().join("middle.mzML");
    let output = temp.path().join("result.mzML");
    let marker = r#"<userParam name="TDF calibration qualification" value="experimental approximate m/z, source model not qualified, mobility collapsed"/>"#;
    fs::write(
        &input,
        fixture().replace("<scanList count=", &format!("{marker}<scanList count=")),
    )
    .unwrap();
    convert::convert(
        &input,
        &middle,
        &Options::default(),
        &AtomicBool::new(false),
    )
    .unwrap();
    let mut options = Options::default();
    options.loss_policy.deny.push(Loss::UnqualifiedCalibration);
    let result = convert::convert(&middle, &output, &options, &AtomicBool::new(false)).unwrap_err();
    assert!(
        result
            .to_string()
            .contains("inherited unqualified-calibration"),
        "{result:#}"
    );
    assert!(!output.exists());
}
