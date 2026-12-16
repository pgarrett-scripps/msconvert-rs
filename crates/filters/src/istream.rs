//! A tiny `std::istringstream` emulation for porting pwiz filter-argument parsers.
//!
//! pwiz parses filter arguments with `istringstream >> char/double/int/string`,
//! `peek()` and `getline`. Their failure rules matter for which arguments are
//! accepted, so this reproduces the standard semantics the ported code relies on:
//!
//! - every formatted extraction first runs a sentry: if the stream is not
//!   `good()` it sets `failbit` and leaves the target unchanged; otherwise it
//!   skips whitespace and fails (eof + fail) if nothing is left;
//! - a failed number conversion stores 0 (C++11 `num_get`) and sets `failbit`;
//! - reaching the end of the text while extracting sets `eofbit`;
//! - `peek()` at the end sets `eofbit`.
//!
//! Number syntax follows `num_get` with the "C" locale: optional sign, digits,
//! optional fraction, optional exponent (floats only).

/// `std::istringstream` over a string slice.
#[derive(Debug, Clone)]
pub struct IStream<'a> {
    s: &'a [u8],
    pos: usize,
    fail: bool,
    eof: bool,
}

/// `std::isspace` in the "C" locale.
pub fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r')
}

impl<'a> IStream<'a> {
    /// `istringstream(text)`.
    pub fn new(text: &'a str) -> Self {
        IStream {
            s: text.as_bytes(),
            pos: 0,
            fail: false,
            eof: false,
        }
    }

    /// `!fail()` (`operator bool`).
    pub fn ok(&self) -> bool {
        !self.fail
    }

    /// `good()`.
    pub fn good(&self) -> bool {
        !self.fail && !self.eof
    }

    /// `fail()`.
    pub fn failed(&self) -> bool {
        self.fail
    }

    /// `eof()`.
    pub fn at_eof(&self) -> bool {
        self.eof
    }

