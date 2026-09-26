use anyhow::{Context, Result, ensure};
use opentfraw::{
    RawFileReader,
    scan_event::{FractionCollector, Reaction, ScanEvent, ScanEventPreamble},
};
use std::io::{Read, Seek, SeekFrom};

/// Decode the qualified v66 Orbitrap event layout using record fields rather than average sizes.
pub fn repair_v66_events(raw: &mut RawFileReader, input: &mut (impl Read + Seek)) -> Result<bool> {
    if raw.header.version != 66 || raw.num_scans == 0 {
        return Ok(false);
    }
    let start = raw
        .run_header
        .scan_trailer_addr
        .checked_add(4)
        .context("RAW event offset overflow")?;
    let length = raw
        .run_header
        .scan_params_addr
        .checked_sub(start)
        .context("Invalid RAW event bounds")?;
    let count = u64::from(raw.num_scans);
    if length < count * 232 || length > count * 288 {
        return Ok(false);
    }
    input.seek(SeekFrom::Start(start))?;
    let mut first = [0u8; 164];
    input.read_exact(&mut first)?;
    // The qualified primary layout has a 136-byte preamble, no reactions,
    // one mass range and seven calibration coefficients.
    if first[6] != 1
        || first[10] != 0
        || u32_at(&first, 136)? != 0
        || u32_at(&first, 140)? != 1
        || u32_at(&first, 160)? != 7
    {
        return Ok(false);
    }
    input.seek(SeekFrom::Start(start))?;
    let mut limited = input.take(length);
    let mut events = Vec::with_capacity(raw.num_scans as usize);
    for scan in 1..=raw.num_scans {
        let mut preamble = vec![0u8; 136];
        limited
            .read_exact(&mut preamble)
            .with_context(|| format!("Incomplete RAW event preamble at scan {scan}"))?;
        ensure!(
            matches!(preamble[6], 1 | 2)
                && preamble[4] <= 1
                && preamble[5] <= 1
                && preamble[40] == 4,
            "Unqualified RAW v66 event at scan {scan}"
        );
        let dependent = preamble[6] == 2;
        ensure!(
            (preamble[10] == 1) == dependent,
            "Unqualified RAW dependency flag at scan {scan}"
        );
        let mut body = vec![0u8; if dependent { 152 } else { 96 }];
        limited
            .read_exact(&mut body)
            .with_context(|| format!("Incomplete RAW event body at scan {scan}"))?;
        let event = decode_event(preamble, &body)
            .with_context(|| format!("Invalid RAW v66 event at scan {scan}"))?;
        events.push(event);
    }
    ensure!(
        limited.limit() == 0,
        "Unconsumed RAW event bytes, refusing ambiguous layout"
    );
    raw.scan_events = events;
    Ok(true)
}

