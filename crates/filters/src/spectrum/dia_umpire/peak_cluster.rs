// Ported from ProteoWizard pwiz/analysis/dia_umpire/PeakCluster.hpp and
// pwiz/analysis/dia_umpire/IsotopePatternMap.cpp at ed8dc8a (Apache-2.0; Java original by
// Chih-Chiang Tsou, Apache-2.0). See NOTICE.

//! Isotope clusters of peak curves, precursor-fragment grouping and
//! pseudo-MS/MS peak lists.

use super::isotope_pattern_range::ISOTOPE_PATTERN_ARRAY;
use super::math::{ChiSquareGof, in_mass_defect_range};
use super::params::{InstrumentParameter, MzRange, PROTON_F};
use super::peak_curve::{PeakCurve, cal_peak_corr};
use super::scan_data::{XyData, XyPointCollection};
use crate::msvc_sort::msvc_sort;

/// pwiz `IsotopePatternMap`: per isotope, mass -> range (sorted by mass).
pub type IsotopePatternMap = Vec<Vec<(f64, MzRange)>>;

/// `generateIsotopePatternMap(parameter)`.
pub fn generate_isotope_pattern_map(parameter: &InstrumentParameter) -> IsotopePatternMap {
    let count = 2.max(parameter.MaxNoPeakCluster - 1) as usize;
    (0..count)
        .map(|i| {
            ISOTOPE_PATTERN_ARRAY
                .iter()
                .map(|(mass, ranges)| (*mass, MzRange::new(ranges[i].0, ranges[i].1)))
                .collect()
        })
        .collect()
}

/// `map.upper_bound(mass)`, or the last entry when none is greater.
fn pattern_range(map: &[(f64, MzRange)], mass: f32) -> XyData {
    let pos = map.partition_point(|(m, _)| *m <= mass as f64);
    let r = if pos == map.len() {
        map[map.len() - 1].1
    } else {
        map[pos].1
    };
    XyData::new(r.begin, r.end)
}

/// pwiz `PrecursorFragmentPairEdge` (`RTOverlapP`, `AdjustedFragInt`,
/// `ComplementaryFragment` and `MatchedFragMz` never reach the output and are omitted).
#[derive(Clone, Copy, Debug)]
pub struct PrecursorFragmentPairEdge {
    pub peak_curve_index_a: i32,
    pub peak_curve_index_b: i32,
    pub correlation: f32,
    pub fragment_mz: f32,
    pub intensity: f32,
    pub delta_apex: f32,
    pub fragment_ms1_rank: i32,
    pub fragment_ms1_rank_score: f32,
}

/// pwiz `PeakCluster` (curve references are indexes into the level's curve list).
#[derive(Clone, Debug)]
pub struct PeakCluster {
    pub index: i32,
    pub iso_peaks_curves: Vec<Option<usize>>,
    pub mono: usize,
    pub corrs: Vec<f32>,
    pub peak_height: Vec<f32>,
    pub peak_height_rt: Vec<f32>,
    pub peak_area: Vec<f32>,
    pub mz: Vec<f32>,
    pub charge: i32,
    pub iso_map_prob: f32,
    pub peak_dis: Vec<f32>,
    pub overlap_p: f32,
    pub overlap_rt: Vec<f32>,
    /// `NeutralMass()` (computed once from the monoisotopic curve, as pwiz caches it).
    pub neutral_mass: f32,
}

impl PeakCluster {
    fn new(isotopic_num: i32, charge: i32, mono: usize, mono_target_mz: f32) -> Self {
        let n = isotopic_num as usize;
        let mut iso = vec![None; n];
        iso[0] = Some(mono);
        PeakCluster {
            index: 0,
            iso_peaks_curves: iso,
            mono,
            corrs: vec![0.0; n - 1],
            peak_height: vec![0.0; n],
            peak_height_rt: vec![0.0; n],
            peak_area: vec![0.0; n],
            mz: vec![0.0; n],
            charge,
            iso_map_prob: -1.0,
            peak_dis: Vec::new(),
            overlap_p: 0.0,
            overlap_rt: vec![0.0; n - 1],
            neutral_mass: charge as f32 * (mono_target_mz - PROTON_F),
        }
    }

    /// `TargetMz()`.
    pub fn target_mz(&self, curves: &[PeakCurve]) -> f32 {
        if self.mz[0] == 0.0 {
            curves[self.iso_peaks_curves[0].expect("mono")].target_mz
        } else {
            self.mz[0]
        }
    }

