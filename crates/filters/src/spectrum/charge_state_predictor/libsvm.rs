// Ported from LIBSVM 3.0 as bundled with ProteoWizard (libraries/libsvm-3.0/svm.cpp and svm.h at
// ed8dc8a; Copyright (c) 2000-2010 Chih-Chung Chang and Chih-Jen Lin; BSD-3-Clause, see NOTICE),
// and from the model deserialisation in pwiz/analysis/spectrum_processing/
// SpectrumList_ChargeStateCalculator.cpp at ed8dc8a (Apache-2.0).
//
// LIBSVM licence (BSD-3-Clause), reproduced from libraries/libsvm-3.0/COPYRIGHT:
//
// Copyright (c) 2000-2010 Chih-Chung Chang and Chih-Jen Lin
// All rights reserved.
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions
// are met:
//
// 1. Redistributions of source code must retain the above copyright
// notice, this list of conditions and the following disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright
// notice, this list of conditions and the following disclaimer in the
// documentation and/or other materials provided with the distribution.
//
// 3. Neither name of copyright holders nor the names of its contributors
// may be used to endorse or promote products derived from this software
// without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
// ``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
// LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
// A PARTICULAR PURPOSE ARE DISCLAIMED.  IN NO EVENT SHALL THE REGENTS OR
// CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
// EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
// PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
// PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
// LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
// NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
// SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

//! The prediction half of LIBSVM 3.0 (`svm_predict_probability` and what it
//! calls), plus a reader for the boost text archives pwiz stores the ETD
//! charge-state models in.

// LIBSVM's index loops are kept as written so the arithmetic order is unchanged.
#![allow(clippy::needless_range_loop)]

/// LIBSVM `svm_node`: a sparse feature (`index == -1` ends a vector).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SvmNode {
    /// 1-based feature index, or -1 for the terminator.
    pub index: i32,
    /// Feature value.
    pub value: f64,
}

const C_SVC: i32 = 0;
const NU_SVC: i32 = 1;
const LINEAR: i32 = 0;
const POLY: i32 = 1;
const RBF: i32 = 2;
const SIGMOID: i32 = 3;

/// The fields of LIBSVM `svm_model` that pwiz serialises.
#[derive(Clone, Debug, Default)]
pub struct SvmModel {
    /// `param.svm_type`.
    pub svm_type: i32,
    /// `param.kernel_type`.
    pub kernel_type: i32,
    /// `param.degree`.
    pub degree: i32,
    /// `param.gamma`.
    pub gamma: f64,
    /// `param.coef0`.
    pub coef0: f64,
    /// `nr_class`.
    pub nr_class: usize,
    /// `l`: number of support vectors.
    pub l: usize,
    /// `SV`: support vectors, each ending with an `index == -1` node.
    pub sv: Vec<Vec<SvmNode>>,
    /// `sv_coef`: `nr_class - 1` rows of `l` coefficients.
    pub sv_coef: Vec<Vec<f64>>,
    /// `rho`.
    pub rho: Vec<f64>,
    /// `probA`.
    pub prob_a: Vec<f64>,
    /// `probB`.
    pub prob_b: Vec<f64>,
    /// `label`.
    pub label: Vec<i32>,
    /// `nSV`.
    pub n_sv: Vec<usize>,
}

struct Tokens<'a> {
    it: std::str::SplitAsciiWhitespace<'a>,
}

impl Tokens<'_> {
    fn next(&mut self) -> Result<&str, String> {
        self.it
            .next()
            .ok_or_else(|| "svm model archive: unexpected end".to_string())
    }
    fn int(&mut self) -> Result<i64, String> {
        let t = self.next()?;
        t.parse::<i64>()
            .map_err(|_| format!("svm model archive: bad integer {t:?}"))
    }
    fn i32(&mut self) -> Result<i32, String> {
        let v = self.int()?;
        i32::try_from(v).map_err(|_| format!("svm model archive: integer out of range {v}"))
    }
    fn count(&mut self) -> Result<usize, String> {
        let v = self.int()?;
        usize::try_from(v).map_err(|_| format!("svm model archive: bad count {v}"))
    }
    fn f64(&mut self) -> Result<f64, String> {
        let t = self.next()?;
        t.parse::<f64>()
            .map_err(|_| format!("svm model archive: bad real {t:?}"))
    }
}

