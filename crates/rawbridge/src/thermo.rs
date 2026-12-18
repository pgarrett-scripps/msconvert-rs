//! Thermo `.raw`, read directly through rawbridge-thermo (the reader sage-plus-raw became).
//!
//! The file structure (scan index, events, trailers) is parsed once and shared; each reading
//! thread borrows its own file handle from a small pool, so `get` takes `&self` and the run is
//! `Send + Sync` without a lock around the decoding.

use crate::spectrum::{Dissociation, Polarity, Precursor, Spectrum};
use crate::{Backend, Error, Result, ThermoSettings};
use rawbridge_thermo::{
    OpenOptions, PrecursorInfo, RawFileReader, ScanMetadata, ScanMode, scan_metadata,
    try_extract_spectrum_into,
};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub(crate) struct ThermoBackend {
    path: PathBuf,
    raw: RawFileReader,
    settings: ThermoSettings,
    handles: Mutex<Vec<BufReader<File>>>,
}

fn reader_error(path: &Path, e: &rawbridge_thermo::Error) -> Error {
    Error::Reader {
        path: path.to_path_buf(),
        format: crate::Format::Thermo,
        message: e.to_string(),
    }
}

impl ThermoBackend {
    pub(crate) fn open(path: &Path, settings: &ThermoSettings) -> Result<Self> {
        let io = |source| Error::Io {
            path: path.to_path_buf(),
            source,
        };
        let mut source = BufReader::new(File::open(path).map_err(io)?);
        let raw = RawFileReader::open_with(&mut source, OpenOptions::default())
            .map_err(|e| reader_error(path, &e))?;
        Ok(ThermoBackend {
            path: path.to_path_buf(),
            raw,
            settings: settings.clone(),
            handles: Mutex::new(vec![source]),
        })
    }

    fn take_handle(&self) -> Result<BufReader<File>> {
        let pooled = self
            .handles
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop();
        match pooled {
            Some(h) => Ok(h),
            None => File::open(&self.path)
                .map(BufReader::new)
                .map_err(|source| Error::Io {
                    path: self.path.clone(),
                    source,
                }),
        }
    }

    fn give_handle(&self, h: BufReader<File>) {
        self.handles
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(h);
    }

    fn metadata(&self, index: usize) -> Result<ScanMetadata> {
        let idx = u32::try_from(index).map_err(|_| Error::IndexOutOfRange {
            index,
            len: self.len(),
        })?;
        scan_metadata(&self.raw, idx).ok_or(Error::Spectrum {
            path: self.path.clone(),
            index,
            message: "no scan index entry or scan event".into(),
        })
    }
}

impl Backend for ThermoBackend {
    fn len(&self) -> usize {
        self.raw.num_scans as usize
    }

    fn get(&self, index: usize, peaks: bool) -> Result<(Spectrum, usize)> {
        let meta = self.metadata(index)?;
        let decode = peaks && (self.settings.decode_ms1 || meta.ms_level != 1);
        if !decode {
            let mut s = from_metadata(&meta, meta.scan_mode);
            s.metadata_only = true;
            return Ok((s, 0));
        }
        let mut handle = self.take_handle()?;
        let mut mz = Vec::new();
        let mut intensity = Vec::new();
        let result = try_extract_spectrum_into(
            &self.raw,
            &mut handle,
            meta.index as u32,
            !self.settings.centroid,
            &mut mz,
            &mut intensity,
        );
        // A handle whose read failed may sit at any offset; every read seeks first, so it is
        // still fine to reuse.
        self.give_handle(handle);
        let header = result.map_err(|e| Error::Spectrum {
            path: self.path.clone(),
            index,
            message: e.to_string(),
        })?;
        let mut s = from_metadata(&header.metadata, header.scan_mode);
        s.mz = mz;
        s.intensity = intensity;
        Ok((s, header.dropped_peaks))
    }
}

fn from_metadata(m: &ScanMetadata, mode: Option<ScanMode>) -> Spectrum {
    Spectrum {
        index: m.index,
        native_id: format!("controllerType=0 controllerNumber=1 scan={}", m.scan_number),
        ms_level: u8::try_from(m.ms_level).unwrap_or(u8::MAX),
        rt: m.retention_time_min * 60.0,
        polarity: match m.polarity {
            Some(rawbridge_thermo::Polarity::Positive) => Polarity::Positive,
            Some(rawbridge_thermo::Polarity::Negative) => Polarity::Negative,
            _ => Polarity::Unknown,
        },
        centroided: matches!(mode, Some(ScanMode::Centroid)),
        mz: Vec::new(),
        intensity: Vec::new(),
        ion_mobility: None,
        scan_ion_mobility: None,
        faims_cv: m.faims_cv,
        injection_time_ms: m.ion_injection_time_ms,
        tic: Some(m.total_ion_current),
        base_peak_mz: Some(m.base_peak_mz),
        base_peak_intensity: Some(m.base_peak_intensity),
        scan_window: (m.high_mz > 0.0).then_some((m.low_mz, m.high_mz)),
        filter_string: m.filter.clone(),
        precursors: m
            .precursor
            .as_ref()
            .map(|p| precursor(p, m.filter.as_deref()))
            .into_iter()
            .collect(),
        metadata_only: false,
    }
}

fn precursor(p: &PrecursorInfo, filter: Option<&str>) -> Precursor {
    let half = p.isolation_width.map(|w| w / 2.0);
    Precursor {
        selected_mz: p.selected_mz.or(p.target_mz),
        isolation_target_mz: p.target_mz,
        isolation_lower_offset: half,
        isolation_upper_offset: half,
        charge: p.charge.filter(|&c| c != 0),
        intensity: None,
        ion_mobility: None,
        activation: activation(p, filter),
        collision_energy: p.collision_energy,
        collision_energy_is_normalized: p.ce_is_nce,
        spectrum_ref: p
            .master_scan_number
            .map(|n| format!("controllerType=0 controllerNumber=1 scan={n}")),
    }
}

/// Dissociation from the reader's activation code, disambiguated by the filter string the way
/// the filter itself is written (`@cid`, `@hcd`, `@etd`, `@etd..@hcd`).
fn activation(p: &PrecursorInfo, filter: Option<&str>) -> Vec<Dissociation> {
    use rawbridge_thermo::Activation as A;
    let in_filter = |tag: &str| filter.is_some_and(|f| f.contains(tag));
    match p.activation {
        Some(A::HCD) => vec![Dissociation::Hcd],
        Some(A::CID) if in_filter("@hcd") => vec![Dissociation::Hcd],
        Some(A::CID) => vec![Dissociation::Cid],
        Some(A::ETD) => vec![Dissociation::Etd],
        Some(A::EThcD) if in_filter("@cid") => vec![Dissociation::Etd, Dissociation::SupplementalCid],
        Some(A::EThcD) => vec![Dissociation::Etd, Dissociation::SupplementalHcd],
        Some(A::Unknown(code)) => vec![Dissociation::Other(format!("thermo activation code {code}"))],
        Some(_) => vec![Dissociation::Other("thermo activation".into())],
        None => Vec::new(),
    }
}
