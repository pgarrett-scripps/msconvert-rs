use msconvert_rs_core::{Options, readers::Reader};
use mzdata::{prelude::*, spectrum::ArrayType};
use std::path::PathBuf;

fn fixtures() -> PathBuf {
    PathBuf::from(
        std::env::var("MSCONVERT_INSTRUMENT_FIXTURES")
            .expect("Set MSCONVERT_INSTRUMENT_FIXTURES to the qualified fixture directory"),
    )
}

#[test]
#[ignore = "requires independently sourced instrument fixtures"]
fn thermo_large_layout_reads_all_scans() {
    let mut reader =
        Reader::open(&fixtures().join("large-vendor.raw"), &Options::default()).unwrap();
    let mut levels = [0usize; 3];
    while let Some(spectrum) = reader.next_spectrum().unwrap() {
        levels[spectrum.ms_level() as usize] += 1;
        let arrays = spectrum.arrays.as_ref().unwrap();
        assert_eq!(
            arrays.mzs().unwrap().len(),
            arrays.intensities().unwrap().len()
        );
        assert!(
            arrays
                .mzs()
                .unwrap()
                .iter()
                .all(|v| v.is_finite() && *v > 0.0)
        );
    }
    assert_eq!(levels, [0, 3445, 2000]);
}

#[test]
#[ignore = "requires independently sourced instrument fixtures"]
fn bruker_frames_preserve_source_ion_count() {
    let options = Options {
        bruker_frames: true,
        allow_experimental: true,
        allow_approximate_calibration: true,
        ..Default::default()
    };
    let path = fixtures().join("example-dda.d");
    let sql = rusqlite::Connection::open_with_flags(
        path.join("analysis.tdf"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let expected: usize = sql
        .query_row("SELECT SUM(NumPeaks) FROM Frames", [], |row| row.get(0))
        .unwrap();
    let mut reader = Reader::open(&path, &options).unwrap();
    let raw = timsrust::TimsTofPath::new(path.to_str().unwrap())
        .unwrap()
        .frame_reader()
        .unwrap();
    let mut current_frame = None;
    let mut source_frame = None;
    let mut count = 0;
    let mut ms1 = 0;
    while let Some(spectrum) = reader.next_spectrum().unwrap() {
        let arrays = spectrum.arrays.as_ref().unwrap();
        let n = arrays.mzs().unwrap().len();
        count += n;
        let parts: Vec<_> = spectrum
            .id()
            .split_whitespace()
            .map(|v| v.split_once('=').unwrap().1.parse::<usize>().unwrap())
            .collect();
        if current_frame != Some(parts[0]) {
            source_frame = Some(raw.get_frame(parts[0]).unwrap());
            current_frame = Some(parts[0]);
        }
        let frame = source_frame.as_ref().unwrap();
        let mut expected_points = Vec::new();
        for scan in parts[1]..parts[2] {
            expected_points.extend(frame.ions().read_scan(scan).map(|(tof, intensity)| {
                (
                    scan as i64,
                    i64::from(u32::from(tof)),
                    u32::from(intensity) as f64,
                )
            }));
        }
        let tof = arrays
            .get(&ArrayType::NonStandardDataArray {
                name: Box::new("TDF TOF index".into()),
            })
            .unwrap()
            .to_i64()
            .unwrap();
        let scan = arrays
            .get(&ArrayType::NonStandardDataArray {
                name: Box::new("TDF scan index".into()),
            })
            .unwrap()
            .to_i64()
            .unwrap();
        let intensity = arrays
            .get(&ArrayType::IntensityArray)
            .unwrap()
            .to_f64()
            .unwrap();
        let mut points: Vec<_> = scan
            .iter()
            .zip(tof.iter())
            .zip(intensity.iter())
            .map(|((&s, &t), &v)| (s, t, v))
            .collect();
        points.sort_by_key(|v| (v.0, v.1));
        expected_points.sort_by_key(|v| (v.0, v.1));
        assert_eq!(points, expected_points);
        if spectrum.ms_level() == 1 {
            ms1 += 1;
        }
        assert_eq!(
            arrays
                .get(&ArrayType::RawInverseReducedIonMobilityArray)
                .unwrap()
                .data_len()
                .unwrap(),
            n
        );
    }
    assert_eq!(count, expected);
    assert!(ms1 > 0);
}
