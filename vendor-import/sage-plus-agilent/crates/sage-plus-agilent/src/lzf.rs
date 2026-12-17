//! LZF decompression, copied from `openreadout-codecs` (OpenReadout v0.5.0, MIT OR
//! Apache-2.0), the only codec the Agilent reader uses. The error type is a `String` here
//! instead of `CodecError`; the messages read the same.

/// Output cap when the caller gives no expected size (1 GiB).
pub const MAX_UNSIZED_OUTPUT: usize = 1 << 30;
/// Largest up-front allocation (64 MiB).
const MAX_PREALLOC: usize = 64 << 20;

/// LZF decompression (the public liblzf scheme, as in Agilent `MSProfile.bin` and early
/// Bruker TDF frames): a control byte below 32 copies that many plus one literal bytes;
/// otherwise its top three bits are a back-reference length (an extra length byte follows
/// when all three are set) and its low five bits, with the next byte, the distance back.
/// `max_len` caps the output (0 = [`MAX_UNSIZED_OUTPUT`]); a stream that would produce more
/// is an error.
pub fn lzf_decode(data: &[u8], max_len: usize) -> Result<Vec<u8>, String> {
    let limit = if max_len == 0 {
        MAX_UNSIZED_OUTPUT
    } else {
        max_len
    };
    let bad = |detail: &str| format!("lzf: {detail}");
    let mut out: Vec<u8> = Vec::with_capacity(limit.min(MAX_PREALLOC).min(data.len() * 4));
    let mut i = 0usize;
    while i < data.len() {
        let c = usize::from(data[i]);
        i += 1;
        if c < 32 {
            let n = c + 1;
            let lit = data
                .get(i..i + n)
                .ok_or_else(|| bad("literal run past the end of the input"))?;
            if out.len() + n > limit {
                return Err(bad("output exceeds the expected size"));
            }
            out.extend_from_slice(lit);
            i += n;
        } else {
            let mut len = c >> 5;
            if len == 7 {
                len += usize::from(*data.get(i).ok_or_else(|| bad("length byte missing"))?);
                i += 1;
            }
            let lo = usize::from(*data.get(i).ok_or_else(|| bad("distance byte missing"))?);
            i += 1;
            let back = ((c & 0x1f) << 8) + lo + 1;
            let from = out
                .len()
                .checked_sub(back)
                .ok_or_else(|| bad("back-reference before the start of the output"))?;
            let n = len + 2;
            if out.len() + n > limit {
                return Err(bad("output exceeds the expected size"));
            }
            // Overlapping copies repeat bytes written by this very reference.
            for k in 0..n {
                let v = out[from + k];
                out.push(v);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lzf_literals_and_overlapping_references() {
        // literal "ab", then a back-reference of length 4 at distance 2 ("abab"), then "c"
        let s = [0x01, b'a', b'b', 0x40, 0x01, 0x00, b'c'];
        assert_eq!(lzf_decode(&s, 0).unwrap(), b"abababc");
        assert!(lzf_decode(&s, 3).is_err(), "output cap");
        assert!(lzf_decode(&[0x05, b'a'], 0).is_err(), "short literal");
        assert!(
            lzf_decode(&[0x20, 0x05], 0).is_err(),
            "reference before start"
        );
        assert!(lzf_decode(&[0xE0], 0).is_err(), "missing length byte");
    }
}
