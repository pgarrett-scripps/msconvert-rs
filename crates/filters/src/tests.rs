//! Shared test helpers and factory-level tests ported from
//! pwiz/analysis/spectrum_processing/SpectrumListFactoryTest.cpp at ed8dc8a.

use crate::error::FilterError;
use crate::factory::*;
use crate::registry::SPECTRUM_FILTERS;
use msc_model::*;
use std::sync::Arc;

/// `examples::initializeTiny`.
pub fn tiny() -> MSData {
    let mut msd = MSData::new();
    examples::initialize_tiny(&mut msd);
    msd
}

/// Edits spectrum `index` of tiny's in-memory list (pwiz tests mutate the
/// shared `SpectrumPtr` in place; our lists hand out copy-on-write `Arc`s).
pub fn edit_tiny_spectrum(msd: &mut MSData, index: usize, f: impl FnOnce(&mut Spectrum)) {
    let sl = msd.run.spectrum_list_ptr.as_ref().unwrap();
    let mut simple = sl
        .downcast_ref::<SpectrumListSimple>()
        .expect("tiny uses SpectrumListSimple")
        .clone();
    f(Arc::make_mut(&mut simple.spectra[index]));
    msd.run.spectrum_list_ptr = Some(Arc::new(simple));
}

#[test]
fn wrap_basics() {
    // testWrap (the peakPicking part waits for that filter)
    let mut msd = tiny();
    let sl = msd.run.spectrum_list_ptr.clone().unwrap();
    assert!(sl.size() > 2);
    // CompassXtract and pwiz data processing
    assert_eq!(msd.all_data_processing_ptrs().len(), 2);
    assert_eq!(
        msd.all_data_processing_ptrs()[1].processing_methods.len(),
        1
    );

    wrap(&mut msd, "scanNumber [19,20]").unwrap();
    assert_eq!(msd.run.spectrum_list_ptr.as_ref().unwrap().size(), 2);

    // config file lines copied from the command line with quotes intact
    wrap(&mut msd, "'index [1,1]'").unwrap();
    let sl = msd.run.spectrum_list_ptr.clone().unwrap();
    assert_eq!(sl.size(), 1);
    assert_eq!(sl.spectrum_identity(0).unwrap().id, "scan=20");
    let profile = sl
        .spectrum(0, true)
        .unwrap()
        .get_mz_array()
        .unwrap()
        .data
        .clone();
    assert_eq!(profile.len(), 10);
    assert_eq!(profile[0], 0.0);
    assert_eq!(profile[9], 18.0);

    // selection filters add no processing method
    assert_eq!(msd.all_data_processing_ptrs().len(), 2);
    assert_eq!(
        msd.all_data_processing_ptrs()[1].processing_methods.len(),
        1
    );
    assert_eq!(msd.count_filters_applied(), 2);

    // double quotes, no argument
    wrap(&mut msd, "\"stripIT\"").unwrap();
    assert_eq!(msd.count_filters_applied(), 3);
}

#[test]
fn unknown_and_error_kinds() {
    let mut msd = tiny();
    let e = wrap(&mut msd, "bogus 1-2").unwrap_err();
    assert_eq!(
        e,
        FilterError::user("[SpectrumListFactory] Unknown wrapper: bogus 1-2")
    );
    // names are case-sensitive
    assert!(wrap(&mut msd, "MSLevel 1").unwrap_err().is_user_error());
    // not yet ported filters are unknown, not silently ignored
    assert!(
        wrap(&mut msd, "peakPicking true 1-")
            .unwrap_err()
            .is_user_error()
    );
    assert_eq!(msd.count_filters_applied(), 0);
    // IntegerSet syntax errors are runtime errors (fail the file, not the run)
    assert!(!wrap(&mut msd, "msLevel 1,2").unwrap_err().is_user_error());
    // no spectrum list: no-op
    let mut empty = MSData::new();
    wrap(&mut empty, "bogus").unwrap();
}

#[test]
fn wrap_all_collects_errors() {
    let mut msd = tiny();
    let e = wrap_all(&mut msd, &["bogus", "msLevel 2", "polarity sideways"]).unwrap_err();
    assert_eq!(
        e,
        FilterError::user(
            "[SpectrumListFactory] Unknown wrapper: bogus\n[SpectrumListFactory::filterCreator_polarityFilter()] invalid polarity (expected \"positive\" or \"negative\")\n"
        )
    );
    // the valid filter in between was still applied
    assert_eq!(msd.run.spectrum_list_ptr.as_ref().unwrap().size(), 2);

    let mut msd = tiny();
    let e = wrap_all(&mut msd, &["bogus", "msLevel x"]).unwrap_err();
    assert!(!e.is_user_error());
    assert!(
        e.what()
            .ends_with("\n[SpectrumListFactory] Unknown wrapper: bogus\n")
    );
    assert!(e.what().starts_with("invalid syntax \"x\""));

    let mut msd = tiny();
    wrap_all(&mut msd, &["msLevel 2", "sortByScanTime", "metadataFixer"]).unwrap();
    assert_eq!(msd.run.spectrum_list_ptr.as_ref().unwrap().size(), 2);
    assert_eq!(msd.count_filters_applied(), 3);

    // like pwiz, sorting fails when the first two spectra have no comparable
    // scan start time (tiny's scan=21 has none)
    let mut msd = tiny();
    let e = wrap_all(&mut msd, &["msLevel 1", "sortByScanTime"]).unwrap_err();
    assert_eq!(
        e,
        FilterError::runtime("[SortPredicate::ctor] indeterminate result at full detail level\n")
    );
}

#[test]
fn registry_is_consistent() {
    let mut names: Vec<&str> = SPECTRUM_FILTERS.iter().map(|e| e.name).collect();
    for n in &names {
        assert!(
            PWIZ_SPECTRUM_FILTER_ORDER.contains(n),
            "{n} is not a pwiz 3.0.26121 filter"
        );
    }
    names.sort();
    let len = names.len();
    names.dedup();
    assert_eq!(names.len(), len, "duplicate registry line");
    let ordered: Vec<&str> = spectrum_filters().iter().map(|e| e.name).collect();
    let expected: Vec<&str> = PWIZ_SPECTRUM_FILTER_ORDER
        .iter()
        .copied()
        .filter(|n| ordered.contains(n))
        .collect();
    assert_eq!(ordered, expected);
}

#[test]
fn usage_text() {
    // testUsage only prints; check the structure and a verbatim entry
    let brief = usage(false, Some("(more help)"), 80);
    assert!(brief.starts_with("\nSpectrum List Filters\n=====================\n(more help)\nindex <index_value_set>\nid <id_set>\n"));
    assert!(brief.ends_with("\n\n"));
    assert!(brief.lines().all(|l| l.len() <= 80));
    let detailed = usage(true, None, 80);
    assert!(detailed.contains("'[0,2] 5-7' is the set '0 1 2 5 6 7'."));
    assert_eq!(
        usage_for("msLevel"),
        "msLevel <mslevels>\nThis filter selects only spectra with the indicated <mslevels>, expressed as an int_set.\n"
    );
    assert!(
        usage_for("nope")
            .starts_with("Invalid filter name: nope\n\nSupported filters are:\nindex\nid\n")
    );
    let c = chromatogram_usage(false, None, 80);
    assert_eq!(
        c,
        "\nChromatogram List Filters\n=========================\nindex <index_value_set>\n\n"
    );
}
