// Ported from ProteoWizard pwiz/analysis/common/CwtPeakDetector.hpp/.cpp and
// pwiz/utility/misc/sort_together.hpp at ed8dc8a (Apache-2.0). See NOTICE.

//! CantWaiT: continuous wavelet transform (Ricker wavelet) peak picker.
//!
//! The arithmetic follows pwiz operation by operation (same order of
//! summation, same constants, `std::sort` replaced by [`msvc_sort`]) so that
//! picked m/z and intensity values are the profile samples pwiz picks.

use super::PeakDetector;
use crate::msvc_sort::msvc_sort;

/// pwiz `ridgeLine`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct RidgeLine {
    col: i32,
    row: i32,
}

/// pwiz `CwtPeakDetector`.
#[derive(Clone, Debug)]
pub struct CwtPeakDetector {
    min_snr: f64,
    fixed_peaks_keep: i32,
    mz_tol: f64,
    centroid: bool,
    n_scales: i32,
    /// how to scale the wavelet widths, unchanged once it's initialized
    scalings: Vec<f64>,
}

impl CwtPeakDetector {
    /// pwiz `CwtPeakDetector(minSnr, fixedPeaksKeep, mzTol, centroid)`.
    pub fn new(min_snr: f64, fixed_peaks_keep: i32, mz_tol: f64, centroid: bool) -> Self {
        let n_scales = 10;
        // The scaling values relate to the wavelet scales to sample (see pwiz comments).
        let initial_width_scaling = 1.0;
        let final_width_scaling = 7.0;
        let increment_scaling =
            (final_width_scaling - initial_width_scaling) / f64::from(n_scales - 1);
        let scalings = (0..n_scales)
            .map(|i| initial_width_scaling + f64::from(i) * increment_scaling)
            .collect();
        CwtPeakDetector {
            min_snr,
            fixed_peaks_keep,
            mz_tol,
            centroid,
            n_scales,
            scalings,
        }
    }

    /// pwiz `getScales`: the sampling width around each point and the number
    /// of points each wavelet scale reaches on either side.
    #[allow(clippy::needless_range_loop)]
    fn get_scales(
        &self,
        mz_data: &[f64],
        intensity_data: &[f64],
        n_points: &mut [Vec<Vec<i32>>; 2],
        widths: &mut [f64],
    ) -> Result<(), String> {
        let mz_length = mz_data.len();
        let mut x_spacing = vec![0.0f64; mz_length];
        let mut last_x_spacing = 0.0;

        // get the sampling rate as a function of m/z
        // this assumes that zero-intensity points flank the "islands" of data
        for i in 1..mz_length - 1 {
            if intensity_data[i] != 0.0 || intensity_data[i - 1] != 0.0 {
                x_spacing[i] = mz_data[i] - mz_data[i - 1];
                if x_spacing[i] <= 0.0 {
                    return Err("[CwtPeakDetector::getScales] m/z profile data are unsorted or contain duplicates".into());
                }
                if x_spacing[i] > 10.0 {
                    return Err("[CwtPeakDetector::getScales] m/z profile data seems to lack flanking zeros between peak profiles".into());
                }
                last_x_spacing = x_spacing[i];
            } else {
                x_spacing[i] = last_x_spacing;
            }
        }

        x_spacing[0] = x_spacing[1];
        x_spacing[mz_length - 1] = x_spacing[mz_length - 2];

        // small average around each point
        let mut window_size: i32 = 10;
        let len = mz_length as i32;
        if window_size > len {
            window_size = len / 2;
        }
        let hf_window = window_size / 2;

        for i in 1..len - 1 {
            let iu = i as usize;
            let mut scales_to_include = self.n_scales;
            if intensity_data[iu] < 0.75 * intensity_data[iu - 1]
                || intensity_data[iu] < 0.75 * intensity_data[iu + 1]
            {
                scales_to_include = 1;
            }

            let window_low = (i - hf_window).max(0); // inclusive
            let window_high = (i + hf_window).min(len - 1); // not inclusive
            let n_tot = window_high - window_low;

            // get average (std::accumulate: left to right from 0.0)
            let mut sum = 0.0;
            for v in &x_spacing[window_low as usize..window_high.max(window_low) as usize] {
                sum += *v;
            }
            widths[iu] = sum / f64::from(n_tot);

            // figure out the number of wavelet points you'll need to sample for each m/z point
            for j in 0..scales_to_include as usize {
                // the max possible m/z away from the current point where a wavelet may still contribute
                let max_mz_window = widths[iu] * self.scalings[j] * 3.0;

                let mut n_points_left = 0;
                let mut counter = i;
                loop {
                    counter -= 1;
                    if counter < 0 {
                        break;
                    }
                    if mz_data[iu] - mz_data[counter as usize] > max_mz_window {
                        break;
                    }
                    n_points_left += 1;
                }

                let mut n_points_right = 0;
                counter = i;
                loop {
                    counter += 1;
                    if counter >= len {
                        break;
                    }
                    if mz_data[counter as usize] - mz_data[iu] > max_mz_window {
                        break;
                    }
                    n_points_right += 1;
                }

                n_points[0][j][iu] = n_points_left;
                n_points[1][j][iu] = n_points_right;
            }
        }
        Ok(())
    }