impl SvmModel {
    /// Reads a model from the boost `text_iarchive` text written by pwiz's
    /// `serialize`/`load` functions for `svm_model`: the archive header, the
    /// class information of `svm_model`, `svm_parameter` and (once, before
    /// the first node) `svm_node`, then the fields in pwiz's order.
    pub fn from_text_archive(text: &str) -> Result<SvmModel, String> {
        let mut t = Tokens {
            it: text.split_ascii_whitespace(),
        };
        let signature_len = t.count()?;
        let signature = t.next()?;
        if signature_len != signature.len() || signature != "serialization::archive" {
            return Err("svm model archive: bad signature".into());
        }
        t.int()?; // archive library version
        t.int()?; // svm_model: tracking level
        t.int()?; // svm_model: class version
        t.int()?; // svm_parameter: tracking level
        t.int()?; // svm_parameter: class version

        let mut m = SvmModel {
            svm_type: t.i32()?,
            kernel_type: t.i32()?,
            degree: t.i32()?,
            gamma: t.f64()?,
            coef0: t.f64()?,
            ..Default::default()
        };
        m.nr_class = t.count()?;
        m.l = t.count()?;
        if m.nr_class < 2 {
            return Err("svm model archive: fewer than 2 classes".into());
        }
        for i in 0..m.l {
            let mut nodes = Vec::new();
            loop {
                if i == 0 && nodes.is_empty() {
                    t.int()?; // svm_node: tracking level
                    t.int()?; // svm_node: class version
                }
                let node = SvmNode {
                    index: t.i32()?,
                    value: t.f64()?,
                };
                nodes.push(node);
                if node.index == -1 {
                    break;
                }
            }
            m.sv.push(nodes);
        }
        for _ in 0..m.nr_class - 1 {
            let mut row = Vec::with_capacity(m.l);
            for _ in 0..m.l {
                row.push(t.f64()?);
            }
            m.sv_coef.push(row);
        }
        let num_rho = m.nr_class * (m.nr_class - 1) / 2;
        for _ in 0..num_rho {
            m.rho.push(t.f64()?);
            m.prob_a.push(t.f64()?);
            m.prob_b.push(t.f64()?);
        }
        for _ in 0..m.nr_class {
            m.label.push(t.i32()?);
            m.n_sv.push(t.count()?);
        }
        t.int()?; // free_sv
        if t.it.next().is_some() {
            return Err("svm model archive: trailing data".into());
        }
        if m.n_sv.iter().sum::<usize>() != m.l {
            return Err("svm model archive: nSV does not add up to l".into());
        }
        Ok(m)
    }

    /// LIBSVM `Kernel::k_function` (PRECOMPUTED is not supported).
    fn k_function(&self, x: &[SvmNode], y: &[SvmNode]) -> f64 {
        match self.kernel_type {
            LINEAR => dot(x, y),
            POLY => powi(self.gamma * dot(x, y) + self.coef0, self.degree),
            RBF => {
                let mut sum = 0.0;
                let (mut i, mut j) = (0, 0);
                while x[i].index != -1 && y[j].index != -1 {
                    if x[i].index == y[j].index {
                        let d = x[i].value - y[j].value;
                        sum += d * d;
                        i += 1;
                        j += 1;
                    } else if x[i].index > y[j].index {
                        sum += y[j].value * y[j].value;
                        j += 1;
                    } else {
                        sum += x[i].value * x[i].value;
                        i += 1;
                    }
                }
                while x[i].index != -1 {
                    sum += x[i].value * x[i].value;
                    i += 1;
                }
                while y[j].index != -1 {
                    sum += y[j].value * y[j].value;
                    j += 1;
                }
                (-self.gamma * sum).exp()
            }
            SIGMOID => (self.gamma * dot(x, y) + self.coef0).tanh(),
            _ => 0.0,
        }
    }

