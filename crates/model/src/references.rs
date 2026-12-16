// Ported from ProteoWizard pwiz/data/msdata/References.hpp and References.cpp at ed8dc8a (Apache-2.0). See NOTICE.

//! Replaces placeholder references (objects holding only an `id`) with the
//! real objects from an [`MSData`].
//!
//! pwiz counterpart: `pwiz::msdata::References::resolve`. A parser creates
//! `Arc::new(Software::new("id"))` for a `softwareRef="id"` and calls
//! [`resolve_msdata`] (or [`Resolve::resolve`] on a lazily parsed spectrum)
//! afterwards, exactly like pwiz. Objects held in `Arc`s are updated with
//! `Arc::make_mut` (copy-on-write), so a shared object is copied rather than
//! changed under other holders.

use crate::error::{Error, Result};
use crate::lists::{ChromatogramListSimple, SpectrumListSimple};
use crate::msdata::*;
use crate::params::{ParamContainer, ParamGroup};
use std::sync::Arc;

/// Objects that can be referenced by id.
pub trait HasId {
    /// The object's id.
    fn id(&self) -> &str;
    /// Type name in pwiz exception text (MSVC `typeid().name()` style).
    const TYPE_NAME: &'static str;
}

macro_rules! has_id {
    ($t:ty, $name:literal) => {
        impl HasId for $t {
            fn id(&self) -> &str {
                &self.id
            }
            const TYPE_NAME: &'static str = $name;
        }
    };
}

has_id!(ParamGroup, "struct pwiz::data::ParamGroup");
has_id!(SourceFile, "struct pwiz::msdata::SourceFile");
has_id!(Sample, "struct pwiz::msdata::Sample");
has_id!(Software, "struct pwiz::msdata::Software");
has_id!(ScanSettings, "struct pwiz::msdata::ScanSettings");
has_id!(
    InstrumentConfiguration,
    "struct pwiz::msdata::InstrumentConfiguration"
);
has_id!(DataProcessing, "struct pwiz::msdata::DataProcessing");

/// Resolves one reference against a referent list (no-op for `None` or an empty id).
/// pwiz: `resolve(shared_ptr<T>&, const vector<shared_ptr<T>>&)`.
pub fn resolve_ref<T: HasId>(
    reference: &mut Option<Arc<T>>,
    referent_list: &[Arc<T>],
) -> Result<()> {
    if let Some(r) = reference {
        resolve_ptr(r, referent_list)?;
    }
    Ok(())
}

fn resolve_ptr<T: HasId>(reference: &mut Arc<T>, referent_list: &[Arc<T>]) -> Result<()> {
    if reference.id().is_empty() {
        return Ok(());
    }
    match referent_list.iter().find(|r| r.id() == reference.id()) {
        Some(found) => {
            *reference = found.clone();
            Ok(())
        }
        None => {
            let mut msg = format!(
                "[References::resolve()] Failed to resolve reference.\n  object type: {}\n  reference id: {}\n  referent list: {}\n",
                T::TYPE_NAME,
                reference.id(),
                referent_list.len()
            );
            for r in referent_list {
                msg.push_str(&format!("    {}\n", r.id()));
            }
            Err(Error::Runtime(msg))
        }
    }
}

/// Resolves each reference in a vector. pwiz: `resolve(vector<shared_ptr<T>>&, const vector<shared_ptr<T>>&)`.
pub fn resolve_refs<T: HasId>(references: &mut [Arc<T>], referent_list: &[Arc<T>]) -> Result<()> {
    for r in references {
        resolve_ptr(r, referent_list)?;
    }
    Ok(())
}

/// Resolves the references inside an object against `msd`. pwiz: the `References::resolve` overloads.
pub trait Resolve {
    /// pwiz `References::resolve(object, msd)`.
    fn resolve(&mut self, msd: &MSData) -> Result<()>;
}

impl Resolve for ParamContainer {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        resolve_refs(&mut self.param_group_ptrs, &msd.param_group_ptrs)
    }
}

