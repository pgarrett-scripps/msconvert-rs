// Ported from ProteoWizard pwiz/data/msdata/mz5/ReferenceRead_mz5.cpp, the reading functions
// of pwiz/data/msdata/mz5/Datastructures_mz5.cpp, pwiz/data/msdata/Serializer_mz5.cpp (read),
// pwiz/data/msdata/SpectrumList_mz5.cpp, ChromatogramList_mz5.cpp and
// DefaultReaderList.cpp (Reader_mz5) at ed8dc8a (Apache-2.0). See NOTICE.

//! mz5 reader.
//!
//! Faithful to pwiz, including its quirks: contacts are read twice (pwiz's
//! `ReferenceRead_mz5::fill` reads the `Contact` dataset in two identical blocks), a
//! component list comes back as all sources, then analyzers, then detectors, and a
//! cvParam's term is rebuilt from `prefix:%07lu` (so terms whose accession is not a 7-digit
//! number do not round-trip).

use super::connection::{Connection, DataSet};
use super::types::*;
use crate::h5::HDF5_SIGNATURE;
use msc_io::{Error as IoError, Reader, ReaderConfig, Result as IoResult};
use msc_model::cv::{CVID, CVID_Unknown, cv_term_info_by_id};
use msc_model::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

fn rt(m: impl Into<String>) -> msc_model::Error {
    msc_model::Error::Runtime(m.into())
}

/// pwiz `Reader_mz5`.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReaderMz5;

impl Reader for ReaderMz5 {
    /// pwiz `Reader_mz5::getType()`.
    fn type_name(&self) -> &'static str {
        "MZ5"
    }

    /// The HDF5 signature, then a file the mz5 connection accepts (a `FileInformation` or
    /// `Run` dataset).
    fn identify(&self, path: &str, head: &[u8]) -> Option<&'static str> {
        if head.len() < HDF5_SIGNATURE.len() || head[..HDF5_SIGNATURE.len()] != HDF5_SIGNATURE {
            return None;
        }
        Connection::open(path).ok().map(|_| "MZ5")
    }

    fn read(
        &self,
        path: &str,
        _head: &[u8],
        run_index: usize,
        _config: &ReaderConfig,
    ) -> IoResult<MSData> {
        if run_index != 0 {
            return Err(IoError::Unsupported(
                "[Reader_mz5::read] multiple runs not supported, yet...".into(),
            ));
        }
        let mut msd = read_mz5(Path::new(path))?;
        // the file-level ids can't be empty (bfs::basename: name without its last extension)
        if msd.id.is_empty() || msd.run.id.is_empty() {
            let stem = Path::new(path)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            msd.id = stem.clone();
            msd.run.id = stem;
        }
        Ok(msd)
    }
}

/// pwiz `ReferenceRead_mz5`: the shared parameter tables and the file-level lists.
struct RefRead {
    cvrefs: Vec<(String, u32)>,
    cvid_cache: Mutex<HashMap<u32, CVID>>,
    cv_params: Vec<CVParamMZ5>,
    usr_params: Vec<UserParamMZ5>,
    ref_params: Vec<RefMZ5>,
    param_groups: Vec<ParamGroupPtr>,
    source_files: Vec<SourceFilePtr>,
    samples: Vec<SamplePtr>,
    software: Vec<SoftwarePtr>,
    scan_settings: Vec<ScanSettingsPtr>,
    instruments: Vec<InstrumentConfigurationPtr>,
    data_processing: Vec<DataProcessingPtr>,
    spectrum_ids: HashMap<u32, String>,
    minor_version: u16,
}

impl RefRead {
    /// pwiz `getCVID`.
    fn cvid(&self, index: u32) -> CVID {
        let Some((prefix, acc)) = self.cvrefs.get(index as usize) else {
            return CVID_Unknown;
        };
        let mut cache = self.cvid_cache.lock().unwrap_or_else(|e| e.into_inner());
        *cache.entry(index).or_insert_with(|| {
            cv_term_info_by_id(&format!("{prefix}:{acc:07}"))
                .map(|t| t.cvid)
                .unwrap_or(CVID_Unknown)
        })
    }

