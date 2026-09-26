//! Source-coefficient calibration for a restricted TDF model subset.
//! Equations are documented in timsrust-calibration 0.1.1 (Apache-2.0).
//! This implementation validates all inputs and never fits reference spectra.
use anyhow::{Context, Result, ensure};
use std::collections::HashMap;
use timsrust_reader::MetadataDatabase as Connection;

#[derive(Clone, Debug)]
pub(super) struct FrameCalibration {
    mz: Option<MzModel>,
    im: Option<ImModel>,
    pub mz_method: String,
    pub im_method: String,
}
#[derive(Clone, Debug)]
struct MzModel {
    scale: f64,
    timebase: f64,
    delay: f64,
    c0: f64,
}
#[derive(Clone, Debug)]
struct ImModel {
    c6: f64,
    c7: f64,
    offset: f64,
    slope: f64,
}
impl FrameCalibration {
    pub fn has_source_mz(&self) -> bool {
        self.mz.is_some()
    }
    pub fn has_source_mobility(&self) -> bool {
        self.im.is_some()
    }
    pub fn mz(&self, tof: u32) -> Option<f64> {
        self.mz.as_ref().map(|m| {
            let t = f64::from(tof) * m.timebase + m.delay - m.c0;
            m.scale * t * t / 1e12
        })
    }
    pub fn mobility(&self, scan: usize) -> Option<f64> {
        self.im
            .as_ref()
            .map(|m| 1.0 / (m.c6 + m.c7 / (m.offset + m.slope * scan as f64)))
    }
}
fn table_exists(db: &Connection, name: &str) -> Result<bool> {
    Ok(db
        .tables()?
        .iter()
        .any(|table| table.eq_ignore_ascii_case(name)))
}
use crate::readers::tdf_field as field;

fn finite(values: &[f64]) -> Result<()> {
    ensure!(
        values.iter().all(|x| x.is_finite()),
        "Non-finite TDF calibration coefficient"
    );
    Ok(())
}
fn mz_model(c: &[f64; 12], temperature: f64) -> Result<(Option<MzModel>, String)> {
    finite(c)?;
    finite(&[temperature])?;
    if c[0] != 1.0 || c[6] != 0.0 || c[9..].iter().any(|x| *x != 0.0) {
        return Ok((None, "acquisition-boundary approximation, unsupported source m/z model or nonzero higher-order/second-temperature terms".into()));
    }
    let scale = c[8] * (1.0 + c[5] * (c[3] - temperature) / 1e6);
    ensure!(
        c[1] > 0.0 && c[2] > c[7] && scale > 0.0 && scale.is_finite(),
        "Invalid TDF m/z calibration scale"
    );
    Ok((
        Some(MzModel {
            scale,
            timebase: c[1],
            delay: c[2],
            c0: c[7],
        }),
        "source MzCalibration ModelType=1, per-frame T1, zero dC2/C2/C3/C4".into(),
    ))
}
fn im_model(c: &[f64; 11]) -> Result<(Option<ImModel>, String)> {
    finite(c)?;
    if c[0] != 2.0 || c[6] != 1.0 {
        return Ok((
            None,
            "acquisition-boundary approximation, unsupported source mobility model".into(),
        ));
    }
    ensure!(
        c[2] > 0.0 && c[8] > 0.0,
        "Invalid TDF mobility calibration scale"
    );
    let slope = (c[4] - c[3]) / c[2];
    let offset = c[3] - slope * (c[5] + c[1]);
    ensure!(
        slope < 0.0 && offset.is_finite(),
        "Invalid TDF mobility calibration slope"
    );
    Ok((
        Some(ImModel {
            c6: c[7],
            c7: c[8],
            offset,
            slope,
        }),
        "source TimsCalibration ModelType=2, static coefficients, no pressure compensation".into(),
    ))
}

