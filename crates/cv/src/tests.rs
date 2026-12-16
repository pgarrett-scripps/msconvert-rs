// Ported from ProteoWizard pwiz/data/common/cvtest.cpp and CVTranslatorTest.cpp at ed8dc8a (Apache-2.0). See NOTICE.

use super::*;

// cvtest.cpp: test()
#[test]
fn basic_term_info() {
    assert_eq!(cv_term_info(MS_sample_number).name, "sample number");
    assert_eq!(cv_term_info(MS_contact_email).name, "contact email");
    assert_eq!(
        cv_term_info(MS_contact_email).def,
        "Email address of the contact person or organization."
    );

    let z = cv_term_info(MS_zlib_compression);
    assert_eq!(z.parents_is_a, &[MS_binary_data_compression_type]);

    let im = cv_term_info(MS_instrument_model);
    assert_eq!(im.parents_part_of, &[MS_instrument]);

    assert!(cv_term_info(MS_None____OBSOLETE).is_obsolete);

    assert_eq!(
        cv_term_info(MS_regular_expressions_for_a_GUID).def,
        "([A-Fa-f0-9]\\{8\\}-([A-Fa-f0-9]\\{4\\}-)\\{3\\}[A-Fa-f0-9]\\{12\\})."
    );
}

// cvtest.cpp: testIsA()
#[test]
fn is_a() {
    assert!(cv_is_a(UO_dalton, UO_mass_unit));
    assert!(cv_is_a(UO_mass_unit, UO_unit));
    assert!(cv_is_a(UO_dalton, UO_unit));
    assert!(!cv_is_a(UO_dalton, UO_energy_unit));
    assert!(cv_is_a(MS_m_z, MS_m_z));
    assert!(cv_is_a(MS_FT_ICR, MS_mass_analyzer_type));
    assert!(cv_is_a(MS_ion_trap, MS_mass_analyzer_type));
    assert!(cv_is_a(MS_linear_ion_trap, MS_mass_analyzer_type));
    assert!(cv_is_a(MS_linear_ion_trap, MS_ion_trap));
    assert!(cv_is_a(
        MS_radial_ejection_linear_ion_trap,
        MS_mass_analyzer_type
    ));
    assert!(cv_is_a(MS_radial_ejection_linear_ion_trap, MS_ion_trap));
    assert!(cv_is_a(
        MS_radial_ejection_linear_ion_trap,
        MS_linear_ion_trap
    ));
}

// cvtest.cpp: testOtherRelations()
#[test]
fn other_relations() {
    let info = cv_term_info(MS_accuracy);
    assert_eq!(info.other_relations.len(), 2);
    assert_eq!(info.other_relations[0], ("has_units", MS_m_z));
    assert_eq!(info.other_relations[1], ("has_units", UO_parts_per_million));

    let info2 = cv_term_info(MS_Trypsin);
    assert_eq!(info2.other_relations.len(), 1);
    assert_eq!(info2.other_relations[0], ("has_regexp", MS______KR_____P_));
}

// cvtest.cpp: testSynonyms()
#[test]
fn synonyms() {
    let info = cv_term_info(MS_B);
    assert_eq!(info.name, "magnetic field strength");
    assert_eq!(info.exact_synonyms, &["B"]);
    assert_eq!(cv_term_info(MS_QIT).exact_synonyms.len(), 3);

    assert_eq!(cv_term_info(MS_chemical_ionization).short_name(), "CI");
    assert_eq!(cv_term_info(MS_FT_ICR).short_name(), "FT_ICR");
    assert_eq!(
        cv_term_info(MS_fourier_transform_ion_cyclotron_resonance).short_name(),
        "FT_ICR"
    );
    assert_eq!(cv_term_info(CVID_Unknown).short_name(), "Unknown");
}

// cvtest.cpp: testIDTranslation()
#[test]
fn id_translation() {
    let id = |s: &str| cv_term_info_by_id(s).unwrap().cvid;
    assert_eq!(id("MS:1000025"), MS_B);
    assert_eq!(id("MS:1000042"), MS_peak_intensity);
    assert_eq!(id("UO:0000231"), UO_information_unit);
    assert_eq!(id("XX:0000231"), CVID_Unknown);
    assert_eq!(id("UNIMOD:915"), CVID_Unknown);
    assert_eq!(id("FOO:"), CVID_Unknown);
    assert_eq!(id(":FOO"), CVID_Unknown);
    assert_eq!(id("MS"), CVID_Unknown);
    // pwiz throws out_of_range for an unknown MS accession
    assert!(cv_term_info_by_id("MS:9999999").is_err());
}

