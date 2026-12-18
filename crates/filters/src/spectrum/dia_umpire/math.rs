// Ported from ProteoWizard pwiz/analysis/dia_umpire/DiaUmpireMath.hpp at ed8dc8a
// (Apache-2.0, pwiz repository licence; B-spline, wavelet, regression and correlation code by
// Chih-Chiang Tsou, DIA-Umpire, Apache-2.0). See NOTICE.
// The chi-squared CDF replaces boost::math::cdf(chi_squared) (Boost Software License, not
// ported): it is the regularised lower incomplete gamma function written from its textbook
// series and continued-fraction definitions.

//! Numeric helpers of DIA-Umpire: tolerant float comparisons, B-spline
//! smoothing, the Mexican-hat continuous wavelet transform, mass defect test,
//! linear regression, binned Pearson correlation and the chi-squared
//! goodness-of-fit probability.

use super::params::InstrumentParameter;
use super::scan_data::{XyData, XyPointCollection};

/// `isDefinitelyLessThan<float>` (note: true only when `a` is above `b` by less
/// than the relative tolerance, exactly as pwiz).
pub fn is_definitely_less_than(a: f32, b: f32, tolerance: f32, or_equal_to: bool) -> bool {
    let diff = a - b;
    if diff < tolerance {
        return or_equal_to;
    }
    diff < a.abs().max(b.abs()) * tolerance
}

/// `isDefinitelyGreaterThan<float>`.
pub fn is_definitely_greater_than(a: f32, b: f32, tolerance: f32, or_equal_to: bool) -> bool {
    let diff = b - a;
    if diff < tolerance {
        return or_equal_to;
    }
    diff < a.abs().max(b.abs()) * tolerance
}

/// pwiz `BSpline`.
#[derive(Default)]
pub struct BSpline {
    t: Vec<f64>,
}

impl BSpline {
    /// `Run(data, PtNum, smoothDegree)`.
    pub fn run(
        &mut self,
        data: &XyPointCollection,
        pt_num: i32,
        smooth_degree: i32,
    ) -> XyPointCollection {
        let mut out = XyPointCollection::default();
        let p = smooth_degree;
        let n = data.data.len() as i32 - 1;
        let m = data.data.len() as i32 + p;
        self.t = vec![0.0; (m + p).max(0) as usize];
        if data.data.len() <= p as usize {
            return data.clone();
        }
        for i in 0..=n {
            self.t[i as usize] = 0.0;
            self.t[(m - i) as usize] = 1.0;
        }
        let intv = 1.0 / (m - 2 * p) as f64;
        for i in 1..=(m - 1) {
            self.t[(p + i) as usize] = self.t[(p + i - 1) as usize] + intv;
        }
        for i in 0..=pt_num {
            let t = i as f64 / pt_num as f64;
            let pt = self.getbspline(data, t, n, p);
            out.add_xy(pt);
        }
        let last = *data.data.last().expect("non-empty");
        if is_definitely_less_than(out.data.last().expect("non-empty").x, last.x, 1e-8, false) {
            out.add_xy(last);
        }
        if is_definitely_greater_than(out.data[0].x, data.data[0].x, 1e-8, false) {
            out.add_xy(data.data[0]);
        }
        out
    }

    fn getbspline(&self, data: &XyPointCollection, t: f64, n: i32, p: i32) -> XyData {
        let mut pt = XyData::new(0.0, 0.0);
        for i in 0..=n {
            let d = data.data[i as usize];
            pt.x = (pt.x as f64 + d.x as f64 * self.base(i, p, t)) as f32;
            pt.y = (pt.y as f64 + d.y as f64 * self.base(i, p, t)) as f32;
        }
        pt
    }

    fn base(&self, i: i32, p: i32, t: f64) -> f64 {
        let tt = |k: i32| self.t[k as usize];
        if p == 0 {
            if tt(i) <= t && t < tt(i + 1) && tt(i) < tt(i + 1) {
                1.0
            } else {
                0.0
            }
        } else {
            let mut tn1 = 0.0;
            let mut tn2 = 0.0;
            let c1 = if tt(i + p) - tt(i) == 0.0 {
                0.0
            } else {
                tn1 = self.base(i, p - 1, t);
                (t - tt(i)) / (tt(i + p) - tt(i))
            };
            let c2 = if tt(i + p + 1) - tt(i + 1) == 0.0 {
                0.0
            } else {
                tn2 = self.base(i + 1, p - 1, t);
                (tt(i + p + 1) - t) / (tt(i + p + 1) - tt(i + 1))
            };
            (c1 * tn1) + (c2 * tn2)
        }
    }
}

