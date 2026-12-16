// Ported from ProteoWizard pwiz/utility/chemistry/Chemistry.hpp (constants, MassAbundance,
// Formula subset), ChemistryData.cpp (C, H, O, N, S isotopes), Ion.hpp, IsotopeTable.cpp,
// IsotopeCalculator.cpp and IsotopeEnvelopeEstimator.cpp at ed8dc8a (Apache-2.0). See NOTICE.

//! The isotope envelope estimate msPrefix scores peak families against.
//!
//! Only what `PeakFamilyDetectorFT` uses is ported: the averagine formula
//! estimate (C, H, O, N, S), pwiz's isotope tables and convolution, and the
//! `Ion` m/z conversions. pwiz fills all 10000 envelope cache slots at
//! construction; here a slot is computed on first use (same values).

use super::math::{msvc_round, msvc_round_to_u32};
use crate::msvc_sort::msvc_sort;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// pwiz `chemistry::Proton`.
pub(crate) const PROTON: f64 = 1.00727646688;
/// pwiz `chemistry::Neutron`.
pub(crate) const NEUTRON: f64 = 1.00866491560;
/// pwiz `chemistry::Electron`.
pub(crate) const ELECTRON: f64 = 0.00054857991;

/// pwiz `MassAbundance`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct MassAbundance {
    pub mass: f64,
    pub abundance: f64,
}

impl MassAbundance {
    pub(crate) const fn new(mass: f64, abundance: f64) -> Self {
        MassAbundance { mass, abundance }
    }
}

/// pwiz `MassDistribution`.
pub(crate) type MassDistribution = Vec<MassAbundance>;

/// The elements of an averagine formula, in pwiz `Element::Type` order
/// (`C, H, O, N, S`), which is the iteration order of `Formula::data()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Element {
    C,
    H,
    O,
    N,
    S,
}

impl Element {
    pub(crate) const ALL: [Element; 5] =
        [Element::C, Element::H, Element::O, Element::N, Element::S];

    /// pwiz `Element::Info::record(e).isotopes` (ChemistryData.cpp), zero-abundance entries included.
    pub(crate) fn isotopes(self) -> &'static [MassAbundance] {
        const C: [MassAbundance; 3] = [
            MassAbundance::new(12.0, 0.9893),
            MassAbundance::new(13.0033548378, 0.0107),
            MassAbundance::new(14.003241988, 0.0),
        ];
        const H: [MassAbundance; 3] = [
            MassAbundance::new(1.0078250321, 0.999885),
            MassAbundance::new(2.014101778, 0.000115),
            MassAbundance::new(3.0160492675, 0.0),
        ];
        const O: [MassAbundance; 3] = [
            MassAbundance::new(15.9949146221, 0.99757),
            MassAbundance::new(16.9991315, 0.00038),
            MassAbundance::new(17.9991604, 0.00205),
        ];
        const N: [MassAbundance; 2] = [
            MassAbundance::new(14.0030740052, 0.99632),
            MassAbundance::new(15.0001088984, 0.00368),
        ];
        const S: [MassAbundance; 4] = [
            MassAbundance::new(31.97207069, 0.9493),
            MassAbundance::new(32.9714585, 0.0076),
            MassAbundance::new(33.96786683, 0.0429),
            MassAbundance::new(35.96708088, 0.0002),
        ];
        match self {
            Element::C => &C,
            Element::H => &H,
            Element::O => &O,
            Element::N => &N,
            Element::S => &S,
        }
    }

    /// pwiz `Element::Info::record(e).monoisotope.mass` (the most abundant isotope).
    fn monoisotope_mass(self) -> f64 {
        let mut best = MassAbundance::default();
        for p in self.isotopes() {
            if p.abundance > best.abundance {
                best = *p;
            }
        }
        best.mass
    }

    /// Maximum atom count of pwiz's precomputed table (`tableInfo_`).
    fn max_atom_count(self) -> i32 {
        match self {
            Element::C => 5000,
            Element::H => 8000,
            Element::N => 1500,
            Element::O => 1500,
            Element::S => 50,
        }
    }
}