    /// pwiz `calcCorrelation`: correlation of the Ricker wavelet with the data
    /// at every sample and every midpoint between samples.
    fn calc_correlation(
        &self,
        mz: &[f64],
        intensity: &[f64],
        wavelet_points: &[Vec<Vec<i32>>; 2],
        widths: &[f64],
        matrix: &mut [Vec<f64>],
    ) -> Result<(), String> {
        let mz_length = mz.len();

        // pwiz pads the arrays by 500 zeros on each side; only the data part is
        // ever read, so the padding survives only as ricker2d's buffer limit
        let padding_points = 500usize;
        let mut wavelet_data = vec![0.0f64; padding_points];

        // calculate correlation between wavelet and spectrum data, populate correlation matrix
        for i in 0..self.n_scales as usize {
            let current_scaling = self.scalings[i];
            let mut matrix_index = 2usize; // depends on the starting index in the loop below

            for j in 1..mz_length - 1 {
                // exclude points that are unlikely to have high correlation
                // (first row always: it is the noise estimate)
                if i > 0
                    && (intensity[j] < 0.75 * intensity[j - 1]
                        || intensity[j] < 0.75 * intensity[j + 1])
                {
                    matrix_index += 2;
                    continue;
                }

                let n_points_left = wavelet_points[0][i][j];
                let n_points_right = wavelet_points[1][i][j];

                let width = widths[j] * current_scaling;
                let param1 = 2.0 / ((3.0 * width).sqrt() * 3.141519f64.sqrt().sqrt()); // ricker wavelet parameter
                let param2 = width * width; // ricker wavelet parameter

                ricker2d(
                    mz,
                    j,
                    n_points_left,
                    n_points_right,
                    param1,
                    param2,
                    mz[j],
                    &mut wavelet_data,
                )?;

                let start_point = j - n_points_left as usize;
                let n = (n_points_left + n_points_right + 1) as usize;
                for k in 0..n {
                    matrix[i][matrix_index] += wavelet_data[k] * intensity[start_point + k];
                }
                matrix_index += 1;

                let moverz_shift = (mz[j] + mz[j + 1]) / 2.0;

                // correlation at the midpoint between two m/z points as well
                ricker2d(
                    mz,
                    j,
                    n_points_left,
                    n_points_right,
                    param1,
                    param2,
                    moverz_shift,
                    &mut wavelet_data,
                )?;
                for k in 0..n {
                    matrix[i][matrix_index] += wavelet_data[k] * intensity[start_point + k];
                }
                matrix_index += 1;
            }
        }
        Ok(())
    }

