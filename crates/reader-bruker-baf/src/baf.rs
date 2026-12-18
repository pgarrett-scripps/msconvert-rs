// What pwiz's vendor API (BAF2SQL through pwiz_aux CompassData) reports for a BAF acquisition,
// reconstructed on the open BAF decoder OpenReadout `openreadout-bruker-tims` 0.4.0
// (https://github.com/openreadout/openreadout, MIT OR Apache-2.0; module `baf`, layout in its
// docs/formats/bruker-baf.md). No vendor binary or vendor API source was consulted; every rule
// below that is not a direct decoder value was observed on the pwiz corpus fixture
// CsI_Pos_0_G1_000003.d against msconvert 3.0.26121 output (docs/differences/reader-bruker-baf.md).

//! The catalog of one `analysis.baf` and the gates that keep output inside what an oracle
//! fixture verified.

use msc_io::{Error, Result};
use openreadout_bruker_tims::baf::calibration::{Calibration, parse_payload};
use openreadout_bruker_tims::baf::dataset::BafDataset;
use openreadout_bruker_tims::baf::records::{
    AcquisitionHeader, TAG_ACQUISITION, TAG_PROFILE, TAG_SPECTRUM, TAG_STRINGS, TAG_SUMMARY,
    TAG_TRAILER, TAG_WRITER, cstr, parse_acquisition, parse_pointers, parse_summary, parse_trailer,
};
use openreadout_bruker_tims::baf::spectrum::{parse_spectrum, variable};
use openreadout_core::reader::Dataset;
use openreadout_core::source::Input;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The writer id of the only BAF verified against oracle output (fixture CsI_Pos_0_G1_000003.d).
pub(crate) const VERIFIED_WRITER: &str = "BCC4_3_72_0";
/// The instrument serial number the vendor API reports for that writer and an apex instrument.
/// Its source in the file is unknown (no field holds it); see the differences file.
pub(crate) const OBSERVED_SERIAL: &str = "-1.3";

/// Largest record read whole.
const MAX_RECORD: u64 = 1 << 30;

fn unsupported(what: impl std::fmt::Display) -> Error {
    Error::Unsupported(format!("[Reader_Bruker] Bruker BAF: {what}"))
}

fn malformed(what: impl std::fmt::Display) -> Error {
    Error::Malformed(format!("[Reader_Bruker] Bruker BAF: {what}"))
}

fn decoder(e: openreadout_core::Error) -> Error {
    malformed(format!(
        "the BAF decoder (openreadout-bruker-tims 0.4.0) failed: {e}"
    ))
}

/// One spectrum as the vendor API reports it (everything pwiz asks `MSSpectrum` for).
#[derive(Clone, Debug)]
pub(crate) struct BafSpectrum {
    /// Spectrum id in the file (1-based, consecutive; pwiz's `scan=` number).
    pub id: u32,
    pub ms_level: i32,
    /// Retention time in seconds.
    pub retention_time: f64,
    pub scan_range: (f64, f64),
    /// `true` positive, `false` negative.
    pub positive: bool,
    pub tic: f64,
    pub bpi: f64,
    /// Number of profile samples (`getProfileDataSize`).
    pub profile_size: usize,
}

/// pwiz `CompassData` for one BAF acquisition.
pub(crate) struct BafData {
    pub spectra: Vec<BafSpectrum>,
    /// Acquisition software name (string 4 of the header's string table).
    pub acquisition_software: String,
    /// Its version (string 5).
    pub acquisition_software_version: String,
    /// `getAnalysisDateTime`, already as pwiz writes it.
    pub start_time_stamp: String,
    dataset: Mutex<BafDataset>,
}

fn read_at(file: &mut File, path: &Path, at: u64, n: u64) -> Result<Vec<u8>> {
    let len = usize::try_from(n).map_err(|_| malformed("record too large"))?;
    let mut buf = vec![0u8; len];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut buf).map_err(|e| {
        malformed(format!(
            "{}: cannot read {n} bytes at offset {at}: {e}",
            path.display()
        ))
    })?;
    Ok(buf)
}

fn le_u32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes(s.try_into().expect("4 bytes")))
}

