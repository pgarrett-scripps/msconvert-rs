//! `ostream << setprecision(p) << double` as the oracle's Windows CRT prints it.
//!
//! Not ported code: reimplemented from oracle output. The MSVC CRT the oracle runs under
//! rounds a value that lies exactly halfway between two `p`-digit decimals away from zero
//! (`52.890625` prints as `52.89063`), where Rust and glibc round half to even (`52.89062`).
//! Every other value is rounded to nearest, as everywhere.

use msc_model::lexical::format_g;

/// `printf("%.*g", p, v)` with ties rounded away from zero.
pub(crate) fn format_g_msvc(v: f64, p: usize) -> String {
    let p = p.max(1);
    if !v.is_finite() || v == 0.0 {
        return format_g(v, p);
    }
    match tie_digits(v, p) {
        None => format_g(v, p),
        Some((digits, exp)) => {
            // round the p leading digits up (away from zero)
            let mut d: Vec<u8> = digits[..p].to_vec();
            let mut exp = exp;
            let mut i = p;
            loop {
                if i == 0 {
                    d.insert(0, b'1');
                    d.truncate(p);
                    exp += 1;
                    break;
                }
                i -= 1;
                if d[i] == b'9' {
                    d[i] = b'0';
                } else {
                    d[i] += 1;
                    break;
                }
            }
            render_g(v.is_sign_negative(), &d, exp, p)
        }
    }
}

/// If `v` lies exactly halfway between two `p`-significant-digit decimals, its leading
/// digits (at least `p + 1`) and decimal exponent.
fn tie_digits(v: f64, p: usize) -> Option<(Vec<u8>, i32)> {
    // cheap screen: 40 extra digits; a tie shows as `5` followed by zeros
    let screen = format!("{:.*e}", p + 40, v.abs());
    let (m, _) = screen.split_once('e')?;
    let digits: Vec<u8> = m.bytes().filter(u8::is_ascii_digit).collect();
    if digits[p] != b'5' || digits[p + 1..].iter().any(|&c| c != b'0') {
        return None;
    }
    // confirm with the exact expansion (every f64 has at most 767 significant digits)
    let exact = format!("{:.*e}", 800, v.abs());
    let (m, e) = exact.split_once('e')?;
    let digits: Vec<u8> = m.bytes().filter(u8::is_ascii_digit).collect();
    if digits[p] != b'5' || digits[p + 1..].iter().any(|&c| c != b'0') {
        return None;
    }
    Some((digits, e.parse().ok()?))
}

/// `%g` layout of the rounded digits `d` (exactly `p` of them) with decimal exponent `exp`.
fn render_g(negative: bool, d: &[u8], exp: i32, p: usize) -> String {
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    let trim = |s: String| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        }
    };
    let digits = std::str::from_utf8(d).expect("ascii digits");
    if exp < -4 || exp >= p as i32 {
        let mantissa = trim(format!("{}.{}", &digits[..1], &digits[1..]));
        let sign = if exp < 0 { '-' } else { '+' };
        out.push_str(&format!("{mantissa}e{sign}{:02}", exp.abs()));
    } else if exp >= 0 {
        let int_len = exp as usize + 1;
        out.push_str(&trim(format!(
            "{}.{}",
            &digits[..int_len],
            &digits[int_len..]
        )));
    } else {
        let zeros = "0".repeat((-exp - 1) as usize);
        out.push_str(&trim(format!("0.{zeros}{digits}")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ties_round_away_from_zero() {
        // oracle values (MSVC CRT)
        assert_eq!(format_g_msvc(52.890625, 7), "52.89063");
        assert_eq!(format_g_msvc(30680.625, 7), "30680.63");
        assert_eq!(format_g_msvc(369351.25, 7), "369351.3");
        assert_eq!(format_g_msvc(-52.890625, 7), "-52.89063");
        // carries
        assert_eq!(format_g_msvc(9999999.5, 7), "1e+07");
        assert_eq!(format_g_msvc(2.5, 1), "3");
        assert_eq!(
            format_g_msvc(0.000123456785, 8),
            format_g(0.000123456785, 8)
        );
        assert_eq!(format_g_msvc(0.0625, 2), "0.063");
        // not ties: as everywhere
        assert_eq!(format_g_msvc(0.1, 7), "0.1");
        assert_eq!(format_g_msvc(110.0, 7), "110");
        assert_eq!(format_g_msvc(1.364412e8, 7), "1.364412e+08");
        assert_eq!(format_g_msvc(0.0, 7), "0");
    }
}