    /// `GetMaxMz()`.
    pub fn max_mz(&self) -> f32 {
        for i in (1..self.mz.len()).rev() {
            if self.mz[i] > 0.0 {
                return self.mz[i];
            }
        }
        self.mz[0]
    }

    /// `IsotopeComplete(minIsonum)`.
    pub fn isotope_complete(&self, min: i32) -> bool {
        (0..min as usize).all(|i| !(self.iso_peaks_curves[i].is_none() && self.mz[i] == 0.0))
    }

    /// `CalcPeakArea_V2()`.
    fn calc_peak_area_v2(&mut self, curves: &[PeakCurve]) {
        let mono = &curves[self.mono];
        let mut start_rt = mono.start_rt();
        let mut end_rt = mono.end_rt();
        if self.iso_peaks_curves.len() > 1
            && let Some(c1) = self.iso_peaks_curves[1]
        {
            start_rt = mono.start_rt().min(curves[c1].start_rt());
            end_rt = mono.end_rt().max(curves[c1].end_rt());
        }
        if end_rt == start_rt {
            start_rt = mono.smooth_data.data[0].x;
            end_rt = mono.smooth_data.data[mono.smooth_data.data.len() - 1].x;
        }
        for i in 0..self.iso_peaks_curves.len() {
            let Some(ci) = self.iso_peaks_curves[i] else {
                break;
            };
            let peak = &curves[ci];
            for pt in &peak.smooth_data.data {
                if pt.x >= start_rt && pt.x <= end_rt {
                    self.peak_area[i] += pt.y;
                    if pt.y > self.peak_height[i] {
                        self.peak_height[i] = pt.y;
                        self.peak_height_rt[i] = pt.x;
                    }
                }
            }
            self.mz[i] = peak.target_mz;
        }
    }

    /// `GetChiSquareProbByIsoMap` (via `UpdateIsoMapProb`).
    fn chi_square_prob_by_iso_map(&mut self, map: &IsotopePatternMap, gof: &ChiSquareGof) -> f32 {
        if self.peak_dis.is_empty() {
            self.peak_dis = vec![0.0; self.peak_height.len()];
            let first = self.peak_height[0];
            for i in 0..self.peak_dis.len() {
                if self.peak_height[i] > 0.0 {
                    self.peak_dis[i] = self.peak_height[i] / first;
                }
            }
        }
        let ranges: Vec<XyData> = map
            .iter()
            .map(|m| pattern_range(m, self.neutral_mass))
            .collect();
        let mut theo = vec![0f32; map.len()];
        theo[0] = 1.0;
        for i in 1..map.len() {
            let r = ranges[i - 1];
            let pd = self.peak_dis[i];
            if pd >= r.y && pd <= r.x {
                theo[i] = pd;
            } else if (self.peak_dis[1] - r.y).abs() > (pd - r.x).abs() {
                theo[i] = r.x;
            } else {
                theo[i] = r.y;
            }
        }
        gof.goodness_of_fit_prob(&theo, &self.peak_dis)
    }
}

/// Inputs shared by all `PeakCurveClusteringCorrKDtree` jobs of one level.
pub struct ClusteringContext<'a> {
    pub curves: &'a [PeakCurve],
    pub parameter: &'a InstrumentParameter,
    pub isotope_map: &'a IsotopePatternMap,
    pub gof: &'a ChiSquareGof,
    pub start_charge: i32,
    pub end_charge: i32,
    pub max_no_of_clusters: i32,
    pub min_no_of_clusters: i32,
}

/// Result of one clustering job.
pub struct ClusteringResult {
    pub clusters: Vec<PeakCluster>,
    /// (curve, charge) pairs for `ChargeGrouped.insert(charge)`.
    pub charge_grouped: Vec<(usize, i32)>,
}

