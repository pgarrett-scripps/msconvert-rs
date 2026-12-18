// SPDX-License-Identifier: MPL-2.0
//
// Non-Negative Least Squares Algorithm for Eigen.
// Copyright (C) 2013 Hannes Matuschek, hmatuschek at uni-potsdam.de
//
// This Source Code Form is subject to the terms of the Mozilla Public License, v. 2.0. If a copy of
// the MPL was not distributed with this file, You can obtain one at http://mozilla.org/MPL/2.0/.
//
// Ported from Eigen unsupported/Eigen/NNLS via pwiz libraries/Eigen/nnls.h at ed8dc8a (MPL-2.0).
// The Eigen 3.4.0 kernels it calls (makeHouseholder, applyHouseholderOnTheLeft,
// HouseholderSequence::applyThisOnTheLeft, triangular_solve_vector, redux, general_matrix_vector_product,
// gebp_kernel and the lazy coefficient product, all MPL-2.0, pwiz libraries/Eigen/src at ed8dc8a) are
// reproduced in the floating-point operation order of an SSE2 (Packet2d, no FMA) x64 build, which is how
// the oracle msconvert evaluates them. All MPL-derived code of the demultiplex filter lives in this one
// file; see docs/differences/filters-demux.md.

//! Lawson–Hanson NNLS with incremental Householder QR (Eigen `NNLS<MatrixXd>`).
//!
//! API: [`NnlsSolver::new`] (pwiz `NNLS(A, max_iter, eps)`), [`NnlsSolver::solve`] and
//! [`NnlsSolver::x`]. Solves `min ||Ax - b||² s.t. x >= 0` one right-hand side at a time.

use super::matrix::Mat;

/// Doubles per SSE2 packet (`Packet2d`).
const PACKET: usize = 2;

/// Eigen `redux_impl<scalar_sum_op, ..., LinearVectorizedTraversal, NoUnrolling>` for an expression
/// without direct access (alignedStart = 0): two packet accumulators, then `predux`, then the scalar
/// tail. `sum()` of an empty expression is 0.
fn redux_sum(n: usize, f: impl Fn(usize) -> f64) -> f64 {
    if n == 0 {
        return 0.0;
    }
    let aligned_size2 = (n / (2 * PACKET)) * (2 * PACKET);
    let aligned_size = (n / PACKET) * PACKET;
    if aligned_size == 0 {
        let mut res = f(0);
        for i in 1..n {
            res += f(i);
        }
        return res;
    }
    let mut p0 = [f(0), f(1)];
    if aligned_size > PACKET {
        let mut p1 = [f(2), f(3)];
        let mut index = 2 * PACKET;
        while index < aligned_size2 {
            p0 = [p0[0] + f(index), p0[1] + f(index + 1)];
            p1 = [p1[0] + f(index + 2), p1[1] + f(index + 3)];
            index += 2 * PACKET;
        }
        p0 = [p0[0] + p1[0], p0[1] + p1[1]];
        if aligned_size > aligned_size2 {
            p0 = [p0[0] + f(aligned_size2), p0[1] + f(aligned_size2 + 1)];
        }
    }
    let mut res = p0[0] + p0[1];
    for i in aligned_size..n {
        res += f(i);
    }
    res
}

/// `a.cwiseProduct(b).sum()` (Eigen inner product).
fn dot(a: &[f64], b: &[f64]) -> f64 {
    redux_sum(a.len(), |i| a[i] * b[i])
}

/// `v.squaredNorm()`.
fn squared_norm(v: &[f64]) -> f64 {
    redux_sum(v.len(), |i| v[i] * v[i])
}