/// (length, tag) of the record at `at`.
fn record_head(file: &mut File, path: &Path, at: u64, file_len: u64) -> Result<(u64, u32)> {
    let h = read_at(file, path, at, 8)?;
    let len = u64::from(le_u32(&h, 0).unwrap_or(0));
    let tag = le_u32(&h, 4).unwrap_or(0);
    if len < 8 || at.saturating_add(len) > file_len || tag & 0xFFFF_0000 != 0xBFA0_0000 {
        return Err(malformed(format!(
            "offset {at} is not a BAF record (length {len}, tag {tag:#010x})"
        )));
    }
    if len > MAX_RECORD {
        return Err(malformed(format!("record of {len} bytes at offset {at}")));
    }
    Ok((len, tag))
}

fn read_record(file: &mut File, path: &Path, at: u64, file_len: u64) -> Result<(u32, Vec<u8>)> {
    let (len, tag) = record_head(file, path, at, file_len)?;
    Ok((tag, read_at(file, path, at, len)?))
}

/// The header's string table, every slot kept. Consumer-side parsing: openreadout 0.4.0
/// `parse_strings` stops at the first empty string (offset 0), which drops the acquisition
/// software and its version when the operator string is empty (fixture CsI_Pos_0_G1_000003.d;
/// reported upstream). Layout as openreadout documents it: u32 length, u32 tag, u32 header
/// size, then u32 offsets (relative to the sub-record) of strings 2..n, string 1 at the header
/// size. Here an offset of 0 is an empty string and the table ends at the first offset outside
/// the sub-record.
pub(crate) fn header_strings(acquisition: &[u8]) -> Vec<String> {
    let needle = TAG_STRINGS.to_le_bytes();
    let Some(tag_at) = acquisition
        .windows(4)
        .enumerate()
        .skip(52)
        .find(|(_, w)| *w == needle)
        .map(|(i, _)| i)
    else {
        return Vec::new();
    };
    let start = tag_at - 4;
    let Some(len) = le_u32(acquisition, start).map(|v| v as usize) else {
        return Vec::new();
    };
    let Some(sub) = acquisition.get(start..start + len) else {
        return Vec::new();
    };
    let Some(hdr) = le_u32(sub, 8).map(|v| v as usize) else {
        return Vec::new();
    };
    let mut out = vec![cstr(sub, hdr, sub.len())];
    let mut p = 12;
    while p + 4 <= hdr.min(sub.len()) {
        let off = le_u32(sub, p).unwrap_or(0) as usize;
        if off >= sub.len() {
            break;
        }
        out.push(if off == 0 {
            String::new()
        } else {
            cstr(sub, off, sub.len())
        });
        p += 4;
    }
    out
}

/// `encode_xml_datetime(getAnalysisDateTime())`: the vendor API reports the local acquisition
/// time (UTC plus the recorded offset); pwiz writes it truncated to seconds and marked `Z`.
/// Observed on CsI_Pos_0_G1_000003.d: UTC 2008-11-04T16:55:29.157, offset -360 min ->
/// `2008-11-04T10:55:29Z`.
pub(crate) fn local_time_stamp(utc: &str, offset_minutes: i16) -> Option<String> {
    let num = |a: usize, b: usize| utc.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, s) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    let secs = days_from_civil(y, mo, d) * 86_400
        + h * 3600
        + mi * 60
        + s
        + i64::from(offset_minutes) * 60;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, mo, d) = civil_from_days(days);
    Some(format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    ))
}

// Howard Hinnant's civil calendar algorithms (public domain).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The vendor API's scan-range bound from an FT-ICR acquisition variable (`MW_low`, `MW_high`).
/// Observed: `MW_low` 346.5081143496826 is reported as 347.0 and `MW_high` 2000.0 as 2000.0.
/// Rounding to nearest and rounding up agree on these; values with a fractional part at or
/// below one half, where they would disagree, fail closed.
pub(crate) fn scan_bound(name: &str, v: f64) -> Result<f64> {
    if !v.is_finite() || v <= 0.0 {
        return Err(unsupported(format!(
            "scan range variable {name} = {v} is not a positive m/z; the reported scan window is unverified"
        )));
    }
    let frac = v - v.floor();
    if frac == 0.0 {
        Ok(v)
    } else if frac > 0.5 {
        Ok(v.ceil())
    } else {
        Err(unsupported(format!(
            "scan range variable {name} = {v}: only whole values and fractions above one half are verified (the vendor API reports 346.508 as 347)"
        )))
    }
}