    /// pwiz `getPeakLines`: per-column best scale, noise per window of the
    /// first row, then local maxima at least `mzTol` apart with enough SNR.
    fn get_peak_lines(
        &self,
        corr_matrix: &[Vec<f64>],
        x: &[f64],
        all_lines: &mut Vec<RidgeLine>,
        snrs: &mut Vec<f64>,
    ) {
        let corr_matrix_length = corr_matrix[0].len() as i32;
        let at = |row: i32, col: i32| corr_matrix[row as usize][col as usize];

        // step 1
        let mut col_maxes = vec![0i32; corr_matrix_length as usize];
        for i in 0..corr_matrix_length {
            let mut corr_max = 0.0;
            for j in 0..self.n_scales {
                if at(j, i) > corr_max {
                    corr_max = at(j, i);
                    col_maxes[i as usize] = j;
                }
            }
        }

        // step 2, setup bins of 300 points and calculate noise threshold within each bin
        let noise_per = 95.0;
        let mut window_size: i32 = 300;
        if window_size > corr_matrix_length {
            window_size = corr_matrix_length / 2;
        }
        let hf_window = window_size / 2;
        let window_size = 2 * hf_window; // ensures consistency since original window_size could be odd

        let n_noise_bins = corr_matrix_length / window_size + 1;
        let mut noises = vec![0.0f64; n_noise_bins as usize];
        for i in 0..n_noise_bins {
            let window_low = i * window_size; // inclusive
            let mut window_high = window_low + window_size; // not inclusive
            if i == n_noise_bins - 1 {
                window_high = corr_matrix_length;
            }
            let n_tot = window_high - window_low;

            let mut sorted_data: Vec<f64> =
                corr_matrix[0][window_low as usize..window_high as usize].to_vec();
            msvc_sort(&mut sorted_data, &mut |a, b| a < b);

            let mut noise = score_at_percentile(noise_per, &sorted_data, n_tot);
            if noise < 1.0 {
                noise = 1.0;
            }
            noises[i as usize] = noise;
        }

        let interpolated_x_points: Vec<f64> = (0..corr_matrix_length)
            .map(|i| convert_col_to_mz(x, i))
            .collect();

        let cm = |c: i32| col_maxes[c as usize];

        // step 3, find local maxima that are separated by at least mzTol_
        for i in 2..corr_matrix_length - 2 {
            let correlation_val = at(cm(i), i);
            if correlation_val < at(cm(i - 1), i - 1)
                || correlation_val < at(cm(i - 2), i - 2)
                || correlation_val < at(cm(i + 1), i + 1)
                || correlation_val < at(cm(i + 2), i + 2)
            {
                continue;
            }

            let mz_col = convert_col_to_mz(x, i);
            let low_tol = mz_col - self.mz_tol;
            let high_tol = mz_col + self.mz_tol;

            // get the indices for the lower and upper bounds
            let low_bound = get_col_low_bound(&interpolated_x_points, low_tol);
            let high_bound = get_col_high_bound(&interpolated_x_points, high_tol);

            let mut max_corr = 0.0;
            let mut max_col = 0i32;
            for j in low_bound..=high_bound {
                let row = cm(j);
                if at(row, j) > max_corr {
                    max_corr = at(row, j);
                    max_col = j;
                }
            }

            let mut noise_bin = max_col / window_size;
            if noise_bin > n_noise_bins - 1 {
                noise_bin = n_noise_bins - 1;
            }
            let snr = max_corr / noises[noise_bin as usize];

            if snr < self.min_snr {
                continue;
            }

            let new_line = RidgeLine {
                col: max_col,
                row: cm(max_col),
            };
            match all_lines.last().copied() {
                Some(prev) => {
                    let mz_new_line = convert_col_to_mz(x, max_col);
                    let mz_prev_line = convert_col_to_mz(x, prev.col);
                    let mz_diff = mz_new_line - mz_prev_line;
                    let corr_prev = at(prev.row, prev.col);
                    if mz_diff > self.mz_tol {
                        all_lines.push(new_line);
                        snrs.push(snr);
                    } else if max_corr > corr_prev {
                        // replace the last ridge line
                        all_lines.pop();
                        snrs.pop();
                        all_lines.push(new_line);
                        snrs.push(snr);
                    }
                }
                None => {
                    all_lines.push(new_line);
                    snrs.push(snr);
                }
            }
        }
    }