/// `general_matrix_vector_product<..., ColMajor, ...>::run`: `res += alpha * lhs * rhs` with the
/// column blocking of Eigen 3.4 (each output accumulates its block's products from zero, in column
/// order, then `res = c * alpha + res`). `lhs(i, j)` reads the (rows x cols) operand; `lhs_stride`
/// is its leading dimension (for the blocking heuristic).
fn gemv_col_major(
    rows: usize,
    cols: usize,
    lhs_stride: usize,
    lhs: impl Fn(usize, usize) -> f64,
    rhs: &[f64],
    res: &mut [f64],
    alpha: f64,
) {
    let block_cols = if cols < 128 {
        cols
    } else if lhs_stride * 8 < 32000 {
        16
    } else {
        4
    };
    if block_cols == 0 {
        return;
    }
    let mut j2 = 0;
    while j2 < cols {
        let jend = (j2 + block_cols).min(cols);
        for (i, r) in res.iter_mut().enumerate().take(rows) {
            let mut c = 0.0;
            for (j, &x) in rhs.iter().enumerate().take(jend).skip(j2) {
                c += lhs(i, j) * x;
            }
            *r += alpha * c;
        }
        j2 += block_cols;
    }
}

/// Copy of the system matrix plus the solver state of Eigen's `NNLS` class.
pub(super) struct NnlsSolver {
    /// pwiz `_max_iter`.
    max_iter: i32,
    /// pwiz `_num_ls`.
    num_ls: i32,
    /// pwiz `_Np`.
    np: usize,
    /// pwiz `_epsilon`.
    epsilon: f64,
    /// pwiz `_A`.
    a: Mat,
    /// pwiz `_AtA`.
    ata: Mat,
    /// pwiz `_x`.
    x: Vec<f64>,
    /// pwiz `_w`.
    w: Vec<f64>,
    /// pwiz `_y`.
    y: Vec<f64>,
    /// pwiz `_Atb`.
    atb: Vec<f64>,
    /// pwiz `_P.indices()`.
    p: Vec<usize>,
    /// pwiz `_QR` (rows x cols, column-major).
    qr: Mat,
    /// pwiz `_qrCoeffs`.
    qr_coeffs: Vec<f64>,
}

impl NnlsSolver {
    /// pwiz `NNLS(const MatrixType &A, int max_iter, Scalar eps)`: copies `A` and precomputes `AᵀA`.
    pub(super) fn new(a: &Mat, max_iter: i32, eps: f64) -> Self {
        let n = a.cols;
        NnlsSolver {
            max_iter,
            num_ls: 0,
            np: 0,
            epsilon: eps,
            ata: ata_product(a),
            x: vec![0.0; n],
            w: vec![0.0; n],
            y: vec![0.0; n],
            atb: vec![0.0; n],
            p: (0..n).collect(),
            qr: Mat::zeros(a.rows, n),
            qr_coeffs: vec![0.0; n],
            a: a.clone(),
        }
    }

    /// The last solution (pwiz `x()`); left as is when `solve` gave up.
    pub(super) fn x(&self) -> &[f64] {
        &self.x
    }

    /// pwiz `NNLS::solve(b, MAX_DESCENT)`. False when the iteration limit is reached or the passive
    /// least-squares solution is NaN. Errors if the passive set outgrows the number of rows (Eigen's
    /// QR update asserts `k < rows` in debug builds and is undefined otherwise).
    pub(super) fn solve(&mut self, b: &[f64]) -> Result<bool, String> {
        let n = self.a.cols;
        self.num_ls = 0;
        self.x.iter_mut().for_each(|v| *v = 0.0);
        for (i, p) in self.p.iter_mut().enumerate() {
            *p = i;
        }
        self.np = 0;
        // _Atb = _A.transpose() * b (row-major GEMV)
        self.atb = at_b(&self.a, b);

        loop {
            self.update_gradient();
            if n == self.np || (self.max_z() - self.epsilon) < 0.0 {
                return Ok(true);
            }
            let idx = self.argmax_z();
            self.add_to_p(idx)?;

            loop {
                if 0 < self.max_iter && self.num_ls >= self.max_iter {
                    return Ok(false);
                }
                self.solve_ls_p(b);

                let mut feasable = true;
                let mut alpha = f64::MAX;
                // Eigen leaves remIdx uninitialised; it is always set when a value is infeasible
                let mut rem_idx = 0usize;
                for i in 0..self.np {
                    let idx = self.p[i];
                    let yi = self.y[idx];
                    if yi.is_nan() {
                        return Ok(false);
                    }
                    if yi <= 0.0 {
                        let xi = self.x[idx];
                        let t = if yi - xi == 0.0 {
                            f64::MAX
                        } else {
                            -xi / (yi - xi)
                        };
                        if alpha >= t {
                            alpha = t;
                            rem_idx = i;
                        }
                        feasable = false;
                    }
                }
                if feasable {
                    self.x.copy_from_slice(&self.y);
                    break;
                }
                for i in 0..self.np {
                    let idx = self.p[i];
                    self.x[idx] += alpha * (self.y[idx] - self.x[idx]);
                }
                self.rem_from_p(rem_idx)?;
            }
        }
    }

