// Ported from ProteoWizard pwiz_tools/commandline/msdiff.cpp at ed8dc8a (Apache-2.0). See NOTICE.

//! `msc-msdiff`: drop-in for pwiz `msdiff`. See [`msc_diff::msdiff`].

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let readers = msc_diff::msdiff::default_readers();
    let code = msc_diff::msdiff::main_with(
        &args,
        &readers,
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    );
    std::process::exit(code);
}
