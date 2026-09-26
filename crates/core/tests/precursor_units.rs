use msconvert_rs_core::{Options, convert::convert, readers::Reader, writers::Writer};
use std::{fs, sync::atomic::AtomicBool};

#[test]
fn precursor_intensity_preserves_source_units_precision_and_absence_of_units() {
    for unit in [
        "unitCvRef=\"MS\" unitAccession=\"MS:1000132\" unitName=\"percent of base peak\"",
        "unitCvRef=\"MS\" unitAccession=\"MS:1000814\" unitName=\"counts per second\"",
        "",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let mgf = temp.path().join("source.mgf");
        fs::write(
            &mgf,
            "BEGIN IONS\nTITLE=scan=1\nPEPMASS=500\nRTINSECONDS=60\n100 20\n200 40\nEND IONS\n",
        )
        .unwrap();
        let seed = temp.path().join("seed.mzML");
        let options = Options {
            indexed: false,
            ..Default::default()
        };
        convert(&mgf, &seed, &options, &AtomicBool::new(false)).unwrap();
        let intensity = format!(
            "<cvParam cvRef=\"MS\" accession=\"MS:1000042\" name=\"peak intensity\" value=\"123456789.125\" {unit}/>"
        );
        let source = temp.path().join("input.mzML");
        let mut xml = fs::read_to_string(seed).unwrap();
        if let Some(marker) = xml.find("msconvert-rs precursor intensity absent") {
            let begin = xml[..marker].rfind('<').unwrap();
            let end = marker + xml[marker..].find('>').unwrap() + 1;
            xml.replace_range(begin..end, "");
        }
        let xml = xml.replace("<selectedIon>", &format!("<selectedIon>{intensity}"));
        fs::write(&source, xml).unwrap();
        let output = temp.path().join("output.mzML");
        convert(&source, &output, &options, &AtomicBool::new(false)).unwrap();
        let xml = fs::read_to_string(output).unwrap();
        let begin = xml.find("<selectedIon>").unwrap();
        let end = begin + xml[begin..].find("</selectedIon>").unwrap();
        let ion = &xml[begin..end];
        assert_eq!(ion.matches("accession=\"MS:1000042\"").count(), 1);
        assert!(ion.contains("value=\"123456789.125\""));
        if unit.is_empty() {
            assert!(!ion.contains("MS:1000131"));
            assert!(!ion.contains("MS:1000132"));
            assert!(!ion.contains("MS:1000814"));
        } else {
            let accession = if unit.contains("1000132") {
                "MS:1000132"
            } else {
                "MS:1000814"
            };
            assert!(ion.contains(accession));
            assert!(!ion.contains("MS:1000131"));
        }
        let changed = temp.path().join("changed.mzML");
        let mut reader = Reader::open(&source, &options).unwrap();
        let mut spectrum = reader.next_spectrum().unwrap().unwrap();
        spectrum.description.precursor[0].ions[0].intensity = 42.5;
        let mut writer = Writer::new(
            fs::File::create(&changed).unwrap(),
            &source,
            &reader.metadata,
            1,
            &options,
        )
        .unwrap();
        writer.write(&spectrum).unwrap();
        writer.close().unwrap();
        let changed = fs::read_to_string(changed).unwrap();
        assert!(changed.contains("value=\"42.5\""));
        assert!(!changed.contains("123456789.125"));
        if !unit.is_empty() {
            assert!(changed.contains(if unit.contains("1000132") {
                "MS:1000132"
            } else {
                "MS:1000814"
            }));
        }
    }
}
