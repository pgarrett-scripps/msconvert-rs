use super::{arrays64, cv};
use crate::Spectrum;
use anyhow::{Context, Result, ensure};
use mzdata::{
    params::{Param, Unit},
    spectrum::*,
};
use std::{collections::HashMap, sync::Arc};
use timsrust::core::{Converter, Frame, MSLevel, ScanIndex};

#[path = "bruker_calibration.rs"]
mod calibration;

struct IsolationSegment {
    start: usize,
    end: usize,
    mz: f64,
    width: f64,
    energy: f64,
    selected_mz: Option<f64>,
    charge: Option<i32>,
    parent: Option<usize>,
}

pub struct BrukerFrames {
    reader: timsrust::tdf::TdfFrameReader,
    windows: HashMap<usize, Vec<IsolationSegment>>,
    polarities: HashMap<usize, ScanPolarity>,
    scan_counts: HashMap<usize, usize>,
    frame_ids: Vec<usize>,
    next_frame: usize,
    frame: Option<Frame>,
    segments: Vec<(usize, usize)>,
    next_segment: usize,
    spectrum_index: usize,
    mz_converter: timsrust::MzConverter,
    im_converter: timsrust::ImConverter,
    calibration: HashMap<usize, calibration::FrameCalibration>,
}

impl BrukerFrames {
    pub fn new(path: &timsrust::TimsTofPath, allow_approximate_calibration: bool) -> Result<Self> {
        let reader = path.frame_reader()?;
        ensure!(
            matches!(
                reader.get_acquisition(),
                timsrust::core::AcquisitionType::DDAPASEF
                    | timsrust::core::AcquisitionType::DIAPASEF
            ),
            "Only DDA-PASEF and DIA-PASEF frame export is supported"
        );
        let mut frame_ids: Vec<_> = reader.iter_indices().collect();
        frame_ids.sort_unstable();
        let db = sage_plus_tdf::MetadataDatabase::open(
            std::path::Path::new(path.as_ref()).join("analysis.tdf"),
        )?;
        let mut polarities = HashMap::new();
        let mut scan_counts = HashMap::new();
        for row in db.table("Frames")? {
            let id = super::tdf_field::<usize>(&row, "Id")?;
            let polarity = super::tdf_field::<String>(&row, "Polarity")?;
            let scans = super::tdf_field::<usize>(&row, "NumScans")?;
            scan_counts.insert(id, scans);
            let value = match polarity.as_str() {
                "+" => ScanPolarity::Positive,
                "-" => ScanPolarity::Negative,
                _ => ScanPolarity::Unknown,
            };
            polarities.insert(id, value);
        }
        let mut windows: HashMap<usize, Vec<IsolationSegment>> = HashMap::new();
        let dia = reader.get_acquisition() == timsrust::core::AcquisitionType::DIAPASEF;
        let precursor_rows = if dia {
            Vec::new()
        } else {
            db.table("Precursors")?
        };
        let mut precursor_by_id = HashMap::new();
        for row in precursor_rows {
            precursor_by_id.insert(super::tdf_field::<usize>(&row, "Id")?, row);
        }
        let window_rows = if dia {
            let source = db.table("DiaFrameMsMsWindows")?;
            let mut rows = Vec::new();
            for info in db.table("DiaFrameMsMsInfo")? {
                let group: usize = super::tdf_field(&info, "WindowGroup")?;
                for window in &source {
                    if super::tdf_field::<usize>(window, "WindowGroup")? == group {
                        let frame: usize = super::tdf_field(&info, "Frame")?;
                        let mut columns = Vec::with_capacity(window.columns().len() + 1);
                        let mut values = Vec::with_capacity(columns.capacity());
                        for (column, value) in window.iter() {
                            if !column.eq_ignore_ascii_case("Frame") {
                                columns.push(column.to_owned());
                                values.push(value.clone());
                            }
                        }
                        columns.push("Frame".to_owned());
                        values.push(sage_plus_tdf::SqlValue::Integer(i64::try_from(frame)?));
                        rows.push(sage_plus_tdf::MetadataRow::new(columns, values)?);
                    }
                }
            }
            rows
        } else {
            db.table("PasefFrameMsMsInfo")?
        };
        let mut ordered = Vec::with_capacity(window_rows.len());
        for row in window_rows {
            let id: usize = super::tdf_field(&row, "Frame")?;
            let precursor = if dia {
                None
            } else {
                super::tdf_field::<Option<usize>>(&row, "Precursor")?
                    .and_then(|id| precursor_by_id.get(&id))
            };
            let window = IsolationSegment {
                start: super::tdf_field(&row, "ScanNumBegin")?,
                end: super::tdf_field(&row, "ScanNumEnd")?,
                mz: super::tdf_field(&row, "IsolationMz")?,
                width: super::tdf_field(&row, "IsolationWidth")?,
                energy: super::tdf_field(&row, "CollisionEnergy")?,
                selected_mz: precursor
                    .map(|r| super::tdf_field(r, "MonoisotopicMz"))
                    .transpose()?
                    .flatten(),
                charge: precursor
                    .map(|r| super::tdf_field(r, "Charge"))
                    .transpose()?
                    .flatten(),
                parent: precursor
                    .map(|r| super::tdf_field(r, "Parent"))
                    .transpose()?
                    .flatten(),
            };
            ordered.push((id, window));
        }
        ordered.sort_by_key(|(id, window)| (*id, window.start));
        for (id, window) in ordered {
            ensure!(
                window.mz.is_finite()
                    && window.mz > 0.0
                    && window.width.is_finite()
                    && window.width >= 0.0
                    && window.energy.is_finite()
                    && window.energy >= 0.0,
                "Invalid TDF isolation metadata"
            );
            windows.entry(id).or_default().push(window);
        }
        for id in &frame_ids {
            let info = reader.get_info(*id)?;
            if dia && info.ms_level() == MSLevel::MS2 {
                ensure!(
                    windows.get(id).is_some_and(|w| !w.is_empty()),
                    "DIA frame {id} has no isolation-window schedule"
                );
            }
            if let Some(w) = windows.get(id) {
                ensure!(
                    info.ms_level() == MSLevel::MS2,
                    "Isolation windows attached to non-MS2 frame {id}"
                );
                let count = *scan_counts.get(id).context("Missing frame scan count")?;
                segments(
                    count,
                    &w.iter().map(|x| x.start).collect::<Vec<_>>(),
                    &w.iter().map(|x| x.end).collect::<Vec<_>>(),
                    w.len(),
                )?;
            }
        }
        let calibration = calibration::read(&db)?;
        if !allow_approximate_calibration {
            for (frame, model) in &calibration {
                ensure!(
                    model.has_source_mz() && model.has_source_mobility(),
                    "TDF frame {frame} has no supported source m/z or mobility calibration. Approximation can exceed 1000 ppm on tested data. Use --allow-approximate-calibration only for raw-coordinate investigation. m/z: {}. Mobility: {}",
                    model.mz_method,
                    model.im_method
                );
            }
        }
        Ok(Self {
            calibration,
            reader,
            windows,
            polarities,
            scan_counts,
            frame_ids,
            next_frame: 0,
            frame: None,
            segments: Vec::new(),
            next_segment: 0,
            spectrum_index: 0,
            mz_converter: path.mz_converter().context("Missing TDF m/z calibration")?,
            im_converter: path
                .im_converter()
                .context("Missing TDF mobility calibration")?,
        })
    }