    /// pwiz `refinePeaks`: picks the most intense sample (or the centroid)
    /// under each ridge line, then removes noise and duplicate peaks.
    #[allow(clippy::too_many_arguments)]
    fn refine_peaks(
        &self,
        noisy_x: &[f64],
        noisy_y: &[f64],
        lines: &[RidgeLine],
        widths: &[f64],
        smooth_x: &mut Vec<f64>,
        smooth_y: &mut Vec<f64>,
        snrs: &mut Vec<f64>,
    ) -> Result<(), String> {
        if lines.is_empty() {
            return Ok(());
        }

        for line in lines {
            let mz_col = convert_col_to_mz(noisy_x, line.col);

            let current_scaling = self.scalings[line.row as usize];
            let offset = current_scaling * widths[(line.col / 2) as usize];

            // get the indices for the lower and upper bounds that encapsulate the peak
            let start_fitting_point = get_col_low_bound(noisy_x, mz_col - offset);
            let end_fitting_point = get_col_high_bound(noisy_x, mz_col + offset);

            let mut max_intensity = 0.0;
            let mut intensity_accumulator = 0.0;
            let mut mz_centroid = 0.0;
            let mut best_mz = 0.0;

            if self.centroid {
                // weighted average of points in the peak to get centroid m/z
                for j in start_fitting_point..=end_fitting_point {
                    let j = j as usize;
                    intensity_accumulator += noisy_y[j];
                    mz_centroid += noisy_y[j] * noisy_x[j];
                    if noisy_y[j] >= max_intensity {
                        max_intensity = noisy_y[j];
                    }
                }
                best_mz = mz_centroid / intensity_accumulator;
            } else {
                // the highest point; ties go to the highest m/z
                for j in start_fitting_point..=end_fitting_point {
                    let j = j as usize;
                    intensity_accumulator += noisy_y[j];
                    if noisy_y[j] >= max_intensity {
                        max_intensity = noisy_y[j];
                        best_mz = noisy_x[j];
                    }
                }
            }
            let _ = intensity_accumulator;

            if smooth_x.last() != Some(&best_mz) {
                smooth_x.push(best_mz);
                smooth_y.push(max_intensity);
            }
        }

        // intensity threshold filter for removing peaks with intensity of 1 and the
        // best matched wavelet at the lowest scale (indicative of noise). pwiz indexes
        // `lines` by the peak index even when duplicate peaks were skipped above.
        let mut k = smooth_x.len() as isize - 1;
        while k > 0 {
            let ku = k as usize;
            if smooth_y[ku] < 2.0 && lines[ku].row < 1 {
                smooth_x.remove(ku);
                smooth_y.remove(ku);
                snrs.remove(ku);
            }
            k -= 1;
        }

        // peaks are occasionally out of order
        sort_together(smooth_x, &mut [&mut *smooth_y, &mut *snrs]);

        // possible to list the same peak if two lines are drawn on the same peak
        // and fall back to the same max intensity value
        let mut k = smooth_x.len() as isize - 1;
        while k > 0 {
            let ku = k as usize;
            if smooth_x[ku] - smooth_x[ku - 1] < self.mz_tol {
                let remove_peak_index = if smooth_y[ku] > smooth_y[ku - 1] {
                    ku - 1
                } else {
                    ku
                };
                smooth_x.remove(remove_peak_index);
                smooth_y.remove(remove_peak_index);
                snrs.remove(remove_peak_index);
            }
            k -= 1;
        }

        // If required, trim number of peaks to requested size (Turbocharger).
        if self.fixed_peaks_keep > 0 {
            let size_snr = snrs.len() as i32;
            if size_snr > self.fixed_peaks_keep {
                let updated_percent_lines_to_filter =
                    100.0 * (1.0 - (f64::from(self.fixed_peaks_keep) / snrs.len() as f64));
                let mut sorted_snrs = snrs.clone();
                msvc_sort(&mut sorted_snrs, &mut |a, b| a < b);
                let cutoff = score_at_percentile(
                    updated_percent_lines_to_filter,
                    &sorted_snrs,
                    sorted_snrs.len() as i32,
                );
                let mut idx = 0;
                while idx < snrs.len() {
                    if snrs[idx] < cutoff {
                        // pwiz erases past the end of the peak arrays when snrs is
                        // longer (undefined behaviour; the oracle crashes): fail closed
                        if idx >= smooth_x.len() {
                            return Err(format!(
                                "[CwtPeakDetector::detect()] fixed peak trim index {idx} is past the end of {} peaks ({} SNR values); pwiz behaviour is undefined here",
                                smooth_x.len(),
                                snrs.len()
                            ));
                        }
                        smooth_x.remove(idx);
                        smooth_y.remove(idx);
                        snrs.remove(idx);
                    } else {
                        idx += 1;
                    }
                }
            }
        }
        Ok(())
    }
}