/// `PeakCurveClusteringCorrKDtree::operator()` for target curve `target`.
/// `curves` must be sorted by `TargetMz` (it is, after smoothing), which
/// replaces pwiz's R-tree range query (strict `within` box).
pub fn cluster_curve(ctx: &ClusteringContext, target: usize) -> ClusteringResult {
    let curves = ctx.curves;
    let p = ctx.parameter;
    let peak_a = &curves[target];
    let lowrt = ((peak_a.apex_rt - p.DeltaApex) as f64 - 1e-4) as f32;
    let highrt = ((peak_a.apex_rt + p.DeltaApex) as f64 + 1e-4) as f32;
    let lowmz =
        InstrumentParameter::get_mz_by_ppm((peak_a.target_mz as f64 - 1e-4) as f32, 1, p.MS1PPM);
    let highmz = InstrumentParameter::get_mz_by_ppm(
        (peak_a.target_mz as f64
            + 1e-4
            + (ctx.max_no_of_clusters as f32 / ctx.start_charge as f32) as f64) as f32,
        1,
        -p.MS1PPM,
    );

    // R-tree query: lowrt < ApexRT < highrt and lowmz < TargetMz < highmz, ordered by TargetMz
    let first = curves.partition_point(|c| c.target_mz <= lowmz);
    let candidates: Vec<usize> = (first..curves.len())
        .take_while(|&i| curves[i].target_mz < highmz)
        .filter(|&i| curves[i].apex_rt > lowrt && curves[i].apex_rt < highrt)
        .collect();

    let mut result = ClusteringResult {
        clusters: Vec::new(),
        charge_grouped: Vec::new(),
    };
    let arange = peak_a.end_rt() - peak_a.start_rt();
    for charge in (ctx.start_charge..=ctx.end_charge).rev() {
        let mass = charge as f32 * (peak_a.target_mz - PROTON_F);
        if mass < p.MinPrecursorMass
            || mass > p.MaxPrecursorMass
            || (p.MassDefectFilter && !in_mass_defect_range(mass, p.MassDefectOffset))
        {
            continue;
        }
        let mut cluster =
            PeakCluster::new(ctx.max_no_of_clusters, charge, target, peak_a.target_mz);
        let ranges: Vec<XyData> = (0..(ctx.max_no_of_clusters - 1) as usize)
            .map(|i| pattern_range(&ctx.isotope_map[i], cluster.neutral_mass))
            .collect();

        for pkidx in 1..ctx.max_no_of_clusters {
            let ppmthreshold = p.MS1PPM + (p.MS1PPM * pkidx as f32 * 0.5f32);
            let theomz = peak_a.target_mz + (pkidx as f32 * (PROTON_F / charge as f32));
            let lowtheomz = InstrumentParameter::get_mz_by_ppm(theomz, charge, ppmthreshold);
            let uptheomz = InstrumentParameter::get_mz_by_ppm(theomz, charge, -ppmthreshold);
            let start = candidates.partition_point(|&c| curves[c].target_mz < lowtheomz);

            let mut maxscore = 0f32;
            let mut maxcorr = 0f32;
            let mut maxoverlap = 0f32;
            let mut closest: Option<usize> = None;
            for &bi in &candidates[start..] {
                let peak_b = &curves[bi];
                if peak_b.target_mz <= peak_a.target_mz {
                    continue;
                }
                if peak_b.target_mz > uptheomz {
                    break;
                }
                let brange = peak_b.end_rt() - peak_b.start_rt();
                let (a_s, a_e, b_s, b_e) = (
                    peak_a.start_rt(),
                    peak_a.end_rt(),
                    peak_b.start_rt(),
                    peak_b.end_rt(),
                );
                let mut overlap_p = 0f32;
                if a_s >= b_s && a_s <= b_e && a_e >= b_e {
                    overlap_p = (b_e - a_s) / brange;
                } else if a_e >= b_s && a_e <= b_e && a_s <= b_s {
                    overlap_p = (a_e - b_s) / brange;
                } else if a_s <= b_s && a_e >= b_e {
                    overlap_p = 1.0;
                } else if a_s >= b_s && a_e <= b_e {
                    overlap_p = arange / brange;
                }

                if p.TargetIDOnly
                    || (overlap_p > p.MiniOverlapP
                        && (!p.CheckMonoIsotopicApex
                            || (peak_a.apex_rt >= b_s
                                && peak_a.apex_rt <= b_e
                                && peak_b.apex_rt >= a_s
                                && peak_b.apex_rt <= a_e)))
                {
                    let ppm = InstrumentParameter::calc_ppm(theomz, peak_b.target_mz);
                    if ppm < ppmthreshold {
                        let mut corr = cal_peak_corr(peak_a, peak_b, p.NoPeakPerMin);
                        if corr.is_nan() {
                            corr = 0.0;
                        }
                        let peak_int_a = peak_a.apex_int;
                        let peak_int_b =
                            peak_b.max_intensity_by_region_range(a_s.max(b_s), b_e.min(a_e));
                        if (p.TargetIDOnly && corr > 0.2f32) || corr > p.IsoCorrThreshold {
                            let int_ratio = peak_int_b / peak_int_a;
                            let r = ranges[(pkidx - 1) as usize];
                            let mut intscore = if int_ratio > r.y && int_ratio <= r.x {
                                1.0
                            } else if (int_ratio - r.y).abs() > (int_ratio - r.x).abs() {
                                1.0 - (int_ratio - r.x).abs()
                            } else {
                                1.0 - (int_ratio - r.y).abs()
                            };
                            if intscore < 0.0 {
                                intscore = 0.0;
                            }
                            let score = ((ppmthreshold - ppm) / ppmthreshold) + corr + intscore;
                            if maxscore < score {
                                maxscore = score;
                                closest = Some(bi);
                                maxcorr = corr;
                                maxoverlap = overlap_p;
                            }
                        }
                    }
                }
            }

            if let Some(c) = closest {
                let k = (pkidx - 1) as usize;
                cluster.corrs[k] = maxcorr;
                cluster.iso_peaks_curves[pkidx as usize] = Some(c);
                cluster.overlap_rt[k] = maxoverlap;
                if pkidx == 1 {
                    cluster.overlap_p = maxoverlap;
                }
            } else {
                break;
            }
        }

        if cluster.isotope_complete(ctx.min_no_of_clusters) {
            cluster.calc_peak_area_v2(curves);
            if cluster.iso_map_prob == -1.0 {
                cluster.iso_map_prob = cluster.chi_square_prob_by_iso_map(ctx.isotope_map, ctx.gof);
            }
            if p.TargetIDOnly || cluster.iso_map_prob > p.IsoPattern {
                if !p.TargetIDOnly
                    || (p.RemoveGroupedPeaks
                        && cluster.corrs[0] > p.RemoveGroupedPeaksCorr
                        && cluster.overlap_p > p.RemoveGroupedPeaksRTOverlap)
                {
                    for i in 1..cluster.iso_peaks_curves.len() {
                        if let Some(c) = cluster.iso_peaks_curves[i]
                            && cluster.corrs[i - 1] > p.RemoveGroupedPeaksCorr
                            && cluster.overlap_rt[i - 1] > p.RemoveGroupedPeaksRTOverlap
                        {
                            result.charge_grouped.push((c, charge));
                        }
                    }
                }
                result.clusters.push(cluster);
            }
        }
    }
    result
}

