// Ported from ProteoWizard pwiz/analysis/common/LocalMaximumPeakDetector.hpp/.cpp at ed8dc8a
// (Apache-2.0). See NOTICE.

//! Local maximum peak picker: a sample is a peak when no sample within
//! `(window - 1) / 2` positions on either side is higher, after zero samples
//! are filled in around the data.

use super::PeakDetector;
use super::zero_sample_filler;

/// pwiz `LocalMaximumPeakDetector`.
#[derive(Clone, Debug)]
pub struct LocalMaximumPeakDetector {
    window: usize,
}

impl LocalMaximumPeakDetector {
    /// pwiz `LocalMaximumPeakDetector(windowSize)`.
    pub fn new(window_size: usize) -> Self {
        LocalMaximumPeakDetector {
            window: window_size,
        }
    }
}

impl PeakDetector for LocalMaximumPeakDetector {
    fn detect(
        &self,
        x: &[f64],
        y: &[f64],
        x_peak_values: &mut Vec<f64>,
        y_peak_values: &mut Vec<f64>,
    ) -> Result<(), String> {
        if x.len() != y.len() {
            return Err(
                "[LocalMaximumPeakDetector::detect()] x and y arrays must be the same size".into(),
            );
        }
        if x.is_empty() {
            return Ok(());
        }

        // the size of the window in either direction
        let flank = self.window.wrapping_sub(1) / 2;

        // fill in missing samples based on window size
        // note: we don't need all the missing samples because a window full of zeros
        //       will always smooth to a 0, regardless of the X values involved
        let mut x_copy = Vec::new();
        let mut y_copy = Vec::new();
        zero_sample_filler::fill(x, y, &mut x_copy, &mut y_copy, flank + 1)?;

        let end = y_copy.len().saturating_sub(flank);
        for i in flank..end {
            let is_peak =
                (1..=flank).all(|j| !(y_copy[i] < y_copy[i - j] || y_copy[i] < y_copy[i + j]));
            if is_peak {
                x_peak_values.push(x_copy[i]);
                y_peak_values.push(y_copy[i]);
            }
        }
        Ok(())
    }

    fn name(&self) -> &'static str {
        "local maximum peak picker"
    }
}
