// Ported from ProteoWizard pwiz/analysis/demux/CubicHermiteSpline.hpp/.cpp and IInterpolation.hpp at ed8dc8a
// (Apache-2.0), which wrap pwiz libraries/CSpline/CSpline.cpp at ed8dc8a:
//
//   Copyright (c) 2014 by James Bremner
//   All rights reserved.
//
//   Use license: Modified from standard BSD license.
//
//   Redistribution and use in source and binary forms are permitted provided that the above copyright
//   notice and this paragraph are duplicated in all such forms and that any documentation, advertising
//   materials, Web server pages, and other materials related to such distribution and use acknowledge
//   that the software was developed by James Bremner. The name "James Bremner" may not be used to
//   endorse or promote products derived from this software without specific prior written permission.
//
//   THIS SOFTWARE IS PROVIDED ``AS IS'' AND WITHOUT ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING,
//   WITHOUT LIMITATION, THE IMPLIED WARRANTIES OF MERCHANTIBILITY AND FITNESS FOR A PARTICULAR PURPOSE.
//
//   The code in the constructor, which calculates the coefficients of the spline curve, is by
//   stackoverflow user cpp http://stackoverflow.com/users/2606524/cpp as provided in the stackoverflow
//   answer http://stackoverflow.com/a/19216702/16582 and was released under the cc-wiki licence with
//   attirbution ( this paragraph ) required.
//
// The coefficient computation is the natural cubic spline algorithm of Burden & Faires (Numerical
// Analysis, Algorithm 3.4), kept in CSpline's operation order. See NOTICE.

//! Natural cubic spline interpolation. pwiz: `CubicHermiteSpline` (despite its name, a natural cubic
//! spline through CSpline's `cSpline`).

use msc_model::{Error, Result};

/// One cubic segment: `a + b dx + c dx² + d dx³` from `x`.
#[derive(Clone, Copy, Debug)]
struct SplineSet {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    x: f64,
}

/// pwiz `CubicHermiteSpline` over `cSpline`.
#[derive(Clone, Debug)]
pub(super) struct CubicHermiteSpline {
    sets: Vec<SplineSet>,
}

/// pwiz `cSpline::IsInputSane`: non-empty, equal lengths, ascending, no two x closer than 1e-5.
fn is_input_sane(x: &[f64], y: &[f64]) -> bool {
    if x.is_empty() || y.is_empty() {
        return false;
    }
    if x.len() != y.len() {
        return false;
    }
    // std::is_sorted: no element is less than its predecessor (NaN compares false)
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    let sorted = x.windows(2).all(|w| !(w[1] < w[0]));
    if !sorted {
        return false;
    }
    !x.windows(2).any(|w| (w[1] - w[0]).abs() < 1.0e-5)
}

impl CubicHermiteSpline {
    /// pwiz `CubicHermiteSpline(points, values)`: errors with pwiz's message on unusable input.
    pub fn new(x: &[f64], y: &[f64]) -> Result<Self> {
        if !is_input_sane(x, y) {
            return Err(Error::runtime(
                "[CubicHermiteSpline] unusable values were provided to the spline function.",
            ));
        }
        let n = x.len() - 1;
        let a: Vec<f64> = y.to_vec();
        let mut b = vec![0.0; n];
        let mut d = vec![0.0; n];
        let h: Vec<f64> = (0..n).map(|i| x[i + 1] - x[i]).collect();
        let alpha: Vec<f64> = (1..n)
            .map(|i| 3.0 * (a[i + 1] - a[i]) / h[i] - 3.0 * (a[i] - a[i - 1]) / h[i - 1])
            .collect();
        let mut c = vec![0.0; n + 1];
        let mut l = vec![0.0; n + 1];
        let mut mu = vec![0.0; n + 1];
        let mut z = vec![0.0; n + 1];
        l[0] = 1.0;
        mu[0] = 0.0;
        z[0] = 0.0;
        for i in 1..n {
            l[i] = 2.0 * (x[i + 1] - x[i - 1]) - h[i - 1] * mu[i - 1];
            mu[i] = h[i] / l[i];
            z[i] = (alpha[i - 1] - h[i - 1] * z[i - 1]) / l[i];
        }
        l[n] = 1.0;
        z[n] = 0.0;
        c[n] = 0.0;
        for j in (0..n).rev() {
            c[j] = z[j] - mu[j] * c[j + 1];
            b[j] = (a[j + 1] - a[j]) / h[j] - h[j] * (c[j + 1] + 2.0 * c[j]) / 3.0;
            d[j] = (c[j + 1] - c[j]) / 3.0 / h[j];
        }
        let sets = (0..n)
            .map(|i| SplineSet {
                a: a[i],
                b: b[i],
                c: c[i],
                d: d[i],
                x: x[i],
            })
            .collect();
        Ok(CubicHermiteSpline { sets })
    }

    /// pwiz `Interpolate(x)` (`cSpline::getY`): the segment starting at the last knot `<= x`
    /// (the first segment below the first knot, the last one beyond the last).
    pub fn interpolate(&self, x: f64) -> f64 {
        let size = self.sets.len() as isize;
        let mut j: isize = 0;
        while j < size {
            if self.sets[j as usize].x > x {
                if j == 0 {
                    j += 1;
                }
                break;
            }
            j += 1;
        }
        j -= 1;
        // a single knot leaves no segment: pwiz reads mySplineSet_[-1]; report NaN instead
        let Some(s) = usize::try_from(j).ok().and_then(|j| self.sets.get(j)) else {
            return f64::NAN;
        };
        let dx = x - s.x;
        s.a + s.b * dx + s.c * dx * dx + s.d * dx * dx * dx
    }

    /// pwiz `IsDifferentiable()`.
    #[cfg(test)]
    pub fn is_differentiable(&self) -> bool {
        false
    }

    /// pwiz `IsIntegrable()`.
    #[cfg(test)]
    pub fn is_integrable(&self) -> bool {
        false
    }

    /// pwiz `Differentiate(x)`.
    #[cfg(test)]
    pub fn differentiate(&self, _x: f64) -> Result<f64> {
        Err(Error::runtime(
            "[CubicHermiteSpline] attempted to differentiate a non-differentiable implementation of IInterpolation.",
        ))
    }

    /// pwiz `Integrate(a, b)`.
    #[cfg(test)]
    pub fn integrate(&self, _a: f64, _b: f64) -> Result<f64> {
        Err(Error::runtime(
            "[CubicHermiteSpline] attempted to integrate a non-integrable implementation of IInterpolation.",
        ))
    }
}
