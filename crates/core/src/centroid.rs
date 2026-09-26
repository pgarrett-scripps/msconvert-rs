//! Experimental centroiding on observed samples with no reconstructed padding.
use crate::Spectrum;
use anyhow::{Result, ensure};
use mzdata::{
    params::Param,
    prelude::*,
    spectrum::{ArrayType, SignalContinuity},
};

pub const ALGORITHM: &str = "native-local-max-v1";

#[derive(Debug)]
pub struct CentroidResult {
    pub mz: Vec<f64>,
    pub intensity: Vec<f64>,
    pub fitted: usize,
    pub apex_fallbacks: usize,
    pub unbounded_edge_samples: usize,
}

/// Detect bounded local maxima and fit a log parabola on nonuniform coordinates.
/// Intensity is the observed apex height, not integrated area or fitted height.
pub fn pick(mz: &[f64], intensity: &[f64], minimum_intensity: f64) -> Result<CentroidResult> {
    ensure!(
        mz.len() == intensity.len(),
        "Centroid input array lengths differ"
    );
    ensure!(
        minimum_intensity.is_finite() && minimum_intensity >= 0.0,
        "Invalid centroid threshold"
    );
    ensure!(
        mz.iter().all(|v| v.is_finite() && *v >= 0.0),
        "Centroiding needs finite nonnegative m/z"
    );
    ensure!(
        mz.windows(2).all(|v| v[0] < v[1]),
        "Centroiding needs strictly increasing m/z"
    );
    ensure!(
        intensity.iter().all(|v| v.is_finite() && *v >= 0.0),
        "Centroiding needs finite nonnegative intensities"
    );
    let mut result = CentroidResult {
        mz: Vec::new(),
        intensity: Vec::new(),
        fitted: 0,
        apex_fallbacks: 0,
        unbounded_edge_samples: 0,
    };
    if intensity.is_empty() {
        return Ok(result);
    }
    result.unbounded_edge_samples = usize::from(intensity[0] > 0.0)
        + usize::from(intensity.len() > 1 && intensity[intensity.len() - 1] > 0.0);
    let mut i = 1;
    while i + 1 < mz.len() {
        let mut end = i;
        while end + 1 < intensity.len() && intensity[end + 1] == intensity[i] {
            end += 1;
        }
        if end + 1 < intensity.len()
            && intensity[i] > 0.0
            && intensity[i] >= minimum_intensity
            && intensity[i] > intensity[i - 1]
            && intensity[end] > intensity[end + 1]
        {
            let middle = i + (end - i) / 2;
            let mut center = mz[middle];
            let fitted = if end == i {
                log_parabola_vertex(
                    mz[i - 1],
                    mz[i],
                    mz[i + 1],
                    intensity[i - 1],
                    intensity[i],
                    intensity[i + 1],
                )
            } else {
                None
            };
            if let Some(value) = fitted {
                center = value;
                result.fitted += 1;
            } else {
                result.apex_fallbacks += 1;
            }
            result.mz.push(center);
            result.intensity.push(intensity[i]);
        }
        i = end + 1;
    }
    Ok(result)
}

fn log_parabola_vertex(
    left: f64,
    middle: f64,
    right: f64,
    y_left: f64,
    y_middle: f64,
    y_right: f64,
) -> Option<f64> {
    if y_left <= 0.0 || y_middle <= 0.0 || y_right <= 0.0 {
        return None;
    }
    let dl = middle - left;
    let dr = right - middle;
    if dl.max(dr) / dl.min(dr) > 4.0 {
        return None;
    }
    // Scale coordinates and intensities before taking logarithms for stability.
    let scale = dl.max(dr);
    let x_left = -dl / scale;
    let x_right = dr / scale;
    let l_left = y_left.ln() - y_middle.ln();
    let l_right = y_right.ln() - y_middle.ln();
    let a = (l_right / x_right - l_left / x_left) / (x_right - x_left);
    let b = l_left / x_left - a * x_left;
    if !a.is_finite() || !b.is_finite() || a >= 0.0 {
        return None;
    }
    let offset = -b / (2.0 * a) * scale;
    let result = middle + offset;
    if result.is_finite() && result >= left && result <= right {
        Some(result)
    } else {
        None
    }
}