    /// pwiz `ReferenceRead_mz5::fill(cv, user, groups, ...)`: replaces each non-empty range.
    fn fill(&self, pc: &mut ParamContainer, pl: &ParamListMZ5) -> msc_model::Result<()> {
        if pl.cv_end != pl.cv_start {
            let (s, e) = (pl.cv_start as usize, pl.cv_end as usize);
            if self.cv_params.len() < e || s > e {
                return Err(rt("ParamListHelper: cvParam out of range"));
            }
            pc.cv_params = self.cv_params[s..e]
                .iter()
                .map(|p| CVParam {
                    cvid: self.cvid(p.type_cv_ref_id),
                    value: from_fixed(&p.value),
                    units: self.cvid(p.unit_cv_ref_id),
                })
                .collect();
        }
        if pl.usr_end != pl.usr_start {
            let (s, e) = (pl.usr_start as usize, pl.usr_end as usize);
            if self.usr_params.len() < e || s > e {
                return Err(rt("ParamListHelper: userParam out of range"));
            }
            pc.user_params = self.usr_params[s..e]
                .iter()
                .map(|p| UserParam {
                    name: from_fixed(&p.name),
                    value: from_fixed(&p.value),
                    type_: from_fixed(&p.type_),
                    units: self.cvid(p.unit_cv_ref_id),
                })
                .collect();
        }
        if pl.ref_end != pl.ref_start {
            let (s, e) = (pl.ref_start as usize, pl.ref_end as usize);
            if self.ref_params.len() < e || s > e {
                return Err(rt("ParamListHelper: refParam out of range"));
            }
            pc.param_group_ptrs = self.ref_params[s..e]
                .iter()
                .map(|r| {
                    self.param_groups
                        .get(r.ref_id as usize)
                        .cloned()
                        .ok_or_else(|| rt("ReferenceRead_mz5::getParamGroupPtr: out of range"))
                })
                .collect::<msc_model::Result<_>>()?;
        }
        Ok(())
    }

    fn params(&self, pl: &ParamListMZ5) -> msc_model::Result<ParamContainer> {
        let mut pc = ParamContainer::default();
        self.fill(&mut pc, pl)?;
        Ok(pc)
    }

    fn get<T: Clone>(list: &[T], r: RefMZ5) -> Option<T> {
        if r.ref_id == NO_REF {
            None
        } else {
            list.get(r.ref_id as usize).cloned()
        }
    }

    fn dp(&self, r: RefMZ5) -> Option<DataProcessingPtr> {
        Self::get(&self.data_processing, r)
    }
    fn sf(&self, r: RefMZ5) -> Option<SourceFilePtr> {
        Self::get(&self.source_files, r)
    }
    fn spectrum_id(&self, r: RefMZ5) -> String {
        if r.ref_id == NO_REF {
            return String::new();
        }
        self.spectrum_ids
            .get(&r.ref_id)
            .cloned()
            .unwrap_or_default()
    }

    /// pwiz `PrecursorMZ5::fillPrecursor`.
    fn precursor(&self, p: &Precursor5) -> msc_model::Result<Precursor> {
        let mut out = Precursor::default();
        if self.minor_version >= 10 {
            self.fill(&mut out.params, &p.params)?;
        }
        self.fill(&mut out.activation.params, &p.activation)?;
        self.fill(&mut out.isolation_window.params, &p.isolation_window)?;
        out.spectrum_id = self.spectrum_id(p.spectrum);
        out.source_file_ptr = self.sf(p.source_file);
        out.external_spectrum_id = p.external_spectrum_id.clone();
        for si in &p.selected_ions {
            out.selected_ions.push(SelectedIon {
                params: self.params(si)?,
            });
        }
        Ok(out)
    }
}

/// Owned copy of a `PrecursorMZ5`.
struct Precursor5 {
    external_spectrum_id: String,
    params: ParamListMZ5,
    activation: ParamListMZ5,
    isolation_window: ParamListMZ5,
    selected_ions: Vec<ParamListMZ5>,
    spectrum: RefMZ5,
    source_file: RefMZ5,
}

impl Precursor5 {
    unsafe fn from(p: &PrecursorMZ5) -> Precursor5 {
        unsafe {
            Precursor5 {
                external_spectrum_id: from_c(p.external_spectrum_id),
                params: p.params,
                activation: p.activation,
                isolation_window: p.isolation_window,
                selected_ions: p.selected_ions.slice::<ParamListMZ5>().to_vec(),
                spectrum: p.spectrum_ref_id,
                source_file: p.source_file_ref_id,
            }
        }
    }
}

