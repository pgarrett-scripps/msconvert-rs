//! Textbook Lawson–Hanson NNLS (Lawson & Hanson, "Solving Least Squares Problems", 1974, ch. 23),
//! written independently of Eigen. Test-only: it measures how far the MPL-2.0 port in `nnls.rs`
//! is from a clean-room solver, in case that file ever has to be replaced
//! (docs/differences/filters-demux.md).

#![allow(clippy::needless_range_loop)]

use super::matrix::Mat;

/// Solves the dense symmetric system `m x = r` (Gaussian elimination with partial pivoting).
fn solve_dense(mut m: Vec<Vec<f64>>, mut r: Vec<f64>) -> Vec<f64> {
    let n = r.len();
    for col in 0..n {
        let pivot = (col..n)
            .max_by(|&a, &b| m[a][col].abs().total_cmp(&m[b][col].abs()))
            .unwrap_or(col);
        m.swap(col, pivot);
        r.swap(col, pivot);
        let d = m[col][col];
        if d == 0.0 {
            continue;
        }
        for row in col + 1..n {
            let f = m[row][col] / d;
            for k in col..n {
                m[row][k] -= f * m[col][k];
            }
            r[row] -= f * r[col];
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = r[i];
        for k in i + 1..n {
            s -= m[i][k] * x[k];
        }
        x[i] = if m[i][i] == 0.0 { 0.0 } else { s / m[i][i] };
    }
    x
}

/// Least squares on the passive columns via the normal equations.
fn passive_ls(a: &Mat, b: &[f64], passive: &[usize]) -> Vec<f64> {
    let p = passive.len();
    let mut m = vec![vec![0.0; p]; p];
    let mut r = vec![0.0; p];
    for (i, &ci) in passive.iter().enumerate() {
        for (j, &cj) in passive.iter().enumerate() {
            m[i][j] = a.col(ci).iter().zip(a.col(cj)).map(|(x, y)| x * y).sum();
        }
        r[i] = a.col(ci).iter().zip(b).map(|(x, y)| x * y).sum();
    }
    solve_dense(m, r)
}

/// Lawson–Hanson active-set NNLS.
pub(super) fn nnls(a: &Mat, b: &[f64], max_iter: usize, tol: f64) -> Vec<f64> {
    let n = a.cols;
    let mut x = vec![0.0; n];
    let mut passive: Vec<usize> = Vec::new();
    let gradient = |x: &[f64]| -> Vec<f64> {
        let residual: Vec<f64> = (0..a.rows)
            .map(|r| b[r] - (0..n).map(|c| a.get(r, c) * x[c]).sum::<f64>())
            .collect();
        (0..n)
            .map(|c| a.col(c).iter().zip(&residual).map(|(p, q)| p * q).sum())
            .collect()
    };
    for _ in 0..max_iter {
        let w = gradient(&x);
        let candidate = (0..n)
            .filter(|c| !passive.contains(c))
            .max_by(|&p, &q| w[p].total_cmp(&w[q]));
        let Some(j) = candidate.filter(|&j| w[j] > tol) else {
            break;
        };
        passive.push(j);
        loop {
            let z = passive_ls(a, b, &passive);
            if z.iter().all(|&v| v > 0.0) {
                for (k, &c) in passive.iter().enumerate() {
                    x[c] = z[k];
                }
                break;
            }
            let mut alpha = f64::INFINITY;
            for (k, &c) in passive.iter().enumerate() {
                if z[k] <= 0.0 {
                    alpha = alpha.min(x[c] / (x[c] - z[k]));
                }
            }
            for (k, &c) in passive.iter().enumerate() {
                x[c] += alpha * (z[k] - x[c]);
            }
            passive.retain(|&c| x[c] > tol);
            for c in 0..n {
                if !passive.contains(&c) {
                    x[c] = 0.0;
                }
            }
            if passive.is_empty() {
                break;
            }
        }
    }
    x
}