    pub fn spectrum_count(&self) -> Result<usize> {
        self.frame_ids.iter().try_fold(0usize, |total, id| {
            let count = *self
                .scan_counts
                .get(id)
                .context("Missing frame scan count")?;
            let intervals = self.windows.get(id);
            let starts: Vec<_> = intervals.into_iter().flatten().map(|w| w.start).collect();
            let ends: Vec<_> = intervals.into_iter().flatten().map(|w| w.end).collect();
            let n = segments(count, &starts, &ends, starts.len())?.len();
            total.checked_add(n).context("TDF spectrum count overflow")
        })
    }
    pub fn next_spectrum(&mut self) -> Result<Option<Spectrum>> {
        if self.next_segment >= self.segments.len() {
            if self.next_frame == self.frame_ids.len() {
                return Ok(None);
            }
            let mut frame = self.reader.get_frame(self.frame_ids[self.next_frame])?;
            if let Some(windows) = self.windows.get(&frame.index()) {
                let quadrupole = timsrust::core::QuadrupoleSettings {
                    index: frame.index(),
                    scan_starts: windows.iter().map(|w| w.start).collect(),
                    scan_ends: windows.iter().map(|w| w.end).collect(),
                    isolation_windows: windows
                        .iter()
                        .map(|w| {
                            timsrust::core::IsolationWindow::new_from_center(
                                w.mz.into(),
                                w.width.into(),
                                w.energy,
                            )
                        })
                        .collect(),
                };
                let info = frame.info();
                let updated = timsrust::core::FrameInfo::new(
                    Arc::new(quadrupole),
                    info.index(),
                    info.rt_in_seconds(),
                    info.intensity_correction_factor(),
                    info.acquisition_type(),
                    info.ms_level(),
                    info.window_group(),
                    info.cycle_index(),
                );
                frame.set_info(updated);
            }
            self.next_frame += 1;
            let ions = frame.ions();
            ensure!(!ions.scan_offsets().is_empty(), "Missing TDF scan offsets");
            ensure!(
                ions.tof_indices().len() == ions.intensities().len(),
                "TDF array length mismatch"
            );
            ensure!(
                ions.scan_offsets().first() == Some(&0)
                    && ions.scan_offsets().last() == Some(&frame.len()),
                "Invalid TDF scan endpoints"
            );
            ensure!(
                ions.scan_offsets().windows(2).all(|v| v[0] <= v[1]),
                "Invalid TDF scan offsets"
            );
            let q = frame.info().quadrupole_settings();
            self.segments = segments(
                ions.scan_count(),
                &q.scan_starts,
                &q.scan_ends,
                q.isolation_windows.len(),
            )?;
            self.frame = Some(frame);
            self.next_segment = 0;
        }
        let frame = self.frame.as_ref().context("Missing TDF frame")?;
        let (start, end) = self.segments[self.next_segment];
        self.next_segment += 1;
        let mut spectrum = spectrum(
            frame,
            start,
            end,
            self.spectrum_index,
            &self.mz_converter,
            &self.im_converter,
            self.calibration
                .get(&frame.index())
                .context("Missing frame calibration")?,
        )?;
        spectrum.description.polarity = self
            .polarities
            .get(&frame.index())
            .copied()
            .unwrap_or(ScanPolarity::Unknown);
        if let Some(window) = self
            .windows
            .get(&frame.index())
            .and_then(|windows| windows.iter().find(|w| w.start == start))
        {
            let precursor = spectrum
                .description
                .precursor
                .first_mut()
                .context("Missing TDF isolation window")?;
            if let Some(mz) = window.selected_mz {
                ensure!(mz.is_finite() && mz > 0.0, "Invalid selected precursor m/z");
                precursor.ions.push(SelectedIon {
                    mz,
                    charge: window.charge,
                    ..Default::default()
                });
            }
            if let Some(parent) = window.parent {
                let info = self.reader.get_info(parent)?;
                ensure!(
                    info.ms_level() == MSLevel::MS1 && parent < frame.index(),
                    "Invalid DDA parent frame"
                );
                let count = self
                    .scan_counts
                    .get(&parent)
                    .context("Missing parent scan count")?;
                precursor.precursor_id =
                    Some(format!("frame={parent} scanStart=0 scanEnd={count}"));
            }
        }
        self.spectrum_index += 1;
        Ok(Some(spectrum))
    }
}