pub fn apply(spectrum: &mut Spectrum, minimum_intensity: f64) -> Result<()> {
    match spectrum.signal_continuity() {
        SignalContinuity::Centroid => return Ok(()),
        SignalContinuity::Profile => {}
        SignalContinuity::Unknown => {
            anyhow::bail!("Centroiding requires known profile representation")
        }
    }
    let arrays = spectrum
        .raw_arrays()
        .ok_or_else(|| anyhow::anyhow!("Centroiding requires decoded profile arrays"))?;
    ensure!(
        arrays.len() == 2,
        "Centroiding with additional point arrays is unsupported"
    );
    let mz = arrays.mzs()?.to_vec();
    let intensity = arrays
        .get(&ArrayType::IntensityArray)
        .ok_or_else(|| anyhow::anyhow!("Missing profile intensities"))?
        .to_f64()?
        .to_vec();
    let peaks = pick(&mz, &intensity, minimum_intensity)?;
    crate::filters::replace_arrays(spectrum, &peaks.mz, &peaks.intensity)?;
    spectrum.description.signal_continuity = SignalContinuity::Centroid;
    for (name, value) in [
        ("msconvert-rs centroid algorithm", ALGORITHM.to_owned()),
        (
            "msconvert-rs centroid minimum intensity",
            minimum_intensity.to_string(),
        ),
        (
            "msconvert-rs centroid profile policy",
            "observed samples only, no reconstructed zeros".into(),
        ),
        (
            "msconvert-rs centroid intensity policy",
            "observed apex height, not integrated area".into(),
        ),
        (
            "msconvert-rs centroid fitted peaks",
            peaks.fitted.to_string(),
        ),
        (
            "msconvert-rs centroid apex fallbacks",
            peaks.apex_fallbacks.to_string(),
        ),
        (
            "msconvert-rs centroid unbounded edge samples",
            peaks.unbounded_edge_samples.to_string(),
        ),
    ] {
        spectrum
            .description
            .params
            .push(Param::new_key_value(name, value));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nonuniform_gaussian_centroid_known_answer() {
        let mz: Vec<f64> = vec![99.7, 99.85, 99.96, 100.04, 100.17, 100.3];
        let center = 100.012;
        let intensity: Vec<_> = mz
            .iter()
            .map(|x| 1234.0 * (-0.5 * ((x - center) / 0.08).powi(2)).exp())
            .collect();
        let result = pick(&mz, &intensity, 0.0).unwrap();
        assert_eq!(result.mz.len(), 1);
        assert!((result.mz[0] - center).abs() < 1e-12);
        assert_eq!(result.intensity[0], intensity[3]);
        assert_eq!(result.fitted, 1);
    }
    #[test]
    fn separated_peaks_and_threshold() {
        let result = pick(
            &[1., 2., 3., 4., 5., 6., 7.],
            &[0., 10., 0., 0., 30., 0., 0.],
            20.,
        )
        .unwrap();
        assert_eq!(result.mz, vec![5.]);
        assert_eq!(result.intensity, vec![30.]);
        assert_eq!(result.apex_fallbacks, 1);
    }
    #[test]
    fn plateau_is_one_observed_apex_and_edges_are_not_fabricated() {
        let result = pick(&[1., 2., 3., 4., 5., 6.], &[5., 0., 10., 10., 0., 5.], 0.).unwrap();
        assert_eq!(result.mz, vec![3.]);
        assert_eq!(result.unbounded_edge_samples, 2);
    }
    #[test]
    fn malformed_profiles_reject() {
        assert!(pick(&[1., 1., 2.], &[1., 2., 1.], 0.).is_err());
        assert!(pick(&[1., 2., 3.], &[0., f64::NAN, 0.], 0.).is_err());
        assert!(pick(&[1., 2., 3.], &[0., -1., 0.], 0.).is_err());
    }
    #[test]
    fn pipeline_preserves_identity_and_records_transformation() {
        let mut s = Spectrum::from_arrays_and_description(
            crate::readers::arrays64(&[1., 2., 3.], &[0., 1.00000000001, 0.]).unwrap(),
            mzdata::spectrum::SpectrumDescription {
                id: "scan=7".into(),
                signal_continuity: SignalContinuity::Profile,
                ..Default::default()
            },
        );
        apply(&mut s, 0.).unwrap();
        assert_eq!(s.id(), "scan=7");
        assert!(matches!(s.signal_continuity(), SignalContinuity::Centroid));
        assert_eq!(
            s.raw_arrays()
                .unwrap()
                .get(&ArrayType::IntensityArray)
                .unwrap()
                .to_f64()
                .unwrap()[0],
            1.00000000001
        );
        assert!(
            s.description
                .params
                .iter()
                .any(|p| p.name == "msconvert-rs centroid algorithm"
                    && p.value.as_str() == ALGORITHM)
        );
        let count = s.description.params.len();
        apply(&mut s, 0.).unwrap();
        assert_eq!(s.description.params.len(), count);
    }
    #[test]
    fn gap_avoids_unjustified_fit() {
        let result = pick(&[1., 2., 20.], &[1., 10., 1.], 0.).unwrap();
        assert_eq!(result.mz, vec![2.]);
        assert_eq!(result.fitted, 0);
    }
}
