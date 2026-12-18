// Ported from ProteoWizard pwiz/analysis/spectrum_processing/SpectrumList_ChargeFromIsotope.cpp at ed8dc8a
// (Apache-2.0). See NOTICE. The CRT generator and the bound searches are reimplemented from their
// documented behaviour (no Microsoft source is used).

//! MSVC runtime behaviour the Windows oracle depends on.

/// MSVC `RAND_MAX`.
pub const RAND_MAX: u32 = 0x7fff;

/// MSVC CRT `srand`/`rand`: the linear congruential generator
/// `state = state * 214013 + 2531011`, returning bits 16..30.
#[derive(Clone, Debug)]
pub struct Rand {
    state: u32,
}

impl Rand {
    /// `srand(seed)`.
    pub fn new(seed: u32) -> Self {
        Rand { state: seed }
    }

    /// `rand()`, in `0..=RAND_MAX`.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> u32 {
        self.state = self.state.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.state >> 16) & RAND_MAX
    }
}

/// `std::upper_bound` with `val_lt(e)` = `value < e`: the first element for
/// which it holds. Same probe sequence as the standard library's binary
/// search, so inconsistent predicates (NaN) give the same index.
pub fn upper_bound<T>(v: &[T], mut val_lt: impl FnMut(&T) -> bool) -> usize {
    let mut first = 0;
    let mut count = v.len();
    while count > 0 {
        let step = count / 2;
        let mid = first + step;
        if val_lt(&v[mid]) {
            count = step;
        } else {
            first = mid + 1;
            count -= step + 1;
        }
    }
    first
}

/// `std::lower_bound` with `elem_lt(e)` = `e < value`.
pub fn lower_bound<T>(v: &[T], mut elem_lt: impl FnMut(&T) -> bool) -> usize {
    let mut first = 0;
    let mut count = v.len();
    while count > 0 {
        let step = count / 2;
        let mid = first + step;
        if elem_lt(&v[mid]) {
            first = mid + 1;
            count -= step + 1;
        } else {
            count = step;
        }
    }
    first
}

/// `int(x)` as compiled for x64 (`cvttsd2si`): truncation, with NaN and
/// out-of-range values giving `INT_MIN`.
pub fn trunc_to_i32(x: f64) -> i32 {
    // NaN is outside every range
    if !(-2_147_483_648.0..2_147_483_648.0).contains(&x) {
        i32::MIN
    } else {
        x as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn msvc_rand_sequence() {
        // MSVC: srand(1); rand() x5 gives 41 18467 6334 26500 19169
        let mut r = Rand::new(1);
        let v: Vec<u32> = (0..5).map(|_| r.next()).collect();
        assert_eq!(v, vec![41, 18467, 6334, 26500, 19169]);
    }

    #[test]
    fn bounds() {
        let v = [1.0, 2.0, 2.0, 3.0];
        assert_eq!(upper_bound(&v, |&x| 2.0 < x), 3);
        assert_eq!(lower_bound(&v, |&x| x < 2.0), 1);
        assert_eq!(upper_bound(&v, |&x| 5.0 < x), 4);
        assert_eq!(lower_bound(&v, |&x| x < 0.0), 0);
        assert_eq!(trunc_to_i32(f64::INFINITY), i32::MIN);
        assert_eq!(trunc_to_i32(2.7), 2);
    }
}
