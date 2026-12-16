// Ported from ProteoWizard pwiz/analysis/spectrum_processing/SpectrumListFactory.cpp and
// pwiz/analysis/chromatogram_processing/ChromatogramListFactory.cpp (wrap, usage) at ed8dc8a
// (Apache-2.0). See NOTICE.

//! `--filter` and `--chromatogramFilter` dispatch.
//! pwiz: `SpectrumListFactory`, `ChromatogramListFactory`.

use crate::error::{FilterError, Result};
use crate::istream::is_space;
use crate::registry::{CHROMATOGRAM_FILTERS, SPECTRUM_FILTERS};
use msc_model::{ChromatogramListPtr, MSData, SpectrumListPtr};

/// Builds a spectrum filter: `(msd, inner list, argument text)`.
/// The argument is everything after the filter name, including the leading
/// space. pwiz: `FilterCreator` (`msd.run.spectrumListPtr` is passed as `inner`).
pub type SpectrumFilterCreator = fn(&MSData, SpectrumListPtr, &str) -> Result<SpectrumListPtr>;

/// Builds a chromatogram filter. pwiz: ChromatogramListFactory `FilterCreator`.
pub type ChromatogramFilterCreator =
    fn(&MSData, ChromatogramListPtr, &str) -> Result<ChromatogramListPtr>;

/// One `--filter` entry. pwiz: `JumpTableEntry` (`command`, `usage[0]`, `usage[1]`, `creator`).
#[derive(Clone, Copy)]
pub struct SpectrumFilterEntry {
    /// Filter name, matched case-sensitively (pwiz `command`).
    pub name: &'static str,
    /// Argument synopsis, exactly as pwiz (`usage[0]`).
    pub usage: &'static str,
    /// Detailed help, exactly as pwiz (`usage[1]`).
    pub details: &'static str,
    /// Constructor (pwiz `filterCreator_*`).
    pub create: SpectrumFilterCreator,
}

/// One `--chromatogramFilter` entry.
#[derive(Clone, Copy)]
pub struct ChromatogramFilterEntry {
    /// Filter name.
    pub name: &'static str,
    /// Argument synopsis, exactly as pwiz.
    pub usage: &'static str,
    /// Detailed help, exactly as pwiz.
    pub details: &'static str,
    /// Constructor.
    pub create: ChromatogramFilterCreator,
}

/// pwiz's spectrum jump table order (SpectrumListFactory.cpp:1689); help lists
/// registered filters in this order whatever order the registry lines are in.
pub const PWIZ_SPECTRUM_FILTER_ORDER: [&str; 39] = [
    "index",
    "id",
    "msLevel",
    "chargeState",
    "precursorRecalculation",
    "mzRefiner",
    "lockmassRefiner",
    "precursorRefine",
    "peakPicking",
    "scanNumber",
    "scanEvent",
    "scanTime",
    "sortByScanTime",
    "stripIT",
    "metadataFixer",
    "titleMaker",
    "threshold",
    "mzWindow",
    "mzPrecursors",
    "isolationWindows",
    "isolationWidth",
    "defaultArrayLength",
    "zeroSamples",
    "mzPresent",
    "scanSumming",
    "thermoScanFilter",
    "mzShift",
    "MS2Denoise",
    "MS2Deisotope",
    "ETDFilter",
    "demultiplex",
    "chargeStatePredictor",
    "turbocharger",
    "activation",
    "collisionEnergy",
    "analyzer",
    "analyzerType",
    "polarity",
    "diaUmpire",
];

/// pwiz's chromatogram jump table order.
pub const PWIZ_CHROMATOGRAM_FILTER_ORDER: [&str; 2] = ["index", "lockmassRefiner"];

fn order_of(order: &[&str], name: &str) -> usize {
    order.iter().position(|n| *n == name).unwrap_or(usize::MAX)
}