struct Scan5 {
    external_spectrum_id: String,
    params: ParamListMZ5,
    windows: Vec<ParamListMZ5>,
    instrument: RefMZ5,
    source_file: RefMZ5,
    spectrum: RefMZ5,
}

/// Owned copy of a `SpectrumMZ5`.
struct Spectrum5 {
    id: String,
    spot_id: String,
    params: ParamListMZ5,
    scan_list_params: ParamListMZ5,
    scans: Vec<Scan5>,
    precursors: Vec<Precursor5>,
    products: Vec<ParamListMZ5>,
    dp: RefMZ5,
    source_file: RefMZ5,
    index: u32,
}

/// Owned copy of a `ChromatogramMZ5`.
struct Chromatogram5 {
    id: String,
    params: ParamListMZ5,
    precursor: Precursor5,
    product_isolation_window: ParamListMZ5,
    dp: RefMZ5,
    index: u32,
}

fn ranges(index: &[u32]) -> Vec<(u64, u64)> {
    // mz5 writes these as 32 bit values, so deal with overflow
    let mut out = Vec::with_capacity(index.len());
    let (mut last, mut correction) = (0u64, 0u64);
    for &v in index {
        let mut current = v as u64 + correction;
        if last > current {
            correction += 0x1_0000_0000;
            current = v as u64 + correction;
        }
        out.push((last, current));
        last = current;
    }
    out
}

/// pwiz `SpectrumList_mz5`.
pub struct SpectrumListMz5 {
    rref: Arc<RefRead>,
    conn: Arc<Mutex<Connection>>,
    dp: Option<DataProcessingPtr>,
    spectra: Vec<Spectrum5>,
    bins: Vec<BinaryDataMZ5>,
    ranges: Vec<(u64, u64)>,
    identities: Vec<SpectrumIdentity>,
    id_map: HashMap<String, usize>,
    spot_map: HashMap<String, IndexList>,
}

impl SpectrumList for SpectrumListMz5 {
    fn size(&self) -> usize {
        self.spectra.len()
    }
    fn spectrum_identity(&self, index: usize) -> msc_model::Result<&SpectrumIdentity> {
        self.identities.get(index).ok_or_else(|| {
            msc_model::Error::OutOfRange(
                "[SpectrumList_mz5Impl::spectrumIdentity()] out of range".into(),
            )
        })
    }
    fn find(&self, id: &str) -> usize {
        self.id_map.get(id).copied().unwrap_or(self.size())
    }
    fn find_spot_id(&self, spot_id: &str) -> IndexList {
        self.spot_map.get(spot_id).cloned().unwrap_or_default()
    }
    fn spectrum(&self, index: usize, get_binary_data: bool) -> msc_model::Result<SpectrumPtr> {
        let s5 = self.spectra.get(index).ok_or_else(|| {
            msc_model::Error::OutOfRange("[SpectrumList_mz5Impl::spectrum()] out of range".into())
        })?;
        let r = &self.rref;
        let mut s = Spectrum::default();
        if !s5.id.is_empty() {
            s.identity.id = s5.id.clone();
        }
        s.identity.spot_id = s5.spot_id.clone();
        s.identity.index = s5.index as usize;
        s.data_processing_ptr = r.dp(s5.dp);
        s.source_file_ptr = r.sf(s5.source_file);
        r.fill(&mut s.params, &s5.params)?;
        for p in &s5.precursors {
            s.precursors.push(r.precursor(p)?);
        }
        for p in &s5.products {
            s.products.push(Product {
                isolation_window: IsolationWindow {
                    params: r.params(p)?,
                },
            });
        }
        for sc in &s5.scans {
            let mut scan = Scan::default();
            r.fill(&mut scan.params, &sc.params)?;
            for w in &sc.windows {
                scan.scan_windows.push(ScanWindow {
                    params: r.params(w)?,
                });
            }
            scan.instrument_configuration_ptr = RefRead::get(&r.instruments, sc.instrument);
            scan.source_file_ptr = r.sf(sc.source_file);
            scan.spectrum_id = r.spectrum_id(sc.spectrum);
            scan.external_spectrum_id = sc.external_spectrum_id.clone();
            s.scan_list.scans.push(scan);
        }
        r.fill(&mut s.scan_list.params, &s5.scan_list_params)?;
        let (start, end) = self.ranges[index];
        s.default_array_length = (end - start) as usize;
        if get_binary_data && !self.bins[index].empty() {
            let (mz, inten) = {
                let mut c = self.conn.lock().unwrap_or_else(|e| e.into_inner());
                (
                    c.get_data(DataSet::SpectrumMZ, start, end)
                        .map_err(|e| rt(e.to_string()))?,
                    c.get_data(DataSet::SpectrumIntensity, start, end)
                        .map_err(|e| rt(e.to_string()))?,
                )
            };
            s.set_mz_intensity_arrays(&mz, &inten, CVID_Unknown)?;
            let b = &self.bins[index];
            let x = s.get_mz_array().expect("set above");
            let y = s.get_intensity_array().expect("set above");
            let xi = s
                .binary_data_array_ptrs
                .iter()
                .position(|a| Arc::ptr_eq(a, &x));
            let yi = s
                .binary_data_array_ptrs
                .iter()
                .position(|a| Arc::ptr_eq(a, &y));
            drop((x, y));
            if let Some(xi) = xi {
                let a = Arc::make_mut(&mut s.binary_data_array_ptrs[xi]);
                r.fill(&mut a.params, &b.x_params)?;
                if b.x_dp.ref_id != NO_REF {
                    a.data_processing_ptr = r.dp(b.x_dp);
                }
            }
            if let Some(yi) = yi {
                let a = Arc::make_mut(&mut s.binary_data_array_ptrs[yi]);
                r.fill(&mut a.params, &b.y_params)?;
                if b.y_dp.ref_id != NO_REF {
                    a.data_processing_ptr = r.dp(b.y_dp);
                }
            }
        }
        Ok(Arc::new(s))
    }
    fn data_processing_ptr(&self) -> Option<DataProcessingPtr> {
        self.dp.clone()
    }
}