fn segments(
    count: usize,
    starts: &[usize],
    ends: &[usize],
    windows: usize,
) -> Result<Vec<(usize, usize)>> {
    ensure!(count > 0, "TDF frame contains no mobility scans");
    ensure!(
        starts.len() == windows && ends.len() == windows,
        "Invalid TDF quadrupole arrays"
    );
    let mut intervals: Vec<_> = starts.iter().copied().zip(ends.iter().copied()).collect();
    intervals.sort_unstable();
    ensure!(
        intervals.iter().all(|&(a, b)| a < b && b <= count),
        "Invalid TDF quadrupole interval"
    );
    ensure!(
        intervals.windows(2).all(|v| v[0].1 <= v[1].0),
        "Overlapping TDF quadrupole intervals"
    );
    let mut boundaries = vec![0, count];
    for &(a, b) in &intervals {
        boundaries.extend([a, b]);
    }
    boundaries.sort_unstable();
    boundaries.dedup();
    Ok(boundaries.windows(2).map(|v| (v[0], v[1])).collect())
}

fn spectrum(
    frame: &Frame,
    start: usize,
    end: usize,
    index: usize,
    mz_converter: &timsrust::MzConverter,
    im_converter: &timsrust::ImConverter,
    calibration: &calibration::FrameCalibration,
) -> Result<Spectrum> {
    let ions = frame.ions();
    let mut points = Vec::with_capacity(ions.scan_offsets()[end] - ions.scan_offsets()[start]);
    for scan in start..end {
        let scan_index = ScanIndex::try_from(scan)?;
        let mobility = calibration
            .mobility(scan)
            .unwrap_or_else(|| f64::from(im_converter.convert(scan_index)));
        ensure!(
            mobility.is_finite() && mobility > 0.0,
            "Invalid calibrated TDF mobility"
        );
        for (tof, intensity) in ions.read_scan(scan) {
            let mz = calibration
                .mz(u32::from(tof))
                .unwrap_or_else(|| f64::from(mz_converter.convert(tof)));
            ensure!(mz.is_finite() && mz > 0.0, "Invalid calibrated TDF m/z");
            points.push((
                mz,
                f64::from(u32::from(intensity)),
                mobility,
                u32::from(tof) as i64,
                scan as i64,
            ));
        }
    }
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.4.cmp(&b.4)));
    let mz: Vec<_> = points.iter().map(|v| v.0).collect();
    let intensity: Vec<_> = points.iter().map(|v| v.1).collect();
    let mut arrays = arrays64(&mz, &intensity)?;
    let mut mobility = DataArray::from_name_and_type(
        &ArrayType::RawInverseReducedIonMobilityArray,
        BinaryDataArrayType::Float64,
    );
    mobility.unit = Unit::VoltSecondPerSquareCentimeter;
    let mut tof = DataArray::from_name_and_type(
        &ArrayType::NonStandardDataArray {
            name: Box::new("TDF TOF index".into()),
        },
        BinaryDataArrayType::Int64,
    );
    let mut scan_indices = DataArray::from_name_and_type(
        &ArrayType::NonStandardDataArray {
            name: Box::new("TDF scan index".into()),
        },
        BinaryDataArrayType::Int64,
    );
    for point in points {
        mobility.push(point.2)?;
        tof.push(point.3)?;
        scan_indices.push(point.4)?;
    }
    arrays.add(mobility);
    arrays.add(tof);
    arrays.add(scan_indices);
    let ms_level = match frame.info().ms_level() {
        MSLevel::MS1 => 1,
        MSLevel::MS2 => 2,
        _ => anyhow::bail!("Unknown TDF MS level"),
    };
    let mut description = SpectrumDescription {
        id: format!("frame={} scanStart={start} scanEnd={end}", frame.index()),
        index,
        ms_level,
        signal_continuity: SignalContinuity::Centroid,
        polarity: ScanPolarity::Unknown,
        ..Default::default()
    };
    description.params.push(Param::new_key_value(
        "TDF m/z calibration",
        calibration.mz_method.clone(),
    ));
    description.params.push(Param::new_key_value(
        "TDF mobility calibration",
        calibration.im_method.clone(),
    ));
    description.params.push(Param::new_key_value(
        "TDF calibration qualification",
        "experimental, one real DIA reference, no broad instrument or pressure-drift qualification",
    ));
    description.params.push(Param::new_key_value(
        "TDF acquisition mode",
        format!("{:?}", frame.info().acquisition_type()),
    ));
    description.params.push(Param::new_key_value(
        "TDF window group",
        format!("{:?}", frame.info().window_group()),
    ));
    description.params.push(Param::new_key_value(
        "TDF mobility scan begin",
        start as i64,
    ));
    description.params.push(Param::new_key_value(
        "TDF mobility scan end exclusive",
        end as i64,
    ));
    description.params.push(Param::new_key_value(
        "TDF representation",
        "raw mobility-resolved frame segment",
    ));
    description.params.push(Param::new_key_value(
        "TDF intensity scaling",
        "raw integer detector counts, no accumulation-time correction",
    ));
    description.params.push(Param::new_key_value(
        "TDF intensity correction factor",
        frame.info().intensity_correction_factor(),
    ));
    description.acquisition.scans.push(ScanEvent {
        start_time: frame.info().rt_in_seconds() / 60.0,
        ..Default::default()
    });
    if let Some(window) = frame
        .info()
        .quadrupole_settings()
        .get_isolation_window(start)
    {
        let lower = f64::from(window.lower());
        let upper = f64::from(window.upper());
        let ce = window.collision_energy();
        ensure!(
            lower.is_finite()
                && upper.is_finite()
                && lower > 0.0
                && upper >= lower
                && ce.is_finite()
                && ce >= 0.0,
            "Invalid TDF isolation metadata"
        );
        let mut precursor = Precursor {
            isolation_window: IsolationWindow::new(
                ((lower + upper) / 2.0) as f32,
                lower as f32,
                upper as f32,
                IsolationWindowState::Complete,
            ),
            ..Default::default()
        };
        precursor
            .activation
            .params
            .push(cv(1000045, "collision energy", ce, Unit::Electronvolt));
        description.precursor.push(precursor);
    } else if ms_level == 2 {
        description.params.push(Param::new_key_value(
            "TDF isolation metadata",
            "no quadrupole setting recorded for these mobility scans",
        ));
    }
    Ok(Spectrum::from_arrays_and_description(arrays, description))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn segments_preserve_gaps_and_boundaries() {
        assert_eq!(
            segments(10, &[2, 6], &[4, 9], 2).unwrap(),
            vec![(0, 2), (2, 4), (4, 6), (6, 9), (9, 10)]
        );
        assert_eq!(segments(10, &[], &[], 0).unwrap(), vec![(0, 10)]);
    }
    #[test]
    fn rejects_overlapping_or_invalid_windows() {
        assert!(segments(10, &[2, 3], &[5, 6], 2).is_err());
        assert!(segments(10, &[0], &[11], 1).is_err());
        assert!(segments(0, &[], &[], 0).is_err());
        assert!(segments(10, &[0], &[], 1).is_err());
    }
}
