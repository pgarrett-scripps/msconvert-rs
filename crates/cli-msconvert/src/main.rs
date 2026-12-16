//! `msconvert`: drop-in command line of ProteoWizard msconvert 3.0.26121.

use msc_cli::{Console, UnwiredEngine, emit_outcome, parse_args, run};

fn main() {
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let code = match parse_args(&argv) {
        Err(outcome) => {
            emit_outcome(&outcome, &mut Console::stdio(false));
            outcome.exit_code
        }
        Ok(config) => {
            if !config.parse_notices.is_empty() {
                Console::stdio(false).stdout(&config.parse_notices);
            }
            run(&config, &UnwiredEngine)
        }
    };
    std::process::exit(code);
}