    /// LIBSVM `svm_predict_values` for classification; fills `dec_values`.
    fn predict_values(&self, x: &[SvmNode], dec_values: &mut [f64]) {
        let nr_class = self.nr_class;
        let kvalue: Vec<f64> = self.sv.iter().map(|sv| self.k_function(x, sv)).collect();
        let mut start = vec![0usize; nr_class];
        for i in 1..nr_class {
            start[i] = start[i - 1] + self.n_sv[i - 1];
        }
        let mut p = 0;
        for i in 0..nr_class {
            for j in (i + 1)..nr_class {
                let mut sum = 0.0;
                let (si, sj) = (start[i], start[j]);
                let (ci, cj) = (self.n_sv[i], self.n_sv[j]);
                let coef1 = &self.sv_coef[j - 1];
                let coef2 = &self.sv_coef[i];
                for k in 0..ci {
                    sum += coef1[si + k] * kvalue[si + k];
                }
                for k in 0..cj {
                    sum += coef2[sj + k] * kvalue[sj + k];
                }
                sum -= self.rho[p];
                dec_values[p] = sum;
                p += 1;
            }
        }
    }

    /// LIBSVM `svm_predict_probability`: the per-class probabilities (in
    /// `label` order). Only probability-capable classification models are
    /// supported (the only kind pwiz embeds).
    pub fn predict_probability(&self, x: &[SvmNode]) -> Result<Vec<f64>, String> {
        if !(self.svm_type == C_SVC || self.svm_type == NU_SVC)
            || self.prob_a.is_empty()
            || self.prob_b.is_empty()
        {
            return Err("svm model has no probability information".into());
        }
        if !matches!(self.kernel_type, LINEAR | POLY | RBF | SIGMOID) {
            return Err(format!(
                "svm kernel type {} is not supported",
                self.kernel_type
            ));
        }
        if x.last().map(|n| n.index) != Some(-1) {
            return Err("svm input vector is not terminated".into());
        }
        let nr_class = self.nr_class;
        let mut dec_values = vec![0.0; nr_class * (nr_class - 1) / 2];
        self.predict_values(x, &mut dec_values);

        let min_prob = 1e-7;
        let mut pairwise_prob = vec![vec![0.0; nr_class]; nr_class];
        let mut k = 0;
        for i in 0..nr_class {
            for j in (i + 1)..nr_class {
                pairwise_prob[i][j] = min(
                    max(
                        sigmoid_predict(dec_values[k], self.prob_a[k], self.prob_b[k]),
                        min_prob,
                    ),
                    1.0 - min_prob,
                );
                pairwise_prob[j][i] = 1.0 - pairwise_prob[i][j];
                k += 1;
            }
        }
        let mut prob_estimates = vec![0.0; nr_class];
        multiclass_probability(nr_class, &pairwise_prob, &mut prob_estimates);
        Ok(prob_estimates)
    }
}

/// LIBSVM `min` template: `(x < y) ? x : y`.
fn min(x: f64, y: f64) -> f64 {
    if x < y { x } else { y }
}

/// LIBSVM `max` template: `(x > y) ? x : y`.
fn max(x: f64, y: f64) -> f64 {
    if x > y { x } else { y }
}

/// LIBSVM `powi`.
fn powi(base: f64, times: i32) -> f64 {
    let (mut tmp, mut ret) = (base, 1.0);
    let mut t = times;
    while t > 0 {
        if t % 2 == 1 {
            ret *= tmp;
        }
        tmp *= tmp;
        t /= 2;
    }
    ret
}

