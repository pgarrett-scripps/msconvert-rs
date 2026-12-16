// Ported from ProteoWizard pwiz/analysis/demux/DemuxTypes.hpp at ed8dc8a (Apache-2.0). See NOTICE.

//! Dense column-major matrix of doubles. pwiz: `DemuxTypes::MatrixType`
//! (`Eigen::Matrix<double, Dynamic, Dynamic>`), storage only.

/// Column-major `rows x cols` matrix.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mat {
    /// Number of rows.
    pub rows: usize,
    /// Number of columns.
    pub cols: usize,
    /// Column-major data (`data[r + c * rows]`).
    pub data: Vec<f64>,
}

impl Mat {
    /// Zero-filled matrix (Eigen leaves new matrices uninitialised; pwiz writes every element it reads).
    pub fn zeros(rows: usize, cols: usize) -> Self {
        Mat {
            rows,
            cols,
            data: vec![0.0; rows * cols],
        }
    }

    /// Element `(r, c)`.
    pub fn get(&self, r: usize, c: usize) -> f64 {
        self.data[r + c * self.rows]
    }

    /// Mutable element `(r, c)`.
    pub fn get_mut(&mut self, r: usize, c: usize) -> &mut f64 {
        &mut self.data[r + c * self.rows]
    }

    /// Column `c`.
    pub fn col(&self, c: usize) -> &[f64] {
        &self.data[c * self.rows..(c + 1) * self.rows]
    }

    /// Mutable column `c`.
    pub fn col_mut(&mut self, c: usize) -> &mut [f64] {
        &mut self.data[c * self.rows..(c + 1) * self.rows]
    }

    /// Copy of row `r`.
    pub fn row(&self, r: usize) -> Vec<f64> {
        (0..self.cols).map(|c| self.get(r, c)).collect()
    }

    /// `m.row(r).setZero()`.
    pub fn zero_row(&mut self, r: usize) {
        for c in 0..self.cols {
            *self.get_mut(r, c) = 0.0;
        }
    }

    /// `m.row(r) *= w`.
    pub fn scale_row(&mut self, r: usize, w: f64) {
        for c in 0..self.cols {
            *self.get_mut(r, c) *= w;
        }
    }
}
