//! `titleMaker` (size M): NOT YET PORTED. Port it into this file only.
//!
//! pwiz: `filterCreator_*` for `titleMaker` in pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp,
//! SpectrumList_TitleMaker.cpp. See docs/clone/FILTERS-HOWTO.md. When ported: add the provenance header line,
//! write `fn create(ctx: &FilterContext, inner: SpectrumListPtr, arg: &str) -> Result<SpectrumListPtr>`,
//! set `ENTRY` to `Some(SpectrumFilterEntry { info: INFO, create })`, and add the ported tests below.

use crate::factory::{FilterInfo, SpectrumFilterEntry};

/// Name and pwiz help text (verbatim; checked against tests/fixtures/pwiz_usage.json).
pub const INFO: FilterInfo = FilterInfo {
    name: "titleMaker",
    usage: "<format_string>",
    details: "This filter adds or replaces spectrum titles according to specified <format_string>. You can use it, for example, to customize the TITLE line in MGF output in msconvert.  The following keywords are recognized: \n   \"<RunId>\" - prints the spectrum's Run id - for example, \"Data.d\" from \"C:/Agilent/Data.d/AcqData/mspeak.bin\"\n   \"<Index>\" - prints the spectrum's index\n   \"<Id>\" - prints the spectrum's nativeID\n   \"<SourcePath>\" - prints the path of the spectrum's source data\n   \"<ScanNumber>\" - if the nativeID can be represented as a single number, prints that number, else index+1\n   \"<IonMobility>\" - for the first scan of a spectrum, prints the \"ion mobility drift time\" or \"inverse reduced ion mobility\" value\n   \"<ActivationType>\" - for the first precursor, prints the spectrum's \"dissociation method\" value\n   \"<IsolationMz>\" - for the first precursor, prints the spectrum's \"isolation target m/z\" value\n   \"<PrecursorSpectrumId>\" - prints the nativeID of the spectrum of the first precursor\n   \"<SelectedIonMz>\" - prints the m/z value of the first selected ion of the first precursor\n   \"<ChargeState>\" - prints the charge state for the first selected ion of the first precursor\n   \"<SpectrumType>\" - prints the spectrum type\n   \"<ScanStartTimeInSeconds>\" - prints the spectrum's first scan's start time, in seconds\n   \"<ScanStartTimeInMinutes>\" - prints the spectrum's first scan's start time, in minutes\n   \"<BasePeakMz>\" - prints the spectrum's base peak m/z\n   \"<BasePeakIntensity>\" - prints the spectrum's base peak intensity\n   \"<TotalIonCurrent>\" - prints the spectrum's total ion current\n   \"<MsLevel>\" - prints the spectrum's MS level\nFor example, to create a TITLE line in msconvert MGF output with the \"name.first_scan.last_scan.charge\" style (eg. \"mydata.145.145.2\"), use\n--filter \"titleMaker <RunId>.<ScanNumber>.<ScanNumber>.<ChargeState>\"",
};

/// Registry entry: `None` until ported, so the name is still an unknown filter.
pub const ENTRY: Option<SpectrumFilterEntry> = None;
