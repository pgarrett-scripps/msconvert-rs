//! Base64 and zlib (RFC 1950/1951) decoding for the ETD SVM models that pwiz
//! embeds in SpectrumList_ChargeStateCalculator.cpp as base64 text of zlib
//! streams (pwiz decodes them with boost::iostreams `base64_decoder` and
//! `zlib_decompressor`).
//!
//! Written for this crate from RFC 1950/1951 (no code copied). The zlib
//! trailer's Adler-32 checksum is verified, so any decoding error fails
//! instead of producing a wrong model.

/// Decodes standard base64 (RFC 4648 alphabet), skipping ASCII whitespace.
pub fn base64_decode(text: &str) -> Result<Vec<u8>, String> {
    fn value(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some(u32::from(c - b'A')),
            b'a'..=b'z' => Some(u32::from(c - b'a') + 26),
            b'0'..=b'9' => Some(u32::from(c - b'0') + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    let mut padding = false;
    for &c in text.as_bytes() {
        if c.is_ascii_whitespace() {
            continue;
        }
        if c == b'=' {
            padding = true;
            continue;
        }
        if padding {
            return Err("base64: data after padding".into());
        }
        let v = value(c).ok_or_else(|| format!("base64: invalid character {:?}", c as char))?;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u32,
    bit_count: u32,
}

impl BitReader<'_> {
    fn bits(&mut self, need: u32) -> Result<u32, String> {
        while self.bit_count < need {
            let byte = *self
                .data
                .get(self.pos)
                .ok_or("zlib: unexpected end of data")?;
            self.pos += 1;
            self.bit_buf |= u32::from(byte) << self.bit_count;
            self.bit_count += 8;
        }
        let v = self.bit_buf & ((1u32 << need) - 1);
        self.bit_buf >>= need;
        self.bit_count -= need;
        Ok(v)
    }

    fn align_to_byte(&mut self) {
        self.bit_buf = 0;
        self.bit_count = 0;
    }
}

const MAX_BITS: usize = 15;

/// Canonical Huffman code: number of codes per length and symbols in code order.
struct Huffman {
    count: [u16; MAX_BITS + 1],
    symbol: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Huffman, String> {
        let mut count = [0u16; MAX_BITS + 1];
        for &l in lengths {
            count[usize::from(l)] += 1;
        }
        // reject over-subscribed codes (incomplete codes are allowed)
        let mut left: i32 = 1;
        for &c in &count[1..] {
            left <<= 1;
            left -= i32::from(c);
            if left < 0 {
                return Err("zlib: over-subscribed Huffman code".into());
            }
        }
        let mut offs = [0u16; MAX_BITS + 1];
        for len in 1..MAX_BITS {
            offs[len + 1] = offs[len] + count[len];
        }
        let mut symbol = vec![0u16; lengths.len()];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbol[usize::from(offs[usize::from(l)])] = sym as u16;
                offs[usize::from(l)] += 1;
            }
        }
        Ok(Huffman { count, symbol })
    }

    fn decode(&self, r: &mut BitReader) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..=MAX_BITS {
            code |= r.bits(1)? as i32;
            let count = i32::from(self.count[len]);
            if code - count < first {
                return Ok(self.symbol[(index + (code - first)) as usize]);
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err("zlib: invalid Huffman code".into())
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

fn inflate_codes(
    r: &mut BitReader,
    out: &mut Vec<u8>,
    lencode: &Huffman,
    distcode: &Huffman,
) -> Result<(), String> {
    loop {
        let sym = lencode.decode(r)?;
        if sym < 256 {
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let s = usize::from(sym - 257);
            if s >= LEN_BASE.len() {
                return Err("zlib: invalid length symbol".into());
            }
            let len = usize::from(LEN_BASE[s]) + r.bits(u32::from(LEN_EXTRA[s]))? as usize;
            let d = usize::from(distcode.decode(r)?);
            if d >= DIST_BASE.len() {
                return Err("zlib: invalid distance symbol".into());
            }
            let dist = usize::from(DIST_BASE[d]) + r.bits(u32::from(DIST_EXTRA[d]))? as usize;
            if dist > out.len() {
                return Err("zlib: distance too far back".into());
            }
            let start = out.len() - dist;
            for k in 0..len {
                let b = out[start + k];
                out.push(b);
            }
        }
    }
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += u32::from(x);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// Decompresses a zlib stream and verifies its Adler-32 checksum.
pub fn zlib_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 6 {
        return Err("zlib: stream too short".into());
    }
    let (cmf, flg) = (data[0], data[1]);
    if cmf & 0x0f != 8 || (u16::from(cmf) * 256 + u16::from(flg)) % 31 != 0 || flg & 0x20 != 0 {
        return Err("zlib: invalid header".into());
    }
    let mut r = BitReader {
        data: &data[2..],
        pos: 0,
        bit_buf: 0,
        bit_count: 0,
    };
    let mut out = Vec::new();
    loop {
        let last = r.bits(1)?;
        match r.bits(2)? {
            0 => {
                r.align_to_byte();
                let p = r.pos;
                let hdr = r.data.get(p..p + 4).ok_or("zlib: truncated stored block")?;
                let len = usize::from(u16::from_le_bytes([hdr[0], hdr[1]]));
                let nlen = u16::from_le_bytes([hdr[2], hdr[3]]);
                if nlen != !(len as u16) {
                    return Err("zlib: stored block length mismatch".into());
                }
                let body = r
                    .data
                    .get(p + 4..p + 4 + len)
                    .ok_or("zlib: truncated stored block")?;
                out.extend_from_slice(body);
                r.pos = p + 4 + len;
            }
            1 => {
                let mut lengths = [0u8; 288];
                lengths[..144].fill(8);
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                lengths[280..].fill(8);
                let lencode = Huffman::new(&lengths)?;
                let distcode = Huffman::new(&[5u8; 30])?;
                inflate_codes(&mut r, &mut out, &lencode, &distcode)?;
            }
            2 => {
                let nlen = r.bits(5)? as usize + 257;
                let ndist = r.bits(5)? as usize + 1;
                let ncode = r.bits(4)? as usize + 4;
                if nlen > 286 || ndist > 30 {
                    return Err("zlib: bad dynamic block counts".into());
                }
                const ORDER: [usize; 19] = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut code_lengths = [0u8; 19];
                for &o in &ORDER[..ncode] {
                    code_lengths[o] = r.bits(3)? as u8;
                }
                let lencode = Huffman::new(&code_lengths)?;
                let mut lengths = vec![0u8; nlen + ndist];
                let mut index = 0;
                while index < nlen + ndist {
                    let sym = lencode.decode(&mut r)?;
                    if sym < 16 {
                        lengths[index] = sym as u8;
                        index += 1;
                    } else {
                        let (value, repeat) = match sym {
                            16 => {
                                if index == 0 {
                                    return Err("zlib: repeat with no previous length".into());
                                }
                                (lengths[index - 1], 3 + r.bits(2)? as usize)
                            }
                            17 => (0, 3 + r.bits(3)? as usize),
                            _ => (0, 11 + r.bits(7)? as usize),
                        };
                        if index + repeat > nlen + ndist {
                            return Err("zlib: too many code lengths".into());
                        }
                        lengths[index..index + repeat].fill(value);
                        index += repeat;
                    }
                }
                if lengths[256] == 0 {
                    return Err("zlib: no end-of-block code".into());
                }
                let lit = Huffman::new(&lengths[..nlen])?;
                let dist = Huffman::new(&lengths[nlen..])?;
                inflate_codes(&mut r, &mut out, &lit, &dist)?;
            }
            _ => return Err("zlib: invalid block type".into()),
        }
        if last == 1 {
            break;
        }
    }
    let p = r.pos;
    let trailer = r
        .data
        .get(p..p + 4)
        .ok_or("zlib: missing Adler-32 trailer")?;
    let expected = u32::from_be_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    if adler32(&out) != expected {
        return Err("zlib: Adler-32 checksum mismatch".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("aGVs\nbG8h").unwrap(), b"hello!");
        assert!(base64_decode("aGV*").is_err());
    }

    #[test]
    fn zlib_fixed_and_stored() {
        // python3: base64.b64encode(zlib.compress(b"hello hello hello hello"))
        let z = base64_decode("eJzLSM3JyVfIQCcBaAMIsQ==").unwrap();
        assert_eq!(zlib_decompress(&z).unwrap(), b"hello hello hello hello");
        // python3: zlib.compress(b"abc", 0) (a stored block)
        let z = base64_decode("eAEBAwD8/2FiYwJNASc=").unwrap();
        assert_eq!(zlib_decompress(&z).unwrap(), b"abc");
        // corrupt checksum
        let mut z = base64_decode("eJzLSM3JyVfIQCcBaAMIsQ==").unwrap();
        let n = z.len();
        z[n - 1] ^= 1;
        assert!(zlib_decompress(&z).is_err());
    }
}