/// Registered spectrum filters in pwiz help order.
pub fn spectrum_filters() -> Vec<&'static SpectrumFilterEntry> {
    let mut v: Vec<_> = SPECTRUM_FILTERS.iter().collect();
    v.sort_by_key(|e| order_of(&PWIZ_SPECTRUM_FILTER_ORDER, e.name));
    v
}

/// Registered chromatogram filters in pwiz help order.
pub fn chromatogram_filters() -> Vec<&'static ChromatogramFilterEntry> {
    let mut v: Vec<_> = CHROMATOGRAM_FILTERS.iter().collect();
    v.sort_by_key(|e| order_of(&PWIZ_CHROMATOGRAM_FILTER_ORDER, e.name));
    v
}

/// Splits `wrapper` into (command, arg) like pwiz: `iss >> command` (first
/// whitespace-delimited token) and `arg = wrapper.substr(command.size())`.
fn split_command(wrapper: &str) -> (String, String) {
    let command: String = wrapper
        .trim_start_matches(|c: char| c.is_ascii() && is_space(c as u8))
        .split(|c: char| c.is_ascii() && is_space(c as u8))
        .next()
        .unwrap_or("")
        .to_string();
    let arg = String::from_utf8_lossy(&wrapper.as_bytes()[command.len().min(wrapper.len())..])
        .into_owned();
    (command, arg)
}

/// Resolves the entry for `wrapper`, retrying with one layer of quotes removed
/// (a quoted command line copied into a config file, e.g. `filter="index [3,7]"`).
/// Returns the entry index and the argument text.
fn lookup<'a, E>(
    entries: &'a [E],
    name_of: fn(&E) -> &str,
    wrapper: &str,
) -> Option<(&'a E, String)> {
    let (mut command, mut arg) = split_command(wrapper);
    if let Some(e) = entries.iter().find(|e| name_of(e) == command) {
        return Some((e, arg));
    }
    let quot = if command.starts_with('"') {
        "\""
    } else if command.starts_with('\'') {
        "'"
    } else {
        ""
    };
    if quot.is_empty() {
        return None;
    }
    command.remove(0);
    if !arg.is_empty() {
        if arg.ends_with(quot) {
            arg.pop();
        }
    } else if command.ends_with(quot) {
        command.pop();
    }
    entries
        .iter()
        .find(|e| name_of(e) == command)
        .map(|e| (e, arg))
}

/// Applies one `--filter` to `list`. Like pwiz's `wrap` but without touching
/// an `MSData`: the caller replaces its list and calls `msd.filter_applied()`
/// (use [`wrap`] to do both). Unknown filter: `User("[SpectrumListFactory] Unknown wrapper: ...")`.
pub fn wrap_list(list: SpectrumListPtr, wrapper: &str, msd: &MSData) -> Result<SpectrumListPtr> {
    let Some((entry, arg)) = lookup(SPECTRUM_FILTERS, |e| e.name, wrapper) else {
        return Err(FilterError::user(format!(
            "[SpectrumListFactory] Unknown wrapper: {wrapper}"
        )));
    };
    (entry.create)(msd, list, &arg)
}

/// Wraps `msd.run.spectrum_list_ptr` with one filter and counts it
/// (`msd.filter_applied()`). No-op without a spectrum list.
/// pwiz: `SpectrumListFactory::wrap(MSData&, const string&)`.
pub fn wrap(msd: &mut MSData, wrapper: &str) -> Result<()> {
    let Some(list) = msd.run.spectrum_list_ptr.clone() else {
        return Ok(());
    };
    let filtered = wrap_list(list, wrapper, msd)?;
    msd.filter_applied(); // increase the filter count
    msd.run.spectrum_list_ptr = Some(filtered);
    Ok(())
}

