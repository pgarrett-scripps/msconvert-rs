// Ported from ProteoWizard pwiz/utility/misc/optimized_lexical_cast.hpp and pwiz/utility/misc/String.cpp at ed8dc8a (Apache-2.0). See NOTICE.
// The real-number formatter reproduces boost::spirit::karma::real_inserter (Boost Software License 1.0),
// reimplemented from its documented algorithm in boost 1.86 karma/numeric/detail/real_utils.hpp.

//! String/number conversions with pwiz's exact semantics.
//!
//! pwiz stores every cvParam value as text, so how numbers become text (and
//! back) decides parity. Three pwiz conversions matter:
//!
//! - [`LexicalCast`]: `boost::lexical_cast<T>(std::string)` as overridden by
//!   pwiz `optimized_lexical_cast.hpp`, i.e. C `strtod`/`strtol` prefix
//!   parsing (`"1.9"` as `int` is `1`, trailing junk is ignored, failure only
//!   when nothing at all was parsed or an integer overflows). Integer widths
//!   follow the Windows build (the oracle): `long` is 32-bit.
//! - [`lexical_cast_string`] / [`CvParamValue`]: `boost::lexical_cast<std::string>(T)`,
//!   which prints doubles with 17 significant digits (`%.17g`) and floats with 9.
//!   Used by the pwiz `CVParam(cvid, value)` constructors.
//! - [`to_string_f64`] / [`SetValue`]: `pwiz::util::toString(double)`, a
//!   boost::spirit::karma generator with 12 fractional digits (5 for float),
//!   used by `ParamContainer::set(cvid, double)`. Examples: `5.0`, `0.1`,
//!   `123456.0` prints as `1.23456e05`.

use crate::error::{Error, Result};
use std::sync::OnceLock;

// ---------------------------------------------------------------------------
// C library prefix parsers
// ---------------------------------------------------------------------------