/// pwiz `ChromatogramList_mz5`.
pub struct ChromatogramListMz5 {
    rref: Arc<RefRead>,
    conn: Arc<Mutex<Connection>>,
    dp: Option<DataProcessingPtr>,
    chromatograms: Vec<Chromatogram5>,
    bins: Vec<BinaryDataMZ5>,
    ranges: Vec<(u64, u64)>,
    identities: Vec<ChromatogramIdentity>,
    id_map: HashMap<String, usize>,
}

impl ChromatogramList for ChromatogramListMz5 {
    fn size(&self) -> usize {
        self.chromatograms.len()
    }
    fn chromatogram_identity(&self, index: usize) -> msc_model::Result<&ChromatogramIdentity> {
        self.identities.get(index).ok_or_else(|| {
            msc_model::Error::OutOfRange(
                "ChromatogramList_mz5Impl::chromatogramIdentity() out of range".into(),
            )
        })
    }
    fn find(&self, id: &str) -> usize {
        self.id_map.get(id).copied().unwrap_or(self.size())
    }
    fn chromatogram(
        &self,
        index: usize,
        get_binary_data: bool,
    ) -> msc_model::Result<ChromatogramPtr> {
        let c5 = self.chromatograms.get(index).ok_or_else(|| {
            msc_model::Error::OutOfRange(
                "ChromatogramList_mz5Impl::chromatogram() out of range".into(),
            )
        })?;
        let r = &self.rref;
        let mut c = Chromatogram::default();
        if !c5.id.is_empty() {
            c.identity.id = c5.id.clone();
        }
        c.identity.index = c5.index as usize;
        r.fill(&mut c.params, &c5.params)?;
        c.data_processing_ptr = r.dp(c5.dp);
        c.precursor = r.precursor(&c5.precursor)?;
        r.fill(
            &mut c.product.isolation_window.params,
            &c5.product_isolation_window,
        )?;
        let (start, end) = self.ranges[index];
        c.default_array_length = (end - start) as usize;
        if get_binary_data && !self.bins[index].empty() {
            let (time, inten) = {
                let mut k = self.conn.lock().unwrap_or_else(|e| e.into_inner());
                (
                    k.get_data(DataSet::ChomatogramTime, start, end)
                        .map_err(|e| rt(e.to_string()))?,
                    k.get_data(DataSet::ChromatogramIntensity, start, end)
                        .map_err(|e| rt(e.to_string()))?,
                )
            };
            c.set_time_intensity_arrays(&time, &inten, CVID_Unknown, CVID_Unknown)?;
            let b = &self.bins[index];
            for (is_x, pl, dp) in [(true, &b.x_params, b.x_dp), (false, &b.y_params, b.y_dp)] {
                let target = if is_x {
                    msc_model::cv::MS_time_array
                } else {
                    msc_model::cv::MS_intensity_array
                };
                if let Some(i) = c
                    .binary_data_array_ptrs
                    .iter()
                    .position(|a| a.has_cv_param(target))
                {
                    let a = Arc::make_mut(&mut c.binary_data_array_ptrs[i]);
                    r.fill(&mut a.params, pl)?;
                    if dp.ref_id != NO_REF {
                        a.data_processing_ptr = r.dp(dp);
                    }
                }
            }
        }
        Ok(Arc::new(c))
    }
    fn data_processing_ptr(&self) -> Option<DataProcessingPtr> {
        self.dp.clone()
    }
}