impl PeakDetector for CwtPeakDetector {
    fn detect(
        &self,
        x_: &[f64],
        y_: &[f64],
        x_peak_values: &mut Vec<f64>,
        y_peak_values: &mut Vec<f64>,
    ) -> Result<(), String> {
        if x_.len() != y_.len() {
            return Err("[CwtPeakDetector::detect()] x and y arrays must be the same size".into());
        }
        if x_.len() <= 2 {
            return Ok(());
        }

        // local array copies
        let mut x = x_.to_vec();
        let mut y = y_.to_vec();

        // ensure data is m/z sorted
        sort_together(&mut x, &mut [&mut y]);

        // bin identical m/z values
        let mut binned_x = Vec::with_capacity(x.len());
        let mut binned_y: Vec<f64> = Vec::with_capacity(y.len());
        binned_x.push(x[0]);
        binned_y.push(y[0]);
        let mut i = 1;
        while i < x.len() {
            let back = *binned_x.last().expect("non-empty");
            if (back - x[i]).abs() < 1e-6 {
                while i < x.len() && (back - x[i]).abs() < 1e-6 {
                    *binned_y.last_mut().expect("non-empty") += y[i];
                    i += 1;
                }
            } else {
                binned_x.push(x[i]);
                binned_y.push(y[i]);
                i += 1;
            }
        }
        let x = binned_x;
        let y = binned_y;

        let mz_length = x.len(); // number of data points in spectrum
        if mz_length <= 2 {
            return Ok(());
        }
        let corr_matrix_length = 2 * mz_length - 1;
        let n_scales = self.n_scales as usize;

        let mut corr_matrix = vec![vec![0.0f64; corr_matrix_length]; n_scales];
        let mut widths = vec![0.0f64; mz_length];
        let mut wavelet_points = [
            vec![vec![0i32; mz_length]; n_scales],
            vec![vec![0i32; mz_length]; n_scales],
        ];

        self.get_scales(&x, &y, &mut wavelet_points, &mut widths)?;
        self.calc_correlation(&x, &y, &wavelet_points, &widths, &mut corr_matrix)?;

        let mut all_lines = Vec::new();
        let mut snrs = Vec::new();
        self.get_peak_lines(&corr_matrix, &x, &mut all_lines, &mut snrs);

        x_peak_values.reserve(all_lines.len());
        y_peak_values.reserve(all_lines.len());
        self.refine_peaks(
            &x,
            &y,
            &all_lines,
            &widths,
            x_peak_values,
            y_peak_values,
            &mut snrs,
        )?;
        Ok(())
    }