fn is_c_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// C `strtod` in the "C" locale. Returns the value and the number of bytes
/// consumed (0 when no conversion could be performed, value 0).
pub fn strtod(s: &str) -> (f64, usize) {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && is_c_space(b[i]) {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let rest = &b[i..];
    let starts_ci =
        |pat: &[u8]| rest.len() >= pat.len() && rest[..pat.len()].eq_ignore_ascii_case(pat);
    let sign = |v: f64| if neg { -v } else { v };

    if starts_ci(b"inf") {
        let n = if starts_ci(b"infinity") { 8 } else { 3 };
        return (sign(f64::INFINITY), i + n);
    }
    if starts_ci(b"nan") {
        let mut j = 3;
        if rest.get(3) == Some(&b'(') {
            let mut k = 4;
            while k < rest.len() && (rest[k].is_ascii_alphanumeric() || rest[k] == b'_') {
                k += 1;
            }
            if rest.get(k) == Some(&b')') {
                j = k + 1;
            }
        }
        return (sign(f64::NAN), i + j);
    }
    // hexadecimal floating point
    if rest.len() >= 2 && rest[0] == b'0' && (rest[1] == b'x' || rest[1] == b'X') {
        let h = &rest[2..];
        let has_digit = h.first().is_some_and(|c| c.is_ascii_hexdigit())
            || (h.first() == Some(&b'.') && h.get(1).is_some_and(|c| c.is_ascii_hexdigit()));
        if has_digit {
            let (v, n) = parse_hex_float(h);
            return (sign(v), i + 2 + n);
        }
        // "0x" without digits parses as "0"
        return (sign(0.0), i + 1);
    }
    // decimal
    let mut j = 0;
    let mut mant = String::new();
    while j < rest.len() && rest[j].is_ascii_digit() {
        mant.push(rest[j] as char);
        j += 1;
    }
    let int_digits = mant.len();
    let mut frac = String::new();
    if j < rest.len() && rest[j] == b'.' {
        let mut k = j + 1;
        while k < rest.len() && rest[k].is_ascii_digit() {
            frac.push(rest[k] as char);
            k += 1;
        }
        if int_digits > 0 || !frac.is_empty() {
            j = k;
        }
    }
    if int_digits == 0 && frac.is_empty() {
        return (0.0, 0);
    }
    let mut exp = String::new();
    if j < rest.len() && (rest[j] == b'e' || rest[j] == b'E') {
        let mut k = j + 1;
        let mut e = String::new();
        if k < rest.len() && (rest[k] == b'+' || rest[k] == b'-') {
            e.push(rest[k] as char);
            k += 1;
        }
        let start = k;
        while k < rest.len() && rest[k].is_ascii_digit() {
            e.push(rest[k] as char);
            k += 1;
        }
        if k > start {
            exp = e;
            j = k;
        }
    }
    let text = format!(
        "{}.{}e{}",
        if mant.is_empty() { "0" } else { &mant },
        if frac.is_empty() { "0" } else { &frac },
        if exp.is_empty() { "0" } else { &exp }
    );
    let v: f64 = text.parse().unwrap_or_else(|_| {
        // exponent text too long for the std parser: saturate like strtod
        let exp_neg = exp.starts_with('-');
        let all_zero = mant.bytes().chain(frac.bytes()).all(|c| c == b'0');
        if all_zero || exp_neg {
            0.0
        } else {
            f64::INFINITY
        }
    });
    (sign(v), i + j)
}

fn parse_hex_float(h: &[u8]) -> (f64, usize) {
    let mut j = 0;
    let mut mant: u128 = 0;
    let mut exp2: i64 = 0;
    let mut seen_point = false;
    while j < h.len() {
        let c = h[j];
        if c == b'.' && !seen_point {
            seen_point = true;
            j += 1;
            continue;
        }
        let Some(d) = (c as char).to_digit(16) else {
            break;
        };
        if mant >> 120 == 0 {
            mant = (mant << 4) | d as u128;
            if seen_point {
                exp2 -= 4;
            }
        } else if !seen_point {
            exp2 += 4;
        }
        j += 1;
    }
    if j < h.len() && (h[j] == b'p' || h[j] == b'P') {
        let mut k = j + 1;
        let mut eneg = false;
        if k < h.len() && (h[k] == b'+' || h[k] == b'-') {
            eneg = h[k] == b'-';
            k += 1;
        }
        let start = k;
        let mut e: i64 = 0;
        while k < h.len() && h[k].is_ascii_digit() {
            e = e.saturating_mul(10).saturating_add((h[k] - b'0') as i64);
            k += 1;
        }
        if k > start {
            exp2 = exp2.saturating_add(if eneg { -e } else { e });
            j = k;
        }
    }
    let v = (mant as f64) * 2f64.powi(exp2.clamp(-2000, 2000) as i32);
    (v, j)
}

/// C `strtol`/`strtoll`/`strtoul`/`strtoull` (base 10) over a signed or
/// unsigned range. Returns (value, consumed, overflow).
fn strtoint(s: &str, min: i128, max: i128, unsigned: bool) -> (i128, usize, bool) {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && is_c_space(b[i]) {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let start = i;
    let mut mag: i128 = 0;
    let mut overflow = false;
    while i < b.len() && b[i].is_ascii_digit() {
        if !overflow {
            mag = mag * 10 + (b[i] - b'0') as i128;
            if mag > (1i128 << 100) {
                overflow = true;
            }
        }
        i += 1;
    }
    if i == start {
        return (0, 0, false);
    }
    if unsigned {
        // strtoul negates the magnitude in the unsigned type
        if overflow || mag > max {
            return (max, i, true);
        }
        let v = if neg && mag != 0 { max + 1 - mag } else { mag };
        (v, i, false)
    } else {
        let v = if neg { -mag } else { mag };
        if overflow || v > max {
            (max, i, true)
        } else if v < min {
            (min, i, true)
        } else {
            (v, i, false)
        }
    }
}

// ---------------------------------------------------------------------------
// string -> value
// ---------------------------------------------------------------------------

/// `boost::lexical_cast<T>(const std::string&)` with pwiz's
/// `optimized_lexical_cast.hpp` overrides.
pub trait LexicalCast: Sized {
    /// Converts text to `Self`; `Err(BadLexicalCast)` where pwiz throws `bad_lexical_cast`.
    fn lexical_cast(s: &str) -> Result<Self>;

    /// `boost::lexical_cast<T>(0)`: the value pwiz `valueAs<T>()` returns for an empty value.
    fn lexical_zero() -> Self;

    /// `CVParam::valueAs<T>()` / `UserParam::valueAs<T>()`: empty text gives
    /// `lexical_cast<T>(0)`, otherwise `lexical_cast<T>(value)`; `bool` is
    /// specialised to `value == "true"`.
    fn param_value_as(s: &str) -> Result<Self> {
        if s.is_empty() {
            Ok(Self::lexical_zero())
        } else {
            Self::lexical_cast(s)
        }
    }
}

fn bad(s: &str) -> Error {
    Error::BadLexicalCast(s.to_string())
}

impl LexicalCast for f64 {
    fn lexical_cast(s: &str) -> Result<Self> {
        let (v, n) = strtod(s);
        if v == 0.0 && n == 0 {
            Err(bad(s))
        } else {
            Ok(v)
        }
    }
    fn lexical_zero() -> Self {
        0.0
    }
}

impl LexicalCast for f32 {
    fn lexical_cast(s: &str) -> Result<Self> {
        let (v, n) = strtod(s);
        let v = v as f32;
        if v == 0.0 && n == 0 {
            Err(bad(s))
        } else {
            Ok(v)
        }
    }
    fn lexical_zero() -> Self {
        0.0
    }
}

macro_rules! int_lexical {
    ($t:ty, $min:expr, $max:expr, $unsigned:expr, $doc:literal) => {
        #[doc = $doc]
        impl LexicalCast for $t {
            fn lexical_cast(s: &str) -> Result<Self> {
                let (v, n, overflow) = strtoint(s, $min as i128, $max as i128, $unsigned);
                if (v == 0 && n == 0) || overflow {
                    Err(bad(s))
                } else {
                    Ok(v as $t)
                }
            }
            fn lexical_zero() -> Self {
                0
            }
        }
    };
}

int_lexical!(
    i32,
    i32::MIN,
    i32::MAX,
    false,
    "`int` and Windows `long` (`(int)strtol`)."
);
int_lexical!(i64, i64::MIN, i64::MAX, false, "`long long` (`strtoll`).");
int_lexical!(
    u32,
    0,
    u32::MAX,
    true,
    "`unsigned int` and Windows `unsigned long` (`strtoul`)."
);
int_lexical!(u64, 0, u64::MAX, true, "`unsigned long long` (`strtoull`).");
int_lexical!(
    usize,
    0,
    usize::MAX,
    true,
    "`size_t` (Windows x64: `unsigned long long`, `strtoull`)."
);

impl LexicalCast for bool {
    /// pwiz: false iff the text is `"0"` or case-insensitive `"false"`; everything else is true.
    fn lexical_cast(s: &str) -> Result<Self> {
        Ok(!(s == "0" || (s.len() == 5 && s.eq_ignore_ascii_case("false"))))
    }
    fn lexical_zero() -> Self {
        false
    }
    /// `CVParam::valueAs<bool>()` specialisation: `value == "true"`.
    fn param_value_as(s: &str) -> Result<Self> {
        Ok(s == "true")
    }
}

impl LexicalCast for String {
    fn lexical_cast(s: &str) -> Result<Self> {
        Ok(s.to_string())
    }
    /// `lexical_cast<std::string>(0)` is `"0"`.
    fn lexical_zero() -> Self {
        "0".to_string()
    }
}

/// `boost::logic::tribool`: empty text is indeterminate (`None`).
impl LexicalCast for Option<bool> {
    fn lexical_cast(s: &str) -> Result<Self> {
        if s.is_empty() {
            Ok(None)
        } else {
            Ok(Some(bool::lexical_cast(s)?))
        }
    }
    fn lexical_zero() -> Self {
        Some(false)
    }
}

// ---------------------------------------------------------------------------
// value -> string: boost::lexical_cast<std::string>
// ---------------------------------------------------------------------------

/// `printf("%.*g", precision, v)` with the special values boost prints (`nan`, `-nan`, `inf`, `-inf`).
pub fn format_g(v: f64, precision: usize) -> String {
    if v.is_nan() {
        return if v.is_sign_negative() {
            "-nan".into()
        } else {
            "nan".into()
        };
    }
    if v.is_infinite() {
        return if v < 0.0 { "-inf".into() } else { "inf".into() };
    }
    let p = precision.max(1);
    if v == 0.0 {
        return if v.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    let e_form = format!("{:.*e}", p - 1, v);
    let (mantissa, exp) = e_form.split_once('e').expect("exponent");
    let x: i64 = exp.parse().expect("exponent value");
    if x < -4 || x >= p as i64 {
        let m = trim_fraction_zeros(mantissa);
        let sign = if x < 0 { '-' } else { '+' };
        format!("{}e{}{:02}", m, sign, x.abs())
    } else {
        let decimals = (p as i64 - 1 - x).max(0) as usize;
        trim_fraction_zeros(&format!("{:.*}", decimals, v)).to_string()
    }
}

fn trim_fraction_zeros(s: &str) -> &str {
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        s
    }
}

/// `boost::lexical_cast<std::string>(T)`.
pub trait LexicalString {
    /// Converts `self` the way `boost::lexical_cast<std::string>` does.
    fn lexical_string(&self) -> String;
}

impl LexicalString for f64 {
    /// 17 significant digits (`max_digits10`), `%g` style.
    fn lexical_string(&self) -> String {
        format_g(*self, 17)
    }
}

impl LexicalString for f32 {
    /// 9 significant digits (`max_digits10`), `%g` style.
    fn lexical_string(&self) -> String {
        format_g(*self as f64, 9)
    }
}

macro_rules! int_lexical_string {
    ($($t:ty),*) => {$(
        impl LexicalString for $t {
            fn lexical_string(&self) -> String {
                self.to_string()
            }
        }
    )*};
}
int_lexical_string!(i8, i16, i32, i64, u8, u16, u32, u64, usize, isize);

impl LexicalString for bool {
    /// `lexical_cast<std::string>(bool)` is `"1"`/`"0"`.
    fn lexical_string(&self) -> String {
        if *self { "1".into() } else { "0".into() }
    }
}

impl LexicalString for str {
    fn lexical_string(&self) -> String {
        self.to_string()
    }
}

impl LexicalString for String {
    fn lexical_string(&self) -> String {
        self.clone()
    }
}

/// Free-function form of [`LexicalString`].
pub fn lexical_cast_string<T: LexicalString + ?Sized>(v: &T) -> String {
    v.lexical_string()
}

// ---------------------------------------------------------------------------
// value -> string: pwiz::util::toString (boost::spirit::karma)
// ---------------------------------------------------------------------------

/// pwiz `pwiz::util::RealConvertPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RealConvertPolicy {
    /// Fixed notation for 1e-3 <= |x| < 1e5 (and 0), scientific otherwise.
    AutoNotation,
    /// Always fixed notation.
    FixedNotation,
    /// Always scientific notation.
    ScientificNotation,
}

fn pow10_table() -> &'static [f64] {
    static T: OnceLock<Vec<f64>> = OnceLock::new();
    T.get_or_init(|| {
        (0..=308)
            .map(|i| format!("1e{i}").parse::<f64>().expect("pow10"))
            .collect()
    })
}

