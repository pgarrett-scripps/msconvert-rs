// Ported from ProteoWizard pwiz/utility/misc/Base64.cpp at ed8dc8a (Apache-2.0). See NOTICE.

//! Base64 as pwiz writes and reads it.
//!
//! Encoding is standard RFC 4648 with `=` padding. Decoding is deliberately as lenient as
//! pwiz's: characters outside the alphabet count as zero bits rather than errors, `=` reduces
//! the byte count of its 4-character group, and a short final group still yields bytes.

const CHAR_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

const fn byte_table() -> [u8; 256] {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 64 {
        t[CHAR_TABLE[i] as usize] = i as u8;
        i += 1;
    }
    t
}

const BYTE_TABLE: [u8; 256] = byte_table();

/// Encoded length for `byte_count` input bytes.
pub fn encoded_len(byte_count: usize) -> usize {
    byte_count.div_ceil(3) * 4
}

/// Encode bytes as base64 text.
pub fn encode(bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(encoded_len(bytes.len()));
    for chunk in bytes.chunks(3) {
        let mut int24 = 0u32;
        for (i, &b) in chunk.iter().enumerate() {
            int24 |= (b as u32) << ((2 - i) * 8);
        }
        let mut group = [0u8; 4];
        for i in (0..4).rev() {
            group[i] = CHAR_TABLE[(int24 & 0x3f) as usize];
            int24 >>= 6;
        }
        let padding = 3 - chunk.len();
        if padding > 0 {
            group[3] = b'=';
        }
        if padding > 1 {
            group[2] = b'=';
        }
        out.extend_from_slice(&group);
    }
    // Only ASCII alphabet characters were written.
    String::from_utf8(out).expect("base64 output is ASCII")
}

/// Decode base64 text the way pwiz's `Base64::textToBinary` does.
pub fn decode(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len().div_ceil(4) * 3);
    for group in text.chunks(4) {
        let mut int24 = 0u32;
        let mut padding = 0usize;
        for (i, &c) in group.iter().enumerate() {
            if c == b'=' {
                padding += 1;
            } else {
                int24 |= (BYTE_TABLE[c as usize] as u32) << ((3 - i) * 6);
            }
        }
        for i in 0..3usize.saturating_sub(padding) {
            out.push((int24 >> ((2 - i) * 8)) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc4648_vectors() {
        let cases: [(&str, &str); 7] = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, enc) in cases {
            assert_eq!(encode(plain.as_bytes()), enc);
            assert_eq!(decode(enc.as_bytes()), plain.as_bytes());
        }
    }

    #[test]
    fn lenient_like_pwiz() {
        // A short final group still produces three bytes, as in pwiz.
        assert_eq!(decode(b"Zm9vYg").len(), 6);
        // Characters outside the alphabet decode as zero bits.
        assert_eq!(decode(b"A\nAA"), vec![0, 0, 0]);
    }
}