    fn name(&self) -> &'static str {
        "CantWaiT (continuous wavelet transform) peak picker"
    }
}

/// pwiz `sort_together(sortValues, cosortValues...)` (unstable `std::sort` of
/// an index permutation by `sortValues`; only the first `sortValues.len()`
/// elements of each co-sorted vector are permuted).
fn sort_together(sort_values: &mut Vec<f64>, cosort: &mut [&mut Vec<f64>]) {
    let size = sort_values.len();
    let mut indices: Vec<usize> = (0..size).collect();
    {
        let sv: &Vec<f64> = sort_values;
        msvc_sort(&mut indices, &mut |a, b| sv[*a] < sv[*b]);
    }
    let sorted: Vec<f64> = indices.iter().map(|&i| sort_values[i]).collect();
    *sort_values = sorted;
    for c in cosort.iter_mut() {
        let permuted: Vec<f64> = indices.iter().map(|&i| c[i]).collect();
        c[..size].copy_from_slice(&permuted);
    }
}

/// pwiz anonymous `ricker2d`: the Ricker (Mexican hat) wavelet centred at
/// `central_mz`, sampled at the data points around `col`.
#[allow(clippy::too_many_arguments)]
fn ricker2d(
    mz: &[f64],
    col: usize,
    ricker_points_left: i32,
    ricker_points_right: i32,
    a: f64,
    wsq: f64,
    central_mz: f64,
    total: &mut [f64],
) -> Result<(), String> {
    if ricker_points_right + ricker_points_left >= total.len() as i32 {
        return Err("[CwtPeakDetector::ricker2d] invalid input parameters".into());
    }
    let start = col - ricker_points_left as usize;
    let end = col + ricker_points_right as usize;
    for (cnt, i) in (start..=end).enumerate() {
        let vec = mz[i] - central_mz;
        let tsq = vec * vec;
        let modv = 1.0 - tsq / wsq;
        let gauss = (-tsq / (2.0 * wsq)).exp(); // pwiz: -1.0 * tsq (bit-identical)
        total[cnt] = a * modv * gauss;
    }
    Ok(())
}

/// pwiz `getColLowBound`: first point not less than `target` (`lower_bound`).
fn get_col_low_bound(mzs: &[f64], target: f64) -> i32 {
    mzs.partition_point(|v| *v < target) as i32
}

/// pwiz `getColHighBound`: last point not greater than `target`
/// (`upper_bound - 1`; -1 when every point is greater).
#[allow(clippy::neg_cmp_op_on_partial_ord)] // upper_bound's `target < v`, NaN-exact
fn get_col_high_bound(mzs: &[f64], target: f64) -> i32 {
    mzs.partition_point(|v| !(target < *v)) as i32 - 1
}

/// pwiz `scoreAtPercentile` (scipy.scoreatpercentile on a sorted slice).
fn score_at_percentile(perc: f64, data_sorted: &[f64], n_tot: i32) -> f64 {
    // using nTot - 1, which is what's done in scipy.scoreatpercentile
    let n_below = f64::from(n_tot - 1) * perc / 100.0;
    if n_below.ceil() == n_below {
        data_sorted[n_below as usize]
    } else {
        let lo_ind = n_below.floor();
        let hi_ind = n_below.ceil();
        let fraction = n_below - lo_ind;
        let lo = data_sorted[lo_ind as usize];
        let hi = data_sorted[hi_ind as usize];
        lo + (hi - lo) * fraction
    }
}

/// pwiz `convertColToMZ`: even columns are samples, odd columns midpoints.
fn convert_col_to_mz(mzs: &[f64], col: i32) -> f64 {
    let map_index = (col / 2) as usize;
    if col % 2 == 1 {
        (mzs[map_index] + mzs[map_index + 1]) / 2.0
    } else {
        mzs[map_index]
    }
}
