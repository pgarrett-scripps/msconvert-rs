// Ported from ProteoWizard pwiz/analysis/common/ZeroSampleFiller.cpp at ed8dc8a (Apache-2.0). See NOTICE.

//! `ZeroSampleFiller::fill`: inserts zero-intensity samples around islands of
//! profile data, inferring the sample spacing from neighbouring samples.
//!
//! Private copy for the local maximum peak picker (the `zeroSamples` filter
//! unit ports its own). pwiz reads one element past either end of the arrays
//! for a single-sample island at the edge of a one- or two-sample array; this
//! port reads such missing neighbours as `0.0` (see
//! docs/differences/filters-peakpicking.md).

/// Missing neighbours read as 0 instead of pwiz's out-of-bounds read.
fn at(v: &[f64], i: isize) -> f64 {
    if i < 0 {
        return 0.0;
    }
    v.get(i as usize).copied().unwrap_or(0.0)
}

/// pwiz `ZeroSampleFiller::fill(x, y, xFilled, yFilled, zeroSampleCount)`.
pub fn fill(
    x: &[f64],
    y: &[f64],
    x_filled: &mut Vec<f64>,
    y_filled: &mut Vec<f64>,
    zero_sample_count: usize,
) -> Result<(), String> {
    if x.len() != y.len() {
        return Err("[ZeroSampleFiller::fill()] x and y arrays must be the same size".into());
    }

    // start with the original data
    x_filled.clear();
    x_filled.extend_from_slice(x);
    y_filled.clear();
    y_filled.extend_from_slice(y);

    let zsc = zero_sample_count as isize;

    // insert flanking zeros around non-zero data points
    let mut was_in_data = false;
    let mut i = y.len() as isize - 1;
    while i >= 0 {
        let now_in_data = y_filled[i as usize] > 0.0;
        if now_in_data && !was_in_data {
            // step forward to check for missing samples

            // at i==0, fudge the first order delta
            let first_order_delta = if i < 1 {
                at(x_filled, i + 1) - x_filled[i as usize]
            } else {
                x_filled[i as usize] - x_filled[i as usize - 1]
            };

            // at i==1 or when possibly between signals, assume no second order delta
            let second_order_delta = if i < 2 || y_filled[i as usize - 1] == 0.0 {
                0.0
            } else {
                first_order_delta - (x_filled[i as usize - 1] - x_filled[i as usize - 2])
            };
            let mut total_delta = 0.0;
            for j in 1..=zsc {
                total_delta += second_order_delta;
                let new_x = x_filled[(i + j - 1) as usize] + first_order_delta + total_delta;

                let oob = i + j >= y.len() as isize;

                // sampleDelta should never be less than negative firstOrderDelta
                let sample_delta = if oob {
                    0.0
                } else {
                    x_filled[(i + j) as usize] - new_x
                };
                if sample_delta < -first_order_delta {
                    break;
                }

                // if out of bounds or newX is a valid missing sample, insert a new zero point
                if oob || sample_delta > first_order_delta {
                    x_filled.insert((i + j) as usize, new_x);
                    y_filled.insert((i + j) as usize, 0.0);
                }
            }
        }
        was_in_data = now_in_data;
        i -= 1;
    }

    was_in_data = false;
    let mut i: isize = 0;
    let mut end = y_filled.len() as isize;
    while i < end {
        let now_in_data = y_filled[i as usize] > 0.0;
        if now_in_data && !was_in_data {
            // step backward to check for missing samples

            // at i==end-1, fudge the first order delta
            let first_order_delta = if i == end - 1 {
                x_filled[i as usize] - at(x_filled, i - 1)
            } else {
                x_filled[i as usize + 1] - x_filled[i as usize]
            };

            // at i==end-2 or when possibly between signals, assume no second order delta
            let second_order_delta = if i == end - 2 || at(y_filled, i + 1) == 0.0 {
                0.0
            } else {
                (at(x_filled, i + 2) - at(x_filled, i + 1)) - first_order_delta
            };
            let mut total_delta = 0.0;
            for j in 1..=zsc {
                total_delta += second_order_delta;
                let new_x = (x_filled[(i - j + 1) as usize] - first_order_delta) - total_delta;

                let oob = i - j < 0;

                // xFilled[i-j] and newX should be nearly equal if they are the same sample

                // sampleDelta should never be greater than firstOrderDelta
                let sample_delta = if oob {
                    0.0
                } else {
                    x_filled[(i - j) as usize] - new_x
                };
                if sample_delta > first_order_delta {
                    break;
                }

                // if out of bounds or newX is a valid missing sample, insert a new zero point
                if oob || sample_delta <= -first_order_delta {
                    x_filled.insert((i - j + 1) as usize, new_x);
                    y_filled.insert((i - j + 1) as usize, 0.0);
                    i += 1;
                }
            }
        }
        was_in_data = now_in_data;
        i += 1;
        end = y_filled.len() as isize;
    }
    Ok(())
}
