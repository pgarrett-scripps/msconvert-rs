use msconvert_rs_core::{Options, convert::convert, readers::Reader};
use mzdata::prelude::*;
use std::{fs, sync::atomic::AtomicBool};
#[test]
fn compression_levels_preserve_exact_f64_arrays_and_validate() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("source.mgf");
    let mut text = String::from("BEGIN IONS\nTITLE=scan=1\nPEPMASS=500\nRTINSECONDS=60\n");
    for i in 0..2000 {
        text.push_str(&format!(
            "{} {}\n",
            100.0 + i as f64 / 7.0,
            123.456789012345
        ));
    }
    text.push_str("END IONS\n");
    fs::write(&input, text).unwrap();
    let mut sizes = vec![];
    for level in [0, 1, 6, 9] {
        let options = Options {
            compression_level: level,
            ..Default::default()
        };
        let output = temp.path().join(format!("level-{level}.mzML"));
        let report = convert(&input, &output, &options, &AtomicBool::new(false)).unwrap();
        assert_eq!(report.options.compression_level, level);
        sizes.push(report.output_bytes);
        let mut source = Reader::open(&input, &options).unwrap();
        let mut target = Reader::open(&output, &options).unwrap();
        let a = source.next_spectrum().unwrap().unwrap();
        let b = target.next_spectrum().unwrap().unwrap();
        assert_eq!(
            a.raw_arrays().unwrap().mzs().unwrap(),
            b.raw_arrays().unwrap().mzs().unwrap()
        );
        assert_eq!(
            a.raw_arrays()
                .unwrap()
                .get(&mzdata::spectrum::ArrayType::IntensityArray)
                .unwrap()
                .to_f64()
                .unwrap(),
            b.raw_arrays()
                .unwrap()
                .get(&mzdata::spectrum::ArrayType::IntensityArray)
                .unwrap()
                .to_f64()
                .unwrap()
        );
    }
    assert!(sizes[0] > sizes[1]);
}
