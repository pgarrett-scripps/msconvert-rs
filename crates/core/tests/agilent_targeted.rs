use msconvert_rs_core::{
    Options,
    convert::convert,
    readers::{Reader, Source},
};
use mzdata::{prelude::*, spectrum::ScanPolarity};
use std::{fs, path::Path, sync::atomic::AtomicBool};

fn fixture(path: &Path) {
    fs::create_dir_all(path.join("AcqData")).unwrap();
    let mut bytes = vec![0u8; 92 + 196];
    bytes[0..4].copy_from_slice(&257u32.to_le_bytes());
    bytes[88..92].copy_from_slice(&92u32.to_le_bytes());
    let record = &mut bytes[92..];
    record[0..4].copy_from_slice(&1u32.to_le_bytes());
    record[4..8].copy_from_slice(&7u32.to_le_bytes());
    record[12..20].copy_from_slice(&2.5f64.to_le_bytes());
    record[20..22].copy_from_slice(&2u16.to_le_bytes());
    record[76..84].copy_from_slice(&0f64.to_le_bytes());
    record[84..92].copy_from_slice(&500.2f64.to_le_bytes());
    record[100..108].copy_from_slice(&300.1f64.to_le_bytes());
    record[108..116].copy_from_slice(&300.1f64.to_le_bytes());
    record[144..148].copy_from_slice(&3u32.to_le_bytes());
    record[156..160].copy_from_slice(&12u32.to_le_bytes());
    record[160..164].copy_from_slice(&1u32.to_le_bytes());
    fs::write(path.join("AcqData/MSScan.bin"), bytes).unwrap();
    let mut peaks = 300.1f64.to_le_bytes().to_vec();
    peaks.extend(123.25f32.to_le_bytes());
    fs::write(path.join("AcqData/MSPeak.bin"), peaks).unwrap();
    fs::write(path.join("AcqData/acqmethod.xml"), "<AcqMethod><MSAcqMethod><msInstrument>QQQ</msInstrument><timeSegments><timeSegment><index>1</index><scanSegments><scanSegment><index>7</index><scanType>DynamicMRM</scanType><isTriggeredMRM>false</isTriggeredMRM><ionPolarity>Negative</ionPolarity><scanElements><scanElement><index>1</index><ms1LowMz>500.2</ms1LowMz><ms2LowMz>300.1</ms2LowMz><collisionEnergy>0</collisionEnergy></scanElement></scanElements></scanSegment></scanSegments></timeSegment></timeSegments></MSAcqMethod></AcqMethod>").unwrap();
}

#[test]
fn targeted_conversion_has_direct_chromatogram_metadata_and_no_fabricated_widths() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("input.d");
    fixture(&input);
    let output = temp.path().join("out.mzML");
    let options = Options {
        allow_experimental: true,
        ..Default::default()
    };
    convert(&input, &output, &options, &AtomicBool::new(false)).unwrap();
    let xml = fs::read_to_string(&output).unwrap();
    let chrom = xml.split("<chromatogram ").nth(1).unwrap();
    assert!(chrom.contains("<precursor>"));
    assert!(chrom.contains("<product>"));
    assert!(!chrom.contains("<precursorList"));
    assert!(!chrom.contains("<productList"));
    assert!(!xml.contains("MS:1000828"));
    assert!(!xml.contains("MS:1000829"));
    assert!(xml.contains("name=\"collision energy\" value=\"0\""));
    let mut read = Reader::open(&output, &options).unwrap();
    let spectrum = read.next_spectrum().unwrap().unwrap();
    assert_eq!(spectrum.polarity(), ScanPolarity::Negative);
    assert_eq!(spectrum.precursor().unwrap().ions[0].mz, 500.2);
    if let Source::Mzml { reader, .. } = &mut read.source {
        assert_eq!(reader.chromatogram_index.len(), 1);
        let chromatogram = reader.get_chromatogram_by_index(0).unwrap();
        assert_eq!(chromatogram.time().unwrap().as_ref(), &[2.5]);
        assert_eq!(chromatogram.intensity().unwrap().as_ref(), &[123.25]);
        assert!(chromatogram.precursor().is_some());
        assert!(chromatogram.product().is_some());
    } else {
        panic!("Expected mzML reader");
    }
}

#[test]
fn contradictory_or_missing_acquisition_method_cannot_produce_output() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("input.d");
    fixture(&input);
    let output = temp.path().join("out.mzML");
    let options = Options {
        allow_experimental: true,
        ..Default::default()
    };
    let path = input.join("AcqData/acqmethod.xml");
    let xml = fs::read_to_string(&path).unwrap().replace("500.2", "600.2");
    fs::write(&path, xml).unwrap();
    let error = convert(&input, &output, &options, &AtomicBool::new(false)).unwrap_err();
    assert!(error.to_string().contains("disagree"));
    assert!(!output.exists());
    fs::remove_file(&path).unwrap();
    assert!(Reader::open(&input, &options).is_err());
}