/// `CorrCalcCluster2Curve::operator()`: precursor-fragment edges of one cluster.
/// `by_rt` is `PeakCurveSortedListApexRT` (apex RT, curve) in multimap order.
pub fn corr_calc_cluster_to_curve(
    cluster: &PeakCluster,
    cluster_curves: &[PeakCurve],
    by_rt: &[(f32, usize)],
    curves: &[PeakCurve],
    p: &InstrumentParameter,
) -> Vec<PrecursorFragmentPairEdge> {
    let lo = cluster.peak_height_rt[0] - p.DeltaApex;
    let hi = cluster.peak_height_rt[0] + p.DeltaApex;
    let start = by_rt.partition_point(|(rt, _)| *rt < lo);
    let end = by_rt.partition_point(|(rt, _)| *rt < hi);
    let target = &cluster_curves[cluster.mono];
    let (t_s, t_e) = (target.start_rt(), target.end_rt());
    let ms1rtrange = t_e - t_s;
    let mut high_corr_cnt = 0;
    let mut list = Vec::new();
    if start < end {
        for &(_, ci) in &by_rt[start..end] {
            let curve = &curves[ci];
            if curve.target_mz > cluster.neutral_mass {
                continue;
            }
            let (c_s, c_e) = (curve.start_rt(), curve.end_rt());
            let range = c_e - c_s;
            let mut overlap_p = 0f32;
            if t_s >= c_s && t_s <= c_e && t_e >= c_e {
                overlap_p = (c_e - t_s) / ms1rtrange;
            } else if t_e >= c_s && t_e <= c_e && t_s <= c_s {
                overlap_p = (t_e - c_s) / ms1rtrange;
            } else if t_s <= c_s && t_e >= c_e {
                overlap_p = range / ms1rtrange;
            } else if t_s >= c_s && t_e <= c_e {
                overlap_p = 1.0;
            }
            if overlap_p > p.RTOverlap
                && target.apex_rt >= c_s
                && target.apex_rt <= c_e
                && curve.apex_rt >= t_s
                && curve.apex_rt <= t_e
            {
                let apex_diff = (target.apex_rt - curve.apex_rt).abs();
                let corr = cal_peak_corr(target, curve, p.NoPeakPerMin);
                if !corr.is_nan() && corr > p.CorrThreshold {
                    list.push(PrecursorFragmentPairEdge {
                        peak_curve_index_a: cluster.index,
                        peak_curve_index_b: curve.index,
                        correlation: corr,
                        fragment_mz: curve.target_mz,
                        intensity: curve.apex_int,
                        delta_apex: apex_diff,
                        fragment_ms1_rank: 0,
                        fragment_ms1_rank_score: 1.0,
                    });
                    if corr > p.HighCorrThreshold {
                        high_corr_cnt += 1;
                    }
                }
            }
        }
    }
    if high_corr_cnt < p.MinHighCorrCnt {
        list.clear();
    }
    list
}

