// Ported from ProteoWizard pwiz_tools/commandline/msconvert.cpp (go, processFile, main) at
// ed8dc8a (Apache-2.0). See NOTICE.
//! msconvert's driver loop (`go`) around a pluggable conversion [`Engine`], and the console
//! streams (`os_`, `cout`, `cerr`).

use crate::config::Config;
use crate::help;
use crate::parse::{CliOutcome, OutcomeKind};
use std::cell::RefCell;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Line ending for everything printed on the console: platform-native, as a native pwiz build
/// writes it (`\r\n` from the Windows C runtime's text mode, `\n` elsewhere). The oracle is the
/// Windows build, so the contract tests normalise only the line ending when comparing.
/// Converted data written to stdout (`-o -`) goes through [`Console::data_stdout`] and is not
/// translated.
#[cfg(windows)]
pub const CONSOLE_EOL: &str = "\r\n";
/// See the Windows definition.
#[cfg(not(windows))]
pub const CONSOLE_EOL: &str = "\n";

/// The three console streams msconvert writes to. `status` is `os_`: stdout, or stderr when
/// converted data goes to stdout (`-o -`). Text passed in uses `\n`; it is written with
/// [`CONSOLE_EOL`].
pub struct Console {
    out: Box<dyn Write>,
    err: Box<dyn Write>,
    status_to_stderr: bool,
}

impl Console {
    /// The process's stdout and stderr.
    pub fn stdio(status_to_stderr: bool) -> Self {
        Console {
            out: Box::new(io::stdout()),
            err: Box::new(io::stderr()),
            status_to_stderr,
        }
    }

    pub fn new(out: Box<dyn Write>, err: Box<dyn Write>, status_to_stderr: bool) -> Self {
        Console {
            out,
            err,
            status_to_stderr,
        }
    }

    /// An in-memory console for tests: returns the console and the captured (stdout, stderr).
    pub fn capture(status_to_stderr: bool) -> (Self, SharedBuffer, SharedBuffer) {
        let out = SharedBuffer::default();
        let err = SharedBuffer::default();
        (
            Console::new(
                Box::new(out.clone()),
                Box::new(err.clone()),
                status_to_stderr,
            ),
            out,
            err,
        )
    }

    fn write_text(w: &mut dyn Write, text: &str) {
        let translated = text.replace('\n', CONSOLE_EOL);
        // Console write failures (closed pipe) are ignored, as iostreams do.
        let _ = w.write_all(translated.as_bytes());
        let _ = w.flush();
    }

    /// `*os_ << text`
    pub fn status(&mut self, text: &str) {
        if self.status_to_stderr {
            Self::write_text(&mut *self.err, text);
        } else {
            Self::write_text(&mut *self.out, text);
        }
    }

    /// `cout << text`
    pub fn stdout(&mut self, text: &str) {
        Self::write_text(&mut *self.out, text);
    }

    /// `cerr << text`
    pub fn stderr(&mut self, text: &str) {
        Self::write_text(&mut *self.err, text);
    }

    /// The untranslated stdout stream for converted data (`-o -`).
    pub fn data_stdout(&mut self) -> &mut dyn Write {
        &mut *self.out
    }

    /// Whether status lines go to stderr.
    pub fn status_to_stderr(&self) -> bool {
        self.status_to_stderr
    }
}

/// A cloneable in-memory `Write` target.
#[derive(Clone, Default, Debug)]
pub struct SharedBuffer(Rc<RefCell<Vec<u8>>>);

impl SharedBuffer {
    pub fn bytes(&self) -> Vec<u8> {
        self.0.borrow().clone()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.borrow()).into_owned()
    }
}

impl Write for SharedBuffer {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// How a conversion failed, by the C++ exception type msconvert would have seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConvertError {
    /// `pwiz::util::user_error` (bad filter name, no run matches `--runIndexSet`, output path
    /// equals input path, ...): msconvert prints the message to stderr and exits 1 at once,
    /// without converting the remaining files.
    User(String),
    /// Any other `std::exception` out of `processFile` (unreadable file, failed runs): the file
    /// counts as failed; msconvert prints the message and `Error processing file <name>` to the
    /// status stream and continues with the next file.
    Failed(String),
    /// A `std::exception` that escapes `go()` itself: message plus the "Please report" block
    /// on stderr, exit 1.
    Fatal(String),
}

