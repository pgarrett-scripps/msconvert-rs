//! The spectrum a search engine reads: peaks plus the metadata it needs, nothing else.

use serde::{Deserialize, Serialize};

/// Scan polarity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Polarity {
    /// Positive ion mode.
    Positive,
    /// Negative ion mode.
    Negative,
    /// The file does not say.
    #[default]
    Unknown,
}

/// The unit of an ion mobility value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IonMobilityUnit {
    /// Inverse reduced ion mobility 1/K0, in V·s/cm² (Bruker timsTOF).
    InverseK0VsPerCm2,
    /// Drift time in milliseconds (Waters, Agilent drift-tube IMS).
    DriftTimeMs,
}

/// One ion mobility value with its unit.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct IonMobility {
    /// The value, in `unit`.
    pub value: f64,
    /// Its unit.
    pub unit: IonMobilityUnit,
}

/// A per-peak ion mobility array, parallel to [`Spectrum::mz`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IonMobilityArray {
    /// One value per peak, in `unit`.
    pub values: Vec<f64>,
    /// Their unit.
    pub unit: IonMobilityUnit,
}

/// A dissociation method applied to a precursor.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dissociation {
    /// Collision-induced dissociation (resonance, ion trap).
    Cid,
    /// Beam-type CID, HCD.
    Hcd,
    /// Electron transfer dissociation.
    Etd,
    /// Electron capture dissociation.
    Ecd,
    /// Electron activated dissociation.
    Ead,
    /// Ultraviolet photodissociation.
    Uvpd,
    /// Infrared multiphoton dissociation.
    Irmpd,
    /// Supplemental CID (ETciD).
    SupplementalCid,
    /// Supplemental beam-type CID (EThcD).
    SupplementalHcd,
    /// Another method, by its PSI-MS name.
    Other(String),
}

/// One precursor of an MSn spectrum.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Precursor {
    /// Selected ion m/z (the monoisotopic m/z when the instrument refined it).
    pub selected_mz: Option<f64>,
    /// Isolation window target m/z.
    pub isolation_target_mz: Option<f64>,
    /// Isolation window lower offset from the target, in m/z (positive number).
    pub isolation_lower_offset: Option<f64>,
    /// Isolation window upper offset from the target, in m/z (positive number).
    pub isolation_upper_offset: Option<f64>,
    /// Charge state, when known.
    pub charge: Option<i32>,
    /// Precursor intensity, when the file records it.
    pub intensity: Option<f64>,
    /// Precursor ion mobility (timsTOF PASEF), when known.
    pub ion_mobility: Option<IonMobility>,
    /// Dissociation methods, in file order.
    pub activation: Vec<Dissociation>,
    /// Collision energy, in the file's unit (eV, or normalized collision energy on Thermo when
    /// `collision_energy_is_normalized`).
    pub collision_energy: Option<f64>,
    /// Whether `collision_energy` is a normalized collision energy (Thermo NCE).
    pub collision_energy_is_normalized: bool,
    /// Native id of the precursor (survey) spectrum, when known.
    pub spectrum_ref: Option<String>,
}

/// One spectrum.
///
/// Times are in **seconds**; m/z in Th; intensities as the instrument reports them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Spectrum {
    /// Position in the run, `0..Run::len()`.
    pub index: usize,
    /// Native id, as msconvert writes it (e.g. `controllerType=0 controllerNumber=1 scan=17`).
    pub native_id: String,
    /// MS level (1 = survey).
    pub ms_level: u8,
    /// Retention time (scan start time) in **seconds**.
    pub rt: f64,
    /// Polarity.
    pub polarity: Polarity,
    /// True when the peaks are centroids, false for profile data.
    pub centroided: bool,
    /// m/z values, ascending.
    pub mz: Vec<f64>,
    /// Intensities, parallel to `mz`.
    pub intensity: Vec<f32>,
    /// Per-peak ion mobility, when the spectrum carries one.
    pub ion_mobility: Option<IonMobilityArray>,
    /// Ion mobility of the whole scan (a single IMS scan), when known.
    pub scan_ion_mobility: Option<IonMobility>,
    /// FAIMS compensation voltage, in volts.
    pub faims_cv: Option<f64>,
    /// Ion injection (fill) time in milliseconds.
    pub injection_time_ms: Option<f64>,
    /// Total ion current.
    pub tic: Option<f64>,
    /// Base peak m/z.
    pub base_peak_mz: Option<f64>,
    /// Base peak intensity.
    pub base_peak_intensity: Option<f64>,
    /// Scan window (lower, upper) m/z.
    pub scan_window: Option<(f64, f64)>,
    /// Thermo filter string (or another vendor's scan description), when the file has one.
    pub filter_string: Option<String>,
    /// Precursors, empty for MS1.
    pub precursors: Vec<Precursor>,
    /// True when the peaks were deliberately not decoded (see the vendor settings); the
    /// metadata is still filled in.
    pub metadata_only: bool,
}

impl Spectrum {
    /// Number of peaks.
    pub fn len(&self) -> usize {
        self.mz.len()
    }

    /// True when the spectrum has no peaks.
    pub fn is_empty(&self) -> bool {
        self.mz.is_empty()
    }

    /// Retention time in minutes.
    pub fn rt_minutes(&self) -> f64 {
        self.rt / 60.0
    }
}