/// Applies every filter in order, collecting errors like pwiz: all filters are
/// attempted; if any non-user error occurred the result is
/// `Runtime(other errors + user errors)`, else `User(user errors)`; each
/// message is followed by `\n`.
/// pwiz: `SpectrumListFactory::wrap(MSData&, const vector<string>&)`.
pub fn wrap_all(msd: &mut MSData, wrappers: &[impl AsRef<str>]) -> Result<()> {
    let mut user_errors = String::new();
    let mut other_errors = String::new();
    for w in wrappers {
        match wrap(msd, w.as_ref()) {
            Ok(()) => {}
            Err(FilterError::User(m)) => {
                user_errors.push_str(&m);
                user_errors.push('\n');
            }
            Err(FilterError::Runtime(m)) => {
                other_errors.push_str(&m);
                other_errors.push('\n');
            }
        }
    }
    if !other_errors.is_empty() {
        return Err(FilterError::Runtime(other_errors + &user_errors));
    }
    if !user_errors.is_empty() {
        return Err(FilterError::User(user_errors));
    }
    Ok(())
}

/// Applies one `--chromatogramFilter` to `list`; `Ok(None)` for an unknown
/// name (pwiz prints `[ChromatogramListFactory] Ignoring wrapper: ...` to
/// stderr and continues).
pub fn wrap_chromatogram_list(
    list: ChromatogramListPtr,
    wrapper: &str,
    msd: &MSData,
) -> Result<Option<ChromatogramListPtr>> {
    let Some((entry, arg)) = lookup(CHROMATOGRAM_FILTERS, |e| e.name, wrapper) else {
        eprintln!("[ChromatogramListFactory] Ignoring wrapper: {wrapper}");
        return Ok(None);
    };
    (entry.create)(msd, list, &arg).map(Some)
}

/// pwiz `ChromatogramListFactory::wrap(MSData&, const string&)`.
pub fn wrap_chromatogram(msd: &mut MSData, wrapper: &str) -> Result<()> {
    let Some(list) = msd.run.chromatogram_list_ptr.clone() else {
        return Ok(());
    };
    if let Some(filtered) = wrap_chromatogram_list(list, wrapper, msd)? {
        msd.filter_applied();
        msd.run.chromatogram_list_ptr = Some(filtered);
    }
    Ok(())
}

/// pwiz `ChromatogramListFactory::wrap(MSData&, const vector<string>&)`:
/// applied in order, the first error propagates (no aggregation).
pub fn wrap_chromatogram_all(msd: &mut MSData, wrappers: &[impl AsRef<str>]) -> Result<()> {
    for w in wrappers {
        wrap_chromatogram(msd, w.as_ref())?;
    }
    Ok(())
}

const INT_SET_HELP: &str = "Many filters take 'int_set' arguments.  An 'int_set' is a list of intervals of the form [a,b] or a[-][b].\n\
For example '[0,3]' and '0-3' both mean 'the set of integers from 0 to 3 inclusive'.\n\
'1-' means 'the set of integers from 1 to the largest allowable number'.  \n\
'9' is also an integer set, equivalent to '[9,9]'.\n\
'[0,2] 5-7' is the set '0 1 2 5 6 7'. \n\n";

/// pwiz's "tidy up the word wrap" pass of `usage()`.
fn word_wrap(s: String, max_line_length: usize) -> String {
    let mut str = s.into_bytes();
    let mut last_pos = 0usize;
    let mut cur_pos = max_line_length;
    while cur_pos < str.len() {
        let newline_pos = str[..=cur_pos].iter().rposition(|&c| c == b'\n');
        match newline_pos {
            Some(nl) if nl > last_pos => {
                last_pos = cur_pos;
                cur_pos = nl + max_line_length + 1;
            }
            _ => {
                // no newline within next wrap chars, add one
                let space_pos = str[..=cur_pos].iter().rposition(|&c| c == b' ');
                last_pos = cur_pos;
                match space_pos {
                    None => cur_pos += 1, // no spaces, go long
                    Some(sp) => {
                        str[sp] = b'\n';
                        cur_pos = sp + max_line_length + 1;
                    }
                }
            }
        }
    }
    String::from_utf8_lossy(&str).into_owned()
}