/// Qualify the fixed-isolation nondependent v66 MS2 layout without inferring reactions.
pub fn qualified_fixed_isolation_ms2(
    raw: &RawFileReader,
    input: &mut (impl Read + Seek),
) -> Result<bool> {
    if raw.header.version != 66 || raw.num_scans == 0 {
        return Ok(false);
    }
    let start = raw
        .run_header
        .scan_trailer_addr
        .checked_add(4)
        .context("RAW event offset overflow")?;
    let length = raw
        .run_header
        .scan_params_addr
        .checked_sub(start)
        .context("Invalid RAW event bounds")?;
    if length != u64::from(raw.num_scans) * 288
        || raw.scan_events.iter().any(|event| {
            event.preamble.ms_power() != Some(opentfraw::MsPower::Ms2)
                || event.preamble.is_dependent()
        })
    {
        return Ok(false);
    }
    input.seek(SeekFrom::Start(start))?;
    let mut limited = input.take(length);
    let mut isolation = None;
    for original in &raw.scan_events {
        let mut preamble = vec![0u8; 136];
        limited.read_exact(&mut preamble)?;
        if preamble[6] != 2
            || preamble[10] != 0
            || preamble[4] > 1
            || preamble[5] > 1
            || preamble[40] != 4
        {
            return Ok(false);
        }
        let mut body = [0u8; 152];
        limited.read_exact(&mut body)?;
        let decoded = match decode_event(preamble, &body) {
            Ok(decoded) => decoded,
            Err(_) => return Ok(false),
        };
        let reaction = &decoded.reactions[0];
        let current = (reaction.precursor_mz, reaction.unknown_double);
        if current.1 <= 0.0 || isolation.is_some_and(|previous| previous != current) {
            return Ok(false);
        }
        isolation = Some(current);
        if original.preamble.bytes != decoded.preamble.bytes
            || original.coefficients != decoded.coefficients
            || original.reactions.len() != 1
        {
            return Ok(false);
        }
        let upstream = &original.reactions[0];
        if upstream.precursor_mz != reaction.precursor_mz
            || upstream.unknown_double != reaction.unknown_double
            || upstream.energy != reaction.energy
            || upstream.unknown_long1 != reaction.unknown_long1
            || upstream.unknown_long2 != reaction.unknown_long2
        {
            return Ok(false);
        }
    }
    Ok(limited.limit() == 0)
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        bytes
            .get(offset..offset + 4)
            .context("Truncated RAW event field")?
            .try_into()?,
    ))
}
fn f64_at(bytes: &[u8], offset: usize) -> Result<f64> {
    let v = f64::from_le_bytes(
        bytes
            .get(offset..offset + 8)
            .context("Truncated RAW event field")?
            .try_into()?,
    );
    ensure!(v.is_finite(), "Nonfinite RAW event field");
    Ok(v)
}
fn decode_event(preamble: Vec<u8>, body: &[u8]) -> Result<ScanEvent> {
    let dependent = preamble[6] == 2;
    ensure!(
        body.len() == if dependent { 152 } else { 96 },
        "Unsupported event length"
    );
    ensure!(
        u32_at(body, 0)? == u32::from(dependent),
        "Unexpected reaction count"
    );
    let fc = if dependent { 64 } else { 8 };
    ensure!(
        u32_at(body, fc - 4)? == 1 && u32_at(body, fc + 16)? == 7,
        "Unexpected scan range or coefficient count"
    );
    let low_mz = f64_at(body, fc)?;
    let high_mz = f64_at(body, fc + 8)?;
    ensure!(
        low_mz > 0.0 && high_mz >= low_mz && high_mz <= 50_000.0,
        "Invalid scan range"
    );
    let coefficients = (0..7)
        .map(|i| f64_at(body, fc + 20 + i * 8))
        .collect::<Result<Vec<_>>>()?;
    ensure!(
        coefficients[3] > 0.0,
        "Invalid Orbitrap frequency calibration"
    );
    ensure!(
        body[fc + 76..].iter().all(|&b| b == 0),
        "Unexpected RAW event tail"
    );
    let reactions = if dependent {
        ensure!(
            body[36..60].iter().all(|&b| b == 0),
            "Unsupported dependent-event fields"
        );
        let precursor_mz = f64_at(body, 4)?;
        let width = f64_at(body, 12)?;
        let energy = f64_at(body, 20)?;
        ensure!(
            precursor_mz > 0.0 && precursor_mz <= 50_000.0 && width >= 0.0 && energy >= 0.0,
            "Invalid reaction metadata"
        );
        vec![Reaction {
            precursor_mz,
            unknown_double: width,
            energy,
            unknown_long1: u32_at(body, 28)?,
            unknown_long2: u32_at(body, 32)?,
        }]
    } else {
        Vec::new()
    };
    Ok(ScanEvent {
        preamble: ScanEventPreamble { bytes: preamble },
        reactions,
        fraction_collectors: vec![FractionCollector { low_mz, high_mz }],
        coefficients,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(dependent: bool) -> (Vec<u8>, Vec<u8>) {
        let mut preamble = vec![0u8; 136];
        preamble[6] = if dependent { 2 } else { 1 };
        let mut body = vec![0u8; if dependent { 152 } else { 96 }];
        body[..4].copy_from_slice(&u32::from(dependent).to_le_bytes());
        let fc = if dependent { 64 } else { 8 };
        body[fc - 4..fc].copy_from_slice(&1u32.to_le_bytes());
        body[fc..fc + 8].copy_from_slice(&100.0f64.to_le_bytes());
        body[fc + 8..fc + 16].copy_from_slice(&1000.0f64.to_le_bytes());
        body[fc + 16..fc + 20].copy_from_slice(&7u32.to_le_bytes());
        body[fc + 44..fc + 52].copy_from_slice(&2e8f64.to_le_bytes());
        if dependent {
            body[4..12].copy_from_slice(&500f64.to_le_bytes());
            body[20..28].copy_from_slice(&20f64.to_le_bytes());
        }
        (preamble, body)
    }
    #[test]
    fn decodes_both_qualified_record_lengths() {
        for dependent in [false, true] {
            let (p, b) = fixture(dependent);
            let e = decode_event(p, &b).unwrap();
            assert_eq!(e.coefficients.len(), 7);
            assert_eq!(e.coefficients[3], 2e8);
            assert_eq!(e.reactions.len(), usize::from(dependent));
        }
    }
    #[test]
    fn rejects_truncated_and_unqualified_events() {
        let (p, mut b) = fixture(true);
        assert!(decode_event(p.clone(), &b[..151]).is_err());
        b[36] = 1;
        assert!(decode_event(p, &b).is_err());
    }
}
