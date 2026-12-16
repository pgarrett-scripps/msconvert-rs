use anyhow::{Result, ensure};
use msconvert_rs_core::{Options, centroid, readers::Reader};
use mzdata::{prelude::*, spectrum::ArrayType};
use std::path::Path;

fn main() -> Result<()> {
    let path = std::env::args()
        .nth(1)
        .ok_or_else(|| anyhow::anyhow!("Usage: centroid_probe INPUT.raw"))?;
    let input_sha256 = msconvert_rs_core::convert::input_digest(Path::new(&path))?;
    let mut profile = Reader::open(Path::new(&path), &Options::default())?;
    let stored_options = Options {
        stored_centroids: true,
        ..Options::default()
    };
    let mut stored = Reader::open(Path::new(&path), &stored_options)?;
    let mut scans = Vec::new();
    while let Some(spectrum) = profile.next_spectrum()? {
        let reference = stored
            .next_spectrum()?
            .ok_or_else(|| anyhow::anyhow!("Missing stored centroid spectrum"))?;
        ensure!(
            spectrum.id() == reference.id(),
            "Spectrum identities differ"
        );
        let arrays = spectrum
            .raw_arrays()
            .ok_or_else(|| anyhow::anyhow!("Missing profile arrays"))?;
        let mz = arrays.mzs()?;
        let intensity = arrays
            .get(&ArrayType::IntensityArray)
            .ok_or_else(|| anyhow::anyhow!("Missing intensity"))?
            .to_f64()?;
        let native = centroid::pick(&mz, &intensity, 0.0)?;
        let reference_arrays = reference
            .raw_arrays()
            .ok_or_else(|| anyhow::anyhow!("Missing centroid arrays"))?;
        let reference_mz = reference_arrays.mzs()?;
        let mut ppm: Vec<_> = native
            .mz
            .iter()
            .filter_map(|mass| {
                reference_mz
                    .iter()
                    .map(|reference| ((mass - reference) / reference * 1e6).abs())
                    .min_by(f64::total_cmp)
            })
            .collect();
        ppm.sort_by(f64::total_cmp);
        scans.push(serde_json::json!({
            "id": spectrum.id(), "stored_profile_samples": mz.len(),
            "native_peaks": native.mz.len(), "stored_centroid_peaks": reference_mz.len(),
            "fitted": native.fitted, "apex_fallbacks": native.apex_fallbacks,
            "unbounded_edge_samples": native.unbounded_edge_samples,
            "nearest_stored_mz_ppm_median": ppm.get(ppm.len()/2),
            "nearest_stored_mz_ppm_max": ppm.last(),
            "native_peaks_with_nearest_stored_within_10ppm": ppm.iter().filter(|v| **v <= 10.0).count()
        }));
    }
    ensure!(
        stored.next_spectrum()?.is_none(),
        "Stored centroid stream has extra spectra"
    );
    ensure!(
        input_sha256 == msconvert_rs_core::convert::input_digest(Path::new(&path))?,
        "Source changed during qualification"
    );
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "algorithm": centroid::ALGORITHM,
            "input": path,
        "input_sha256": input_sha256,
        "tool_version": env!("CARGO_PKG_VERSION"),
        "upstream_reader": "sage-plus-raw 0.2.0",
            "qualification": "experimental, descriptive comparison only",
            "comparison_policy": "nearest stored m/z, no one-to-one matching and no equivalence claim",
            "profile_policy": "observed samples without reconstructed zeros",
            "scans": scans
        }))?
    );
    Ok(())
}