impl<T: Resolve> Resolve for Vec<T> {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        for o in self {
            o.resolve(msd)?;
        }
        Ok(())
    }
}

impl<T: Resolve + Clone> Resolve for Arc<T> {
    /// pwiz `resolve(vector<shared_ptr<T>>&, msd)` resolves each pointee in place.
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        Arc::make_mut(self).resolve(msd)
    }
}

macro_rules! resolve_params_only {
    ($($t:ty),*) => {$(
        impl Resolve for $t {
            fn resolve(&mut self, msd: &MSData) -> Result<()> {
                self.params.resolve(msd)
            }
        }
    )*};
}

resolve_params_only!(
    ParamGroup,
    FileContent,
    SourceFile,
    Contact,
    Sample,
    Component,
    Target,
    IsolationWindow,
    SelectedIon,
    Activation,
    ScanWindow
);

impl Resolve for FileDescription {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.file_content.resolve(msd)?;
        self.source_file_ptrs.resolve(msd)?;
        self.contacts.resolve(msd)
    }
}

impl Resolve for ComponentList {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.0.resolve(msd)
    }
}

impl Resolve for InstrumentConfiguration {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.params.resolve(msd)?;
        self.component_list.resolve(msd)?;
        resolve_ref(&mut self.software_ptr, &msd.software_ptrs)
    }
}

impl Resolve for ProcessingMethod {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.params.resolve(msd)?;
        resolve_ref(&mut self.software_ptr, &msd.software_ptrs)
    }
}

impl Resolve for DataProcessing {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.processing_methods.resolve(msd)
    }
}

impl Resolve for ScanSettings {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        resolve_refs(
            &mut self.source_file_ptrs,
            &msd.file_description.source_file_ptrs,
        )?;
        self.targets.resolve(msd)
    }
}

impl Resolve for Precursor {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.params.resolve(msd)?;
        resolve_ref(
            &mut self.source_file_ptr,
            &msd.file_description.source_file_ptrs,
        )?;
        self.isolation_window.resolve(msd)?;
        self.selected_ions.resolve(msd)?;
        self.activation.resolve(msd)
    }
}

impl Resolve for Product {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.isolation_window.resolve(msd)
    }
}

impl Resolve for Scan {
    /// Also defaults a missing instrument configuration to the run's default.
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.params.resolve(msd)?;
        if self.instrument_configuration_ptr.is_none() {
            self.instrument_configuration_ptr =
                msd.run.default_instrument_configuration_ptr.clone();
        }
        resolve_ref(
            &mut self.instrument_configuration_ptr,
            &msd.instrument_configuration_ptrs,
        )?;
        self.scan_windows.resolve(msd)
    }
}

impl Resolve for ScanList {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.params.resolve(msd)?;
        self.scans.resolve(msd)
    }
}

impl Resolve for BinaryDataArray {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.params.resolve(msd)?;
        resolve_ref(&mut self.data_processing_ptr, &msd.data_processing_ptrs)
    }
}

impl Resolve for Spectrum {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.params.resolve(msd)?;
        resolve_ref(&mut self.data_processing_ptr, &msd.data_processing_ptrs)?;
        resolve_ref(
            &mut self.source_file_ptr,
            &msd.file_description.source_file_ptrs,
        )?;
        self.scan_list.resolve(msd)?;
        self.precursors.resolve(msd)?;
        self.products.resolve(msd)?;
        self.binary_data_array_ptrs.resolve(msd)
    }
}

impl Resolve for Chromatogram {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.params.resolve(msd)?;
        resolve_ref(&mut self.data_processing_ptr, &msd.data_processing_ptrs)?;
        self.binary_data_array_ptrs.resolve(msd)
    }
}

impl Resolve for Run {
    fn resolve(&mut self, msd: &MSData) -> Result<()> {
        self.params.resolve(msd)?;
        resolve_ref(
            &mut self.default_instrument_configuration_ptr,
            &msd.instrument_configuration_ptrs,
        )?;
        resolve_ref(&mut self.sample_ptr, &msd.sample_ptrs)?;
        resolve_ref(
            &mut self.default_source_file_ptr,
            &msd.file_description.source_file_ptrs,
        )
    }
}

