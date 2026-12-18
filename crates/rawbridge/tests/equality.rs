//! The API's spectra equal msconvert's conversion of the same file.
//!
//! For each vendor fixture: msconvert-rs reads the file with the same reader settings and
//! writes mzML (its default encoding: 64-bit m/z, 32-bit intensity) to a temporary file;
//! rawbridge then opens both the vendor file and that mzML, and every spectrum must agree on
//! native id, MS level, RT, m/z, intensity and precursors (selected m/z, charge, intensity,
//! isolation window, precursor ion mobility) at parity tier A's array tolerance (relative 1e-6).
//!
//! The fixtures are the pwiz vendor-reader test data under `~/.cache/msconvert-rs` (see
//! `parity/fixtures.toml`). A missing fixture is reported and skipped, as the reader crates'
//! fixture tests do.

#![allow(missing_docs)]

use rawbridge::{Settings, Spectrum};
use std::path::{Path, PathBuf};

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").expect("HOME is set"))
}

/// A pwiz vendor-reader fixture, from the pwiz checkout or the extracted fixture cache.
fn fixture(vendor: &str, name: &str) -> Option<PathBuf> {
    let candidates = [
        home().join(format!(
            ".cache/msconvert-rs/pwiz/pwiz/data/vendor_readers/{vendor}/Reader_{vendor}_Test.data/{name}"
        )),
        home().join(format!(
            ".cache/msconvert-rs/fixtures/Reader_{vendor}_Test.data/{name}"
        )),
    ];
    let found = candidates.into_iter().find(|p| p.exists());
    if found.is_none() {
        eprintln!("skipped: fixture {vendor}/{name} is not under ~/.cache/msconvert-rs");
    }
    found
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rawbridge-eq-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// msconvert-rs's conversion of `path` to mzML, with the reader config `settings` mean.
fn msconvert_mzml(reader: &dyn msc_io::Reader, path: &Path, settings: &Settings) -> PathBuf {
    let format = rawbridge::detect(path).unwrap();
    let text = path.to_str().unwrap();
    let head = msc_io::read_head(text, 512).unwrap();
    let msd = reader
        .read(text, &head, 0, &settings.reader_config(format))
        .unwrap_or_else(|e| panic!("msconvert-rs read {}: {e}", path.display()));
    let out = scratch(&format!(
        "{}.mzML",
        path.file_name().unwrap().to_string_lossy()
    ));
    let mut file = std::io::BufWriter::new(std::fs::File::create(&out).unwrap());
    msc_io::Writer::write(
        &msc_mzml::write::MzMLWriter,
        &msd,
        &mut file,
        &msc_io::WriteConfig::default(),
        &mut msc_io::NoProgress,
    )
    .unwrap();
    std::io::Write::flush(&mut file).unwrap();
    out
}

const TOL: f64 = 1e-6;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-12 || (a - b).abs() / a.abs().max(b.abs()) <= TOL
}

