//! `msconvert`: drop-in command line of ProteoWizard msconvert 3.0.26121. Built only with the
//! `msconvert-bin` cargo feature; the default binary is `rawbridge` (`rawbridge convert`).

fn main() {
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    std::process::exit(rawbridge_cli::msconvert_main(&argv));
}
