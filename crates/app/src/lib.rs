//! rawbridge command line (composition root).
//!
//! [`msconvert_main`] is the drop-in command line of ProteoWizard msconvert 3.0.26121. The
//! `rawbridge` binary runs it as `rawbridge convert <msconvert args>`; the binary named
//! `msconvert` (cargo feature `msconvert-bin`, off by default) runs it directly. Both go through
//! this one function, so their output is identical.

mod registry;

use std::ffi::OsString;

use msc_cli::{Console, emit_outcome, parse_args, run};
use msc_convert::{Converter, FilterFactory};
use msc_model::MSData;

/// Adapter from the driver's filter hook to msc-filters (pwiz SpectrumListFactory /
/// ChromatogramListFactory).
struct Filters;

fn map(e: msc_filters::FilterError) -> msc_io::Error {
    match e {
        msc_filters::FilterError::User(m) => msc_io::Error::User(m),
        msc_filters::FilterError::Runtime(m) => msc_io::Error::Malformed(m),
    }
}

impl FilterFactory for Filters {
    fn wrap_spectrum_list(
        &self,
        msd: &mut MSData,
        filter: &str,
        _warn: &mut dyn FnMut(&str),
    ) -> msc_io::Result<()> {
        msc_filters::wrap(msd, filter).map_err(map)
    }
    fn wrap_chromatogram_list(
        &self,
        msd: &mut MSData,
        filter: &str,
        _warn: &mut dyn FnMut(&str),
    ) -> msc_io::Result<()> {
        msc_filters::wrap_chromatogram(msd, filter).map_err(map)
    }
}

fn engine() -> Converter {
    Converter::new(registry::readers(), registry::writers()).with_filters(Box::new(Filters))
}

/// `--report <PATH>` (an extra, not in pwiz): takes the report flags off the command line and
/// runs msconvert with a recording engine. `None` if the flag is absent; the caller then runs
/// the plain pwiz path on the untouched argv.
fn run_with_report(argv: &[OsString]) -> Option<i32> {
    if !argv
        .iter()
        .skip(1)
        .any(|a| a == "--report" || a.to_str().is_some_and(|s| s.starts_with("--report=")))
    {
        return None;
    }
    Some(match msc_report::extract_args(argv) {
        Err(m) => {
            Console::stdio(false).stderr(&format!("{m}\n"));
            1
        }
        Ok((rest, opts)) => msc_report::run_reported(argv, &rest, &opts, |recorder| {
            Box::new(engine().with_observer(recorder))
        }),
    })
}

/// msconvert's `main`: `argv[0]` is the program name (only used as a name, never parsed), the
/// rest are msconvert's arguments. Returns the process exit code.
pub fn msconvert_main(argv: &[OsString]) -> i32 {
    if let Some(code) = run_with_report(argv) {
        return code;
    }
    match parse_args(argv) {
        Err(outcome) => {
            emit_outcome(&outcome, &mut Console::stdio(false));
            outcome.exit_code
        }
        Ok(config) => {
            if !config.parse_notices.is_empty() {
                Console::stdio(false).stdout(&config.parse_notices);
            }
            run(&config, &engine())
        }
    }
}