macro_rules! karma_real {
    ($name:ident, $t:ty, $max_exp10:expr) => {
        fn $name(value: $t, precision: u32, policy: RealConvertPolicy) -> String {
            #[inline]
            fn pow10(dim: i64) -> $t {
                pow10_table()[dim as usize] as $t
            }
            #[inline]
            fn trunc_to_long(n: $t) -> i64 {
                if n.is_sign_negative() {
                    n.ceil() as i64
                } else {
                    n.floor() as i64
                }
            }
            fn int_inserter(n: $t) -> String {
                if n.abs() < (i64::MAX as $t) {
                    return (n as i64).to_string();
                }
                let num = n;
                let mut n = n;
                let mut exp = 0i64;
                let mut digits = Vec::new();
                loop {
                    let d = (n % 10.0).floor() as i64;
                    digits.push(char::from(b'0' + d as u8));
                    exp += 1;
                    n = (num / pow10(exp)).floor();
                    if n == 0.0 {
                        break;
                    }
                }
                digits.iter().rev().collect()
            }

            let mut out = String::new();
            if value.is_nan() || value.is_infinite() {
                if value.is_sign_negative() {
                    out.push('-');
                }
                out.push_str(if value.is_nan() { "nan" } else { "inf" });
                return out;
            }
            let fixed = match policy {
                RealConvertPolicy::FixedNotation => true,
                RealConvertPolicy::ScientificNotation => false,
                RealConvertPolicy::AutoNotation => {
                    if value == 0.0 {
                        true
                    } else {
                        let a = value.abs() as f64;
                        (1e-3..1e5).contains(&a)
                    }
                }
            };
            let mut n = value;
            let mut sign_val = false;
            if n.is_sign_negative() {
                n = -n;
                sign_val = true;
            }
            let mut precexp_offset = false;
            let mut dim: $t = 0.0;
            if !fixed && n != 0.0 {
                dim = n.log10();
                if dim > 0.0 {
                    n /= pow10(trunc_to_long(dim));
                } else if n < 1.0 {
                    let exp = trunc_to_long(-dim);
                    dim = -(exp as $t);
                    if exp > $max_exp10 {
                        n *= pow10($max_exp10);
                        n *= pow10(exp - $max_exp10);
                    } else {
                        n *= pow10(exp);
                    }
                    if n < 1.0 {
                        n *= 10.0;
                        dim -= 1.0;
                        precexp_offset = true;
                    }
                }
            }
            let precexp = pow10(precision as i64);
            let mut integer_part = n.trunc();
            let mut fractional_part = n - integer_part;
            if precexp_offset {
                fractional_part = ((fractional_part * precexp + 0.5) * 10.0).floor() / 10.0;
            } else {
                fractional_part = (fractional_part * precexp + 0.5).floor();
            }
            if fractional_part >= precexp {
                fractional_part = (fractional_part - precexp).floor();
                integer_part += 1.0;
                if integer_part >= 10.0 && !fixed {
                    integer_part /= 10.0;
                    dim += 1.0;
                }
            }
            let long_int_part = integer_part.floor();
            let mut long_frac_part = fractional_part;
            let mut prec = precision;
            {
                let frac_part_floor = long_frac_part;
                if long_frac_part != 0.0 {
                    while prec != 0 && (long_frac_part % 10.0).floor() as i64 == 0 {
                        long_frac_part = (long_frac_part / 10.0).floor();
                        prec -= 1;
                    }
                } else {
                    prec = 0;
                }
                if precision != prec {
                    long_frac_part = frac_part_floor / pow10((precision - prec) as i64);
                }
            }
            if sign_val && long_int_part == 0.0 && long_frac_part == 0.0 {
                sign_val = false;
            }
            if sign_val {
                out.push('-');
            }
            out.push_str(&int_inserter(long_int_part));
            out.push('.');
            // fraction_part(sink, long_frac_part, prec, precision)
            let mut digits: $t = if long_frac_part == 0.0 {
                1.0
            } else {
                (long_frac_part + 1.0).log10().ceil()
            };
            while digits < prec as $t {
                out.push('0');
                digits += 1.0;
            }
            if precision != 0 {
                out.push_str(&int_inserter(long_frac_part));
            }
            if !fixed {
                let e = trunc_to_long(dim);
                out.push('e');
                if e < 0 {
                    out.push('-');
                }
                if e.abs() < 10 {
                    out.push('0');
                }
                out.push_str(&e.abs().to_string());
            }
            out
        }
    };
}

