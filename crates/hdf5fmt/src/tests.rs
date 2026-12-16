// Ported from ProteoWizard pwiz/data/msdata/Serializer_mz5_Test.cpp (testWriteRead,
// testThreadSafety) at ed8dc8a (Apache-2.0). See NOTICE.

//! Write/read round trips of the tiny example document, compared with the pwiz Diff port.

use crate::{mz5, mzmlb};
use msc_diff::{DiffConfig, diff_msdata};
use msc_io::{Format, NoProgress, WriteConfig};
use msc_model::*;
use msc_numcodec::{Compression, Numpress, Precision, Prediction};
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("msc-hdf5fmt-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn tiny() -> MSData {
    let mut msd = MSData::new();
    examples::initialize_tiny(&mut msd);
    msd
}

fn mz5_write_read(msd: &MSData, config: &WriteConfig, name: &str) -> MSData {
    let path = scratch(name);
    let p = path.to_str().unwrap();
    mz5::write_mz5(msd, p, config, &mut NoProgress).unwrap();
    let msd2 = mz5::read_mz5(&path).unwrap();
    std::fs::remove_file(&path).ok();
    msd2
}

fn mzmlb_write_read(msd: &MSData, config: &WriteConfig, name: &str) -> MSData {
    let path = scratch(name);
    let p = path.to_str().unwrap();
    mzmlb::write_mzmlb(msd, p, config, &mut NoProgress).unwrap();
    let msd2 = mzmlb::read_mzmlb(&path, false).unwrap();
    std::fs::remove_file(&path).ok();
    msd2
}

fn assert_same(a: &MSData, b: &MSData, config: &DiffConfig, what: &str) {
    let d = diff_msdata(a, b, config).unwrap();
    assert!(!d.is_different(), "{what}: round trip differs:\n{d}");
}

fn set_precision(c: &mut WriteConfig, p: Precision) {
    c.binary_encoder.precision = p;
    for acc in ["MS:1000514", "MS:1000515", "MS:1000595"] {
        c.binary_encoder.precision_overrides.insert(acc.into(), p);
    }
}

/// pwiz Serializer_mz5_Test `testWriteRead`.
fn mz5_test_write_read(tag: &str) {
    let msd = tiny();
    let mut config = WriteConfig {
        format: Format::Mz5,
        ..Default::default()
    };
    set_precision(&mut config, Precision::Bits64);
    config.binary_encoder.compression = Compression::Zlib;
    let back = mz5_write_read(&msd, &config, &format!("{tag}-64.mz5"));
    assert_same(&msd, &back, &DiffConfig::default(), "64-bit zlib");
    set_precision(&mut config, Precision::Bits32);
    let back = mz5_write_read(&msd, &config, &format!("{tag}-32.mz5"));
    assert_same(&msd, &back, &DiffConfig::default(), "32-bit zlib");
    config.continue_on_error = true;
    let back = mz5_write_read(&msd, &config, &format!("{tag}-coe.mz5"));
    assert_same(&msd, &back, &DiffConfig::default(), "continueOnError");
    // pwiz: "TODO: test without compression"
    config.binary_encoder.compression = Compression::None;
    let back = mz5_write_read(&msd, &config, &format!("{tag}-none.mz5"));
    assert_same(&msd, &back, &DiffConfig::default(), "no compression");
}

#[test]
fn mz5_write_read_tiny() {
    mz5_test_write_read("single");
}

/// pwiz Serializer_mz5_Test `testThreadSafety` (2, 4 and 8 threads).
#[test]
fn mz5_thread_safety() {
    for n in [2, 4, 8] {
        let handles: Vec<_> = (0..n)
            .map(|i| std::thread::spawn(move || mz5_test_write_read(&format!("t{n}-{i}"))))
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    }
}

/// The mz5 reader reproduces pwiz's duplicated contacts.
#[test]
fn mz5_contacts_are_read_twice() {
    let msd = tiny();
    assert!(!msd.file_description.contacts.is_empty());
    let back = mz5_write_read(&msd, &WriteConfig::default(), "contacts.mz5");
    assert_eq!(
        back.file_description.contacts.len(),
        2 * msd.file_description.contacts.len()
    );
}

/// Serializer_mzML_Test `testWriteRead` cases, through mzMLb.
#[test]
fn mzmlb_write_read_tiny() {
    let msd = tiny();
    let mut n = 0;
    let mut case = |config: &WriteConfig, diff: &DiffConfig| {
        n += 1;
        let back = mzmlb_write_read(&msd, config, &format!("tiny{n}.mzMLb"));
        assert_same(&msd, &back, diff, &format!("case {n}"));
    };
    for zlib in [false, true] {
        let mut diff = DiffConfig::default();
        let mut config = WriteConfig {
            format: Format::MzMLb,
            ..Default::default()
        };
        if zlib {
            config.binary_encoder.compression = Compression::Zlib;
        } else {
            config.mzmlb_compression_level = 0;
        }
        case(&config, &diff);
        config.binary_encoder.precision = Precision::Bits32;
        case(&config, &diff);
        config.mzmlb_chunk_size = 64;
        case(&config, &diff);
        diff.precision = 0.01;
        config.binary_encoder.numpress = Numpress::Linear;
        case(&config, &diff);
        config.binary_encoder.numpress = Numpress::Pic;
        case(&config, &diff);
        config.binary_encoder.numpress = Numpress::None;
        config
            .binary_encoder
            .numpress_overrides
            .insert("MS:1000515".into(), Numpress::Slof);
        case(&config, &diff);
        config.binary_encoder.numpress_overrides.clear();
        // truncation and prediction (mzMLb only)
        diff.precision = 1e-3;
        config
            .binary_encoder
            .truncation_overrides
            .insert("MS:1000514".into(), 7);
        config
            .binary_encoder
            .prediction_overrides
            .insert("MS:1000514".into(), Prediction::Linear);
        config
            .binary_encoder
            .prediction_overrides
            .insert("MS:1000515".into(), Prediction::Delta);
        case(&config, &diff);
    }
}

#[test]
fn readers_identify_by_content() {
    use msc_io::Reader;
    let msd = tiny();
    let a = scratch("ident.mzMLb");
    let b = scratch("ident.mz5");
    mzmlb::write_mzmlb(
        &msd,
        a.to_str().unwrap(),
        &WriteConfig::default(),
        &mut NoProgress,
    )
    .unwrap();
    mz5::write_mz5(
        &msd,
        b.to_str().unwrap(),
        &WriteConfig::default(),
        &mut NoProgress,
    )
    .unwrap();
    let (ha, hb) = (
        msc_io::read_head(a.to_str().unwrap(), 512).unwrap(),
        msc_io::read_head(b.to_str().unwrap(), 512).unwrap(),
    );
    let (rb, r5) = (crate::ReaderMzMLb, crate::ReaderMz5);
    assert_eq!(rb.identify(a.to_str().unwrap(), &ha), Some("mzMLb"));
    assert_eq!(rb.identify(b.to_str().unwrap(), &hb), None);
    assert_eq!(r5.identify(b.to_str().unwrap(), &hb), Some("MZ5"));
    assert_eq!(r5.identify(a.to_str().unwrap(), &ha), None);
    assert_eq!(rb.identify("x", b"<?xml"), None);
}
