#![no_main]
use libfuzzer_sys::fuzz_target;
use msconvert_rs_core::{Options, convert::validate_file};
use std::io::Write;

fuzz_target!(|data: &[u8]| {
    if data.is_empty() || data.len() > 1024 * 1024 {
        return;
    }
    let suffix = if data[0] & 1 == 0 { ".mzML" } else { ".mgf" };
    if let Ok(mut file) = tempfile::Builder::new().suffix(suffix).tempfile() {
        if file.write_all(&data[1..]).is_ok() {
            let options = Options {
                max_decompressed_bytes: 4 * 1024 * 1024,
                max_peaks_per_spectrum: 10000,
                ..Options::default()
            };
            let _ = validate_file(file.path(), &options);
        }
    }
});