/// LIBSVM `Kernel::dot`.
fn dot(px: &[SvmNode], py: &[SvmNode]) -> f64 {
    let mut sum = 0.0;
    let (mut i, mut j) = (0, 0);
    while px[i].index != -1 && py[j].index != -1 {
        if px[i].index == py[j].index {
            sum += px[i].value * py[j].value;
            i += 1;
            j += 1;
        } else if px[i].index > py[j].index {
            j += 1;
        } else {
            i += 1;
        }
    }
    sum
}

/// LIBSVM `sigmoid_predict`.
fn sigmoid_predict(decision_value: f64, a: f64, b: f64) -> f64 {
    let f_apb = decision_value * a + b;
    if f_apb >= 0.0 {
        (-f_apb).exp() / (1.0 + (-f_apb).exp())
    } else {
        1.0 / (1.0 + f_apb.exp())
    }
}

/// LIBSVM `multiclass_probability` (method 2 of Wu, Lin and Weng).
fn multiclass_probability(k: usize, r: &[Vec<f64>], p: &mut [f64]) {
    let max_iter = 100usize.max(k);
    let mut q = vec![vec![0.0; k]; k];
    let mut qp = vec![0.0; k];
    let eps = 0.005 / k as f64;

    for t in 0..k {
        p[t] = 1.0 / k as f64; // valid if k = 1
        q[t][t] = 0.0;
        for j in 0..t {
            q[t][t] += r[j][t] * r[j][t];
            q[t][j] = q[j][t];
        }
        for j in (t + 1)..k {
            q[t][t] += r[j][t] * r[j][t];
            q[t][j] = -r[j][t] * r[t][j];
        }
    }
    for _ in 0..max_iter {
        // stopping condition, recalculate QP,pQP for numerical accuracy
        let mut p_qp = 0.0;
        for t in 0..k {
            qp[t] = 0.0;
            for j in 0..k {
                qp[t] += q[t][j] * p[j];
            }
            p_qp += p[t] * qp[t];
        }
        let mut max_error = 0.0;
        for &v in qp.iter() {
            let error = (v - p_qp).abs();
            if error > max_error {
                max_error = error;
            }
        }
        if max_error < eps {
            break;
        }

        for t in 0..k {
            let diff = (-qp[t] + p_qp) / q[t][t];
            p[t] += diff;
            p_qp = (p_qp + diff * (diff * q[t][t] + 2.0 * qp[t])) / (1.0 + diff) / (1.0 + diff);
            for j in 0..k {
                qp[j] = (qp[j] + diff * q[t][j]) / (1.0 + diff);
                p[j] /= 1.0 + diff;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_class_rbf_probability() {
        // a hand-made archive: 2 classes, 2 support vectors, RBF gamma 0.5
        let text = "22 serialization::archive 7 0 0 0 0 0 2 3 0.5 0 2 2 0 0 \
                    1 1 -1 0 \
                    1 -1 -1 0 \
                    1 -1 \
                    0 -2 0 \
                    1 1 -1 1 1";
        let m = SvmModel::from_text_archive(text).unwrap();
        assert_eq!(m.l, 2);
        assert_eq!(m.label, [1, -1]);
        let x = [
            SvmNode {
                index: 1,
                value: 1.0,
            },
            SvmNode {
                index: -1,
                value: 0.0,
            },
        ];
        let p = m.predict_probability(&x).unwrap();
        // dec = 1*k(x,sv0) - 1*k(x,sv1) - 0 = 1 - exp(-0.5*4)
        let dec = 1.0 - (-2.0f64).exp();
        let pair = 1.0 / (1.0 + (-2.0 * dec).exp());
        assert!((p[0] - pair).abs() < 1e-2, "{p:?} vs {pair}");
        assert!((p[0] + p[1] - 1.0).abs() < 1e-12);
        assert!(SvmModel::from_text_archive(&format!("{text} 5")).is_err());
    }
}