const WAVELET_ESL: i32 = -5;
const WAVELET_ESR: i32 = 5;

/// pwiz `WaveletMassDetector` (Mexican-hat CWT ridge detection).
pub struct WaveletMassDetector<'a> {
    parameter: &'a InstrumentParameter,
    data_point: &'a [XyData],
    npoints: f64,
    mexhat: Vec<f32>,
    npoints_half: f64,
    d: i32,
    /// `PeakRidge`: local maxima per scale.
    pub peak_ridge: Vec<Vec<XyData>>,
}

impl<'a> WaveletMassDetector<'a> {
    pub fn new(
        parameter: &'a InstrumentParameter,
        data_point: &'a [XyData],
        no_points: i32,
    ) -> Self {
        let npoints = no_points as f64;
        let wstep = (WAVELET_ESR - WAVELET_ESL) as f64 / npoints;
        let len = npoints as usize;
        let mut mexhat = vec![0f32; len];
        let mut wavelet_index = WAVELET_ESL as f64;
        for v in mexhat.iter_mut() {
            *v = cwt_mexhat_real(wavelet_index, 0.3, 0.0) as f32;
            wavelet_index += wstep;
        }
        WaveletMassDetector {
            parameter,
            data_point,
            npoints,
            mexhat,
            npoints_half: npoints / 2.0,
            d: (npoints as i32) / (WAVELET_ESR - WAVELET_ESL),
            peak_ridge: Vec::new(),
        }
    }

    /// `Run()`.
    pub fn run(&mut self) {
        let dp = self.data_point;
        let span = dp[dp.len() - 1].x - dp[0].x;
        let maxscale = (span.min(self.parameter.MaxCurveRTRange).max(0.5f32)
            * self.parameter.NoPeakPerMin as f32
            / (WAVELET_ESR + WAVELET_ESR) as f32) as i32;
        let sym = self.parameter.SymThreshold;
        self.peak_ridge = Vec::with_capacity(maxscale.max(0) as usize);
        for scale_level in 0..maxscale {
            let wavelet = self.perform_cwt(scale_level * 2 + 5);
            let mut ridge = Vec::new();
            let mut lastpt = wavelet[0];
            let mut localmax = XyData::new(0.0, 0.0);
            let mut startpt = wavelet[0];
            let mut increasing = false;
            let mut decreasing = false;
            for cwtidx in 1..wavelet.len() {
                let current = wavelet[cwtidx];
                if current.y > lastpt.y {
                    if decreasing
                        && localmax.y > 0.0
                        && (lastpt.y <= startpt.y
                            || (lastpt.y - startpt.y).abs() / localmax.y < sym)
                    {
                        ridge.push(localmax);
                        localmax = current;
                        startpt = lastpt;
                    }
                    increasing = true;
                    decreasing = false;
                } else if current.y < lastpt.y {
                    if increasing && localmax.y < lastpt.y {
                        localmax = lastpt;
                    }
                    decreasing = true;
                    increasing = false;
                }
                lastpt = current;
                if cwtidx == wavelet.len() - 1
                    && decreasing
                    && localmax.y > 0.0
                    && (current.y <= startpt.y || (current.y - startpt.y).abs() / localmax.y < sym)
                {
                    ridge.push(localmax);
                }
            }
            self.peak_ridge.push(ridge);
        }
    }

    fn perform_cwt(&self, scale_level: i32) -> Vec<XyData> {
        let dp = self.data_point;
        let length = dp.len() as i32;
        let mut out = vec![XyData::default(); dp.len()];
        let a_esl = scale_level * WAVELET_ESL;
        let a_esr = scale_level * WAVELET_ESR;
        let npoints_half = self.npoints_half as i32;
        let npoints = self.npoints as i32;
        let sqrt_scale = (scale_level as f64).sqrt();
        for dx in 0..length {
            let t1 = (a_esl + dx).max(0);
            let t2 = (a_esr + dx).min(length - 1);
            let mut intensity = 0f32;
            for i in t1..=t2 {
                let ind = (npoints_half + (self.d * (i - dx) / scale_level)).clamp(0, npoints - 1);
                intensity += dp[i as usize].y * self.mexhat[ind as usize];
            }
            intensity = (intensity as f64 / sqrt_scale) as f32;
            if intensity < 0.0 {
                intensity = 0.0;
            }
            out[dx as usize] = XyData::new(dp[dx as usize].x, intensity);
        }
        out
    }
}