    /// `_w = _Atb - *_AtA * _x` (Eigen evaluates `dst = a; dst -= A*x` with a column-major GEMV).
    fn update_gradient(&mut self) {
        let n = self.a.cols;
        let mut w = self.atb.clone();
        let ata = &self.ata;
        gemv_col_major(n, n, n, |i, j| ata.get(i, j), &self.x, &mut w, -1.0);
        self.w = w;
    }

    /// pwiz `_max_Z`.
    fn max_z(&self) -> f64 {
        let n = self.a.cols;
        let mut m = self.w[self.p[self.np]];
        for i in (self.np + 1)..n {
            let v = self.w[self.p[i]];
            if m < v {
                m = v;
            }
        }
        m
    }

    /// pwiz `_argmax_Z`.
    fn argmax_z(&self) -> usize {
        let n = self.a.cols;
        let mut m_idx = self.np;
        let mut m = self.w[self.p[m_idx]];
        for i in (self.np + 1)..n {
            let v = self.w[self.p[i]];
            if m < v {
                m = v;
                m_idx = i;
            }
        }
        m_idx
    }

    /// pwiz `_addToP`.
    fn add_to_p(&mut self, idx: usize) -> Result<(), String> {
        self.p.swap(idx, self.np);
        self.np += 1;
        let col = self.p[self.np - 1];
        self.qr_update(col, self.np - 1)
    }

    /// pwiz `_remFromP`.
    fn rem_from_p(&mut self, idx: usize) -> Result<(), String> {
        self.p.swap(idx, self.np - 1);
        self.np -= 1;
        for i in idx..self.np {
            let col = self.p[i];
            self.qr_update(col, i)?;
        }
        Ok(())
    }

    /// `internal::nnls_householder_qr_inplace_update(_QR, _qrCoeffs, _A.col(col), k)`.
    fn qr_update(&mut self, col: usize, k: usize) -> Result<(), String> {
        let rows = self.qr.rows;
        if k >= rows {
            return Err(format!(
                "NNLS: passive set size {} exceeds the {} rows of the design matrix",
                k + 1,
                rows
            ));
        }
        let new_column = self.a.col(col).to_vec();
        self.qr.col_mut(k).copy_from_slice(&new_column);
        for i in 0..k {
            let remaining = rows - i;
            let tau = self.qr_coeffs[i];
            let essential: Vec<f64> = self.qr.col(i)[i + 1..].to_vec();
            let target = &mut self.qr.col_mut(k)[i..];
            debug_assert_eq!(target.len(), remaining);
            apply_householder_on_the_left(target, &essential, tau);
        }
        let (tau, beta) = make_householder_in_place(&mut self.qr.col_mut(k)[k..]);
        self.qr_coeffs[k] = tau;
        *self.qr.get_mut(k, k) = beta;
        Ok(())
    }

    /// pwiz `_solveLS_P`: `tmp = b`, apply Qᵀ (reflectors 0..Np in order), back-substitute with R,
    /// then `_y = P * [tmp.head(Np); 0]`.
    fn solve_ls_p(&mut self, b: &[f64]) {
        let rows = self.qr.rows;
        let rank = self.np;
        let mut tmp = b.to_vec();
        // householderSequence(QR.leftCols(rank), coeffs.head(rank)).transpose(): m_reverse, so
        // reflector k acts on tmp.bottomRows(rows - k)
        for k in 0..rank {
            let essential = &self.qr.col(k)[k + 1..];
            let tau = self.qr_coeffs[k];
            apply_householder_on_the_left(&mut tmp[k..rows], essential, tau);
        }
        triangular_solve_upper(&self.qr, rank, &mut tmp[..rank]);
        let mut y_perm = vec![0.0; self.a.cols];
        y_perm[..rank].copy_from_slice(&tmp[..rank]);
        for (i, &v) in y_perm.iter().enumerate() {
            self.y[self.p[i]] = v;
        }
        self.num_ls += 1;
    }
}