/// The subset of pwiz `Formula` used here: counts of C, H, O, N, S.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Formula {
    counts: [i32; 5],
}

impl Formula {
    pub(crate) fn get(&self, e: Element) -> i32 {
        self.counts[e as usize]
    }

    pub(crate) fn set(&mut self, e: Element, count: i32) {
        self.counts[e as usize] = count;
    }

    /// pwiz `Formula::data()`: non-zero counts in `Element::Type` order.
    pub(crate) fn data(&self) -> impl Iterator<Item = (Element, i32)> + '_ {
        Element::ALL
            .iter()
            .map(|&e| (e, self.get(e)))
            .filter(|&(_, n)| n != 0)
    }

    /// pwiz `Formula("H2O1").monoisotopicMass()`: the parser accumulates
    /// `monoisotope.mass * count` in text order (H, then O).
    pub(crate) fn water_monoisotopic_mass() -> f64 {
        let mut mono = 0.0;
        mono += Element::H.monoisotope_mass() * 2.0;
        mono += Element::O.monoisotope_mass() * 1.0;
        mono
    }

    /// pwiz `Formula("H2O1")`.
    pub(crate) fn water() -> Formula {
        let mut f = Formula::default();
        f.set(Element::H, 2);
        f.set(Element::O, 1);
        f
    }

    /// pwiz `Formula::operator+=`.
    pub(crate) fn add(&mut self, that: &Formula) {
        for i in 0..5 {
            self.counts[i] += that.counts[i];
        }
    }
}

/// pwiz `Ion::neutralMass(mz, protonDelta)` (electronDelta = neutronDelta = 0).
pub(crate) fn ion_neutral_mass(mz: f64, proton_delta: i32) -> f64 {
    let charge = proton_delta;
    debug_assert!(charge != 0);
    mz * charge as f64 - ((PROTON * proton_delta as f64) + (ELECTRON * 0.0) + (NEUTRON * 0.0))
}

/// pwiz `Ion::mz(neutralMass, protonDelta)` (electronDelta = neutronDelta = 0).
pub(crate) fn ion_mz(neutral_mass: f64, proton_delta: i32) -> f64 {
    let z = proton_delta;
    debug_assert!(z != 0);
    let m = neutral_mass + (PROTON * proton_delta as f64) + (ELECTRON * 0.0) + (NEUTRON * 0.0);
    m / z as f64
}

/// pwiz `IsotopeTable`: abundances of every isotope combination for 1..=maxAtomCount atoms.
pub(crate) struct IsotopeTable {
    md: MassDistribution,
    max_atom_count: i32,
    cutoff: f64,
    extents: Vec<i32>,
    record_size: usize,
    table: Vec<f64>,
}

/// pwiz anonymous `tailCutoffPosition`.
fn tail_cutoff_position(n: i32, p: f64, cutoff: f64) -> i32 {
    let mut probability = (1.0 - p).powf(n as f64);
    let k_expected = n as f64 * p;
    for k in 0..=n {
        if k as f64 > k_expected && probability < cutoff {
            return k;
        }
        probability *= p / (1.0 - p) * (n - k) as f64 / (k + 1) as f64;
    }
    n + 1
}

impl IsotopeTable {
    /// pwiz `IsotopeTable(md, maxAtomCount, cutoff)`.
    pub(crate) fn new(
        md: &[MassAbundance],
        max_atom_count: i32,
        cutoff: f64,
    ) -> Result<Self, String> {
        let mut t = IsotopeTable {
            md: md.to_vec(),
            max_atom_count,
            cutoff,
            extents: Vec::new(),
            record_size: 0,
            table: Vec::new(),
        };
        // sortMassDistribution
        t.md.retain(|ma| ma.abundance != 0.0);
        let mut md = std::mem::take(&mut t.md);
        msvc_sort(&mut md, &mut |a, b| a.abundance > b.abundance);
        t.md = md;
        if t.md.is_empty() {
            return Err("[IsotopeTable::sortMassDistribution()] No isotopes!".into());
        }
        // allocateTable
        for i in 1..t.md.len() {
            let p = t.md[i].abundance;
            t.extents
                .push(tail_cutoff_position(t.max_atom_count, p, t.cutoff));
        }
        t.record_size = t.extents.iter().map(|&e| e as usize).product();
        t.table = vec![0.0; t.max_atom_count as usize * t.record_size];
        t.compute_table_values()?;
        Ok(t)
    }

