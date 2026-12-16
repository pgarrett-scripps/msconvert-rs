//! `chargeStatePredictor` (size M/XL): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `chargeStatePredictor` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! SpectrumList_ChargeStateCalculator.cpp (makeMS2 needs the libsvm models). See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "chargeStatePredictor",
    usage: "[overrideExistingCharge=<true|false (false)>] [maxMultipleCharge=<int (3)>] [minMultipleCharge=<int (2)>] [singleChargeFractionTIC=<real (0.9)>] [maxKnownCharge=<int (0)>] [makeMS2=<true|false (false)>]",
    details: "Predicts MSn spectrum precursors to be singly or multiply charged depending on the ratio of intensity above and below the precursor m/z, or optionally using the \"makeMS2\" algorithm\n  <overrideExistingCharge> : always override existing charge information (default:\"false\")\n  <maxMultipleCharge> (default 3) and <minMultipleCharge> (default 2): range of values to add to the spectrum's existing \"MS_possible_charge_state\" values.If these are the same values, the spectrum's MS_possible_charge_state values are removed and replaced with this single value.\n  <singleChargeFractionTIC> : is a percentage expressed as a value between 0 and 1 (the default is 0.9, or 90 percent). This is the value used as the previously mentioned ratio of intensity above and below the precursor m/z.\n  <maxKnownCharge> (default is 0, meaning no maximum): the maximum charge allowed for \"known\" charges even if override existing charge is false. This allows overriding junk charge calls like +15 peptides.\n  <algorithmMakeMS2> : default is \"false\", when set to \"true\" the \"makeMS2\" algorithm is used instead of the one described above.",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