/// The conversion engine (wired in S1). It sees the parsed [`Config`] and writes its own status
/// lines through the [`Console`], exactly as `processFile` and `mergeFiles` do.
pub trait Engine {
    /// `processFile(filename, config, readers, args)` after its first line: read the input,
    /// apply `--runIndexSet`, then per run: contact info, spectrum and chromatogram filters,
    /// `calculating source file checksums`, MS:1001885 with
    /// [`Config::command_line_parameters`], `\nwriting output file: <path>` (see
    /// [`crate::output_filename`] and [`crate::output_is_input`]), strip options, write. Per-run
    /// errors go to stderr as `Error writing run <n>:\n<what>`; afterwards it prints `\n` to the
    /// status stream and, if runs failed, returns
    /// `Failed("Conversion failed for <k> runs in <file name>.")`.
    ///
    /// `run` has already printed `processing file: <input>`. Returns the paths written.
    fn convert_file(
        &self,
        input: &str,
        config: &Config,
        console: &mut Console,
    ) -> Result<Vec<PathBuf>, ConvertError>;

    /// `mergeFiles(filenames, config, readers)`, whole: it prints its own
    /// `processing file:` lines and per-file read errors, and returns the failed file count
    /// (the process exit code). `Failed` and `Fatal` both end the program as `Fatal` does.
    fn merge_files(
        &self,
        inputs: &[String],
        config: &Config,
        console: &mut Console,
    ) -> Result<usize, ConvertError>;
}

/// Placeholder engine for S0: every file fails with `conversion engine not wired (S1)`.
pub struct UnwiredEngine;

const UNWIRED: &str = "conversion engine not wired (S1)";

impl Engine for UnwiredEngine {
    fn convert_file(
        &self,
        _: &str,
        _: &Config,
        _: &mut Console,
    ) -> Result<Vec<PathBuf>, ConvertError> {
        Err(ConvertError::Failed(UNWIRED.to_string()))
    }

    fn merge_files(
        &self,
        inputs: &[String],
        _: &Config,
        console: &mut Console,
    ) -> Result<usize, ConvertError> {
        for input in inputs {
            console.status(&format!("processing file: {input}\n"));
            console.stderr(&format!("Error reading file {input}:\n{UNWIRED}\n"));
        }
        Ok(inputs.len())
    }
}

fn fatal(console: &mut Console, message: &str) -> i32 {
    console.stderr(&format!("{message}\n{}", help::REPORT_BLOCK));
    1
}

/// `go(config, args)`: prints the configuration, creates the output directory and converts
/// each file (or merges them). Returns the exit code: the number of failed files, or 1 after a
/// user error or an unexpected error.
pub fn run(config: &Config, engine: &dyn Engine) -> i32 {
    let mut console = Console::stdio(config.output_path == "-");
    run_with_console(config, engine, &mut console)
}

/// [`run`] with explicit console streams.
pub fn run_with_console(config: &Config, engine: &dyn Engine, console: &mut Console) -> i32 {
    console.status(&config.dump());

    if config.output_path != "-"
        && !Path::new(&config.output_path).exists()
        && let Err(e) = std::fs::create_dir_all(&config.output_path)
    {
        return fatal(
            console,
            &format!(
                "boost::filesystem::create_directories: {e}: \"{}\"",
                config.output_path
            ),
        );
    }

    if config.merge {
        return match engine.merge_files(&config.filenames, config, console) {
            Ok(failed) => i32::try_from(failed).unwrap_or(i32::MAX),
            Err(ConvertError::User(m)) => {
                console.stderr(&format!("{m}\n"));
                1
            }
            Err(ConvertError::Failed(m)) | Err(ConvertError::Fatal(m)) => fatal(console, &m),
        };
    }

    // pwiz prints a warning here when running on Wine with several files; this build never
    // runs on Wine.
    let mut failed: i32 = 0;
    for filename in &config.filenames {
        console.status(&format!("processing file: {filename}\n"));
        match engine.convert_file(filename, config, console) {
            Ok(_) => {}
            Err(ConvertError::User(m)) => {
                console.stderr(&format!("{m}\n"));
                return 1;
            }
            Err(ConvertError::Failed(m)) => {
                failed += 1;
                console.status(&format!("{m}\n"));
                console.status(&format!("Error processing file {filename}\n\n"));
            }
            Err(ConvertError::Fatal(m)) => return fatal(console, &m),
        }
    }
    failed
}

/// Writes an early-exit outcome the way msconvert's `main` does. For help output the empty
/// stderr line is written first: with both streams on one terminal or pipe, the reference
/// shows it before the (buffered) stdout text.
pub fn emit_outcome(outcome: &CliOutcome, console: &mut Console) {
    if outcome.kind == OutcomeKind::Help {
        console.stderr(&outcome.stderr);
        console.stdout(&outcome.stdout);
    } else {
        console.stdout(&outcome.stdout);
        console.stderr(&outcome.stderr);
    }
}