    fn increment(&self, multi_index: &mut [i32]) {
        for (i, m) in multi_index.iter_mut().enumerate() {
            *m += 1;
            if *m >= self.extents[i] {
                *m = 0; // carry
            } else {
                break;
            }
        }
    }

    fn mass(&self, atom_count: i32, multi_index: &[i32]) -> Result<f64, String> {
        if multi_index.len() != self.extents.len() || multi_index.len() != self.md.len() - 1 {
            return Err("[IsotopeTable::mass()] oops".into());
        }
        let mut result = 0.0;
        let mut atoms_counted = 0;
        for (i, &count) in multi_index.iter().enumerate() {
            result += self.md[i + 1].mass * count as f64;
            atoms_counted += count;
        }
        if atoms_counted > atom_count {
            return Err("[IsotopeTable::mass()] Counted too many atoms.".into());
        }
        result += self.md[0].mass * (atom_count - atoms_counted) as f64;
        Ok(result)
    }

    fn compute_table_values(&mut self) -> Result<(), String> {
        let p0 = self.md[0].abundance;
        for record_index in 0..self.max_atom_count as usize {
            let n = record_index as i32 + 1;
            let begin = record_index * self.record_size;
            let end = begin + self.record_size;
            let mut multi_index = vec![0i32; self.extents.len()];
            self.table[begin] = p0.powf(n as f64);
            self.increment(&mut multi_index);
            for it in begin + 1..end {
                let sum: i32 = multi_index.iter().sum();
                if sum > n {
                    self.table[it] = 0.0;
                } else {
                    // firstNonzeroDimension
                    let Some(previous_dimension) = multi_index.iter().position(|&m| m != 0) else {
                        return Err(
                            "[IsotopeTable::firstNonzeroDimension()] multiIndex is zero.".into(),
                        );
                    };
                    // predecessor
                    let delta: usize = self.extents[..previous_dimension]
                        .iter()
                        .map(|&e| e as usize)
                        .product();
                    let previous_value = self.table[it - delta];
                    // computeNextValue
                    let pj = self.md[previous_dimension + 1].abundance;
                    let k0_previous = (n - sum + 1) as f64;
                    let kj = multi_index[previous_dimension] as f64;
                    self.table[it] = previous_value * pj / p0 * k0_previous / kj;
                }
                self.increment(&mut multi_index);
            }
        }
        Ok(())
    }

    /// pwiz `IsotopeTable::distribution(atomCount)`.
    pub(crate) fn distribution(&self, atom_count: i32) -> Result<MassDistribution, String> {
        if atom_count < 0 || atom_count > self.max_atom_count {
            return Err("[IsotopeTable::distribution()] Index out of range.".into());
        }
        if atom_count == 0 {
            return Ok(MassDistribution::new());
        }
        let mut result = MassDistribution::new();
        let begin = (atom_count as usize - 1) * self.record_size;
        let mut multi_index = vec![0i32; self.extents.len()];
        for it in begin..begin + self.record_size {
            let v = self.table[it];
            if v > self.cutoff {
                result.push(MassAbundance::new(self.mass(atom_count, &multi_index)?, v));
            }
            self.increment(&mut multi_index);
        }
        msvc_sort(&mut result, &mut |a, b| a.mass < b.mass);
        Ok(result)
    }
}

/// pwiz `IsotopeCalculator::NormalizeMass`.
pub(crate) const NORMALIZE_MASS: i32 = 0x01;
/// pwiz `IsotopeCalculator::NormalizeAbundance`.
pub(crate) const NORMALIZE_ABUNDANCE: i32 = 0x02;

