//! The driver loop (`go`) against oracle captures of conversions, with a scripted engine that
//! replays what pwiz's `processFile` printed. Checks the per-file failure count, user-error
//! abort, status stream routing for `-o -`, and the exact console bytes around the engine.
//! Same normalisations as `oracle_contract.rs` (Wine warning line dropped, `\` in
//! `writing output file:` read as `/`, `/tmp/` redirected).

use msc_cli::{
    Config, Console, ConvertError, Engine, output_filename, parse_args, run_with_console,
};
use std::ffi::OsString;
use std::path::PathBuf;

const ORACLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/oracle");

/// What the scripted engine does for one input.
enum Script {
    /// A run converts: checksum line, writing line, trailing newline.
    Converts,
    /// The reader fails.
    ReaderFails,
    /// A filter is a user error (thrown before any status line).
    UserError(&'static str),
    /// A filter throws a runtime error for run 1.
    RunFails(&'static str),
    /// Output path equals input path.
    SamePath,
}

struct Scripted(Vec<(&'static str, Script)>);

impl Engine for Scripted {
    fn convert_file(
        &self,
        input: &str,
        config: &Config,
        console: &mut Console,
    ) -> Result<Vec<PathBuf>, ConvertError> {
        let script = &self.0.iter().find(|(n, _)| *n == input).unwrap().1;
        let out = output_filename(config, input, "source_cid_test_3scans");
        match script {
            Script::Converts => {
                console.status("calculating source file checksums\n");
                console.status(&format!("\nwriting output file: {out}\n"));
                console.status("\n");
                Ok(vec![out.into()])
            }
            Script::ReaderFails => Err(ConvertError::Failed(format!(
                "[ReaderFail]  don't know how to read {input}"
            ))),
            Script::UserError(m) => Err(ConvertError::User(m.to_string())),
            Script::RunFails(m) => {
                console.stderr(&format!("Error writing run 1:\n{m}\n"));
                console.status("\n");
                Err(ConvertError::Failed(format!(
                    "Conversion failed for 1 runs in {input}."
                )))
            }
            Script::SamePath => {
                console.status("calculating source file checksums\n");
                console.status(&format!("\nwriting output file: {out}\n"));
                if msc_cli::output_is_input(input, &out) {
                    return Err(ConvertError::User(
                        "[msconvert] Output filepath is the same as input filepath".into(),
                    ));
                }
                panic!("expected {input} and {out} to be the same file");
            }
        }
    }

    fn merge_files(
        &self,
        _: &[String],
        _: &Config,
        _: &mut Console,
    ) -> Result<usize, ConvertError> {
        unreachable!()
    }
}

fn expected(name: &str, ext: &str, tmp: &str) -> String {
    let raw = std::fs::read(format!("{ORACLE}/captured/{name}.{ext}")).unwrap();
    let text = String::from_utf8_lossy(&raw)
        .replace("/tmp/", tmp)
        .replace("\r\n", msc_cli::CONSOLE_EOL);
    text.split_inclusive('\n')
        .filter(|l| !l.starts_with("Warning: when running on Wine"))
        .map(|l| {
            if l.starts_with("writing output file: ") {
                l.replace('\\', "/")
            } else {
                l.to_string()
            }
        })
        .collect()
}

#[test]
fn driver_loop_matches_oracle() {
    let work = std::env::temp_dir().join(format!("msc-cli-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(work.join("tmp")).unwrap();
    std::fs::copy(format!("{ORACLE}/inputs/tiny.mzML"), work.join("tiny.mzML")).unwrap();
    std::fs::copy(format!("{ORACLE}/inputs/a.txt"), work.join("a.txt")).unwrap();
    std::env::set_current_dir(&work).unwrap();
    let tmp = format!("{}/", work.join("tmp").display());

    let cases: Vec<(&str, Scripted)> = vec![
        (
            "tiny_default",
            Scripted(vec![("tiny.mzML", Script::Converts)]),
        ),
        (
            "tiny_and_missing",
            Scripted(vec![
                ("tiny.mzML", Script::Converts),
                ("a.txt", Script::ReaderFails),
            ]),
        ),
        (
            "tiny_filter_unknown",
            Scripted(vec![(
                "tiny.mzML",
                Script::UserError("[SpectrumListFactory] Unknown wrapper: bogusFilter 1\n"),
            )]),
        ),
        (
            "tiny_filter_two_unknown",
            Scripted(vec![(
                "tiny.mzML",
                Script::UserError(
                    "[SpectrumListFactory] Unknown wrapper: bogusA\n[SpectrumListFactory] Unknown wrapper: bogusB\n",
                ),
            )]),
        ),
        (
            "tiny_filter_bad_arg",
            Scripted(vec![(
                "tiny.mzML",
                Script::RunFails(
                    "invalid syntax \"abc\" for IntegerSet interval; should be [Start,End], Start-End, Start- or just Start, where Start and End are integers\n",
                ),
            )]),
        ),
        (
            "tiny_runindex_nomatch",
            Scripted(vec![(
                "tiny.mzML",
                Script::UserError("[msconvert] No runs correspond to the specified indices"),
            )]),
        ),
        (
            "tiny_same_path",
            Scripted(vec![("tiny.mzML", Script::SamePath)]),
        ),
        (
            "tiny_stdout",
            Scripted(vec![("tiny.mzML", Script::Converts)]),
        ),
    ];

    let all_cases = std::fs::read_to_string(format!("{ORACLE}/cases.txt")).unwrap();
    for (name, engine) in cases {
        let line = all_cases
            .lines()
            .find(|l| l.split('|').next() == Some(name))
            .unwrap();
        let mut argv = vec![OsString::from("msconvert")];
        argv.extend(
            line.split('|')
                .skip(1)
                .map(|a| OsString::from(a.replace("/tmp/", &tmp))),
        );
        let config = parse_args(&argv).unwrap();
        let (mut console, out, err) = Console::capture(config.output_path == "-");
        let code = run_with_console(&config, &engine, &mut console);

        let exp_code: i32 = std::fs::read_to_string(format!("{ORACLE}/captured/{name}.code"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert_eq!(code, exp_code, "{name}: exit code");
        if config.output_path == "-" {
            // Status lines went to stderr; stdout would carry the mzML (engine, S1).
            assert_eq!(err.text(), expected(name, "stderr", &tmp), "{name}: stderr");
            assert_eq!(out.text(), "", "{name}: stdout");
        } else {
            assert_eq!(out.text(), expected(name, "stdout", &tmp), "{name}: stdout");
            assert_eq!(err.text(), expected(name, "stderr", &tmp), "{name}: stderr");
        }
    }
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    std::fs::remove_dir_all(&work).unwrap();
}

/// The S0 placeholder engine fails every file, so the exit code is the file count.
#[test]
fn unwired_engine_fails_each_file() {
    let config = Config {
        filenames: vec!["x.raw".into(), "y.raw".into()],
        output_path: "-".into(),
        ..Config::default()
    };
    let (mut console, out, err) = Console::capture(true);
    let code = run_with_console(&config, &msc_cli::UnwiredEngine, &mut console);
    assert_eq!(code, 2);
    assert_eq!(out.text(), "");
    assert!(err.text().contains(
        &"processing file: x.raw\nconversion engine not wired (S1)\nError processing file x.raw\n\n".replace('\n', msc_cli::CONSOLE_EOL)
    ));
    let merged = Config {
        merge: true,
        ..config
    };
    let (mut console, _, err) = Console::capture(true);
    assert_eq!(
        run_with_console(&merged, &msc_cli::UnwiredEngine, &mut console),
        2
    );
    assert!(
        err.text().contains(
            &"Error reading file y.raw:\nconversion engine not wired (S1)\n"
                .replace('\n', msc_cli::CONSOLE_EOL)
        )
    );
}