impl BafData {
    /// Open `analysis.baf` in `dir` and check that everything pwiz would report lies inside
    /// what an oracle fixture verified.
    pub(crate) fn open(dir: &Path) -> Result<BafData> {
        let baf = find_ci(dir, "analysis.baf")
            .ok_or_else(|| malformed(format!("{} holds no analysis.baf", dir.display())))?;
        for (name, why) in [
            (
                "Calibrator.ami",
                "a recalibration (Calibrator.ami) is present; whether the vendor API applies it to FT-ICR m/z is unverified",
            ),
            (
                "chromatography-data.sqlite",
                "chromatography-data.sqlite traces of BAF acquisitions are unverified",
            ),
        ] {
            if find_ci(dir, name).is_some() {
                return Err(unsupported(why));
            }
        }
        let mut file = File::open(&baf)?;
        let len = file.metadata()?.len();

        // Leading records: the pointer record, then the writer and the acquisition header.
        let (tag, first) = read_record(&mut file, &baf, 0, len)?;
        let pointers = (tag == 0xBFA0_0009)
            .then(|| parse_pointers(&first))
            .flatten()
            .ok_or_else(|| malformed("the first record is not the BAF pointer record"))?;
        if pointers.trailer == 0 || pointers.trailer >= len {
            return Err(unsupported(
                "no trailer index (an acquisition that did not finish?); reading such files is unverified",
            ));
        }
        let mut writer = String::new();
        let mut acquisition = None;
        let mut at = first.len() as u64;
        while at < len && acquisition.is_none() {
            let (rlen, tag) = record_head(&mut file, &baf, at, len)?;
            if tag == TAG_WRITER {
                let r = read_at(&mut file, &baf, at, rlen)?;
                writer = cstr(&r, 8, 40);
            } else if tag == TAG_ACQUISITION {
                acquisition = Some(read_at(&mut file, &baf, at, rlen)?);
            }
            at += rlen;
        }
        let acquisition = acquisition.ok_or_else(|| malformed("no acquisition header record"))?;
        let header: AcquisitionHeader = parse_acquisition(&acquisition).map_err(decoder)?;
        let strings = header_strings(&acquisition);
        let string = |k: usize| strings.get(k).cloned().unwrap_or_default();
        let instrument = string(1);

        // Metadata gate: the vendor API's instrument description, serial number and family
        // come from places the open decoder does not read; they are known only for the
        // verified writer and an apex instrument.
        if writer != VERIFIED_WRITER || !instrument.to_ascii_lowercase().starts_with("apex") {
            return Err(unsupported(format!(
                "only FT-ICR apex acquisitions written by {VERIFIED_WRITER} are verified (fixture CsI_Pos_0_G1_000003.d); this one was written by {writer:?} on instrument {instrument:?}, for which the vendor API's instrument family, description and serial number are unknown"
            )));
        }
        let source_type = header
            .variable_id("SourceType")
            .ok_or_else(|| unsupported("no SourceType variable: the ion source is unknown"))?;

        let (started, offset) = header
            .started_utc
            .clone()
            .ok_or_else(|| unsupported("no acquisition date in the header"))?;
        let start_time_stamp = local_time_stamp(&started, offset)
            .ok_or_else(|| malformed(format!("acquisition date {started:?}")))?;

        // Record offsets from the trailer index.
        let (tag, trailer) = read_record(&mut file, &baf, pointers.trailer, len)?;
        if tag != TAG_TRAILER {
            return Err(unsupported(
                "the pointer record does not lead to a trailer index; reading such files is unverified",
            ));
        }
        let mut spectra_at: BTreeMap<u32, u64> = BTreeMap::new();
        let mut profiles_at: BTreeMap<u32, u64> = BTreeMap::new();
        for (id, off) in parse_trailer(&trailer) {
            if off.saturating_add(8) > len {
                continue;
            }
            if let Ok((_, t)) = record_head(&mut file, &baf, off, len) {
                match t {
                    TAG_SPECTRUM => {
                        spectra_at.insert(id, off);
                    }
                    TAG_PROFILE => {
                        profiles_at.insert(id, off);
                    }
                    _ => {}
                }
            }
        }
        let (tag, summary) = read_record(&mut file, &baf, pointers.summary, len)?;
        if tag != TAG_SUMMARY {
            return Err(unsupported(
                "no summary table: TIC and base peak intensity are unknown",
            ));
        }
        let summary: BTreeMap<u32, _> = parse_summary(&summary)
            .map_err(decoder)?
            .into_iter()
            .map(|e| (e.id, e))
            .collect();

        let (mw_low, mw_high) = (header.variable_id("MW_low"), header.variable_id("MW_high"));
        let mut spectra = Vec::with_capacity(spectra_at.len());
        for (n, (&id, &off)) in spectra_at.iter().enumerate() {
            // pwiz numbers spectra 1..N (`scan=` ids); the vendor API's numbering of files
            // whose ids are not 1..N is unverified.
            if id as usize != n + 1 {
                return Err(unsupported(format!(
                    "spectrum ids are not 1..N (position {} holds id {id}); the vendor API's numbering of such files is unverified",
                    n + 1
                )));
            }
            let (_, rec) = read_record(&mut file, &baf, off, len)?;
            let s = parse_spectrum(&rec).map_err(decoder)?;
            if s.id != id {
                return Err(malformed(format!(
                    "the trailer index names spectrum {id} at offset {off}, the record says {}",
                    s.id
                )));
            }
            if !s.precursors.is_empty() {
                return Err(unsupported(format!(
                    "spectrum {id} is MS{} (precursors, isolation and activation of BAF MS/MS spectra are unverified)",
                    s.ms_level()
                )));
            }
            match s.calibration.as_deref().map(parse_payload) {
                Some(Ok(Calibration::Ft(_))) => {}
                Some(Ok(c)) => {
                    return Err(unsupported(format!(
                        "spectrum {id} has a {} calibration; only FT-ICR m/z are verified (time-of-flight m/z from the open decoder can differ from the vendor API by more than 1 ppm)",
                        c.name()
                    )));
                }
                Some(Err(e)) => {
                    return Err(unsupported(format!(
                        "spectrum {id}: calibration not readable by the open decoder ({e})"
                    )));
                }
                None => return Err(unsupported(format!("spectrum {id} has no calibration"))),
            }
            if s.scan_type[0] != 0 {
                return Err(unsupported(format!(
                    "spectrum {id} has polarity code {}; only positive-mode spectra (code 0) are verified",
                    s.scan_type[0]
                )));
            }
            if s.rt_ms != 0 {
                return Err(unsupported(format!(
                    "spectrum {id} has retention time {} ms; only spectra at retention time 0 are verified (the vendor API's time for others is unverified)",
                    s.rt_ms
                )));
            }
            let source = variable(&s.variables, &header.variables, Some(source_type));
            if source != Some(1.0) {
                return Err(unsupported(format!(
                    "spectrum {id} has SourceType {source:?}; only 1 (ESI) is verified"
                )));
            }
            // Profile data: the verified spectrum has a float32 profile block.
            let poff = profiles_at.get(&id).copied().ok_or_else(|| {
                unsupported(format!(
                    "spectrum {id} has no profile block; centroid-only (line) spectra are unverified"
                ))
            })?;
            let h = read_at(&mut file, &baf, poff, 28)?;
            if h.get(20..24) != Some(&[0x09, 0x04, 0xFF, 0x00][..]) {
                return Err(unsupported(format!(
                    "spectrum {id}: profile coding {:02x?}; only float32 profiles (09 04 ff 00) are verified",
                    h.get(20..24).unwrap_or(&[])
                )));
            }
            let profile_size = le_u32(&h, 24).unwrap_or(0) as usize;
            let sm = summary.get(&id).ok_or_else(|| {
                unsupported(format!(
                    "spectrum {id} has no summary-table entry: its TIC and base peak intensity are unknown"
                ))
            })?;
            let low = variable(&s.variables, &header.variables, mw_low);
            let high = variable(&s.variables, &header.variables, mw_high);
            let (Some(low), Some(high)) = (low, high) else {
                return Err(unsupported(format!(
                    "spectrum {id} lacks MW_low/MW_high: the scan window is unknown"
                )));
            };
            spectra.push(BafSpectrum {
                id,
                ms_level: 1,
                retention_time: f64::from(s.rt_ms) / 1000.0,
                scan_range: (scan_bound("MW_low", low)?, scan_bound("MW_high", high)?),
                positive: true,
                tic: f64::from(sm.stats[4]),
                bpi: f64::from(sm.stats[3]),
                profile_size,
            });
        }

        let dataset = BafDataset::open(&Input::local(dir)).map_err(decoder)?;
        Ok(BafData {
            spectra,
            acquisition_software: string(3),
            acquisition_software_version: string(4),
            start_time_stamp,
            dataset: Mutex::new(dataset),
        })
    }