    /// Unread text.
    pub fn rest(&self) -> &'a str {
        std::str::from_utf8(&self.s[self.pos.min(self.s.len())..]).unwrap_or("")
    }

    /// Formatted-input sentry with `skipws`.
    fn sentry(&mut self) -> bool {
        if !self.good() {
            self.fail = true;
            return false;
        }
        while self.pos < self.s.len() && is_space(self.s[self.pos]) {
            self.pos += 1;
        }
        if self.pos >= self.s.len() {
            self.eof = true;
            self.fail = true;
            return false;
        }
        true
    }

    /// `is >> c` for `char`.
    pub fn read_char(&mut self, target: &mut u8) -> &mut Self {
        if self.sentry() {
            *target = self.s[self.pos];
            self.pos += 1;
        }
        self
    }

    /// `is >> s` for `std::string` (one whitespace-delimited token).
    pub fn read_token(&mut self, target: &mut String) -> &mut Self {
        if self.sentry() {
            let start = self.pos;
            while self.pos < self.s.len() && !is_space(self.s[self.pos]) {
                self.pos += 1;
            }
            if self.pos >= self.s.len() {
                self.eof = true;
            }
            *target = String::from_utf8_lossy(&self.s[start..self.pos]).into_owned();
        }
        self
    }

    /// Length of the numeric prefix `num_get` would accumulate at `pos`, and
    /// whether that prefix is a valid number.
    fn scan_number(&self, allow_float: bool) -> (usize, bool) {
        let s = &self.s[self.pos..];
        let mut i = 0;
        if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
            i += 1;
        }
        let mut digits = 0;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
        if allow_float {
            if i < s.len() && s[i] == b'.' {
                i += 1;
                while i < s.len() && s[i].is_ascii_digit() {
                    i += 1;
                    digits += 1;
                }
            }
            if digits > 0 && i < s.len() && (s[i] == b'e' || s[i] == b'E') {
                i += 1;
                if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
                    i += 1;
                }
                let mut exp_digits = 0;
                while i < s.len() && s[i].is_ascii_digit() {
                    i += 1;
                    exp_digits += 1;
                }
                if exp_digits == 0 {
                    return (i, false);
                }
            }
        }
        (i, digits > 0)
    }

    /// `is >> d` for `double`.
    pub fn read_f64(&mut self, target: &mut f64) -> &mut Self {
        if self.sentry() {
            let (n, valid) = self.scan_number(true);
            let text = std::str::from_utf8(&self.s[self.pos..self.pos + n]).unwrap_or("");
            self.pos += n;
            if self.pos >= self.s.len() {
                self.eof = true;
            }
            match text.parse::<f64>() {
                Ok(v) if valid => *target = v,
                _ => {
                    *target = 0.0;
                    self.fail = true;
                }
            }
        }
        self
    }

    /// `is >> n` for `int` (overflow stores the clamped value and fails).
    pub fn read_i32(&mut self, target: &mut i32) -> &mut Self {
        if self.sentry() {
            let (n, valid) = self.scan_number(false);
            let text = std::str::from_utf8(&self.s[self.pos..self.pos + n]).unwrap_or("");
            self.pos += n;
            if self.pos >= self.s.len() {
                self.eof = true;
            }
            if !valid {
                *target = 0;
                self.fail = true;
            } else {
                match text.parse::<i128>() {
                    Ok(v) if v > i32::MAX as i128 => {
                        *target = i32::MAX;
                        self.fail = true;
                    }
                    Ok(v) if v < i32::MIN as i128 => {
                        *target = i32::MIN;
                        self.fail = true;
                    }
                    Ok(v) => *target = v as i32,
                    Err(_) => {
                        // more digits than i128 holds: overflow
                        *target = if text.starts_with('-') {
                            i32::MIN
                        } else {
                            i32::MAX
                        };
                        self.fail = true;
                    }
                }
            }
        }
        self
    }

    /// `is >> std::boolalpha >> b`: accepts the names `true`/`false`; any other
    /// token stores `false` and fails.
    pub fn read_bool_alpha(&mut self, target: &mut bool) -> &mut Self {
        if self.sentry() {
            let rest = &self.s[self.pos..];
            for (name, value) in [(&b"true"[..], true), (&b"false"[..], false)] {
                if rest.starts_with(name) {
                    self.pos += name.len();
                    if self.pos >= self.s.len() {
                        self.eof = true;
                    }
                    *target = value;
                    return self;
                }
            }
            *target = false;
            self.fail = true;
        }
        self
    }

    /// `peek()` as an `int`: `None` is EOF.
    pub fn peek(&mut self) -> Option<u8> {
        if !self.good() {
            self.fail = true;
            return None;
        }
        if self.pos >= self.s.len() {
            self.eof = true;
            return None;
        }
        Some(self.s[self.pos])
    }

    /// pwiz `getlinePortable(is, s)`: rest of the line, trailing `\r` removed.
    pub fn getline(&mut self, target: &mut String) -> &mut Self {
        if !self.good() {
            self.fail = true;
            return self;
        }
        let start = self.pos;
        while self.pos < self.s.len() && self.s[self.pos] != b'\n' {
            self.pos += 1;
        }
        let line = &self.s[start..self.pos];
        if self.pos < self.s.len() {
            self.pos += 1; // discard the delimiter
        } else {
            self.eof = true;
            if line.is_empty() {
                self.fail = true;
            }
        }
        let mut line = String::from_utf8_lossy(line).into_owned();
        while line.ends_with('\r') {
            line.pop();
        }
        *target = line;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extraction_rules() {
        let mut s = IStream::new(" [0,354] false");
        let (mut o, mut c, mut cl) = (0u8, 0u8, 0u8);
        let (mut a, mut b) = (0.0, 0.0);
        s.read_char(&mut o)
            .read_f64(&mut a)
            .read_char(&mut c)
            .read_f64(&mut b)
            .read_char(&mut cl);
        assert_eq!((o, a, c, b, cl), (b'[', 0.0, b',', 354.0, b']'));
        assert!(s.good());
        let mut flag = true;
        s.read_bool_alpha(&mut flag);
        assert!(!flag);

        let mut s = IStream::new("[1]");
        s.read_char(&mut o);
        assert_eq!(s.peek(), Some(b'1'));
        s.read_f64(&mut a);
        assert_eq!(s.peek(), Some(b']'));
        s.read_char(&mut cl);
        assert_eq!(s.peek(), None);
        assert!(s.ok());
        s.read_char(&mut cl);
        assert!(!s.ok());

        let mut n = 7;
        IStream::new("123-124").read_i32(&mut n);
        assert_eq!(n, 123);
        let mut x = 1.0;
        let mut s = IStream::new("123-124");
        s.read_f64(&mut x);
        assert_eq!((x, s.rest()), (123.0, "-124"));
        let mut s = IStream::new("abc");
        s.read_f64(&mut x);
        assert!(s.failed());
        assert_eq!(x, 0.0);
        let mut s = IStream::new("99999999999");
        s.read_i32(&mut n);
        assert!(s.failed());
        assert_eq!(n, i32::MAX);
    }
}