/// `MatrixBase::makeHouseholderInPlace(tau, beta)` on `v`: writes the essential part into `v[1..]`
/// and returns `(tau, beta)`.
fn make_householder_in_place(v: &mut [f64]) -> (f64, f64) {
    let tail_sq_norm = if v.len() == 1 {
        0.0
    } else {
        squared_norm(&v[1..])
    };
    let c0 = v[0];
    let tol = f64::MIN_POSITIVE;
    if tail_sq_norm <= tol {
        // abs2(imag(c0)) is 0 for real scalars
        v[1..].iter_mut().for_each(|e| *e = 0.0);
        (0.0, c0)
    } else {
        let mut beta = (c0 * c0 + tail_sq_norm).sqrt();
        if c0 >= 0.0 {
            beta = -beta;
        }
        let denom = c0 - beta;
        v[1..].iter_mut().for_each(|e| *e /= denom);
        let tau = (beta - c0) / beta;
        (tau, beta)
    }
}

/// `MatrixBase::applyHouseholderOnTheLeft(essential, tau, workspace)` on a column vector `v`
/// (`essential.len() == v.len() - 1`).
fn apply_householder_on_the_left(v: &mut [f64], essential: &[f64], tau: f64) {
    if v.len() == 1 {
        return;
    }
    if tau != 0.0 {
        let mut tmp = dot(essential, &v[1..]);
        tmp += v[0];
        v[0] -= tau * tmp;
        for (b, &e) in v[1..].iter_mut().zip(essential) {
            *b -= (tau * e) * tmp;
        }
    }
}

/// `triangular_solve_vector<..., OnTheLeft, Upper, ColMajor>` with `R = qr.topLeftCorner(size, size)`.
fn triangular_solve_upper(qr: &Mat, size: usize, rhs: &mut [f64]) {
    const PANEL_WIDTH: usize = 8;
    let mut pi = size;
    while pi > 0 {
        let actual_panel_width = pi.min(PANEL_WIDTH);
        let start_block = pi - actual_panel_width;
        for k in 0..actual_panel_width {
            let i = pi - k - 1;
            if rhs[i] != 0.0 {
                rhs[i] /= qr.get(i, i);
                let r = actual_panel_width - k - 1;
                let s = i - r;
                let ri = rhs[i];
                for (t, v) in rhs.iter_mut().enumerate().skip(s).take(r) {
                    *v -= ri * qr.get(t, i);
                }
            }
        }
        let r = start_block;
        if r > 0 {
            let (head, panel) = rhs.split_at_mut(start_block);
            let panel = &panel[..actual_panel_width];
            gemv_col_major(
                r,
                actual_panel_width,
                qr.rows,
                |row, c| qr.get(row, start_block + c),
                panel,
                head,
                -1.0,
            );
        }
        pi -= actual_panel_width;
    }
}

/// `_A.transpose() * b`: Eigen's row-major GEMV (each output is a packet dot product: even and odd
/// terms in two lanes, `predux`, then the odd tail), written into a zeroed destination.
fn at_b(a: &Mat, b: &[f64]) -> Vec<f64> {
    let m = a.rows;
    (0..a.cols)
        .map(|i| {
            let col = a.col(i);
            let mut l0 = 0.0;
            let mut l1 = 0.0;
            let mut j = 0;
            while j + PACKET <= m {
                l0 += col[j] * b[j];
                l1 += col[j + 1] * b[j + 1];
                j += PACKET;
            }
            let mut cc = l0 + l1;
            while j < m {
                cc += col[j] * b[j];
                j += 1;
            }
            0.0 + 1.0 * cc
        })
        .collect()
}

