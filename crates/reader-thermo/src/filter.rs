// Original work for msconvert-rs (Apache-2.0). Reimplements, from oracle output, the scan
// filter text that pwiz copies from Thermo's RawFileReader (`ScanInfo::filter`); no pwiz or
// vendor code is ported here. pwiz's own filter parser (ScanFilter.cpp) is LGPL and not used.

//! Thermo scan filter strings.
//!
//! Grammar, in the order the oracle writes the tokens:
//! `<analyzer> <polarity> <c|p> <ionization> [sid=<energy>] [t] [d] [cv=<voltage>] <scan type>
//! [msx] ms[<n>] [<precursor>@<activation><energy> ...] [<low>-<high>[, ...]]`.
//! Masses are written with the file's filter mass precision (2 or 4 decimals), energies and
//! voltages with two. Tokens whose source fields are not known (for example enhanced "E",
//! wideband "w", ultra "u", lock mass "lock") are never written.

use crate::detail::ScanType;
use crate::raw::ScanInfo;
use msc_io::{Error, Result};
use std::fmt::Write;

/// Renders the filter string of a scan.
pub fn render(info: &ScanInfo, precision: usize) -> Result<String> {
    use sage_plus_raw::Analyzer as A;
    let p = &info.event.preamble;
    let mut out = String::with_capacity(96);
    out.push_str(match p.analyzer() {
        Some(A::ITMS) => "ITMS",
        Some(A::TQMS) => "TQMS",
        Some(A::SQMS) => "SQMS",
        Some(A::TOFMS) => "TOFMS",
        Some(A::FTMS) => "FTMS",
        Some(A::Sector) => "SECTOR",
        None => {
            return Err(Error::Unsupported(format!(
                "[Reader_Thermo] scan {}: unknown mass analyzer code {} in the scan event",
                info.scan,
                p.bytes.get(40).copied().unwrap_or(0)
            )));
        }
    });
    out.push_str(match p.polarity() {
        Some(sage_plus_raw::Polarity::Positive) => " +",
        Some(sage_plus_raw::Polarity::Negative) => " -",
        None => "",
    });
    out.push_str(if info.is_profile_scan() { " p" } else { " c" });
    use sage_plus_raw::Ionization as I;
    if let Some(ion) = p.ionization() {
        out.push(' ');
        out.push_str(match ion {
            I::EI => "EI",
            I::CI => "CI",
            I::FABI => "FAB",
            I::ESI => "ESI",
            I::APCI => "APCI",
            I::NSI => "NSI",
            I::TSI => "TSP",
            I::FDI => "FD",
            I::MALDI => "MALDI",
            I::GDI => "GD",
        });
    }
    if info.source_cid_on() {
        let _ = write!(out, " sid={:.2}", info.source_offset_voltage()?);
    }
    if info.turbo_scan() {
        out.push_str(" t");
    }
    if info.is_dependent() {
        out.push_str(" d");
    }
    if info.faims_on()
        && let Some(cv) = info.compensation_voltage()
    {
        let _ = write!(out, " cv={cv:.2}");
    }
    out.push(' ');
    out.push_str(match info.scan_type {
        ScanType::Full => "Full",
        ScanType::Zoom => "Z",
        ScanType::Sim => "SIM",
        ScanType::Srm => "SRM",
        ScanType::Crm => "CRM",
        ScanType::Q1 => "Q1MS",
        ScanType::Q3 => "Q3MS",
        ScanType::Unknown => "Full",
    });
    if info.is_msx {
        out.push_str(" msx");
    }
    if info.ms_order == 1 {
        out.push_str(" ms");
    } else {
        let _ = write!(out, " ms{}", info.ms_order);
    }
    let reactions = if info.ms_order > 1 {
        &info.event.reactions[..]
    } else {
        &[]
    };
    for r in reactions {
        let token = crate::raw::PrecursorInfo::token(r.unknown_long1);
        let _ = write!(
            out,
            " {:.*}@{}{:.2}",
            precision, r.precursor_mz, token, r.energy
        );
    }
    let ranges = info.scan_ranges();
    if !ranges.is_empty() {
        out.push_str(" [");
        for (i, (lo, hi)) in ranges.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            let _ = write!(out, "{lo:.precision$}-{hi:.precision$}");
        }
        out.push(']');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn number_formatting() {
        assert_eq!(format!("{:.*}", 2, 722.32421875), "722.32");
        assert_eq!(format!("{:.*}", 4, 419.3155517578125), "419.3156");
        assert_eq!(format!("{:.2}", 111.3924789428711), "111.39");
    }
}
