// Ported from ProteoWizard pwiz/utility/math/round.hpp at ed8dc8a (Apache-2.0). See NOTICE.
// The complex arithmetic reimplements the operation order of MSVC's <complex> (product,
// Smith's division with MSVC's NaN rules, exp); abs uses hypot. Not verified bit-for-bit
// against the oracle's CRT; differences are at most a few ulp of correlation values.

//! Numeric helpers that reproduce the Windows oracle's arithmetic: pwiz's
//! MSVC `round` (`floor(d + .5)`), MSVC's double-to-integer conversions,
//! `std::lower_bound`'s probe sequence and `std::complex<double>`.

/// pwiz `round.hpp` on MSVC: `inline double round(double d) {return floor(d + 0.5);}`.
pub(crate) fn msvc_round(d: f64) -> f64 {
    (d + 0.5).floor()
}

/// `(int)d` as MSVC x64 compiles it (`cvttsd2si` 32-bit): truncation, and
/// `INT_MIN` for NaN and out-of-range values.
pub(crate) fn msvc_f64_to_i32(d: f64) -> i32 {
    if d.is_nan() || d >= 2147483648.0 || d <= -2147483649.0 {
        i32::MIN
    } else {
        d as i32
    }
}

/// `(unsigned int)d` as MSVC x64 compiles it (`cvttsd2si` 64-bit, low 32
/// bits): negative values wrap, NaN and out-of-range give 0.
pub(crate) fn msvc_f64_to_u32(d: f64) -> u32 {
    const TWO_63: f64 = 9_223_372_036_854_775_808.0;
    // NaN is outside every range
    let i = if (-TWO_63..TWO_63).contains(&d) {
        d as i64
    } else {
        i64::MIN
    };
    i as u32
}

/// `(unsigned int)round(d)` with pwiz's MSVC `round`.
pub(crate) fn msvc_round_to_u32(d: f64) -> u32 {
    msvc_f64_to_u32(msvc_round(d))
}

/// `std::lower_bound(first, last, value, less)` with MSVC's probe sequence,
/// so unsorted input gives the same index as the oracle.
pub(crate) fn lower_bound<T>(v: &[T], mut less_than_value: impl FnMut(&T) -> bool) -> usize {
    let mut first = 0usize;
    let mut count = v.len();
    while count > 0 {
        let count2 = count / 2;
        let mid = first + count2;
        if less_than_value(&v[mid]) {
            first = mid + 1;
            count -= count2 + 1;
        } else {
            count = count2;
        }
    }
    first
}

/// `std::complex<double>` with MSVC's operator formulas.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub(crate) const fn new(re: f64, im: f64) -> Self {
        Complex { re, im }
    }

    /// `complex * complex` (`_Mul`).
    pub(crate) fn mul(self, r: Complex) -> Complex {
        let re = self.re * r.re - self.im * r.im;
        let im = self.re * r.im + self.im * r.re;
        Complex { re, im }
    }

    /// `complex * double`.
    pub(crate) fn scale(self, d: f64) -> Complex {
        Complex {
            re: self.re * d,
            im: self.im * d,
        }
    }

    /// `complex / complex` (`_Div`, Smith's algorithm with MSVC's NaN rules).
    pub(crate) fn div(self, r: Complex) -> Complex {
        let (rr, ri) = (r.re, r.im);
        let nan = Complex::new(f64::NAN, f64::NAN);
        if rr.is_nan() || ri.is_nan() {
            nan
        } else if ri.abs() < rr.abs() {
            let wr = ri / rr;
            let wd = rr + wr * ri;
            if wd.is_nan() || wd == 0.0 {
                nan
            } else {
                Complex {
                    re: (self.re + self.im * wr) / wd,
                    im: (self.im - self.re * wr) / wd,
                }
            }
        } else if ri == 0.0 {
            nan
        } else {
            let wr = rr / ri;
            let wd = ri + wr * rr;
            if wd.is_nan() || wd == 0.0 {
                nan
            } else {
                Complex {
                    re: (self.re * wr + self.im) / wd,
                    im: (self.im * wr - self.re) / wd,
                }
            }
        }
    }

    /// `std::exp(complex)`: `(exp(re) cos(im), exp(re) sin(im))`.
    pub(crate) fn exp(self) -> Complex {
        let e = self.re.exp();
        Complex {
            re: self.im.cos() * e,
            im: self.im.sin() * e,
        }
    }

    /// `std::abs(complex)`.
    pub(crate) fn abs(self) -> f64 {
        self.re.hypot(self.im)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msvc_round_and_casts() {
        assert_eq!(msvc_round(2.5), 3.0);
        assert_eq!(msvc_round(-2.5), -2.0);
        assert_eq!(msvc_round(0.49999999999999994), 1.0);
        assert_eq!(msvc_f64_to_i32(f64::NAN), i32::MIN);
        assert_eq!(msvc_f64_to_i32(3e10), i32::MIN);
        assert_eq!(msvc_f64_to_i32(-3.7), -3);
        assert_eq!(msvc_f64_to_u32(-1.0), u32::MAX);
        assert_eq!(msvc_f64_to_u32(f64::NAN), 0);
        assert_eq!(msvc_round_to_u32(9999.4), 9999);
    }

    #[test]
    fn lower_bound_matches_std() {
        let v = [1.0, 2.0, 2.0, 3.0, 5.0];
        for x in [0.0, 1.0, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0] {
            let expected = v.partition_point(|&y| y < x);
            assert_eq!(lower_bound(&v, |&y| y < x), expected);
        }
        assert_eq!(lower_bound(&[] as &[f64], |&y| y < 1.0), 0);
    }

    #[test]
    fn complex_division() {
        let a = Complex::new(1.0, 2.0);
        let b = Complex::new(3.0, -4.0);
        let q = a.div(b);
        assert!((q.re - (-0.2)).abs() < 1e-15 && (q.im - 0.4).abs() < 1e-15);
        assert!(a.div(Complex::new(0.0, 0.0)).re.is_nan());
    }
}
