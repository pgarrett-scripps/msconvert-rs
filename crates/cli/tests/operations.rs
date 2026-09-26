use std::{path::PathBuf, process::Command};
fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_msconvert-rs"))
}
fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/two.mgf")
}
fn json(bytes: &[u8]) -> serde_json::Value {
    serde_json::from_slice(bytes).unwrap()
}
#[test]
fn report_in_new_output_and_custom_filename() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("new/nested");
    let r = binary()
        .arg(fixture())
        .arg("-o")
        .arg(&out)
        .args(["--outfile", "custom.mzML", "--report"])
        .arg(out.join("report.json"))
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    assert!(out.join("custom.mzML").is_file());
    assert_eq!(
        json(&std::fs::read(out.join("report.json")).unwrap())["results"][0]["status"],
        "success"
    );
}
#[test]
fn dry_run_is_read_only_and_its_recipe_executes() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("future");
    let r = binary()
        .arg(fixture())
        .args(["--dry-run", "--json", "--filter", "scanTime [60,90]", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    assert!(!out.exists());
    let recipe = tmp.path().join("recipe.json");
    std::fs::write(
        &recipe,
        serde_json::to_vec(&json(&r.stdout)["recipe"]).unwrap(),
    )
    .unwrap();
    let run = binary()
        .arg("--recipe")
        .arg(&recipe)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        json(&run.stdout)["results"][0]["report"]["spectra_written"],
        1
    );
    assert!(
        !binary()
            .arg("--recipe")
            .arg(recipe)
            .arg("--mgf")
            .output()
            .unwrap()
            .status
            .success()
    );
}
#[test]
fn filelist_and_config_paths_are_relative_to_their_files() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::copy(fixture(), tmp.path().join("sample with spaces.mgf")).unwrap();
    std::fs::write(
        tmp.path().join("files.txt"),
        "# list\n\"sample with spaces.mgf\"\n",
    )
    .unwrap();
    std::fs::write(
        tmp.path().join("recipe.cfg"),
        "filelist=files.txt\noutdir=converted\nmzML=true\nzlib=off\nfilter=scanTime [60,90]\n",
    )
    .unwrap();
    let run = binary()
        .arg("-c")
        .arg(tmp.path().join("recipe.cfg"))
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        json(&run.stdout)["results"][0]["report"]["spectra_written"],
        1
    );
    assert!(
        tmp.path()
            .join("converted/sample with spaces.mzML")
            .exists()
    );
    std::fs::write(tmp.path().join("bad.cfg"), "unknown-option=true\n").unwrap();
    assert!(
        !binary()
            .arg("-c")
            .arg(tmp.path().join("bad.cfg"))
            .output()
            .unwrap()
            .status
            .success()
    );
}
#[test]
fn parallel_batch_reports_every_input_in_request_order() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a.mgf");
    let b = tmp.path().join("b.mgf");
    std::fs::copy(fixture(), &a).unwrap();
    std::fs::copy(fixture(), &b).unwrap();
    let run = binary()
        .arg(&b)
        .arg(&a)
        .args(["--jobs", "2", "--json", "--progress-jsonl", "-o"])
        .arg(tmp.path().join("out"))
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let report = json(&run.stdout);
    assert_eq!(report["results"].as_array().unwrap().len(), 2);
    assert_eq!(
        report["results"][0]["report"]["input"],
        std::fs::canonicalize(&b)
            .unwrap()
            .to_string_lossy()
            .as_ref()
    );
    assert_eq!(
        report["results"][1]["report"]["input"],
        std::fs::canonicalize(&a)
            .unwrap()
            .to_string_lossy()
            .as_ref()
    );
    let events: Vec<_> = String::from_utf8(run.stderr)
        .unwrap()
        .lines()
        .map(|line| json(line.as_bytes()))
        .collect();
    assert!(events.iter().any(|v| v["event"]["stage"] == "completed"));
    assert!(events.iter().any(|v| v["event"]["stage"] == "writing"));
}
#[test]
fn fail_fast_accounts_for_unscheduled_inputs() {
    let tmp = tempfile::tempdir().unwrap();
    let bad = tmp.path().join("bad.raw");
    std::fs::write(&bad, "invalid").unwrap();
    let run = binary()
        .arg(&bad)
        .arg(fixture())
        .args(["--fail-fast", "--json", "-o"])
        .arg(tmp.path().join("out"))
        .output()
        .unwrap();
    assert!(!run.status.success());
    let report = json(&run.stdout);
    assert_eq!(report["results"][0]["status"], "failed");
    assert_eq!(report["results"][1]["status"], "not_started");
    assert_eq!(report["results"][1]["reason"], "fail_fast");
}
#[test]
fn temporary_limit_prevents_publication_and_cleans_stage() {
    let tmp = tempfile::tempdir().unwrap();
    let run = binary()
        .arg(fixture())
        .args(["--max-temp-bytes", "1", "--json", "-o"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert_eq!(json(&run.stdout)["results"][0]["error_code"], "TEMP_LIMIT");
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
}
#[test]
fn decompression_limit_applies_to_conversion_and_validation() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(
        binary()
            .arg(fixture())
            .args(["--gzip", "-o"])
            .arg(tmp.path())
            .output()
            .unwrap()
            .status
            .success()
    );
    let input = tmp.path().join("two.mzML.gz");
    let check = binary()
        .arg("validate")
        .arg(&input)
        .args(["--max-decompressed-bytes", "8", "--json"])
        .output()
        .unwrap();
    assert!(!check.status.success());
    let out = tmp.path().join("limited");
    let run = binary()
        .arg(&input)
        .args(["--max-decompressed-bytes", "8", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert!(!out.join("two.mzML").exists());
}
#[test]
fn inspect_and_validate_are_worker_isolated() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("bad.raw");
    std::fs::write(&input, "truncated RAW").unwrap();
    for command in ["inspect", "validate"] {
        let run = binary()
            .arg(command)
            .arg(&input)
            .arg("--json")
            .output()
            .unwrap();
        assert!(!run.status.success());
        let value = json(&run.stdout);
        assert_eq!(value["status"], "failed");
        assert!(value["error"]["code"].is_string());
    }
}
#[test]
fn experimental_processing_requires_explicit_opt_in() {
    let tmp = tempfile::tempdir().unwrap();
    let run = binary()
        .arg(fixture())
        .args(["--filter", "peakPicking native-local-max", "-o"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert!(!tmp.path().join("two.mzML").exists());
    let help = binary()
        .args(["--help-filter", "threshold"])
        .output()
        .unwrap();
    assert!(help.status.success());
    assert_eq!(json(&help.stdout)[0]["name"], "threshold");
}
#[test]
fn binary_precision_flags_are_recorded_and_applied() {
    let tmp = tempfile::tempdir().unwrap();
    let run = binary()
        .arg(fixture())
        .args(["--mz64", "--inten32", "--json", "-o"])
        .arg(tmp.path())
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let value = json(&run.stdout);
    assert_eq!(value["results"][0]["report"]["options"]["mz_precision"], 64);
    assert_eq!(
        value["results"][0]["report"]["options"]["intensity_precision"],
        32
    );
    let xml = std::fs::read_to_string(tmp.path().join("two.mzML")).unwrap();
    assert!(xml.contains("32-bit float"));
    assert!(
        !binary()
            .arg(fixture())
            .args(["--mgf", "--32", "-o"])
            .arg(tmp.path().join("bad"))
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn ms2_validation_enforces_peak_and_decompression_budgets() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(
        binary()
            .arg(fixture())
            .args(["--ms2", "--gzip", "-o"])
            .arg(tmp.path())
            .output()
            .unwrap()
            .status
            .success()
    );
    let path = tmp.path().join("two.ms2.gz");
    for (flag, value) in [
        ("--max-peaks-per-spectrum", "1"),
        ("--max-decompressed-bytes", "8"),
    ] {
        let run = binary()
            .arg("validate")
            .arg(&path)
            .args([flag, value, "--json"])
            .output()
            .unwrap();
        assert!(!run.status.success());
        assert_eq!(json(&run.stdout)["error"]["code"], "RESOURCE_LIMIT");
    }
}