fn err(e: msc_model::Error) -> IoError {
    match e {
        msc_model::Error::Runtime(m) => IoError::Malformed(m),
        other => IoError::Model(other),
    }
}

/// Reads a whole compound dataset, converts each element with `f`, then frees its
/// variable-length memory.
fn read_all<T: Copy, U>(
    conn: &Connection,
    v: DataSet,
    t: hdf5_sys::h5i::hid_t,
    mut f: impl FnMut(&T) -> IoResult<U>,
) -> IoResult<Vec<U>> {
    if !conn.fields.contains_key(&v) {
        return Ok(Vec::new());
    }
    let mut raw: Vec<T> = conn.read_dataset(v, t)?;
    let out: IoResult<Vec<U>> = raw.iter().map(&mut f).collect();
    Connection::reclaim(t, &mut raw);
    out
}

/// pwiz `Serializer_mz5::read`: metadata eagerly, spectra and chromatograms lazily.
pub fn read_mz5(path: &Path) -> IoResult<MSData> {
    let path_str = path.to_string_lossy().into_owned();
    let conn = Connection::open(&path_str)?;
    let mut msd = MSData::new();
    let t = &conn.types;

    msd.cvs = read_all(
        &conn,
        DataSet::ControlledVocabulary,
        t.cont_vocab.id(),
        |c: &ContVocabMZ5| unsafe {
            Ok(CV {
                id: from_c(c.id),
                uri: from_c(c.uri),
                full_name: from_c(c.fullname),
                version: from_c(c.version),
            })
        },
    )?;
    let cvrefs = read_all(
        &conn,
        DataSet::CVReference,
        t.cv_ref.id(),
        |c: &CVRefMZ5| unsafe { Ok((from_c(c.prefix), c.accession)) },
    )?;
    let cv_params = read_all(
        &conn,
        DataSet::CVParam,
        t.cv_param.id(),
        |c: &CVParamMZ5| Ok(*c),
    )?;
    let usr_params = read_all(
        &conn,
        DataSet::UserParam,
        t.user_param.id(),
        |c: &UserParamMZ5| Ok(*c),
    )?;
    let ref_params = read_all(&conn, DataSet::RefParam, t.ref_.id(), |c: &RefMZ5| Ok(*c))?;

    let mut r = RefRead {
        cvrefs,
        cvid_cache: Mutex::new(HashMap::new()),
        cv_params,
        usr_params,
        ref_params,
        param_groups: Vec::new(),
        source_files: Vec::new(),
        samples: Vec::new(),
        software: Vec::new(),
        scan_settings: Vec::new(),
        instruments: Vec::new(),
        data_processing: Vec::new(),
        spectrum_ids: HashMap::new(),
        minor_version: conn.file_info.minor_version,
    };

    let pgs = read_all(
        &conn,
        DataSet::ParamGroups,
        t.param_group.id(),
        |g: &ParamGroupMZ5| unsafe { Ok((from_c(g.id), g.params)) },
    )?;
    for (id, pl) in pgs {
        let mut g = ParamGroup::new(id);
        r.fill(&mut g.params, &pl).map_err(err)?;
        r.param_groups.push(Arc::new(g));
    }
    msd.param_group_ptrs = r.param_groups.clone();

    // pwiz reads the Contact dataset twice
    let contacts = read_all(
        &conn,
        DataSet::Contact,
        t.param_list.id(),
        |p: &ParamListMZ5| Ok(*p),
    )?;
    for _ in 0..2 {
        for pl in &contacts {
            msd.file_description.contacts.push(Contact {
                params: r.params(pl).map_err(err)?,
            });
        }
    }
    let fc = read_all(
        &conn,
        DataSet::FileContent,
        t.param_list.id(),
        |p: &ParamListMZ5| Ok(*p),
    )?;
    if let Some(pl) = fc.first() {
        r.fill(&mut msd.file_description.file_content.params, pl)
            .map_err(err)?;
    }

    let sfs = read_all(
        &conn,
        DataSet::SourceFiles,
        t.source_file.id(),
        |s: &SourceFileMZ5| unsafe {
            Ok((from_c(s.id), from_c(s.location), from_c(s.name), s.params))
        },
    )?;
    for (id, location, name, pl) in sfs {
        let mut sf = SourceFile::new(id, name, location);
        r.fill(&mut sf.params, &pl).map_err(err)?;
        r.source_files.push(Arc::new(sf));
    }
    msd.file_description.source_file_ptrs = r.source_files.clone();

    let sws = read_all(
        &conn,
        DataSet::Software,
        t.software.id(),
        |s: &SoftwareMZ5| unsafe { Ok((from_c(s.id), from_c(s.version), s.params)) },
    )?;
    for (id, version, pl) in sws {
        let mut sw = Software::new(id);
        sw.version = version;
        r.fill(&mut sw.params, &pl).map_err(err)?;
        r.software.push(Arc::new(sw));
    }
    msd.software_ptrs = r.software.clone();

    let dps = read_all(
        &conn,
        DataSet::DataProcessing,
        t.data_processing.id(),
        |d: &DataProcessingMZ5| unsafe {
            Ok((
                from_c(d.id),
                d.methods.slice::<ProcessingMethodMZ5>().to_vec(),
            ))
        },
    )?;
    for (id, methods) in dps {
        let mut dp = DataProcessing::new(id);
        for m in methods {
            let mut pm = ProcessingMethod {
                order: m.order as i32,
                software_ptr: RefRead::get(&r.software, m.software_ref_id),
                ..Default::default()
            };
            r.fill(&mut pm.params, &m.params).map_err(err)?;
            dp.processing_methods.push(pm);
        }
        r.data_processing.push(Arc::new(dp));
    }
    msd.data_processing_ptrs = r.data_processing.clone();

    let samples = read_all(
        &conn,
        DataSet::Samples,
        t.sample.id(),
        |s: &SampleMZ5| unsafe { Ok((from_c(s.id), from_c(s.name), s.params)) },
    )?;
    for (id, name, pl) in samples {
        let mut s = Sample::new(id, name);
        r.fill(&mut s.params, &pl).map_err(err)?;
        r.samples.push(Arc::new(s));
    }
    msd.sample_ptrs = r.samples.clone();

    let sss = read_all(
        &conn,
        DataSet::ScanSetting,
        t.scan_setting.id(),
        |s: &ScanSettingMZ5| unsafe {
            Ok((
                from_c(s.id),
                s.source_file_ids.slice::<RefMZ5>().to_vec(),
                s.targets.slice::<ParamListMZ5>().to_vec(),
            ))
        },
    )?;
    for (id, sf_refs, targets) in sss {
        let mut ss = ScanSettings::new(id);
        for sr in sf_refs {
            ss.source_file_ptrs
                .push(
                    r.source_files
                        .get(sr.ref_id as usize)
                        .cloned()
                        .ok_or_else(|| {
                            IoError::Malformed(
                                "ReferenceRead_mz5::getSourceFilePtr: out of range".into(),
                            )
                        })?,
                );
        }
        for tl in targets {
            ss.targets.push(Target {
                params: r.params(&tl).map_err(err)?,
            });
        }
        r.scan_settings.push(Arc::new(ss));
    }
    msd.scan_settings_ptrs = r.scan_settings.clone();

    type Ic5 = (String, ParamListMZ5, [Vec<ComponentMZ5>; 3], RefMZ5, RefMZ5);
    let ics = read_all(
        &conn,
        DataSet::InstrumentConfiguration,
        t.instrument_configuration.id(),
        |i: &InstrumentConfigurationMZ5| -> IoResult<Ic5> {
            unsafe {
                Ok((
                    from_c(i.id),
                    i.params,
                    [
                        i.components.sources.slice::<ComponentMZ5>().to_vec(),
                        i.components.analyzers.slice::<ComponentMZ5>().to_vec(),
                        i.components.detectors.slice::<ComponentMZ5>().to_vec(),
                    ],
                    i.scan_setting_ref_id,
                    i.software_ref_id,
                ))
            }
        },
    )?;
    for (id, pl, comps, ss, sw) in ics {
        let mut ic = InstrumentConfiguration::new(id);
        r.fill(&mut ic.params, &pl).map_err(err)?;
        ic.scan_settings_ptr = RefRead::get(&r.scan_settings, ss);
        ic.software_ptr = RefRead::get(&r.software, sw);
        for (list, type_) in comps.iter().zip([
            ComponentType::Source,
            ComponentType::Analyzer,
            ComponentType::Detector,
        ]) {
            for c in list {
                let mut comp = Component::new(type_, c.order as i32);
                r.fill(&mut comp.params, &c.params).map_err(err)?;
                ic.component_list.push(comp);
            }
        }
        r.instruments.push(Arc::new(ic));
    }
    msd.instrument_configuration_ptrs = r.instruments.clone();

    let mut default_spectrum_dp = NO_REF;
    let mut default_chromatogram_dp = NO_REF;
    type Run5 = (String, String, String, String, ParamListMZ5, [RefMZ5; 5]);
    let runs = read_all(
        &conn,
        DataSet::Run,
        t.run.id(),
        |x: &RunMZ5| -> IoResult<Run5> {
            unsafe {
                Ok((
                    from_c(x.id),
                    from_c(x.start_time_stamp),
                    from_c(x.fid),
                    from_c(x.facc),
                    x.params,
                    [
                        x.default_spectrum_dp,
                        x.default_chromatogram_dp,
                        x.default_instrument,
                        x.source_file,
                        x.sample,
                    ],
                ))
            }
        },
    )?;
    if let Some((id, start, fid, facc, pl, refs)) = runs.into_iter().next() {
        if !id.is_empty() {
            msd.run.id = id;
        }
        msd.run.start_time_stamp = start;
        r.fill(&mut msd.run.params, &pl).map_err(err)?;
        msd.run.default_source_file_ptr = r.sf(refs[3]);
        msd.run.default_instrument_configuration_ptr = RefRead::get(&r.instruments, refs[2]);
        msd.run.sample_ptr = RefRead::get(&r.samples, refs[4]);
        msd.id = fid;
        msd.accession = facc;
        default_spectrum_dp = refs[0].ref_id;
        default_chromatogram_dp = refs[1].ref_id;
    }

    // spectrum metadata (pwiz: read once for the index pairs, again by the list)
    let spectra = read_all(
        &conn,
        DataSet::SpectrumMetaData,
        t.spectrum.id(),
        |s: &SpectrumMZ5| unsafe {
            let scans = s
                .scan_list
                .scans
                .slice::<ScanMZ5>()
                .iter()
                .map(|sc| Scan5 {
                    external_spectrum_id: from_c(sc.external_spectrum_id),
                    params: sc.params,
                    windows: sc.scan_windows.slice::<ParamListMZ5>().to_vec(),
                    instrument: sc.instrument_configuration_ref_id,
                    source_file: sc.source_file_ref_id,
                    spectrum: sc.spectrum_ref_id,
                })
                .collect();
            Ok(Spectrum5 {
                id: from_c(s.id),
                spot_id: from_c(s.spot_id),
                params: s.params,
                scan_list_params: s.scan_list.params,
                scans,
                precursors: s
                    .precursors
                    .slice::<PrecursorMZ5>()
                    .iter()
                    .map(|p| Precursor5::from(p))
                    .collect(),
                products: s.products.slice::<ParamListMZ5>().to_vec(),
                dp: s.data_processing_ref_id,
                source_file: s.source_file_ref_id,
                index: s.index,
            })
        },
    )?;
    for s in &spectra {
        r.spectrum_ids
            .entry(s.index)
            .or_insert_with(|| s.id.clone());
    }
    let spectrum_bins = read_all(
        &conn,
        DataSet::SpectrumBinaryMetaData,
        t.binary_data.id(),
        |b: &BinaryDataMZ5| Ok(*b),
    )?;
    let chromatograms = read_all(
        &conn,
        DataSet::ChromatogramMetaData,
        t.chromatogram.id(),
        |c: &ChromatogramMZ5| unsafe {
            Ok(Chromatogram5 {
                id: from_c(c.id),
                params: c.params,
                precursor: Precursor5::from(&c.precursor),
                product_isolation_window: c.product_isolation_window,
                dp: c.data_processing_ref_id,
                index: c.index,
            })
        },
    )?;
    let chromatogram_bins = read_all(
        &conn,
        DataSet::ChromatogramBinaryMetaData,
        t.binary_data.id(),
        |b: &BinaryDataMZ5| Ok(*b),
    )?;
    let ulong = crate::h5::t_ulong();
    let spectrum_index: Vec<u32> = if conn.fields.contains_key(&DataSet::SpectrumIndex) {
        conn.read_dataset(DataSet::SpectrumIndex, ulong)?
    } else {
        Vec::new()
    };
    let chromatogram_index: Vec<u32> = if conn.fields.contains_key(&DataSet::ChromatogramIndex) {
        conn.read_dataset(DataSet::ChromatogramIndex, ulong)?
    } else {
        Vec::new()
    };
    let has_spectra = conn.fields.contains_key(&DataSet::SpectrumMetaData);
    let has_chromatograms = conn.fields.contains_key(&DataSet::ChromatogramMetaData);

    if spectra.len() != spectrum_bins.len() || spectra.len() != spectrum_index.len() {
        return Err(IoError::Malformed(format!(
            "[mz5] {} spectra, {} binary metadata entries and {} index entries",
            spectra.len(),
            spectrum_bins.len(),
            spectrum_index.len()
        )));
    }
    if chromatograms.len() != chromatogram_bins.len()
        || chromatograms.len() != chromatogram_index.len()
    {
        return Err(IoError::Malformed(format!(
            "[mz5] {} chromatograms, {} binary metadata entries and {} index entries",
            chromatograms.len(),
            chromatogram_bins.len(),
            chromatogram_index.len()
        )));
    }

    let rref = Arc::new(r);
    let conn = Arc::new(Mutex::new(conn));
    if has_spectra {
        let identities: Vec<SpectrumIdentity> = spectra
            .iter()
            .map(|s| SpectrumIdentity {
                index: s.index as usize,
                id: s.id.clone(),
                spot_id: s.spot_id.clone(),
                ..Default::default()
            })
            .collect();
        let mut id_map = HashMap::new();
        let mut spot_map: HashMap<String, IndexList> = HashMap::new();
        for (i, si) in identities.iter().enumerate() {
            id_map.entry(si.id.clone()).or_insert(i);
            if !si.spot_id.is_empty() {
                spot_map.entry(si.spot_id.clone()).or_default().push(i);
            }
        }
        msd.run.spectrum_list_ptr = Some(Arc::new(SpectrumListMz5 {
            dp: rref.dp(RefMZ5 {
                ref_id: default_spectrum_dp,
            }),
            rref: rref.clone(),
            conn: conn.clone(),
            ranges: ranges(&spectrum_index),
            spectra,
            bins: spectrum_bins,
            identities,
            id_map,
            spot_map,
        }));
    }
    if has_chromatograms {
        let identities: Vec<ChromatogramIdentity> = chromatograms
            .iter()
            .map(|c| ChromatogramIdentity {
                index: c.index as usize,
                id: c.id.clone(),
                ..Default::default()
            })
            .collect();
        let mut id_map = HashMap::new();
        for (i, ci) in identities.iter().enumerate() {
            id_map.entry(ci.id.clone()).or_insert(i);
        }
        msd.run.chromatogram_list_ptr = Some(Arc::new(ChromatogramListMz5 {
            dp: rref.dp(RefMZ5 {
                ref_id: default_chromatogram_dp,
            }),
            rref,
            conn,
            ranges: ranges(&chromatogram_index),
            chromatograms,
            bins: chromatogram_bins,
            identities,
            id_map,
        }));
    }
    Ok(msd)
}

#[cfg(test)]
mod tests {
    use super::ranges;

    #[test]
    fn index_ranges_handle_32_bit_overflow() {
        assert_eq!(ranges(&[3, 3, 10]), vec![(0, 3), (3, 3), (3, 10)]);
        assert_eq!(
            ranges(&[u32::MAX, 5]),
            vec![(0, u32::MAX as u64), (u32::MAX as u64, 0x1_0000_0005)]
        );
    }
}