karma_real!(karma_f64, f64, 308);
karma_real!(karma_f32, f32, 38);

/// `pwiz::util::toString(double, policy)`: karma real generator with 12 fractional digits.
pub fn to_string_f64(value: f64, policy: RealConvertPolicy) -> String {
    // pwiz HACK: karma overflows on subnormals, so pwiz clamps to the normal range
    let v = if value > 0.0 {
        value.max(f64::MIN_POSITIVE)
    } else if value < 0.0 {
        value.min(-f64::MIN_POSITIVE)
    } else {
        value
    };
    karma_f64(v, 12, policy)
}

/// `pwiz::util::toString(float, policy)`: karma real generator with 5 fractional digits.
pub fn to_string_f32(value: f32, policy: RealConvertPolicy) -> String {
    let v = if value > 0.0 {
        value.max(f32::MIN_POSITIVE)
    } else if value < 0.0 {
        value.min(-f32::MIN_POSITIVE)
    } else {
        value
    };
    karma_f32(v, 5, policy)
}

/// Value conversion used by `ParamContainer::set` (pwiz `toString` overloads,
/// templated `set` falls back to `lexical_cast<std::string>`).
pub trait SetValue {
    /// Text pwiz would store for this value.
    fn set_value_string(&self) -> String;
}

impl SetValue for f64 {
    /// `set(cvid, double)` -> `toString(double)` (karma, 12 fractional digits).
    fn set_value_string(&self) -> String {
        to_string_f64(*self, RealConvertPolicy::AutoNotation)
    }
}