// cvtest.cpp: testPropertyValues() -- UNIMOD definitions and property values are
// deliberately not embedded (licence unconfirmed); accession, name and is_a remain.
#[test]
fn property_values() {
    let phospho = cv_term_info(UNIMOD_Phospho);
    assert_eq!(phospho.id, "UNIMOD:21");
    assert_eq!(phospho.name, "Phospho");
    assert_eq!(phospho.def, "");
    assert!(phospho.property_values.is_empty());
    assert_eq!(phospho.property_value("delta_composition").count(), 0);
    assert!(!phospho.parents_is_a.is_empty());
}

#[test]
fn raw_cvids_never_panic() {
    assert_eq!(CVID::from_raw(1000511), Some(MS_ms_level));
    assert_eq!(CVID::from_raw(-1), Some(CVID_Unknown));
    assert_eq!(CVID::from_raw(999_999_999), None);
    assert_eq!(MS_ms_level.raw(), 1000511);
    let bogus = CVID(123_456_789);
    assert_eq!(cv_term_info(bogus).cvid, CVID_Unknown);
    assert!(!cv_is_a(bogus, MS_spectrum_type));
    assert!(cv_is_a(bogus, bogus));
    assert!(!cv_is_a(CVID_Unknown, MS_spectrum_type));
}

// cvtest.cpp: testThreadSafety() -- the table is immutable static data; exercise concurrent first use.
#[test]
fn thread_safety() {
    let handles: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(|| {
                assert_eq!(cv_term_info_by_name("ms level").unwrap().cvid, MS_ms_level);
                assert_eq!(cvids().len(), all_terms().len());
                assert!(cv_is_a(MS_radial_ejection_linear_ion_trap, MS_ion_trap));
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

// CVTranslatorTest.cpp: test()
#[test]
fn cv_translator() {
    let mut translator = CVTranslator::new();
    assert_eq!(translator.translate("FT-ICR"), MS_FT_ICR);
    assert_eq!(translator.translate(" \nFT -  \tICR\t"), MS_FT_ICR);
    assert_eq!(translator.translate(" Total \t\n iOn  @#$CurRENT"), MS_TIC);
    assert_eq!(translator.translate("Darren Kessner"), CVID_Unknown);
    translator
        .insert("DARREN.#$@#$^KESSNER", MS_software)
        .unwrap();
    assert_eq!(translator.translate("dARren kESSner"), MS_software);
    assert!(translator.insert("darren kessner", MS_m_z).is_err());
    assert_eq!(translator.translate(" itms "), MS_ion_trap);
    assert_eq!(translator.translate(" FTmS\n"), MS_FT_ICR);
}

// Table invariants pwiz relies on.
#[test]
fn table_invariants() {
    assert_eq!(cvids()[0], CVID_Unknown);
    assert_eq!(cv_term_info(CVID_Unknown).id, "??:0000000");
    assert_eq!(MS_ms_level, CVID(1000511));
    assert_eq!(UO_second, CVID(400000010));
    assert_eq!(cv_term_info(UO_second).id, "UO:0000010");
    assert_eq!(cv_term_info(MS_ms_level).value_types, &["xsd:int"]);
    assert_eq!(cv_term_info(MS_ms_level).prefix(), "MS");
    // every parent and relation target is itself a term
    for t in all_terms() {
        for p in t.parents_is_a.iter().chain(t.parents_part_of) {
            assert!(try_cv_term_info(*p).is_some(), "{} parent {}", t.id, p.0);
        }
        assert_eq!(cv_term_info(t.cvid).id, t.id);
    }
    assert_eq!(format!("{:?}", MS_ms_level), "MS_ms_level");
    assert_eq!(format!("{}", MS_ms_level), "1000511");
}

#[test]
fn cv_descriptions() {
    let ms = cv("MS").unwrap();
    assert_eq!(ms.id, "MS");
    assert_eq!(ms.version, "4.1.232");
    assert_eq!(
        ms.full_name,
        "Proteomics Standards Initiative Mass Spectrometry Ontology"
    );
    assert_eq!(
        ms.uri,
        "https://raw.githubusercontent.com/HUPO-PSI/psi-ms-CV/master/psi-ms.obo"
    );
    let uo = cv("UO").unwrap();
    assert_eq!(uo.version, "releases/2026-01-16");
    assert_eq!(uo.full_name, "Unit Ontology");
    assert_eq!(cv("UNIMOD").unwrap().version, "2025-06-17");
    assert_eq!(cv("PEFF").unwrap().uri, ms.uri);
    assert!(cv("XX").is_err());
}
