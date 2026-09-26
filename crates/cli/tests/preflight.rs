use std::{fs, process::Command};
fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_msconvert-rs"))
}
fn mgf(count: usize, last_missing: bool) -> String {
    (0..count)
        .map(|i| {
            format!(
                "BEGIN IONS\nTITLE=scan={}\nPEPMASS=500\n{}100 10\nEND IONS\n",
                i + 1,
                if last_missing && i + 1 == count {
                    String::new()
                } else {
                    "RTINSECONDS=60\n".into()
                }
            )
        })
        .collect()
}
#[test]
fn sampled_preflight_does_not_claim_unseen_spectra_are_valid() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("source.mgf");
    fs::write(&input, mgf(33, true)).unwrap();
    let output = temp.path().join("future");
    let run = binary()
        .arg(&input)
        .args(["--dry-run", "--json", "--require-retention-time", "-o"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    let inspection = &value["inspections"][0];
    assert_eq!(inspection["inspection"]["spectra_examined"], 32);
    assert_eq!(inspection["inspection"]["complete"], false);
    assert_eq!(inspection["conversion_guaranteed"], false);
    assert!(!output.exists());
    let run = binary()
        .arg(&input)
        .args([
            "--dry-run",
            "--preflight-full",
            "--json",
            "--require-retention-time",
            "-o",
        ])
        .arg(&output)
        .output()
        .unwrap();
    assert!(!run.status.success());
    let value: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(value["status"], "blocked");
    assert_eq!(
        value["inspections"][0]["blockers"][0]["code"],
        "REQUIRED_RETENTION_TIME_ABSENT"
    );
    assert!(!output.exists());
}
#[test]
fn preflight_reports_losses_and_unsupported_reader_without_writes() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("source.mgf");
    fs::write(&input, mgf(1, false)).unwrap();
    let run = binary()
        .arg(&input)
        .args(["--dry-run", "--ms2", "--json"])
        .output()
        .unwrap();
    assert!(run.status.success());
    let value: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(
        value["inspections"][0]["losses"][0]["code"],
        "REDUCED_TEXT_METADATA"
    );
    let bad = temp.path().join("unknown.blob");
    fs::write(&bad, "bad").unwrap();
    let run = binary()
        .arg(&bad)
        .args(["--dry-run", "--json"])
        .output()
        .unwrap();
    assert!(!run.status.success());
    let value: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(
        value["inspections"][0]["blockers"][0]["code"],
        "READER_PREFLIGHT_FAILED"
    );
}
#[test]
fn ms1_selection_and_compression_policy_are_explicit() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("source.mgf");
    fs::write(&input, mgf(1, false)).unwrap();
    let run = binary()
        .arg(&input)
        .args(["--ms1", "--dry-run", "--json"])
        .output()
        .unwrap();
    assert!(!run.status.success());
    let value: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(
        value["inspections"][0]["blockers"][0]["code"],
        "NO_SPECTRA_SELECTED"
    );
    assert!(
        !binary()
            .arg(&input)
            .args(["--compression-level", "10", "--dry-run"])
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        !binary()
            .arg(&input)
            .args(["--compression-level", "1", "--no-zlib", "--dry-run"])
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn full_preflight_rejects_duplicate_native_identity() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("duplicate.mgf");
    std::fs::write(&input, mgf(2, false).replace("scan=2", "scan=1")).unwrap();
    let run = binary()
        .arg(&input)
        .args(["--dry-run", "--preflight-full", "--json"])
        .output()
        .unwrap();
    assert!(!run.status.success());
    let value: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert!(
        value["inspections"][0]["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["code"] == "DUPLICATE_NATIVE_ID")
    );
}

#[test]
fn sample_boundary_does_not_claim_eof() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("trailing.mgf");
    fs::write(&input, mgf(32, false) + "invalid trailing text\n").unwrap();
    let run = binary()
        .arg(&input)
        .args(["--dry-run", "--json"])
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(value["inspections"][0]["inspection"]["complete"], false);
    let run = binary()
        .arg(&input)
        .args(["--dry-run", "--preflight-full", "--json"])
        .output()
        .unwrap();
    assert!(!run.status.success());
}

#[test]
fn full_preflight_checks_copied_chromatograms() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("negative.mzML");
    fs::write(
        &input,
        include_bytes!("fixtures/negative-chromatogram.mzML"),
    )
    .unwrap();
    let run = binary()
        .arg(&input)
        .args(["--dry-run", "--preflight-full", "--json"])
        .output()
        .unwrap();
    assert!(!run.status.success());
    let value: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert!(
        value["inspections"][0]["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["code"] == "INVALID_CHROMATOGRAM")
    );
    assert_eq!(
        value["inspections"][0]["inspection"]["chromatograms_examined"],
        1
    );
    let run = binary()
        .arg(&input)
        .args(["--dry-run", "--json"])
        .output()
        .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(
        value["inspections"][0]["inspection"]["chromatograms_complete"],
        false
    );
}