/// `A.transpose() * A` as Eigen 3.4 evaluates it for doubles on SSE2: a lazy coefficient product
/// (vectorised dot products) when `rows + 2 * cols < 20`, otherwise GEMM, whose gebp kernel
/// (mr = 4, nr = 4, pk = 8) accumulates sequentially except in the one-packet row path, where
/// even and odd depth steps of the peeled loop go to separate accumulators.
fn ata_product(a: &Mat) -> Mat {
    let m = a.rows;
    let n = a.cols;
    let mut out = Mat::zeros(n, n);
    if m + n + n < 20 && m > 0 {
        for j in 0..n {
            for i in 0..n {
                *out.get_mut(i, j) = dot(a.col(i), a.col(j));
            }
        }
        return out;
    }
    let peeled_mc2 = (n / 4) * 4;
    let peeled_mc1 = peeled_mc2 + ((n - peeled_mc2) / PACKET) * PACKET;
    let packet_cols4 = (n / 4) * 4;
    let peeled_kc = m & !7usize;
    for j in 0..n {
        let bj = a.col(j);
        for i in 0..n {
            let ai = a.col(i);
            let c = if (peeled_mc2..peeled_mc1).contains(&i) && j < packet_cols4 {
                let mut c = 0.0;
                let mut d = 0.0;
                let mut k = 0;
                while k < peeled_kc {
                    c += ai[k] * bj[k];
                    d += ai[k + 1] * bj[k + 1];
                    c += ai[k + 2] * bj[k + 2];
                    d += ai[k + 3] * bj[k + 3];
                    c += ai[k + 4] * bj[k + 4];
                    d += ai[k + 5] * bj[k + 5];
                    c += ai[k + 6] * bj[k + 6];
                    d += ai[k + 7] * bj[k + 7];
                    k += 8;
                }
                c += d;
                for k in peeled_kc..m {
                    c += ai[k] * bj[k];
                }
                c
            } else {
                let mut c = 0.0;
                for k in 0..m {
                    c += ai[k] * bj[k];
                }
                c
            };
            // traits.acc(C, alpha, R): R = C * 1 + 0
            *out.get_mut(i, j) = c * 1.0 + 0.0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redux_orders_lanes_like_eigen() {
        // 7 terms: lanes {0,2,4}+{1,3,5} via two packets, predux, then tail 6
        let v: Vec<f64> = vec![1e16, 1.0, -1e16, 1.0, 1.0, 1.0, 1.0];
        let s = redux_sum(v.len(), |i| v[i]);
        // p0 = (0,1) + (2,3) = [0, 2]; p0 += (4,5) = [1, 3]; predux 4; tail + 1
        let expected = 5.0;
        // a sequential sum loses the 1 next to 1e16
        assert_eq!(v.iter().sum::<f64>(), 4.0);
        assert_eq!(s, expected);
        assert_eq!(redux_sum(0, |_| 1.0), 0.0);
        assert_eq!(redux_sum(1, |_| 3.0), 3.0);
    }

    #[test]
    fn solves_square_system() {
        // DemuxSolverTest: overlap mask, two expected solutions
        for expected in [
            [0.0, 0.0, 0.0, 11.0, 13.0, 0.0, 0.0],
            [5.0, 3.0, 2.0, 11.0, 13.0, 9.0, 3.0],
        ] {
            let mut a = Mat::zeros(7, 7);
            for i in 0..7 {
                for j in 0..7 {
                    if j == i || j == i + 1 {
                        *a.get_mut(i, j) = 1.0;
                    }
                }
            }
            let b: Vec<f64> = (0..7)
                .map(|i| expected[i] + if i + 1 < 7 { expected[i + 1] } else { 0.0 })
                .collect();
            let mut s = NnlsSolver::new(&a, 50, 1e-10);
            s.solve(&b).unwrap();
            for (x, e) in s.x().iter().zip(expected) {
                assert!((x - e).abs() < 1e-4, "{x} vs {e}");
            }
        }
    }
}
