//! `rawbridge convert <args>` and the `msconvert` feature binary (`--features msconvert-bin`)
//! run the same code path: on every mini parity cell both write the same files, byte for byte,
//! with the same exit code, stdout and stderr. MS1/MS2 `CreationDate` headers (wall clock) are
//! the only text masked.
//!
//! Both run as the oracle did: cwd holds `in/<input>`, argv `in/<input> -o out ARGS`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/mini-parity")
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn mask_creation_date(bytes: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|&b| b == b'\n') {
        if line.starts_with(b"H\tCreationDate") {
            out.extend_from_slice(b"H\tCreationDate <masked>\n");
        } else {
            out.extend_from_slice(line);
        }
    }
    out
}

/// Runs one command in a fresh scratch dir; returns its output and the files it wrote. Both
/// commands of a cell run in the same directory path (one after the other), because the mzML
/// `sourceFile/@location` names it.
fn run(
    n: usize,
    input: &str,
    args: &[&str],
    cmd: &mut Command,
) -> (Output, Vec<(String, Vec<u8>)>) {
    let dir = std::env::temp_dir().join(format!("rb-convert-eq-{}-{n}", std::process::id()));
    let scratch = Scratch(dir.clone());
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("in")).unwrap();
    std::fs::create_dir_all(dir.join("out")).unwrap();
    std::fs::copy(
        data_dir().join("inputs").join(input),
        dir.join("in").join(input),
    )
    .unwrap();
    let output = cmd
        .arg(format!("in/{input}"))
        .args(["-o", "out"])
        .args(args)
        .current_dir(&dir)
        .output()
        .unwrap();
    let mut files: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir.join("out"))
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            let name = e.file_name().to_string_lossy().into_owned();
            (name, mask_creation_date(std::fs::read(e.path()).unwrap()))
        })
        .collect();
    files.sort();
    drop(scratch);
    (output, files)
}

#[test]
fn convert_equals_msconvert() {
    let cells: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(data_dir().join("cells.json")).unwrap())
            .unwrap();
    let cells = cells["cells"].as_array().unwrap();
    assert!(!cells.is_empty());
    let mut failures = Vec::new();
    let mut files_compared = 0;

    for (n, cell) in cells.iter().enumerate() {
        let key = format!(
            "{}::{}",
            cell["fixture"].as_str().unwrap(),
            cell["cell"].as_str().unwrap()
        );
        let input = cell["input"].as_str().unwrap();
        let args: Vec<&str> = cell["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap())
            .collect();

        let mut rb = Command::new(env!("CARGO_BIN_EXE_rawbridge"));
        rb.arg("convert");
        let (rb_out, rb_files) = run(n, input, &args, &mut rb);
        let mut msc = Command::new(env!("CARGO_BIN_EXE_msconvert"));
        let (msc_out, msc_files) = run(n, input, &args, &mut msc);

        if rb_out.status.code() != msc_out.status.code() {
            failures.push(format!(
                "{key}: exit code rawbridge convert {:?}, msconvert {:?}",
                rb_out.status.code(),
                msc_out.status.code()
            ));
        }
        if rb_out.stdout != msc_out.stdout || rb_out.stderr != msc_out.stderr {
            failures.push(format!("{key}: console output differs"));
        }
        let names = |f: &[(String, Vec<u8>)]| f.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
        if names(&rb_files) != names(&msc_files) {
            failures.push(format!(
                "{key}: files rawbridge convert {:?}, msconvert {:?}",
                names(&rb_files),
                names(&msc_files)
            ));
            continue;
        }
        for ((name, a), (_, b)) in rb_files.iter().zip(&msc_files) {
            files_compared += 1;
            if a != b {
                failures.push(format!("{key}/{name}: bytes differ"));
            }
        }
    }
    assert!(files_compared > 0, "no output files compared");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