impl SetValue for f32 {
    /// `set(cvid, float)` -> `toString(float)` (karma, 5 fractional digits).
    fn set_value_string(&self) -> String {
        to_string_f32(*self, RealConvertPolicy::AutoNotation)
    }
}

impl SetValue for bool {
    /// `set<bool>` specialisation: `"true"`/`"false"`.
    fn set_value_string(&self) -> String {
        if *self { "true".into() } else { "false".into() }
    }
}

macro_rules! int_set_value {
    ($($t:ty),*) => {$(
        impl SetValue for $t {
            fn set_value_string(&self) -> String {
                self.to_string()
            }
        }
    )*};
}
int_set_value!(i8, i16, i32, i64, u8, u16, u32, u64, usize, isize);

impl SetValue for &str {
    fn set_value_string(&self) -> String {
        (*self).to_string()
    }
}

impl SetValue for String {
    fn set_value_string(&self) -> String {
        self.clone()
    }
}

impl SetValue for &String {
    fn set_value_string(&self) -> String {
        (*self).clone()
    }
}

/// Value conversion used by the pwiz `CVParam(cvid, value, units)` constructors
/// (`boost::lexical_cast<std::string>`, `bool` specialised to `"true"`/`"false"`).
pub trait CvParamValue {
    /// Text pwiz's CVParam constructor stores for this value.
    fn cv_param_value_string(&self) -> String;
}

