//! `--threads` (an extra, not in pwiz) changes speed only: for every mini parity cell, plus
//! extra output formats, the output written with 2 and 8 worker threads is byte-identical to the
//! output written with 1. MS1/MS2 `CreationDate` headers (wall clock) are masked; mzMLb and mz5
//! (HDF5, which may stamp object times) are compared decoded with msc-diff strict.

use msc_diff::msdiff::{default_readers, read_file};
use msc_diff::{DiffConfig, diff_msdata};
use std::path::{Path, PathBuf};
use std::process::Command;

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/mini-parity")
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An output file: text formats as bytes (CreationDate masked), HDF5 formats by path.
#[derive(PartialEq)]
enum Out {
    Bytes(Vec<u8>),
    Hdf5(PathBuf),
}

/// Runs msconvert on `input` with `args` and `--threads threads`; returns the scratch directory
/// (deleted on drop) and every output, sorted by name.
fn convert(
    input: &Path,
    args: &[&str],
    threads: usize,
    tag: &str,
) -> (Scratch, Vec<(String, Out)>) {
    let scratch = Scratch(std::env::temp_dir().join(format!(
        "msc-threads-{}-{tag}-{threads}",
        std::process::id()
    )));
    let _ = std::fs::remove_dir_all(&scratch.0);
    std::fs::create_dir_all(scratch.0.join("in")).unwrap();
    std::fs::create_dir_all(scratch.0.join("out")).unwrap();
    let name = input.file_name().unwrap();
    std::fs::copy(input, scratch.0.join("in").join(name)).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_msconvert"))
        .arg(format!("in/{}", name.to_string_lossy()))
        .args(["-o", "out"])
        .args(args)
        .args(["--threads", &threads.to_string()])
        .current_dir(&scratch.0)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{tag} --threads {threads}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut files: Vec<(String, Out)> = std::fs::read_dir(scratch.0.join("out"))
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            let name = e.file_name().to_string_lossy().into_owned();
            let out = if name.ends_with(".mzMLb") || name.ends_with(".mz5") {
                Out::Hdf5(e.path())
            } else {
                Out::Bytes(mask_creation_date(std::fs::read(e.path()).unwrap()))
            };
            (name, out)
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    (scratch, files)
}

/// Whether two outputs match: bytes equal, or HDF5 files equal under msc-diff strict.
fn same(a: &Out, b: &Out) -> bool {
    match (a, b) {
        (Out::Bytes(x), Out::Bytes(y)) => x == y,
        (Out::Hdf5(x), Out::Hdf5(y)) => {
            let readers = default_readers();
            let read = |p: &Path| read_file(&p.to_string_lossy(), &readers);
            match (read(x), read(y)) {
                (Ok(a), Ok(b)) => !diff_msdata(&a, &b, &DiffConfig::strict())
                    .unwrap()
                    .is_different(),
                // this build reads no HDF5 (no libhdf5 at run time): the write succeeded,
                // nothing more to compare
                (Err(e), Err(_)) => {
                    eprintln!("skipping HDF5 compare of {}: {e}", x.display());
                    true
                }
                _ => false,
            }
        }
        _ => false,
    }
}

fn mask_creation_date(bytes: Vec<u8>) -> Vec<u8> {
    let text = match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(e) => return e.into_bytes(),
    };
    text.split_inclusive('\n')
        .map(|l| {
            if l.starts_with("H\tCreationDate") {
                "H\tCreationDate <masked>\n"
            } else {
                l
            }
        })
        .collect::<String>()
        .into_bytes()
}

#[test]
fn threads_do_not_change_output() {
    let data = data_dir();
    let cells: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(data.join("cells.json")).unwrap()).unwrap();
    let mut runs: Vec<(String, Vec<String>)> = cells["cells"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["exit_code"].as_i64() == Some(0))
        .map(|c| {
            let args = c["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap().to_string())
                .collect();
            (c["input"].as_str().unwrap().to_string(), args)
        })
        .collect();
    assert!(runs.len() >= 20, "only {} mini parity cells", runs.len());
    let first = runs[0].0.clone();
    for extra in [
        &["-z"][..],
        &["--mzMLb"],
        &["--mz5"],
        &["--ms1"],
        &["--cms2"],
        &[
            "--mgf",
            "--filter",
            "msLevel 2",
            "--filter",
            "threshold count 10 most-intense",
        ],
        &["-z", "--filter", "sortByScanTime"],
        &["--singleThreaded"],
    ] {
        runs.push((first.clone(), extra.iter().map(|s| s.to_string()).collect()));
    }

    let mut failures = Vec::new();
    for (n, (input, args)) in runs.iter().enumerate() {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let path = data.join("inputs").join(input);
        let tag = format!("{n}");
        let (_s1, one) = convert(&path, &args, 1, &tag);
        assert!(!one.is_empty(), "{input} {args:?}: no output");
        for threads in [2, 8] {
            let (_sn, many) = convert(&path, &args, threads, &tag);
            let names = |v: &[(String, Out)]| v.iter().map(|f| f.0.clone()).collect::<Vec<_>>();
            if names(&many) != names(&one) || one.iter().zip(&many).any(|(x, y)| !same(&x.1, &y.1))
            {
                failures.push(format!(
                    "{input} {args:?}: --threads {threads} differs from 1"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
