use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_msconvert-rs"))
}
fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/two.mgf")
}
fn no_staging(path: &std::path::Path) {
    assert!(fs::read_dir(path).unwrap().all(|e| {
        !e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".msconvert-rs-")
    }));
}
#[test]
fn oversized_internal_request_is_rejected() {
    let mut child = binary()
        .arg("__worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let _ = input.write_all(&vec![b' '; 1024 * 1024 + 1]);
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success());
    let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("protocol limit")
    );
}
#[test]
fn internal_request_validates_processing_options() {
    let options = msconvert_rs_core::Options {
        filters: vec![msconvert_rs_core::filters::Filter::NativeCentroid {
            minimum_intensity: 0.,
        }],
        ..Default::default()
    };
    let request = serde_json::json!({"operation":"inspect","input":fixture(),"options":options});
    let mut child = binary()
        .arg("__worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), &request).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success());
    let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        error["error"]["message"]
            .as_str()
            .unwrap()
            .contains("allow-experimental")
    );
}
#[test]
fn competing_publishers_cannot_replace_the_winner() {
    let temp = tempfile::tempdir().unwrap();
    let spawn = || {
        binary()
            .arg(fixture())
            .args(["--json", "-o"])
            .arg(temp.path())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let a = spawn();
    let b = spawn();
    let a = a.wait_with_output().unwrap();
    let b = b.wait_with_output().unwrap();
    assert_ne!(
        a.status.success(),
        b.status.success(),
        "exactly one publisher must succeed"
    );
    assert!(
        binary()
            .arg("validate")
            .arg(temp.path().join("two.mzML"))
            .output()
            .unwrap()
            .status
            .success()
    );
    no_staging(temp.path());
}
#[test]
fn failed_overwrite_preserves_previous_output() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("broken.raw");
    let out = temp.path().join("existing.mzML");
    fs::write(&input, "bad RAW").unwrap();
    fs::write(&out, "previous bytes").unwrap();
    let output = binary()
        .arg(&input)
        .args(["--overwrite", "--outfile", "existing.mzML", "--json", "-o"])
        .arg(temp.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(fs::read_to_string(&out).unwrap(), "previous bytes");
    no_staging(temp.path());
}
#[test]
fn memory_limit_failure_cleans_staging() {
    let temp = tempfile::tempdir().unwrap();
    let output = binary()
        .arg(fixture())
        .args(["--max-memory-mb", "1", "--json", "-o"])
        .arg(temp.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!temp.path().join("two.mzML").exists());
    no_staging(temp.path());
}

#[cfg(unix)]
mod interruption {
    use super::*;
    use std::{
        io::{BufRead, BufReader, BufWriter},
        sync::mpsc,
        time::Duration,
    };
    struct Guard(std::process::Child);
    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    fn acquisition(path: &std::path::Path) {
        let mut file = BufWriter::new(fs::File::create(path).unwrap());
        for index in 0..100000 {
            writeln!(file, "BEGIN IONS\nTITLE=scan={index}\nPEPMASS=500\nRTINSECONDS=1\n100.1 10.1\n200.2 20.2\nEND IONS").unwrap();
        }
    }
    fn start(temp: &std::path::Path, timeout: &str) -> (Guard, mpsc::Receiver<String>) {
        let input = temp.join("large.mgf");
        acquisition(&input);
        let mut child = binary()
            .arg(&input)
            .args([
                "--json",
                "--progress-jsonl",
                "--timeout-seconds",
                timeout,
                "-o",
            ])
            .arg(temp.join("out"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = child.stderr.take().unwrap();
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        (Guard(child), receive)
    }
    fn wait_hashing(events: &mpsc::Receiver<String>) {
        loop {
            let line = events
                .recv_timeout(Duration::from_secs(15))
                .expect("worker did not reach hashing");
            if let Ok(event) = serde_json::from_str::<serde_json::Value>(&line)
                && event["event"]["stage"] == "hashing"
            {
                break;
            }
        }
    }
    fn finish(
        mut guard: Guard,
        events: mpsc::Receiver<String>,
        code: &str,
        temp: &std::path::Path,
    ) {
        loop {
            let line = events
                .recv_timeout(Duration::from_secs(15))
                .expect("worker did not stop");
            if let Ok(event) = serde_json::from_str::<serde_json::Value>(&line)
                && event["event"]["stage"] == "failed"
            {
                assert_eq!(event["event"]["code"], code);
                break;
            }
        }
        assert!(!guard.0.wait().unwrap().success());
        assert!(!temp.join("out/large.mzML").exists());
        no_staging(&temp.join("out"));
    }
    #[test]
    fn cancellation_during_worker_hashing_never_publishes() {
        let temp = tempfile::tempdir().unwrap();
        let (guard, events) = start(temp.path(), "20");
        wait_hashing(&events);
        assert_eq!(unsafe { libc::kill(guard.0.id() as i32, libc::SIGINT) }, 0);
        finish(guard, events, "CANCELLED", temp.path());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn deadline_kills_a_stopped_worker_without_sleep_based_races() {
        let temp = tempfile::tempdir().unwrap();
        let (guard, events) = start(temp.path(), "2");
        wait_hashing(&events);
        let mut stopped = false;
        for task in fs::read_dir(format!("/proc/{}/task", guard.0.id())).unwrap() {
            if let Ok(children) = fs::read_to_string(task.unwrap().path().join("children")) {
                for child in children
                    .split_whitespace()
                    .filter_map(|s| s.parse::<i32>().ok())
                {
                    stopped |= unsafe { libc::kill(child, libc::SIGSTOP) } == 0;
                }
            }
        }
        assert!(stopped, "No worker process was observed");
        finish(guard, events, "TIMEOUT", temp.path());
    }
}