/// `PseudoMSMSProcessing`: builds the peak list of one pseudo-MS/MS spectrum.
pub fn pseudo_msms_peaks(
    mut fragments: Vec<PrecursorFragmentPairEdge>,
    precursor_neutral_mass: f32,
    p: &InstrumentParameter,
) -> (Vec<f64>, Vec<f64>) {
    // operator()
    if fragments.len() >= 2 {
        sort_fragment_by_mz(&mut fragments);
        if p.BoostComplementaryIon {
            fragments = deisotoping_for_peak_cluster_fragment(fragments, precursor_neutral_mass, p);
            // pwiz BoostComplementaryIon() only edits copies of the fragments,
            // so it has no effect on the spectrum; not ported.
        }
    }

    // GetScan
    let mut scan = XyPointCollection::default();
    for f in &fragments {
        let y = if p.AdjustFragIntensity {
            f.intensity * f.correlation * f.correlation
        } else {
            f.intensity
        };
        scan.add_point_keep_max_if_close_value_existed(f.fragment_mz, y, p.MS2PPM);
    }
    (
        scan.data.iter().map(|d| d.x as f64).collect(),
        scan.data.iter().map(|d| d.y as f64).collect(),
    )
}

/// `SortFragmentByMZ` (MSVC `std::sort`).
fn sort_fragment_by_mz(f: &mut [PrecursorFragmentPairEdge]) {
    msvc_sort(f, &mut |a, b| a.fragment_mz < b.fragment_mz);
}

/// `DeisotopingForPeakClusterFragment`.
fn deisotoping_for_peak_cluster_fragment(
    mut fragments: Vec<PrecursorFragmentPairEdge>,
    neutral_mass: f32,
    p: &InstrumentParameter,
) -> Vec<PrecursorFragmentPairEdge> {
    let n = fragments.len();
    let mut newfragments = Vec::new();
    let mut marked = vec![true; n];
    let mut currentmaxindex = 0usize;
    for i in 1..n {
        if InstrumentParameter::calc_ppm(
            fragments[i].fragment_mz,
            fragments[currentmaxindex].fragment_mz,
        ) > p.MS2PPM
        {
            marked[currentmaxindex] = false;
            currentmaxindex = i;
        } else if fragments[i].intensity > fragments[currentmaxindex].intensity {
            currentmaxindex = i;
        }
    }
    marked[currentmaxindex] = false;

    for i in 0..n {
        if marked[i] {
            continue;
        }
        marked[i] = true;
        let mut groupped = false;
        for charge in (1..=2).rev() {
            let mut lastint = fragments[i].intensity;
            let mut found = false;
            for pkidx in 1..5 {
                let targetmz = fragments[i].fragment_mz + pkidx as f32 / charge as f32;
                for j in i + 1..n {
                    if marked[j] {
                        continue;
                    }
                    let t = fragments[j];
                    if (InstrumentParameter::calc_ppm(t.fragment_mz, targetmz) as f64)
                        < p.MS2PPM as f64 * (pkidx as f64 * 0.5 + 1.0)
                    {
                        if t.intensity < lastint {
                            marked[j] = true;
                            lastint = t.intensity;
                            found = true;
                            break;
                        }
                    } else if t.fragment_mz > targetmz {
                        break;
                    }
                }
                if !found {
                    break;
                }
            }
            if found {
                groupped = true;
                let f = &mut fragments[i];
                f.fragment_mz = f.fragment_mz * charge as f32 - (charge - 1) as f32 * PROTON_F;
                if f.fragment_mz <= neutral_mass {
                    newfragments.push(*f);
                }
            }
        }
        if !groupped {
            newfragments.push(fragments[i]);
        }
    }
    sort_fragment_by_mz(&mut newfragments);
    newfragments
}
