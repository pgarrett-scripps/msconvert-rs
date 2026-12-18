//! A bare `analysis.tdf` / `.tsf` / `.baf` resolves against the current directory, as
//! `./analysis.tdf` does.
//!
//! This file holds one test because it changes the process's current directory; a test binary of
//! its own keeps that from racing other tests.

#![allow(missing_docs)]

#[test]
fn bare_bruker_file_resolves_against_current_dir() {
    let root = std::env::temp_dir().join(format!("rawbridge-cwd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let before = std::env::current_dir().unwrap();
    for (marker, want) in [
        ("analysis.tdf", rawbridge::Format::BrukerTdf),
        ("analysis.tsf", rawbridge::Format::BrukerTsf),
        ("analysis.baf", rawbridge::Format::BrukerBaf),
    ] {
        let d = root.join(format!("{marker}.d"));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(marker), b"").unwrap();
        std::env::set_current_dir(&d).unwrap();
        let bare = rawbridge::detect(marker);
        let dotted = rawbridge::detect(format!("./{marker}"));
        std::env::set_current_dir(&before).unwrap();
        assert_eq!(dotted.unwrap(), want, "./{marker}");
        assert_eq!(bare.unwrap(), want, "bare {marker}");
    }
    let _ = std::fs::remove_dir_all(&root);
}