/// pwiz anonymous `coalesce` (the `accumulate` step).
fn coalesce(a: MassAbundance, b: &MassAbundance) -> MassAbundance {
    let abundance = a.abundance + b.abundance;
    let mass = (a.abundance * a.mass + b.abundance * b.mass) / abundance;
    MassAbundance::new(mass, abundance)
}

/// pwiz anonymous `coalesceDistribution`.
fn coalesce_distribution(md: &[MassAbundance], precision: f64) -> MassDistribution {
    let mut result = MassDistribution::new();
    let mut i = 0;
    while i < md.len() {
        let mass = md[i].mass;
        let next = md[i..]
            .iter()
            .position(|ma| (ma.mass - mass).abs() > precision)
            .map_or(md.len(), |p| i + p);
        result.push(md[i..next].iter().fold(MassAbundance::default(), coalesce));
        i = next;
    }
    result
}

/// pwiz anonymous `Convolve`.
fn convolve(m: MassDistribution, n: &MassDistribution, cutoff: f64) -> MassDistribution {
    if m.is_empty() {
        return n.clone();
    }
    if n.is_empty() {
        return m;
    }
    let mut result = MassDistribution::new();
    for i in &m {
        for j in n {
            let mass = i.mass + j.mass;
            let abundance = i.abundance * j.abundance;
            if abundance > cutoff {
                result.push(MassAbundance::new(mass, abundance));
            }
        }
    }
    result
}

/// pwiz anonymous `normalize`.
fn normalize(md: &mut MassDistribution, normalization: i32) {
    if md.is_empty() {
        return;
    }
    let mut abundance_scale = 1.0;
    if normalization & NORMALIZE_ABUNDANCE != 0 {
        let mut sum_squared = 0.0;
        for ma in md.iter() {
            sum_squared += ma.abundance * ma.abundance;
        }
        abundance_scale = f64::sqrt(sum_squared);
    }
    let mass_shift = if normalization & NORMALIZE_MASS != 0 {
        md[0].mass
    } else {
        0.0
    };
    for ma in md.iter_mut() {
        ma.mass -= mass_shift;
        ma.abundance /= abundance_scale;
    }
}

/// pwiz `IsotopeCalculator`.
pub(crate) struct IsotopeCalculator {
    abundance_cutoff: f64,
    mass_precision: f64,
    tables: Vec<(Element, IsotopeTable)>,
}

impl IsotopeCalculator {
    /// pwiz `IsotopeCalculator(abundanceCutoff, massPrecision)`.
    pub(crate) fn new(abundance_cutoff: f64, mass_precision: f64) -> Result<Self, String> {
        let mut tables = Vec::new();
        // pwiz tableInfo_ order: C, H, N, O, S
        for e in [Element::C, Element::H, Element::N, Element::O, Element::S] {
            tables.push((
                e,
                IsotopeTable::new(e.isotopes(), e.max_atom_count(), abundance_cutoff)?,
            ));
        }
        Ok(IsotopeCalculator {
            abundance_cutoff,
            mass_precision,
            tables,
        })
    }

    /// pwiz `IsotopeCalculator::distribution(formula, chargeState, normalization)`.
    pub(crate) fn distribution(
        &self,
        formula: &Formula,
        charge_state: i32,
        normalization: i32,
    ) -> Result<MassDistribution, String> {
        let mut distributions = Vec::new();
        for (e, atom_count) in formula.data() {
            let table = &self
                .tables
                .iter()
                .find(|(te, _)| *te == e)
                .expect("table for every averagine element")
                .1;
            distributions.push(table.distribution(atom_count)?);
        }
        let mut combined = MassDistribution::new();
        for d in &distributions {
            let coalesced = coalesce_distribution(d, self.mass_precision);
            combined = convolve(combined, &coalesced, self.abundance_cutoff);
        }
        msvc_sort(&mut combined, &mut |a, b| a.mass < b.mass);
        let mut result = coalesce_distribution(&combined, self.mass_precision);
        if charge_state != 0 {
            for ma in result.iter_mut() {
                ma.mass = ion_mz(ma.mass, charge_state);
            }
        }
        if normalization != 0 {
            normalize(&mut result, normalization);
        }
        Ok(result)
    }
}

