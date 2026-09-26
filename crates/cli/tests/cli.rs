use std::{path::PathBuf, process::Command};
fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_msconvert-rs"))
}
fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/two.mgf")
}
#[test]
fn conversion_round_trip_and_atomic_overwrite_protection() {
    let tmp = tempfile::tempdir().unwrap();
    let report = tmp.path().join("report.json");
    let first = binary()
        .arg(fixture())
        .args(["--mzML", "-o"])
        .arg(tmp.path())
        .arg("--report")
        .arg(&report)
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let out = tmp.path().join("two.mzML");
    let original = std::fs::read(&out).unwrap();
    let second = binary()
        .arg(fixture())
        .args(["--mzML", "-o"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(!second.status.success());
    assert_eq!(original, std::fs::read(&out).unwrap());
    let valid = binary()
        .arg("validate")
        .arg(&out)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        valid.status.success(),
        "{}",
        String::from_utf8_lossy(&valid.stderr)
    );
    let data: serde_json::Value = serde_json::from_slice(&valid.stdout).unwrap();
    assert_eq!(data["spectra"], 2);
    assert_eq!(data["peaks"], 4);
    let r: serde_json::Value = serde_json::from_slice(&std::fs::read(report).unwrap()).unwrap();
    assert_eq!(r["results"][0]["report"]["spectra_written"], 2);
    let xml = String::from_utf8(original).unwrap();
    assert!(xml.contains("indexedmzML"));
    assert!(!xml.contains("name=\"isolation window target m/z\""));
    assert!(!xml.contains("name=\"collision energy\""));
}
#[test]
fn rejects_truncated_mgf_without_publishing() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("bad.mgf");
    std::fs::write(&input, "BEGIN IONS\nPEPMASS=400\n100 2\n").unwrap();
    let result = binary()
        .arg(&input)
        .arg("-o")
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!tmp.path().join("bad.mzML").exists());
}
#[test]
fn rejects_unknown_filters_and_batch_collisions() {
    let tmp = tempfile::tempdir().unwrap();
    let result = binary()
        .arg(fixture())
        .args(["--filter", "peakPicking vendor msLevel=1-", "-o"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!tmp.path().join("two.mzML").exists());
    let result = binary()
        .arg(fixture())
        .arg(fixture())
        .arg("-o")
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!tmp.path().join("two.mzML").exists());
}
#[test]
fn text_outputs_filters_and_unknown_charge() {
    let tmp = tempfile::tempdir().unwrap();
    let result = binary()
        .arg(fixture())
        .args(["--ms2", "--filter", "scanTime 60 90", "-o"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = std::fs::read_to_string(tmp.path().join("two.ms2")).unwrap();
    assert_eq!(text.lines().filter(|v| v.starts_with("S\t")).count(), 1);
    assert!(text.contains("100.123456789"));
    assert!(text.contains("Z\t2\t999.492723533379"));
    let result = binary()
        .arg(fixture())
        .args(["--mgf", "--filter", "scanTime 100 130", "-o"])
        .arg(tmp.path().join("mgf"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let text = std::fs::read_to_string(tmp.path().join("mgf/two.mgf")).unwrap();
    assert!(!text.contains("CHARGE="));
    assert!(text.contains("PEPMASS=700.75"));
}
#[test]
fn gzip_round_trip_and_report_alias_rejection() {
    let tmp = tempfile::tempdir().unwrap();
    let result = binary()
        .arg(fixture())
        .args(["--gzip", "-o"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let valid = binary()
        .arg("validate")
        .arg(tmp.path().join("two.mzML.gz"))
        .output()
        .unwrap();
    assert!(
        valid.status.success(),
        "{}",
        String::from_utf8_lossy(&valid.stderr)
    );
    let result = binary()
        .arg(fixture())
        .args(["--report"])
        .arg(tmp.path().join("two.mzML"))
        .arg("-o")
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!tmp.path().join("two.mzML").exists());
}
#[test]
fn rejected_empty_selection_has_no_output() {
    let tmp = tempfile::tempdir().unwrap();
    let result = binary()
        .arg(fixture())
        .args(["--filter", "msLevel 3", "-o"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!tmp.path().join("two.mzML").exists());
}

#[test]
fn f64_peaks_survive_mgf_mzml_mgf() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("precise.mgf");
    std::fs::write(
        &source,
        "BEGIN IONS\nTITLE=precise\nPEPMASS=500\n100.12345678901234 123456789.12345679\nEND IONS\n",
    )
    .unwrap();
    let xml_dir = tmp.path().join("xml");
    let first = binary()
        .arg(&source)
        .arg("-o")
        .arg(&xml_dir)
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let mgf_dir = tmp.path().join("mgf");
    let second = binary()
        .arg(xml_dir.join("precise.mzML"))
        .args(["--mgf", "-o"])
        .arg(&mgf_dir)
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    let out = std::fs::read_to_string(mgf_dir.join("precise.mgf")).unwrap();
    assert!(out.contains("100.12345678901234\t123456789.12345679"));
}

#[test]
fn malformed_peak_values_and_metadata_are_rejected() {
    for body in [
        "PEPMASS=500\n100 NaN",
        "PEPMASS=500\ninf 10",
        "PEPMASS=500\nRTINSECONDS=-1\n100 10",
        "PEPMASS=500\nCHARGE=2+ and 3+\n100 10",
        "PEPMASS=500\nTITLE=a\nTITLE=b\n100 10",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let input = tmp.path().join("bad.mgf");
        std::fs::write(&input, format!("BEGIN IONS\n{body}\nEND IONS\n")).unwrap();
        let result = binary()
            .arg(&input)
            .arg("-o")
            .arg(tmp.path())
            .output()
            .unwrap();
        assert!(!result.status.success(), "Accepted {body}");
        assert!(!tmp.path().join("bad.mzML").exists());
        assert!(!std::fs::read_dir(tmp.path()).unwrap().any(|v| {
            v.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".msconvert-rs-")
        }));
    }
}

#[test]
fn malformed_xml_dtd_and_count_disagreement_are_rejected() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(
        binary()
            .arg(fixture())
            .arg("-o")
            .arg(tmp.path())
            .output()
            .unwrap()
            .status
            .success()
    );
    let valid = std::fs::read_to_string(tmp.path().join("two.mzML")).unwrap();
    let list = valid.find("<spectrumList").unwrap();
    let count_start = list + valid[list..].find("count=\"2\"").unwrap();
    let mut mismatch = valid.clone();
    mismatch.replace_range(count_start..count_start + 9, "count=\"3\"");
    let end_decl = valid.find("?>").unwrap() + 2;
    let mut dtd = valid.clone();
    dtd.insert_str(end_decl, "\n<!DOCTYPE mzML [<!ENTITY injected 'x'>]>");
    for (name, xml) in [
        ("count", mismatch),
        ("dtd", dtd),
        ("truncated", valid[..valid.len() / 2].to_owned()),
    ] {
        let path = tmp.path().join(format!("{name}.mzML"));
        std::fs::write(&path, xml).unwrap();
        let result = binary()
            .arg(&path)
            .arg("-o")
            .arg(tmp.path().join("out"))
            .output()
            .unwrap();
        assert!(!result.status.success(), "Accepted {name}");
        assert!(!tmp.path().join(format!("out/{name}.mzML")).exists());
    }
}

#[test]
fn ms2_validation_and_gzip() {
    let tmp = tempfile::tempdir().unwrap();
    let output = binary()
        .arg(fixture())
        .args(["--ms2", "--gzip", "-o"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let check = binary()
        .arg("validate")
        .arg(tmp.path().join("two.ms2.gz"))
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&check.stdout).unwrap();
    assert_eq!(result["spectra"], 2);
    assert_eq!(result["peaks"], 4);
    let bad = tmp.path().join("bad.ms2");
    std::fs::write(&bad, "S\t1\t1\t500\n100 NaN\n").unwrap();
    assert!(
        !binary()
            .arg("validate")
            .arg(bad)
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn failed_acquisition_does_not_stop_batch_or_replace_source() {
    let tmp = tempfile::tempdir().unwrap();
    let bad = tmp.path().join("bad.raw");
    let bytes = b"not a RAW file";
    std::fs::write(&bad, bytes).unwrap();
    let out = tmp.path().join("out");
    let result = binary()
        .arg(&bad)
        .arg(fixture())
        .args(["--json", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(3));
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["results"][0]["status"], "failed");
    assert_eq!(report["results"][1]["status"], "success");
    assert!(!out.join("bad.mzML").exists());
    assert!(out.join("two.mzML").exists());
    assert_eq!(std::fs::read(&bad).unwrap(), bytes);
    let own = tmp.path().join("self.mgf");
    std::fs::copy(fixture(), &own).unwrap();
    let before = std::fs::read(&own).unwrap();
    assert!(
        !binary()
            .arg(&own)
            .args(["--mgf", "--overwrite", "-o"])
            .arg(tmp.path())
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(before, std::fs::read(&own).unwrap());
}

#[test]
fn unfiltered_mzml_preserves_chromatograms() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(
        binary()
            .arg(fixture())
            .arg("-o")
            .arg(tmp.path())
            .output()
            .unwrap()
            .status
            .success()
    );
    let out = tmp.path().join("copy");
    let result = binary()
        .arg(tmp.path().join("two.mzML"))
        .args(["--json", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["results"][0]["report"]["chromatograms_written"], 2);
    let xml = std::fs::read_to_string(out.join("two.mzML")).unwrap();
    assert_eq!(xml.matches("<chromatogram ").count(), 2);
}

#[test]
fn nested_output_rejection_does_not_modify_acquisition() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("sample.d");
    std::fs::create_dir(&source).unwrap();
    let nested = source.join("new/nested");
    let result = binary()
        .arg(&source)
        .arg("-o")
        .arg(&nested)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!source.join("new").exists());
}

#[test]
fn spectrum_indexes_point_at_exact_opening_tags() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(
        binary()
            .arg(fixture())
            .arg("-o")
            .arg(tmp.path())
            .output()
            .unwrap()
            .status
            .success()
    );
    let bytes = std::fs::read(tmp.path().join("two.mzML")).unwrap();
    let xml = std::str::from_utf8(&bytes).unwrap();
    let mut count = 0;
    for record in xml.split("<offset ").skip(1) {
        let offset: usize = record
            .split_once('>')
            .unwrap()
            .1
            .split_once('<')
            .unwrap()
            .0
            .parse()
            .unwrap();
        assert!(
            bytes[offset..].starts_with(b"<spectrum ")
                || bytes[offset..].starts_with(b"<chromatogram ")
        );
        count += 1;
    }
    assert_eq!(count, 4);
}

#[test]
fn filtered_precursor_reference_is_removed_and_recorded() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(
        binary()
            .arg(fixture())
            .arg("-o")
            .arg(tmp.path())
            .output()
            .unwrap()
            .status
            .success()
    );
    let source = tmp.path().join("two.mzML");
    let xml = std::fs::read_to_string(&source).unwrap();
    let linked = xml.replace("<precursor>", "<precursor spectrumRef=\"sample scan 1\">");
    assert_ne!(linked, xml);
    std::fs::write(&source, linked).unwrap();
    let result = binary()
        .arg(&source)
        .args(["--filter", "scanTime 100 130", "-o"])
        .arg(tmp.path().join("selected"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let out = std::fs::read_to_string(tmp.path().join("selected/two.mzML")).unwrap();
    assert!(!out.contains("spectrumRef=\"sample scan 1\""));
    assert!(out.contains("source precursor spectrum omitted from output"));
}