impl CvParamValue for f64 {
    fn cv_param_value_string(&self) -> String {
        self.lexical_string()
    }
}

impl CvParamValue for f32 {
    fn cv_param_value_string(&self) -> String {
        self.lexical_string()
    }
}

impl CvParamValue for bool {
    fn cv_param_value_string(&self) -> String {
        if *self { "true".into() } else { "false".into() }
    }
}

macro_rules! int_cv_param_value {
    ($($t:ty),*) => {$(
        impl CvParamValue for $t {
            fn cv_param_value_string(&self) -> String {
                self.to_string()
            }
        }
    )*};
}
int_cv_param_value!(i8, i16, i32, i64, u8, u16, u32, u64, usize, isize);

impl CvParamValue for &str {
    fn cv_param_value_string(&self) -> String {
        (*self).to_string()
    }
}

impl CvParamValue for String {
    fn cv_param_value_string(&self) -> String {
        self.clone()
    }
}

impl CvParamValue for &String {
    fn cv_param_value_string(&self) -> String {
        (*self).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strtod_prefix_rules() {
        assert_eq!(strtod("1.5abc"), (1.5, 3));
        assert_eq!(strtod("  -2e3x"), (-2000.0, 6));
        assert_eq!(strtod("1e"), (1.0, 1));
        assert_eq!(strtod(".5"), (0.5, 2));
        assert_eq!(strtod("5."), (5.0, 2));
        assert_eq!(strtod("."), (0.0, 0));
        assert_eq!(strtod("abc"), (0.0, 0));
        assert_eq!(strtod("0x10"), (16.0, 4));
        assert_eq!(strtod("0x"), (0.0, 1));
        assert_eq!(strtod("INFINITY").0, f64::INFINITY);
        assert!(strtod("nan(123)").0.is_nan());
        assert_eq!(strtod("nan(123)").1, 8);
        assert_eq!(strtod("1e400").0, f64::INFINITY);
    }

    #[test]
    fn lexical_cast_rules() {
        assert_eq!(i32::lexical_cast("1.9").unwrap(), 1);
        assert_eq!(i32::lexical_cast(" 42 ").unwrap(), 42);
        assert!(i32::lexical_cast("abc").is_err());
        assert!(i32::lexical_cast("3000000000").is_err());
        assert_eq!(i64::lexical_cast("3000000000").unwrap(), 3_000_000_000);
        assert_eq!(u32::lexical_cast("-1").unwrap(), u32::MAX);
        assert_eq!(f64::lexical_cast("2000.012345").unwrap(), 2000.012345);
        assert!(f64::lexical_cast("x").is_err());
        assert_eq!(f64::lexical_cast("0").unwrap(), 0.0);
        assert!(bool::lexical_cast("1").unwrap());
        assert!(!bool::lexical_cast("FALSE").unwrap());
        assert!(bool::lexical_cast("no").unwrap());
        assert!(!bool::param_value_as("1").unwrap());
        assert_eq!(String::param_value_as("").unwrap(), "0");
        assert_eq!(i32::param_value_as("").unwrap(), 0);
    }

    #[test]
    fn lexical_string_double() {
        assert_eq!(2000.012345f64.lexical_string(), "2000.0123450000001");
        assert_eq!(0.1f64.lexical_string(), "0.10000000000000001");
        assert_eq!(420.0f64.lexical_string(), "420");
        assert_eq!(5.8905f64.lexical_string(), "5.8905000000000003");
        assert_eq!(1e20f64.lexical_string(), "1e+20");
        assert_eq!(1.5e-5f64.lexical_string(), "1.5e-05");
        assert_eq!(1.5f32.lexical_string(), "1.5");
        assert_eq!(0.1f32.lexical_string(), "0.100000001");
    }

    #[test]
    fn karma_to_string() {
        let t = |v: f64| to_string_f64(v, RealConvertPolicy::AutoNotation);
        assert_eq!(t(0.0), "0.0");
        assert_eq!(t(5.0), "5.0");
        assert_eq!(t(0.1), "0.1");
        assert_eq!(t(0.05), "0.05");
        assert_eq!(t(123.4), "123.4");
        assert_eq!(t(-123.4), "-123.4");
        assert_eq!(t(2000.012345), "2000.012345");
        assert_eq!(t(1.0 / 3.0), "0.333333333333");
        assert_eq!(t(100000.0), "1.0e05");
        assert_eq!(t(123456.789), "1.23456789e05");
        assert_eq!(t(0.0005), "5.0e-04");
        assert_eq!(t(0.000123), "1.23e-04");
        assert_eq!(t(1e300), "1.0e300");
        assert_eq!(t(f64::NAN), "nan");
        assert_eq!(t(f64::NEG_INFINITY), "-inf");
        assert_eq!(
            to_string_f64(1234567.5, RealConvertPolicy::FixedNotation),
            "1234567.5"
        );
        assert_eq!(
            to_string_f64(1.5, RealConvertPolicy::ScientificNotation),
            "1.5e00"
        );
        assert_eq!(to_string_f32(0.1, RealConvertPolicy::AutoNotation), "0.1");
        assert_eq!(
            to_string_f32(1.0 / 3.0, RealConvertPolicy::AutoNotation),
            "0.33333"
        );
    }
}