/// `cwtMEXHATreal(x, window, b)`.
fn cwt_mexhat_real(x: f64, window: f64, b: f64) -> f64 {
    let c = 0.8673250705840776;
    let window = if window == 0.0 { 1e-200 } else { window };
    let x = (x - b) / window;
    let x2 = x * x;
    c * (1.0 - x2) * (-x2 / 2.0).exp()
}

/// `MassDefect::InMassDefectRange`.
pub fn in_mass_defect_range(mass: f32, d: f32) -> bool {
    let mass_d = mass as f64;
    let d = d as f64;
    let defect = |m: f64| m - m.floor();
    // the argument expressions are double; GetMassDefect takes double
    let u = defect(0.00052738 * mass_d + 0.066015 + d);
    let l = defect(0.00042565 * mass_d + 0.00038210 - d);
    let def = defect(mass_d);
    if u > l {
        return def >= l && def <= u;
    }
    def >= l || def <= u
}

/// `Regression(pointset).GetR2()` when `Mvalue > 0`, else 0 (the only use in DIA-Umpire).
fn regression_r2_if_positive_slope(points: &XyPointCollection) -> f32 {
    let n = points.point_count();
    let (mut sig_xy, mut sig_x, mut sig_y, mut sig_x2) = (0f32, 0f32, 0f32, 0f32);
    for p in &points.data {
        sig_xy += p.x * p.y;
        sig_x += p.x;
        sig_y += p.y;
        sig_x2 += p.x * p.x;
    }
    let nf = n as f32;
    let m = ((nf * sig_xy) - (sig_x * sig_y)) / ((nf * sig_x2) - (sig_x * sig_x));
    let b = (sig_y - (m * sig_x)) / nf;
    let mean_y = sig_y / nf;
    if m.is_nan() || m <= 0.0 {
        return 0.0;
    }
    let mut sst = 0f32;
    for p in &points.data {
        sst += (p.y - mean_y) * (p.y - mean_y);
    }
    let mut ssr = 0f32;
    for p in &points.data {
        let gy = m * p.x + b;
        ssr += (p.y - gy) * (p.y - gy);
    }
    (sst - ssr) / sst
}

/// `PearsonCorr::CalcCorr(A, B, NoPointPerInterval)`.
pub fn calc_corr(a: &XyPointCollection, b: &XyPointCollection, no_point_per_interval: i32) -> f32 {
    let num = a.point_count().max(b.point_count()) / 2;
    let timeinterval = 2.0 / no_point_per_interval as f32;
    if num < 6 {
        return 0.0;
    }
    let num_u = num as usize;
    let mut array_a = vec![0f32; num_u];
    let mut array_b = vec![0f32; num_u];
    let start = a.data[0].x.max(b.data[0].x);

    let fill = |coll: &XyPointCollection, arr: &mut [f32]| {
        let mut i = 0i32;
        let mut low = start;
        let mut up = start + timeinterval;
        for pt in &coll.data {
            while pt.x > up {
                i += 1;
                low = up;
                up = low + timeinterval;
            }
            if i >= num {
                break;
            }
            if pt.x >= low && pt.x < up && pt.y > arr[i as usize] {
                arr[i as usize] = pt.y;
            }
        }
    };
    fill(a, &mut array_a);
    fill(b, &mut array_b);

    for idx in 1..num_u - 1 {
        if array_a[idx] == 0.0 {
            array_a[idx] = (array_a[idx - 1] + array_a[idx + 1]) / 2.0;
        }
        if array_b[idx] == 0.0 {
            array_b[idx] = (array_b[idx - 1] + array_b[idx + 1]) / 2.0;
        }
    }

    let mut pointset = XyPointCollection::default();
    for idx in 0..num_u {
        if array_a[idx] > 0.0 && array_b[idx] > 0.0 {
            pointset.add_point(array_a[idx], array_b[idx]);
        }
    }
    if pointset.point_count() > 5 {
        regression_r2_if_positive_slope(&pointset)
    } else {
        0.0
    }
}

/// pwiz `ChiSquareGOF`.
pub struct ChiSquareGof {
    /// Degrees of freedom of `chimodels` (1 .. maxpeak-1).
    models: Vec<f64>,
}

