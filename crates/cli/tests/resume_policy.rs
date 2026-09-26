use serde_json::Value;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
fn run(inputs: &[&Path], output: &Path, checkpoint: Option<&Path>, flags: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_msconvert-rs"));
    c.args(inputs)
        .arg("-o")
        .arg(output)
        .arg("--json")
        .args(flags);
    if let Some(p) = checkpoint {
        c.arg("--checkpoint").arg(p);
    }
    c.output().unwrap()
}
fn mgf() -> &'static str {
    "BEGIN IONS\nTITLE=one\nPEPMASS=500\nCHARGE=2+\nRTINSECONDS=60\n100 20\nEND IONS\n"
}
fn value(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap()
}
#[test]
fn resumes_successes_and_retries_failed_acquisitions() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    let a = d.join("a.mgf");
    let b = d.join("b.mgf");
    let out = d.join("out");
    let cp = d.join("batch.json");
    fs::write(&a, mgf()).unwrap();
    fs::write(&b, "broken").unwrap();
    let first = run(&[&a, &b], &out, Some(&cp), &[]);
    assert_eq!(first.status.code(), Some(3));
    let before = fs::read(out.join("a.mzML")).unwrap();
    fs::write(&b, mgf()).unwrap();
    let resumed = run(&[&a, &b], &out, Some(&cp), &["--resume", "--jobs", "2"]);
    assert!(
        resumed.status.success(),
        "{}",
        String::from_utf8_lossy(&resumed.stderr)
    );
    let report = value(&resumed);
    assert_eq!(report["results"][0]["resumed"], true);
    assert_eq!(report["results"][1]["resumed"], false);
    assert_eq!(before, fs::read(out.join("a.mzML")).unwrap());
}
#[test]
fn changed_bytes_never_count_as_verified_success() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    let input = d.join("a.mgf");
    let out = d.join("out");
    let cp = d.join("batch.json");
    fs::write(&input, mgf()).unwrap();
    assert!(run(&[&input], &out, Some(&cp), &[]).status.success());
    let file = out.join("a.mzML");
    let mut bytes = fs::read(&file).unwrap();
    bytes[10] ^= 1;
    fs::write(&file, bytes).unwrap();
    assert!(
        !run(&[&input], &out, Some(&cp), &["--resume"])
            .status
            .success()
    );
    let rerun = run(&[&input], &out, Some(&cp), &["--resume", "--overwrite"]);
    assert!(rerun.status.success());
    assert_eq!(value(&rerun)["results"][0]["resumed"], false);
    fs::write(&input, mgf().replace("100 20", "100 21")).unwrap();
    assert!(
        !run(&[&input], &out, Some(&cp), &["--resume"])
            .status
            .success()
    );
}
#[test]
fn rejects_changed_recipe_executable_and_checkpoint_aliases() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    let input = d.join("a.mgf");
    let out = d.join("out");
    let cp = d.join("batch.json");
    fs::write(&input, mgf()).unwrap();
    assert!(run(&[&input], &out, Some(&cp), &[]).status.success());
    assert!(
        !run(
            &[&input],
            &out,
            Some(&cp),
            &["--resume", "--compression-level", "1"]
        )
        .status
        .success()
    );
    let mut manifest: Value = serde_json::from_slice(&fs::read(&cp).unwrap()).unwrap();
    manifest["identity"]["executable_sha256"] = "not-the-executable".into();
    fs::write(&cp, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert!(
        !run(&[&input], &out, Some(&cp), &["--resume"])
            .status
            .success()
    );
    let safe = d.join("other");
    let before = fs::read(&input).unwrap();
    assert!(!run(&[&input], &safe, Some(&input), &[]).status.success());
    assert_eq!(before, fs::read(&input).unwrap());
    assert!(
        !run(&[&input], &safe, Some(&safe.join("a.mzML")), &[])
            .status
            .success()
    );
}
#[test]
fn policies_apply_in_preflight_and_conversion_without_publishing() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    let input = d.join("a.mgf");
    let out = d.join("out");
    fs::write(&input, mgf()).unwrap();
    for flags in [
        vec!["--require-field", "precursor-isolation"],
        vec![
            "--require-field",
            "precursor-isolation",
            "--dry-run",
            "--preflight-full",
        ],
    ] {
        let result = run(&[&input], &out, None, &flags);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stdout).contains("LOSS_POLICY_VIOLATION"));
        assert!(!out.join("a.mzML").exists());
    }
    assert!(
        run(
            &[&input],
            &out,
            None,
            &["--require-field", "precursor-charge"]
        )
        .status
        .success()
    );
    for flags in [
        vec!["--mgf", "--forbid-loss", "reduced-text-metadata"],
        vec!["--mz32", "--forbid-loss", "precision-reduction"],
        vec!["--forbid-loss", "typo"],
    ] {
        assert!(
            !run(&[&input], &d.join("bad"), None, &flags)
                .status
                .success()
        );
    }
}
#[test]
fn policy_survives_recipe_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    let input = d.join("a.mgf");
    let out = d.join("out");
    fs::write(&input, mgf()).unwrap();
    let planned = run(
        &[&input],
        &out,
        None,
        &["--dry-run", "--require-field", "precursor-charge"],
    );
    assert!(planned.status.success());
    let p = d.join("recipe.json");
    fs::write(&p, serde_json::to_vec(&value(&planned)["recipe"]).unwrap()).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_msconvert-rs"))
        .arg("--recipe")
        .arg(&p)
        .arg("--json")
        .output()
        .unwrap();
    assert!(result.status.success());
    assert_eq!(
        value(&result)["results"][0]["report"]["options"]["loss_policy"]["require"][0],
        "precursor-charge"
    );
}

