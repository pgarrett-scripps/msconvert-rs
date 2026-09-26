#![cfg(unix)]

use std::{ffi::CString, os::unix::net::UnixListener, process::Command};

#[test]
fn preflight_rejects_fifo_without_waiting_for_reader_timeout() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("source.mgf");
    let name = CString::new(input.as_os_str().as_encoded_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    let output = temp.path().join("output");
    let result = Command::new(env!("CARGO_BIN_EXE_msconvert-rs"))
        .arg(&input)
        .args(["--dry-run", "--json", "--timeout-seconds", "1", "-o"])
        .arg(&output)
        .output()
        .unwrap();
    assert!(!result.status.success());
    let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(value["error"]["code"], "INVALID_DATA");
    assert_eq!(
        value["error"]["message"],
        "Input must be a regular file or acquisition directory"
    );
    assert!(!output.exists());
}

#[test]
fn core_preflight_rejects_special_file_before_opening_reader() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("source.mgf");
    let _socket = UnixListener::bind(&input).unwrap();
    let error =
        msconvert_rs_core::preflight::plan(&input, &msconvert_rs_core::Options::default(), true)
            .unwrap_err();
    assert_eq!(
        error.to_string(),
        "Input must be a regular file or acquisition directory"
    );
}
