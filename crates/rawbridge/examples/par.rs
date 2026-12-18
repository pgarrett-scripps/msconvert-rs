//! Read every spectrum on the rayon pool (feature `rayon`).
//!
//! `cargo run -p rawbridge --features rayon --example par -- sample.raw`

use rayon::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: par <file.raw | run.d | file.mzML | ...>")?;
    let run = rawbridge::open(&path)?;
    // Each worker reads through `&Run`; nothing but the spectra in flight is held.
    let (spectra, peaks) = run
        .par_spectra()
        .filter_map(Result::ok)
        .map(|s| (1usize, s.mz.len()))
        .reduce(|| (0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let report = run.read_report();
    println!(
        "{path}: {} spectra read in parallel, {peaks} peaks, {} failed",
        spectra, report.failed
    );
    println!(
        "settings used: {}",
        serde_json::to_string(run.settings_used())?
    );
    Ok(())
}