    /// `getProfileData`: m/z and intensities of spectrum `index` (0-based).
    pub(crate) fn profile_data(&self, index: usize) -> Result<(Vec<f64>, Vec<f64>)> {
        let want = &self.spectra[index];
        let mut ds = self
            .dataset
            .lock()
            .map_err(|_| malformed("decoder lock poisoned"))?;
        let sp = ds.read_spectrum(0, index as u64).map_err(decoder)?;
        if sp.scan_number != u64::from(want.id) || sp.centroided {
            return Err(malformed(format!(
                "the decoder returned spectrum {} ({}) for id {}",
                sp.scan_number,
                if sp.centroided { "centroid" } else { "profile" },
                want.id
            )));
        }
        if sp.mz.len() != want.profile_size {
            return Err(malformed(format!(
                "spectrum {}: the profile block declares {} samples, the decoder returned {}",
                want.id,
                want.profile_size,
                sp.mz.len()
            )));
        }
        Ok((sp.mz, sp.intensity.into_iter().map(f64::from).collect()))
    }
}

/// `dir/name`, matching the name case-insensitively.
pub(crate) fn find_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.is_file() {
        return Some(exact);
    }
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| {
            p.is_file()
                && p.file_name()
                    .is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(name))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_time_applies_offset() {
        assert_eq!(
            local_time_stamp("2008-11-04T16:55:29.157", -360).as_deref(),
            Some("2008-11-04T10:55:29Z")
        );
        assert_eq!(
            local_time_stamp("2008-01-01T02:00:00.000", -180).as_deref(),
            Some("2007-12-31T23:00:00Z")
        );
        assert_eq!(
            local_time_stamp("2024-02-28T23:30:00.000", 60).as_deref(),
            Some("2024-02-29T00:30:00Z")
        );
        assert_eq!(local_time_stamp("bad", 0), None);
    }

    #[test]
    fn scan_bound_rounding_gate() {
        assert_eq!(scan_bound("MW_low", 346.5081143496826).unwrap(), 347.0);
        assert_eq!(scan_bound("MW_high", 2000.0).unwrap(), 2000.0);
        assert!(scan_bound("MW_low", 346.25).is_err());
        assert!(scan_bound("MW_low", 346.5).is_err());
        assert!(scan_bound("MW_low", 0.0).is_err());
    }

    #[test]
    fn string_table_keeps_slots_after_an_empty_string() {
        // acquisition record prefix (52 bytes), then a string table: len, tag, hdr 24,
        // offsets [string2 at 24+2, 0 (empty), string4], string 1 at 24.
        let mut sub = Vec::new();
        let body = b"a\0bb\0ccc\0";
        let hdr = 24u32;
        sub.extend_from_slice(&(hdr + body.len() as u32).to_le_bytes());
        sub.extend_from_slice(&TAG_STRINGS.to_le_bytes());
        sub.extend_from_slice(&hdr.to_le_bytes());
        sub.extend_from_slice(&(hdr + 2).to_le_bytes());
        sub.extend_from_slice(&0u32.to_le_bytes());
        sub.extend_from_slice(&(hdr + 5).to_le_bytes());
        sub.extend_from_slice(body);
        let mut rec = vec![0u8; 56];
        rec.extend_from_slice(&sub);
        assert_eq!(header_strings(&rec), vec!["a", "bb", "", "ccc"]);
    }
}