fn close_opt(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => close(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// The first difference between two spectra on the compared fields, if any.
fn difference(a: &Spectrum, b: &Spectrum) -> Option<String> {
    if a.native_id != b.native_id {
        return Some(format!("native id {:?} vs {:?}", a.native_id, b.native_id));
    }
    if a.ms_level != b.ms_level {
        return Some(format!("MS level {} vs {}", a.ms_level, b.ms_level));
    }
    if !close(a.rt, b.rt) {
        return Some(format!("rt {} vs {}", a.rt, b.rt));
    }
    if a.mz.len() != b.mz.len() {
        return Some(format!("{} vs {} peaks", a.mz.len(), b.mz.len()));
    }
    if let Some(i) = (0..a.mz.len()).find(|&i| !close(a.mz[i], b.mz[i])) {
        return Some(format!("m/z[{i}] {} vs {}", a.mz[i], b.mz[i]));
    }
    if let Some(i) = (0..a.intensity.len())
        .find(|&i| !close(f64::from(a.intensity[i]), f64::from(b.intensity[i])))
    {
        return Some(format!(
            "intensity[{i}] {} vs {}",
            a.intensity[i], b.intensity[i]
        ));
    }
    if a.precursors.len() != b.precursors.len() {
        return Some(format!(
            "{} vs {} precursors",
            a.precursors.len(),
            b.precursors.len()
        ));
    }
    for (k, (p, q)) in a.precursors.iter().zip(&b.precursors).enumerate() {
        let same = close_opt(p.selected_mz, q.selected_mz)
            && p.charge == q.charge
            && close_opt(p.intensity, q.intensity)
            && close_opt(p.isolation_target_mz, q.isolation_target_mz)
            && close_opt(p.isolation_lower_offset, q.isolation_lower_offset)
            && close_opt(p.isolation_upper_offset, q.isolation_upper_offset)
            && close_opt(
                p.ion_mobility.map(|m| m.value),
                q.ion_mobility.map(|m| m.value),
            );
        if !same {
            return Some(format!("precursor {k}: {p:?} vs {q:?}"));
        }
    }
    None
}

/// Open `path` and the msconvert-rs mzML of it through rawbridge and compare every spectrum.
fn assert_equal(reader: &dyn msc_io::Reader, path: &Path, settings: &Settings) -> usize {
    let direct = rawbridge::open_with(path, settings).unwrap();
    let mzml = msconvert_mzml(reader, path, settings);
    let converted = rawbridge::open(&mzml).unwrap();
    assert_eq!(
        direct.len(),
        converted.len(),
        "{}: spectrum count",
        path.display()
    );
    let mut differences = Vec::new();
    for i in 0..direct.len() {
        let a = direct.get(i).unwrap();
        let b = converted.get(i).unwrap();
        if let Some(d) = difference(&a, &b) {
            differences.push(format!("spectrum {i} ({}): {d}", a.native_id));
        }
    }
    assert!(
        differences.is_empty(),
        "{}: {} of {} spectra differ from msconvert's mzML; first: {}",
        path.display(),
        differences.len(),
        direct.len(),
        differences[0]
    );
    let _ = std::fs::remove_file(mzml);
    eprintln!(
        "{}: {} spectra equal ({})",
        path.display(),
        direct.len(),
        direct.format()
    );
    direct.len()
}

#[cfg(all(feature = "thermo", feature = "mzml"))]
#[test]
fn thermo_equals_msconvert() {
    // msconvert writes profile scans as stored unless asked to peak-pick, so compare with
    // centroid = false; the centroid default is checked against sage-plus-raw separately.
    let settings = Settings {
        thermo: rawbridge::ThermoSettings {
            centroid: false,
            decode_ms1: true,
        },
        ..Settings::default()
    };
    for name in [
        "BSA-FT-HCD.raw",
        "BSA-FT-ETD.raw",
        "IT-HCD-SPS.raw",
        "FT-HCD-MSX.raw",
        "IsolationMzOffset-ReportedMassOffset.raw",
        "090701-LTQVelos-unittest-01.raw",
    ] {
        if let Some(path) = fixture("Thermo", name) {
            assert_equal(&msc_reader_thermo::ReaderThermo, &path, &settings);
        }
    }
}

#[cfg(all(feature = "bruker", feature = "mzml"))]
#[test]
fn bruker_tdf_equals_msconvert() {
    if let Some(path) = fixture("Bruker", "Hela_QC_PASEF_Slot1-first-6-frames.d") {
        assert!(assert_equal(&msc_reader_bruker::ReaderBruker, &path, &Settings::default()) > 0);
        // Per-scan view too.
        let per_scan = Settings {
            bruker: rawbridge::BrukerSettings {
                combine_ion_mobility_spectra: false,
                ..Default::default()
            },
            ..Settings::default()
        };
        assert_equal(&msc_reader_bruker::ReaderBruker, &path, &per_scan);
    }
}

#[cfg(all(feature = "bruker", feature = "mzml"))]
#[test]
fn bruker_baf_equals_msconvert() {
    if let Some(path) = fixture("Bruker", "CsI_Pos_0_G1_000003.d") {
        assert_equal(&msc_reader_bruker_baf::ReaderBrukerBaf, &path, &Settings::default());
    }
}

#[cfg(all(feature = "waters", feature = "mzml"))]
#[test]
fn waters_equals_msconvert() {
    if let Some(path) = fixture("Waters", "DDA_IsolationWindow.raw") {
        assert_equal(&msc_reader_waters::ReaderWaters, &path, &Settings::default());
    }
}

#[cfg(all(feature = "sciex", feature = "mzml"))]
#[test]
fn sciex_equals_msconvert() {
    if let Some(path) = fixture("ABI", "Enolase_repeats_AQv1.4.2.wiff") {
        assert_equal(&msc_reader_sciex::ReaderABI, &path, &Settings::default());
    }
}

#[cfg(all(feature = "agilent", feature = "mzml"))]
#[test]
fn agilent_equals_msconvert() {
    if let Some(path) = fixture("Agilent", "RS080806_APCI_PIscan_CE35.d") {
        assert_equal(&msc_reader_agilent::ReaderAgilent, &path, &Settings::default());
    }
}

#[cfg(all(feature = "shimadzu", feature = "mzml"))]
#[test]
fn shimadzu_equals_msconvert() {
    if let Some(path) = fixture("Shimadzu", "10nmol_Negative_MS_ID_ON_055.lcd") {
        assert_equal(&msc_reader_shimadzu::ReaderShimadzu, &path, &Settings::default());
    }
}

/// MGF written by msconvert-rs reads back with the same MS2 peaks and precursors.
#[cfg(all(feature = "thermo", feature = "mgf"))]
#[test]
fn mgf_round_trip() {
    let Some(path) = fixture("Thermo", "BSA-FT-HCD.raw") else {
        return;
    };
    let text = path.to_str().unwrap();
    let head = msc_io::read_head(text, 512).unwrap();
    let msd = msc_io::Reader::read(
        &msc_reader_thermo::ReaderThermo,
        text,
        &head,
        0,
        &msc_io::ReaderConfig::default(),
    )
    .unwrap();
    let out = scratch("BSA-FT-HCD.mgf");
    let mut file = std::fs::File::create(&out).unwrap();
    let config = msc_io::WriteConfig {
        format: msc_io::Format::Mgf,
        ..msc_io::WriteConfig::default()
    };
    msc_io::Writer::write(
        &msc_mgf::MgfWriter,
        &msd,
        &mut file,
        &config,
        &mut msc_io::NoProgress,
    )
    .unwrap();
    let mgf = rawbridge::open(&out).unwrap();
    assert_eq!(mgf.format(), rawbridge::Format::Mgf);
    let raw = rawbridge::open_with(
        &path,
        &Settings {
            thermo: rawbridge::ThermoSettings {
                centroid: false,
                decode_ms1: true,
            },
            ..Settings::default()
        },
    )
    .unwrap();
    let ms2: Vec<Spectrum> = raw
        .spectra()
        .map(Result::unwrap)
        .filter(|s| s.ms_level == 2)
        .collect();
    assert_eq!(mgf.len(), ms2.len());
    for (a, b) in ms2.iter().zip(mgf.spectra().map(Result::unwrap)) {
        assert_eq!(a.mz.len(), b.mz.len());
        assert!(a.mz.iter().zip(&b.mz).all(|(x, y)| close(*x, *y)));
        assert!(close_opt(
            a.precursors[0].selected_mz,
            b.precursors[0].selected_mz
        ));
    }
    let _ = std::fs::remove_file(out);
}

/// Detection from content: every fixture is recognised, whatever its name.
#[test]
fn detects_every_fixture_format() {
    use rawbridge::Format;
    let cases = [
        ("Thermo", "BSA-FT-HCD.raw", Format::Thermo),
        ("Waters", "DDA_IsolationWindow.raw", Format::Waters),
        ("Bruker", "Hela_QC_PASEF_Slot1-first-6-frames.d", Format::BrukerTdf),
        ("Bruker", "CsI_Pos_0_G1_000003.d", Format::BrukerBaf),
        ("Agilent", "RS080806_APCI_PIscan_CE35.d", Format::Agilent),
        ("ABI", "Enolase_repeats_AQv1.4.2.wiff", Format::SciexWiff),
        ("Shimadzu", "10nmol_Negative_MS_ID_ON_055.lcd", Format::Shimadzu),
        ("Thermo", "BSA-FT-HCD.mzML", Format::MzML),
    ];
    for (vendor, name, want) in cases {
        if let Some(path) = fixture(vendor, name) {
            assert_eq!(rawbridge::detect(&path).unwrap(), want, "{name}");
        }
    }
    // Content, not the name: a Thermo file under a misleading name is still Thermo.
    if let Some(path) = fixture("Thermo", "BSA-FT-HCD.raw") {
        let renamed = scratch("not-really.wiff");
        std::fs::copy(&path, &renamed).unwrap();
        assert_eq!(rawbridge::detect(&renamed).unwrap(), Format::Thermo);
        let _ = std::fs::remove_file(renamed);
    }
}

/// Errors fail closed and name the problem.
#[test]
fn errors_are_typed() {
    let missing = rawbridge::open("/nonexistent/x.raw").unwrap_err();
    assert!(matches!(missing, rawbridge::Error::Io { .. }), "{missing}");
    let junk = scratch("junk.bin");
    std::fs::write(&junk, b"not a mass spectrometry file").unwrap();
    let e = rawbridge::open(&junk).unwrap_err();
    assert!(matches!(e, rawbridge::Error::UnknownFormat { .. }), "{e}");
    if let Some(path) = fixture("Thermo", "BSA-FT-HCD.raw") {
        let run = rawbridge::open(&path).unwrap();
        let e = run.get(run.len()).unwrap_err();
        assert!(matches!(e, rawbridge::Error::IndexOutOfRange { .. }), "{e}");
    }
}

/// The read report counts what was read; Thermo `decode_ms1 = false` keeps MS1 as metadata.
#[cfg(feature = "thermo")]
#[test]
fn read_report_and_metadata_only() {
    let Some(path) = fixture("Thermo", "090701-LTQVelos-unittest-01.raw") else {
        return;
    };
    let settings = Settings {
        thermo: rawbridge::ThermoSettings {
            decode_ms1: false,
            ..Default::default()
        },
        ..Settings::default()
    };
    let run = rawbridge::open_with(&path, &settings).unwrap();
    let all: Vec<Spectrum> = run.spectra().map(Result::unwrap).collect();
    let report = run.read_report();
    assert_eq!(report.spectra, all.len());
    let ms1 = all.iter().filter(|s| s.ms_level == 1).count();
    assert!(ms1 > 0);
    assert_eq!(report.metadata_only, ms1);
    assert!(all.iter().filter(|s| s.ms_level == 1).all(|s| s.metadata_only && s.mz.is_empty() && s.rt > 0.0));
    assert_eq!(report.read, all.len() - ms1);
    assert_eq!(run.settings_used(), &settings);
}

/// `par_spectra` returns what `spectra` returns, in order.
#[cfg(all(feature = "thermo", feature = "rayon"))]
#[test]
fn parallel_equals_sequential() {
    use rayon::prelude::*;
    let Some(path) = fixture("Thermo", "090701-LTQVelos-unittest-01.raw") else {
        return;
    };
    let run = rawbridge::open(&path).unwrap();
    let seq: Vec<Spectrum> = run.spectra().map(Result::unwrap).collect();
    let par: Vec<Spectrum> = run.par_spectra().map(Result::unwrap).collect();
    assert_eq!(seq, par);
}

/// The timsTOF frame-level API reads frames and PASEF metadata.
#[cfg(feature = "bruker")]
#[test]
fn tdf_frames() {
    let Some(path) = fixture("Bruker", "Hela_QC_PASEF_Slot1-first-6-frames.d") else {
        return;
    };
    let run = rawbridge::open(&path).unwrap();
    let tdf = run.tdf().unwrap();
    let frames: Vec<_> = tdf.frames().map(|f| f.id).collect();
    assert!(!frames.is_empty());
    let frame = tdf.read_frame(frames[0]).unwrap();
    assert_eq!(frame.tof_indices.len(), frame.intensities.len());
    assert!(tdf.pasef_frame_msms_info().is_ok());
    assert!(tdf.precursors().is_ok());
}
