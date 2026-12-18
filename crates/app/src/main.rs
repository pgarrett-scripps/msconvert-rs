//! `rawbridge`: the rawbridge command line.
//!
//! - `rawbridge convert <msconvert args>`: ProteoWizard msconvert 3.0.26121, same flags and
//!   same output (the code path of the `msconvert-bin` feature binary).
//! - `rawbridge info <file>...`: detected format and spectrum count, via `rawbridge::open`.
//! - `rawbridge --version`.

use std::ffi::OsString;
use std::io::Write;

const USAGE: &str = "\
rawbridge: open mass-spec instrument files without vendor software

Usage:
  rawbridge convert <msconvert arguments>   convert like ProteoWizard msconvert 3.0.26121
                                            (`rawbridge convert --help` lists the flags)
  rawbridge info <file>...                  detected format and spectrum count
  rawbridge --version                       print the version
  rawbridge --help                          print this help
";

fn info(paths: &[OsString]) -> i32 {
    if paths.is_empty() {
        eprintln!("rawbridge info: give at least one file");
        return 1;
    }
    let mut code = 0;
    let mut out = std::io::stdout().lock();
    for p in paths {
        match rawbridge::open(p) {
            Ok(run) => {
                let _ = writeln!(
                    out,
                    "{}\t{}\t{} spectra",
                    p.to_string_lossy(),
                    run.format(),
                    run.len()
                );
            }
            Err(e) => {
                eprintln!("rawbridge info: {}: {e}", p.to_string_lossy());
                code = 1;
            }
        }
    }
    code
}

fn main() {
    let argv: Vec<OsString> = std::env::args_os().collect();
    let code = match argv.get(1).and_then(|a| a.to_str()) {
        Some("convert") => {
            let mut inner = Vec::with_capacity(argv.len() - 1);
            inner.push(OsString::from("rawbridge convert"));
            inner.extend_from_slice(&argv[2..]);
            rawbridge_cli::msconvert_main(&inner)
        }
        Some("info") => info(&argv[2..]),
        Some("--version" | "-V") => {
            println!("rawbridge {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("--help" | "-h" | "help") => {
            print!("{USAGE}");
            0
        }
        Some(other) => {
            eprint!("rawbridge: unknown command '{other}'\n\n{USAGE}");
            1
        }
        None => {
            eprint!("{USAGE}");
            1
        }
    };
    std::process::exit(code);
}