/// Help text for the registered spectrum filters.
/// pwiz: `SpectrumListFactory::usage(detailedHelp, morehelp_prompt, maxLineLength)`
/// (msconvert passes 80 for `maxLineLength`).
pub fn usage(detailed_help: bool, morehelp_prompt: Option<&str>, max_line_length: usize) -> String {
    let mut oss = String::from("\nSpectrum List Filters\n=====================\n");
    if !detailed_help {
        if let Some(p) = morehelp_prompt {
            oss.push_str(p);
            oss.push('\n');
        }
    } else {
        oss.push('\n');
        oss.push_str("Note: Filters are applied sequentially in the order that you list them, and the sequence order ");
        oss.push_str("can make a large difference in your output.  In particular, the peakPicking filter must be first ");
        oss.push_str("in line if you wish to use the vendor-supplied centroiding algorithms since these use the vendor ");
        oss.push_str("DLLs, which only operate on raw untransformed data.\n\n");
        oss.push_str(INT_SET_HELP);
    }
    for e in spectrum_filters() {
        if detailed_help {
            oss.push_str(&format!("{} {}\n{}\n\n", e.name, e.usage, e.details));
        } else {
            oss.push_str(&format!("{} {}\n", e.name, e.usage));
        }
    }
    oss.push('\n');
    word_wrap(oss, max_line_length)
}

/// Detailed help for one spectrum filter, or the list of filter names.
/// pwiz: `SpectrumListFactory::usage(const std::string& detailedHelpForFilter)`.
pub fn usage_for(detailed_help_for_filter: &str) -> String {
    let filters = spectrum_filters();
    if let Some(e) = filters.iter().find(|e| e.name == detailed_help_for_filter) {
        return format!("{} {}\n{}\n", e.name, e.usage, e.details);
    }
    let mut oss =
        format!("Invalid filter name: {detailed_help_for_filter}\n\nSupported filters are:\n");
    for e in filters {
        oss.push_str(e.name);
        oss.push('\n');
    }
    oss
}

/// Help text for the registered chromatogram filters.
/// pwiz: `ChromatogramListFactory::usage(detailedHelp, morehelp_prompt, maxLineLength)`.
pub fn chromatogram_usage(
    detailed_help: bool,
    morehelp_prompt: Option<&str>,
    max_line_length: usize,
) -> String {
    let mut oss = String::from("\nChromatogram List Filters\n=========================\n");
    if !detailed_help {
        if let Some(p) = morehelp_prompt {
            oss.push_str(p);
            oss.push('\n');
        }
    } else {
        oss.push('\n');
        oss.push_str("Note: Filters are applied sequentially in the order that you list them, and the sequence order ");
        oss.push_str("can make a large difference in your output.\n\n");
        oss.push_str(INT_SET_HELP);
    }
    for e in chromatogram_filters() {
        if detailed_help {
            oss.push_str(&format!("{} {}\n{}\n\n", e.name, e.usage, e.details));
        } else {
            oss.push_str(&format!("{} {}\n", e.name, e.usage));
        }
    }
    oss.push('\n');
    word_wrap(oss, max_line_length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_split() {
        assert_eq!(
            split_command("index [3,7]"),
            ("index".to_string(), " [3,7]".to_string())
        );
        assert_eq!(
            split_command("stripIT"),
            ("stripIT".to_string(), String::new())
        );
        // pwiz takes substr(command.size()) of the untrimmed text
        assert_eq!(
            split_command(" msLevel 2"),
            ("msLevel".to_string(), "l 2".to_string())
        );
    }

    #[test]
    fn word_wrap_matches_pwiz_rules() {
        assert_eq!(word_wrap("aaa bbb ccc".into(), 5), "aaa\nbbb\nccc");
        assert_eq!(word_wrap("ab\ncd efgh ij".into(), 4), "ab\ncd\nefgh\nij");
        assert_eq!(word_wrap("abcdefgh ij".into(), 4), "abcdefgh\nij");
    }
}