impl ChiSquareGof {
    pub fn new(maxpeak: i32) -> Self {
        ChiSquareGof {
            models: (1..maxpeak).map(|i| i as f64).collect(),
        }
    }

    /// `GetGoodNessOfFitProb(expected, observed)`.
    pub fn goodness_of_fit_prob(&self, expected: &[f32], observed: &[f32]) -> f32 {
        let mut gof = 0f32;
        let mut nopeaks = 0usize;
        for i in 0..observed.len().min(expected.len()) {
            if observed[i] > 0.0 {
                let error = expected[i] - observed[i];
                gof += (error * error) / (expected[i] * expected[i]);
                nopeaks += 1;
            }
        }
        if gof.is_nan() || nopeaks < 2 {
            return 0.0;
        }
        let df = self.models[nopeaks - 2];
        1.0 - chi_squared_cdf(df, gof as f64) as f32
    }
}

/// Chi-squared CDF: P(df/2, x/2), the regularised lower incomplete gamma function.
pub fn chi_squared_cdf(df: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x.is_infinite() {
        return 1.0;
    }
    gamma_p(df / 2.0, x / 2.0)
}

/// Gamma function for positive integers and half-integers (the only arguments used).
fn gamma_half_integer(a: f64) -> f64 {
    let mut g;
    let mut k;
    if (a - a.floor()) == 0.5 {
        g = std::f64::consts::PI.sqrt();
        k = 0.5;
    } else {
        g = 1.0;
        k = 1.0;
    }
    while k < a {
        g *= k;
        k += 1.0;
    }
    g
}

/// Regularised lower incomplete gamma P(a, x) for a = n/2.
fn gamma_p(a: f64, x: f64) -> f64 {
    let ln_prefix = a * x.ln() - x;
    if x < a + 1.0 {
        // series: P = x^a e^-x / Gamma(a+1) * sum_{n>=0} x^n / ((a+1)...(a+n))
        let mut term = 1.0;
        let mut sum = 1.0;
        let mut ap = a;
        for _ in 0..1000 {
            ap += 1.0;
            term *= x / ap;
            sum += term;
            if term.abs() < sum.abs() * 1e-17 {
                break;
            }
        }
        (ln_prefix.exp() / gamma_half_integer(a + 1.0)) * sum
    } else {
        // continued fraction for Q = x^a e^-x / Gamma(a) * 1/(x+1-a- 1(1-a)/(x+3-a- ...)),
        // evaluated with the modified Lentz method
        let tiny = 1e-300;
        let mut b = x + 1.0 - a;
        let mut c = 1.0 / tiny;
        let mut d = 1.0 / b;
        let mut h = d;
        for i in 1..1000 {
            let an = -(i as f64) * (i as f64 - a);
            b += 2.0;
            d = an * d + b;
            if d.abs() < tiny {
                d = tiny;
            }
            c = b + an / c;
            if c.abs() < tiny {
                c = tiny;
            }
            d = 1.0 / d;
            let delta = d * c;
            h *= delta;
            if (delta - 1.0).abs() < 1e-17 {
                break;
            }
        }
        1.0 - (ln_prefix.exp() / gamma_half_integer(a)) * h
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chi_squared_cdf_matches_closed_forms() {
        // df = 2: 1 - exp(-x/2)
        for &x in &[0.01, 0.5, 1.0, 2.0, 5.0, 20.0] {
            let want = 1.0 - (-x / 2.0f64).exp();
            assert!((chi_squared_cdf(2.0, x) - want).abs() < 1e-14, "{x}");
        }
        // df = 4: 1 - exp(-x/2)(1 + x/2)
        for &x in &[0.01, 0.5, 1.0, 3.0, 5.0, 20.0] {
            let want = 1.0 - (-x / 2.0f64).exp() * (1.0 + x / 2.0);
            assert!((chi_squared_cdf(4.0, x) - want).abs() < 1e-14, "{x}");
        }
        // df = 1 at x = 1: erf(sqrt(0.5)) = 0.682689492137085897...
        assert!((chi_squared_cdf(1.0, 1.0) - 0.682_689_492_137_085_9).abs() < 1e-14);
        // df = 3 at x = 2: 0.427593295529120...
        assert!((chi_squared_cdf(3.0, 2.0) - 0.427_593_295_529_120_2).abs() < 1e-13);
    }

    #[test]
    fn mass_defect_range() {
        assert!(in_mass_defect_range(1000.5, 0.1));
        assert!(!in_mass_defect_range(1000.9, 0.1));
    }
}