pub(super) fn read(db: &Connection) -> Result<HashMap<usize, FrameCalibration>> {
    let mut mz_rows = HashMap::new();
    let mut im_rows = HashMap::new();
    let has_mz = table_exists(db, "MzCalibration")?;
    let has_im = table_exists(db, "TimsCalibration")?;
    if !has_mz && !has_im {
        return db
            .table("Frames")?
            .into_iter()
            .map(|row| {
                Ok((
                    field(&row, "Id")?,
                    FrameCalibration {
                        mz: None,
                        im: None,
                        mz_method:
                            "acquisition-boundary approximation, no source MzCalibration table"
                                .into(),
                        im_method:
                            "acquisition-boundary approximation, no source TimsCalibration table"
                                .into(),
                    },
                ))
            })
            .collect();
    }
    if has_mz {
        for row in db.table("MzCalibration")? {
            let names = [
                "ModelType",
                "DigitizerTimebase",
                "DigitizerDelay",
                "T1",
                "T2",
                "dC1",
                "dC2",
                "C0",
                "C1",
                "C2",
                "C3",
                "C4",
            ];
            let mut c = [0.0; 12];
            for (value, name) in c.iter_mut().zip(names) {
                *value = field(&row, name)?;
            }
            mz_rows.insert(field::<usize>(&row, "Id")?, c);
        }
    }
    if has_im {
        for row in db.table("TimsCalibration")? {
            let names = [
                "ModelType",
                "C0",
                "C1",
                "C2",
                "C3",
                "C4",
                "C5",
                "C6",
                "C7",
                "C8",
                "C9",
            ];
            let mut c = [0.0; 11];
            for (value, name) in c.iter_mut().zip(names) {
                *value = field(&row, name)?;
            }
            im_rows.insert(field::<usize>(&row, "Id")?, c);
        }
    }
    let mut result = HashMap::new();
    for row in db.table("Frames")? {
        let frame: usize = field(&row, "Id")?;
        let mz_id: usize = field(&row, "MzCalibration")?;
        let im_id: usize = field(&row, "TimsCalibration")?;
        let temperature = field(&row, "T1")?;
        let scans: usize = field(&row, "NumScans")?;
        let (mz, mz_method) = if has_mz {
            mz_model(
                mz_rows
                    .get(&mz_id)
                    .context("Missing referenced TDF m/z calibration row")?,
                temperature,
            )?
        } else {
            (
                None,
                "acquisition-boundary approximation, no source MzCalibration table".into(),
            )
        };
        let (im, im_method) = if has_im {
            im_model(
                im_rows
                    .get(&im_id)
                    .context("Missing referenced TDF mobility calibration row")?,
            )?
        } else {
            (
                None,
                "acquisition-boundary approximation, no source TimsCalibration table".into(),
            )
        };
        let value = FrameCalibration {
            mz,
            im,
            mz_method,
            im_method,
        };
        if let Some(model) = &value.im {
            ensure!(scans > 0, "No mobility scans for TDF calibration");
            ensure!(
                model.offset + model.slope * (scans - 1) as f64 > 0.0,
                "Invalid TDF mobility voltage interval"
            );
            for scan in [0, scans - 1] {
                let mobility = value.mobility(scan).unwrap();
                ensure!(
                    mobility.is_finite() && mobility > 0.0,
                    "Invalid TDF mobility calibration interval"
                );
            }
        }
        result.insert(frame, value);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn database_links_each_frame_and_rejects_missing_rows() {
        let temp = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(temp.path().join("analysis.tdf")).unwrap();
        db.execute_batch("CREATE TABLE Frames(Id,MzCalibration,TimsCalibration,T1,NumScans);
          CREATE TABLE MzCalibration(Id,ModelType,DigitizerTimebase,DigitizerDelay,T1,T2,dC1,dC2,C0,C1,C2,C3,C4);
          CREATE TABLE TimsCalibration(Id,ModelType,C0,C1,C2,C3,C4,C5,C6,C7,C8,C9);
          INSERT INTO Frames VALUES(1,7,8,25.548975152547968,709),(2,7,8,26,709);
          INSERT INTO MzCalibration VALUES(7,1,0.2,25870,25.62513732863827,25.019305770074833,20,0,317.86417140238336,153159.143753129,0,0,0);
          INSERT INTO TimsCalibration VALUES(8,2,1,708,184.6926329874626,79.85061400603574,33.9622641509434,1,0.02186568239382029,130.77371041337875,12.906584206381972,2589.9498174445566);").unwrap();
        let models = read(&Connection::open(db.path().unwrap()).unwrap()).unwrap();
        let a = models.get(&1).unwrap();
        assert!((a.mz(100000).unwrap() - 317.80525993456973).abs() < 1e-9);
        assert!((a.mobility(400).unwrap() - 0.9776020176662134).abs() < 1e-12);
        assert!(a.mz(100000).unwrap() > models.get(&2).unwrap().mz(100000).unwrap());
        db.execute("UPDATE Frames SET MzCalibration=99 WHERE Id=2", [])
            .unwrap();
        assert!(read(&Connection::open(db.path().unwrap()).unwrap()).is_err());
    }
    #[test]
    fn synthetic_without_calibration_tables_stays_explicitly_approximate() {
        let temp = tempfile::tempdir().unwrap();
        let db = rusqlite::Connection::open(temp.path().join("analysis.tdf")).unwrap();
        db.execute_batch("CREATE TABLE Frames(Id); INSERT INTO Frames VALUES(1);")
            .unwrap();
        let models = read(&Connection::open(db.path().unwrap()).unwrap()).unwrap();
        assert!(models[&1].mz(100).is_none());
        assert!(models[&1].mobility(100).is_none());
        assert!(models[&1].mz_method.contains("approximation"));
    }
    #[test]
    fn source_model_uses_frame_temperature_and_rejects_unsupported_terms() {
        let mut c = [
            1.0,
            0.2,
            25870.0,
            25.62513732863827,
            25.019305770074833,
            20.0,
            0.0,
            317.86417140238336,
            153159.143753129,
            0.0,
            0.0,
            0.0,
        ];
        let (a, _) = mz_model(&c, 25.548975152547968).unwrap();
        let (b, _) = mz_model(&c, 26.0).unwrap();
        assert!(a.unwrap().scale > b.unwrap().scale);
        c[6] = -3.7;
        assert!(mz_model(&c, 25.0).unwrap().0.is_none());
        c[6] = 0.0;
        c[10] = 0.001;
        assert!(mz_model(&c, 25.0).unwrap().0.is_none());
        c[10] = 0.0;
        c[8] = f64::NAN;
        assert!(mz_model(&c, 25.0).is_err());
    }
    #[test]
    fn mobility_rejects_degenerate_models() {
        let mut c = [
            2.0,
            1.0,
            708.0,
            184.6926329874626,
            79.85061400603574,
            33.9622641509434,
            1.0,
            0.02186568239382029,
            130.77371041337875,
            12.906584206381972,
            2589.9498174445566,
        ];
        assert!(im_model(&c).unwrap().0.is_some());
        c[2] = 0.0;
        assert!(im_model(&c).is_err());
        c[2] = 708.0;
        c[0] = 99.0;
        assert!(im_model(&c).unwrap().0.is_none());
    }
}
