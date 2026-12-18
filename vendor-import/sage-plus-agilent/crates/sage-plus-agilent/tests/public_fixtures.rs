//! Checks on the public ProteoWizard Agilent test corpus (`Reader_Agilent_Test.data`). The
//! files are not in this repository: set `AGILENT_PUBLIC_CORPUS` to the extracted
//! `Reader_Agilent_Test.data` directory and run `cargo test --test public_fixtures -- --ignored`.
//! `python scripts/fetch_public_fixtures.py DEST` downloads and hash-checks them into
//! `DEST/Reader_Agilent_Test.data`.

use std::path::PathBuf;

use sage_plus_agilent::AgilentMsReader;
use sage_plus_agilent::core::FormatReader;

fn fixture(name: &str) -> PathBuf {
    let root = std::env::var_os("AGILENT_PUBLIC_CORPUS")
        .expect("set AGILENT_PUBLIC_CORPUS to the Reader_Agilent_Test.data directory (absolute: tests run from the crate directory)");
    PathBuf::from(root).join(name)
}

/// The MRM transition count follows the method, not per-scan product m/z jitter. The GFb
/// method (`192_1.xml`) lists two MRM compounds (y7 813.16, y4 480.24); msconvert 3.0.26121
/// lists 3 SRM chromatograms for GFb and 16 for Thyrxox because the recorded product m/z of
/// one transition differs by about 0.002 between scans. Expected: 2 and 8 (4 products in each
/// of 2 time segments).
#[test]
#[ignore = "needs AGILENT_PUBLIC_CORPUS"]
fn mrm_transition_counts_follow_the_method() {
    for (name, want) in [
        ("GFb_4Scan_TimeSegs_1530_100ng.d", 2),
        ("Thyrxox 5 TS Diff Scan B.d", 8),
    ] {
        let ds = AgilentMsReader.open(&fixture(name)).unwrap();
        let info = ds.info().unwrap();
        let summary = &info.spectra[0].extra["mrm_transitions"];
        assert_eq!(summary["count"], want, "{name}: {summary}");
    }
}