/// pwiz `IsotopeEnvelopeEstimator` with its default config (cacheSize 10000,
/// cacheMaxMass 100000, mass and abundance normalization) and
/// `PeakFamilyDetectorFT`'s calculator (abundance cutoff .01, mass precision .1).
pub(crate) struct IsotopeEnvelopeEstimator {
    calculator: IsotopeCalculator,
    cache_size: u32,
    cache_max_mass: f64,
    normalization: i32,
    cache: Mutex<HashMap<u32, Arc<MassDistribution>>>,
}

/// pwiz anonymous `estimateFormula` (averagine).
fn estimate_formula(mass: f64) -> Formula {
    const AVERAGE_RESIDUE_MASS: f64 = 111.10524;
    const AVERAGE_C: f64 = 4.944;
    const AVERAGE_H: f64 = 7.763;
    const AVERAGE_N: f64 = 1.357;
    const AVERAGE_O: f64 = 1.476;
    const AVERAGE_S: f64 = 0.042;
    let water_mass = Formula::water_monoisotopic_mass();
    let mut residue_count = (mass - water_mass) / AVERAGE_RESIDUE_MASS;
    if residue_count < 0.0 {
        residue_count = 0.0;
    }
    let mut result = Formula::default();
    result.set(Element::C, msvc_round_to_i32(residue_count * AVERAGE_C));
    result.set(Element::H, msvc_round_to_i32(residue_count * AVERAGE_H));
    result.set(Element::N, msvc_round_to_i32(residue_count * AVERAGE_N));
    result.set(Element::O, msvc_round_to_i32(residue_count * AVERAGE_O));
    result.set(Element::S, msvc_round_to_i32(residue_count * AVERAGE_S));
    result.add(&Formula::water());
    result
}

/// `(int)round(x)` with pwiz's MSVC `round` (`floor(x + .5)`).
fn msvc_round_to_i32(x: f64) -> i32 {
    super::math::msvc_f64_to_i32(msvc_round(x))
}

impl IsotopeEnvelopeEstimator {
    /// `PeakFamilyDetectorFT`'s `createIsotopeEnvelopeEstimator()`.
    pub(crate) fn for_peak_family_detector_ft() -> Result<Self, String> {
        Ok(IsotopeEnvelopeEstimator {
            calculator: IsotopeCalculator::new(0.01, 0.1)?,
            cache_size: 10000,
            cache_max_mass: 100000.0,
            normalization: NORMALIZE_MASS | NORMALIZE_ABUNDANCE,
            cache: Mutex::new(HashMap::new()),
        })
    }

    fn mass_to_index(&self, mass: f64) -> Result<u32, String> {
        let index = msvc_round_to_u32(self.cache_size as f64 * mass / self.cache_max_mass);
        if index >= self.cache_size {
            return Err("IsotopeEnvelopeEstimator::massToIndex()] Index out of bounds.".into());
        }
        Ok(index)
    }

    fn index_to_mass(&self, index: u32) -> f64 {
        self.cache_max_mass * index as f64 / self.cache_size as f64
    }

    /// pwiz `IsotopeEnvelopeEstimator::isotopeEnvelope(mass)`.
    pub(crate) fn isotope_envelope(&self, mass: f64) -> Result<Arc<MassDistribution>, String> {
        let index = self.mass_to_index(mass)?;
        if let Some(md) = self.cache.lock().expect("envelope cache").get(&index) {
            return Ok(md.clone());
        }
        let formula = estimate_formula(self.index_to_mass(index));
        let md = Arc::new(
            self.calculator
                .distribution(&formula, 0, self.normalization)?,
        );
        self.cache
            .lock()
            .expect("envelope cache")
            .insert(index, md.clone());
        Ok(md)
    }

    /// Test access to the calculator.
    #[cfg(test)]
    pub(crate) fn calculator(&self) -> &IsotopeCalculator {
        &self.calculator
    }
}