/// Takes a field out of `msd`, resolves it against the rest, and puts it back
/// (also on error).
fn with_taken<T: Default>(
    msd: &mut MSData,
    get: impl Fn(&mut MSData) -> &mut T,
    f: impl FnOnce(&mut T, &MSData) -> Result<()>,
) -> Result<()> {
    let mut taken = std::mem::take(get(msd));
    let r = f(&mut taken, msd);
    *get(msd) = taken;
    r
}

/// Resolves all references in `msd`, in pwiz's order: param groups, samples,
/// instrument configurations, data processing, scan settings, run, then the
/// spectra/chromatograms of `SpectrumListSimple`/`ChromatogramListSimple`.
///
/// pwiz: `References::resolve(MSData&)` (which, like here, does not touch
/// `fileDescription` or `softwarePtrs`).
pub fn resolve_msdata(msd: &mut MSData) -> Result<()> {
    // param groups may reference other param groups; resolve each against the
    // list as it stands at that point (pwiz resolves through shared pointers)
    for i in 0..msd.param_group_ptrs.len() {
        let snapshot = msd.param_group_ptrs.clone();
        let pg = Arc::make_mut(&mut msd.param_group_ptrs[i]);
        resolve_refs(&mut pg.params.param_group_ptrs, &snapshot)?;
    }
    with_taken(msd, |m| &mut m.sample_ptrs, |v, m| v.resolve(m))?;
    with_taken(
        msd,
        |m| &mut m.instrument_configuration_ptrs,
        |v, m| v.resolve(m),
    )?;
    with_taken(msd, |m| &mut m.data_processing_ptrs, |v, m| v.resolve(m))?;
    with_taken(msd, |m| &mut m.scan_settings_ptrs, |v, m| v.resolve(m))?;
    {
        // Run: resolve everything but the lists against the rest of msd
        let mut run = std::mem::take(&mut msd.run);
        let r = run.resolve(msd);
        msd.run = run;
        r?;
    }
    if let Some(mut sl) = msd.run.spectrum_list_ptr.take() {
        let r = resolve_simple_spectra(&mut sl, msd);
        msd.run.spectrum_list_ptr = Some(sl);
        r?;
    }
    if let Some(mut cl) = msd.run.chromatogram_list_ptr.take() {
        let r = resolve_simple_chromatograms(&mut cl, msd);
        msd.run.chromatogram_list_ptr = Some(cl);
        r?;
    }
    Ok(())
}

fn resolve_simple_spectra(sl: &mut crate::lists::SpectrumListPtr, msd: &MSData) -> Result<()> {
    if let Some(list) = Arc::get_mut(sl) {
        if let Some(simple) = list.as_any_mut().downcast_mut::<SpectrumListSimple>() {
            return simple.spectra.resolve(msd);
        }
        return Ok(());
    }
    // shared: resolve a copy and replace this MSData's pointer
    if let Some(simple) = sl.downcast_ref::<SpectrumListSimple>() {
        let mut copy = simple.clone();
        copy.spectra.resolve(msd)?;
        *sl = Arc::new(copy);
    }
    Ok(())
}

fn resolve_simple_chromatograms(
    cl: &mut crate::lists::ChromatogramListPtr,
    msd: &MSData,
) -> Result<()> {
    if let Some(list) = Arc::get_mut(cl) {
        if let Some(simple) = list.as_any_mut().downcast_mut::<ChromatogramListSimple>() {
            return simple.chromatograms.resolve(msd);
        }
        return Ok(());
    }
    if let Some(simple) = cl.downcast_ref::<ChromatogramListSimple>() {
        let mut copy = simple.clone();
        copy.chromatograms.resolve(msd)?;
        *cl = Arc::new(copy);
    }
    Ok(())
}
