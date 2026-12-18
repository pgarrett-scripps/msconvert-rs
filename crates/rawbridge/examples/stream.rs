//! Stream every spectrum of a file in order, with bounded memory.
//!
//! `cargo run -p rawbridge --example stream -- sample.raw`

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: stream <file.raw | run.d | file.mzML | ...>")?;
    let run = rawbridge::open(&path)?;
    println!("{}: {} with {} spectra", path, run.format(), run.len());
    let mut peaks = 0usize;
    for spectrum in run.spectra() {
        match spectrum {
            Ok(s) => {
                peaks += s.mz.len();
                if s.index < 5 {
                    let precursor = s.precursors.first().and_then(|p| p.selected_mz);
                    println!(
                        "  {} MS{} rt={:.2}s {} peaks precursor={:?}",
                        s.native_id,
                        s.ms_level,
                        s.rt,
                        s.mz.len(),
                        precursor
                    );
                }
            }
            Err(e) => eprintln!("  skipped: {e}"),
        }
    }
    println!("{peaks} peaks");
    println!(
        "{}",
        serde_json::to_string_pretty(&run.read_report()).expect("the report serialises")
    );
    Ok(())
}