#[test]
#[cfg(unix)]
fn interrupted_batch_resumes_only_unfinished_acquisitions() {
    use std::{
        io::Write,
        process::Stdio,
        time::{Duration, Instant},
    };
    let temp = tempfile::tempdir().unwrap();
    let d = temp.path();
    let a = d.join("a.mgf");
    let b = d.join("b.mgf");
    let out = d.join("out");
    let cp = d.join("batch.json");
    fs::write(&a, mgf()).unwrap();
    let mut stream = std::io::BufWriter::new(fs::File::create(&b).unwrap());
    for i in 0..30_000 {
        writeln!(
            stream,
            "BEGIN IONS\nTITLE=scan={i}\nPEPMASS=500\nRTINSECONDS=60"
        )
        .unwrap();
        for p in 0..20 {
            writeln!(stream, "{} 20", 100 + p).unwrap();
        }
        writeln!(stream, "END IONS").unwrap();
    }
    drop(stream);
    let mut child = Command::new(env!("CARGO_BIN_EXE_msconvert-rs"))
        .args([&a, &b])
        .arg("-o")
        .arg(&out)
        .arg("--checkpoint")
        .arg(&cp)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let mut committed = false;
    while start.elapsed() < Duration::from_secs(30) {
        if fs::read(&cp)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .is_some_and(|m| m["results"][0]["status"] == "success")
        {
            committed = true;
            break;
        }
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    unsafe {
        libc::kill(child.id() as i32, libc::SIGINT);
    }
    let status = child.wait().unwrap();
    assert!(
        committed,
        "First acquisition never reached durable checkpoint"
    );
    assert_eq!(status.code(), Some(130));
    let original = fs::read(out.join("a.mzML")).unwrap();
    let result = run(&[&a, &b], &out, Some(&cp), &["--resume"]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(value(&result)["results"][0]["resumed"], true);
    assert_eq!(value(&result)["results"][1]["resumed"], false);
    assert_eq!(original, fs::read(out.join("a.mzML")).unwrap());
}
