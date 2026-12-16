// Ported from ProteoWizard pwiz/data/msdata/TextWriter.hpp at ed8dc8a (Apache-2.0). See NOTICE.

//! pwiz `TextWriter`: the indented text dump msdiff prints diff results with.
//!
//! Each method writes one object at the writer's depth (two spaces per level),
//! with children one level deeper, as pwiz's `operator()` overloads do.

use msc_cv::{CVID_Unknown, cv_term_info};
use msc_model::lexical::format_g;
use msc_model::*;
use std::sync::Arc;

/// pwiz `TextWriter` writing into a `String`.
pub struct TextWriter<'a> {
    out: &'a mut String,
    depth: usize,
    array_example_count: usize,
}

impl<'a> TextWriter<'a> {
    /// pwiz `TextWriter(os, depth)` with the default `arrayExampleCount` of 3.
    pub fn new(out: &'a mut String, depth: usize) -> Self {
        Self::with_array_example_count(out, depth, 3)
    }

    /// pwiz `TextWriter(os, depth, arrayExampleCount)`; negative means unlimited.
    pub fn with_array_example_count(out: &'a mut String, depth: usize, count: i64) -> Self {
        TextWriter {
            out,
            depth,
            array_example_count: if count < 0 {
                usize::MAX
            } else {
                count as usize
            },
        }
    }

    /// pwiz `child()`.
    pub fn child(&mut self) -> TextWriter<'_> {
        TextWriter {
            out: self.out,
            depth: self.depth + 1,
            array_example_count: self.array_example_count,
        }
    }

    /// One indented line. pwiz `operator()(const string&)`.
    pub fn line(&mut self, text: &str) -> &mut Self {
        for _ in 0..self.depth * 2 {
            self.out.push(' ');
        }
        self.out.push_str(text);
        self.out.push('\n');
        self
    }

    /// pwiz `operator()(const CVParam&)`.
    pub fn cv_param(&mut self, p: &CVParam) -> &mut Self {
        let mut s = format!("cvParam: {}", cv_term_info(p.cvid).name);
        if !p.value.is_empty() {
            s.push_str(", ");
            s.push_str(&p.value);
        }
        if p.units != CVID_Unknown {
            s.push_str(", ");
            s.push_str(p.units_name());
        }
        self.line(&s)
    }

    /// pwiz `operator()(const UserParam&)`.
    pub fn user_param(&mut self, p: &UserParam) -> &mut Self {
        let mut s = format!("userParam: {}", p.name);
        if !p.value.is_empty() {
            s.push_str(", ");
            s.push_str(&p.value);
        }
        if !p.type_.is_empty() {
            s.push_str(", ");
            s.push_str(&p.type_);
        }
        if p.units != CVID_Unknown {
            s.push_str(", ");
            s.push_str(cv_term_info(p.units).name);
        }
        self.line(&s)
    }

    /// pwiz `operator()(const ParamContainer&)`.
    pub fn params(&mut self, pc: &ParamContainer) -> &mut Self {
        for g in &pc.param_group_ptrs {
            self.line(&format!("referenceableParamGroupRef: {}", g.id));
        }
        for p in &pc.cv_params {
            self.cv_param(p);
        }
        for p in &pc.user_params {
            self.user_param(p);
        }
        self
    }

    /// pwiz `operator()(label, vector)`: the label, then each element as a child.
    fn list<T>(&mut self, label: &str, v: &[T], mut each: impl FnMut(&mut TextWriter<'_>, &T)) {
        self.line(label);
        for x in v {
            each(&mut self.child(), x);
        }
    }

    /// pwiz `operator()(const MSData&, bool metadata_only)`.
    pub fn msdata(&mut self, msd: &MSData, metadata_only: bool) -> Result<&mut Self> {
        self.line("msdata:");
        self.child().line(&format!("id: {}", msd.id));
        if !msd.accession.is_empty() {
            self.child().line(&format!("accession: {}", msd.accession));
        }
        if !msd.version().is_empty() {
            self.child().line(&format!("version: {}", msd.version()));
        }
        if !msd.cvs.is_empty() {
            self.child().list("cvList: ", &msd.cvs, |w, cv| {
                w.line("cv:");
                w.child()
                    .line(&format!("id: {}", cv.id))
                    .line(&format!("fullName: {}", cv.full_name))
                    .line(&format!("version: {}", cv.version))
                    .line(&format!("URI: {}", cv.uri));
            });
        }
        if !msd.file_description.empty() {
            self.child().file_description(&msd.file_description);
        }
        if !msd.param_group_ptrs.is_empty() {
            self.child()
                .list("paramGroupList: ", &msd.param_group_ptrs, |w, pg| {
                    w.line("paramGroup:");
                    w.child().line(&format!("id: {}", pg.id)).params(&pg.params);
                });
        }
        if !msd.sample_ptrs.is_empty() {
            self.child().list("sampleList: ", &msd.sample_ptrs, |w, s| {
                w.line("sample:");
                w.child()
                    .line(&format!("id: {}", s.id))
                    .line(&format!("name: {}", s.name))
                    .params(&s.params);
            });
        }
        if !msd.software_ptrs.is_empty() {
            self.child()
                .list("softwareList: ", &msd.software_ptrs, |w, s| {
                    w.software(s);
                });
        }
        if !msd.scan_settings_ptrs.is_empty() {
            self.child()
                .list("scanSettingsList: ", &msd.scan_settings_ptrs, |w, s| {
                    w.line("scanSettings:");
                    w.child().line(&format!("id: {}", s.id));
                    for t in &s.targets {
                        let mut c = w.child();
                        c.line("target:");
                        c.child().params(&t.params);
                    }
                    w.child()
                        .list("sourceFileList: ", &s.source_file_ptrs, |w, sf| {
                            w.source_file(sf);
                        });
                });
        }
        if !msd.instrument_configuration_ptrs.is_empty() {
            self.child().list(
                "instrumentConfigurationList: ",
                &msd.instrument_configuration_ptrs,
                |w, ic| {
                    w.instrument_configuration(ic);
                },
            );
        }
        if !msd.data_processing_ptrs.is_empty() {
            self.child().list(
                "dataProcessingList: ",
                &msd.data_processing_ptrs,
                |w, dp| {
                    w.data_processing(dp);
                },
            );
        }
        if !msd.run.empty() {
            self.child().run(&msd.run, metadata_only)?;
        }
        Ok(self)
    }

    fn file_description(&mut self, fd: &FileDescription) -> &mut Self {
        self.line("fileDescription:");
        {
            let mut c = self.child();
            c.line("fileContent:");
            c.child().params(&fd.file_content.params);
        }
        self.child()
            .list("sourceFileList: ", &fd.source_file_ptrs, |w, sf| {
                w.source_file(sf);
            });
        for contact in &fd.contacts {
            let mut c = self.child();
            c.line("contact:");
            c.child().params(&contact.params);
        }
        self
    }

    fn source_file(&mut self, sf: &SourceFile) -> &mut Self {
        self.line("sourceFile:");
        self.child()
            .line(&format!("id: {}", sf.id))
            .line(&format!("name: {}", sf.name))
            .line(&format!("location: {}", sf.location))
            .params(&sf.params);
        self
    }

    fn software(&mut self, s: &Software) -> &mut Self {
        self.line("software:");
        self.child()
            .line(&format!("id: {}", s.id))
            .line(&format!("version: {}", s.version))
            .params(&s.params);
        self
    }

    fn instrument_configuration(&mut self, ic: &InstrumentConfiguration) -> &mut Self {
        self.line("instrumentConfiguration:");
        self.child()
            .line(&format!("id: {}", ic.id))
            .params(&ic.params);
        if !ic.component_list.is_empty() {
            let mut c = self.child();
            c.line("componentList:");
            for component in ic.component_list.iter() {
                c.child().component(component);
            }
        }
        if let Some(s) = &ic.software_ptr
            && !s.empty()
        {
            self.child().line(&format!("softwareRef: {}", s.id));
        }
        self
    }

    fn component(&mut self, c: &Component) -> &mut Self {
        match c.type_ {
            ComponentType::Source => {
                self.line("source: ");
            }
            ComponentType::Analyzer => {
                self.line("analyzer: ");
            }
            ComponentType::Detector => {
                self.line("detector: ");
            }
            ComponentType::Unknown => {}
        }
        self.child()
            .line(&format!("order: {}", c.order))
            .params(&c.params);
        self
    }

    fn data_processing(&mut self, dp: &DataProcessing) -> &mut Self {
        self.line("dataProcessing:");
        self.child().line(&format!("id: {}", dp.id));
        for pm in &dp.processing_methods {
            let mut c = self.child();
            c.line("processingMethod:");
            c.child().line(&format!("order: {}", pm.order));
            if let Some(s) = &pm.software_ptr
                && !s.empty()
            {
                c.child().line(&format!("softwareRef: {}", s.id));
            }
            c.child().params(&pm.params);
        }
        self
    }

    fn run(&mut self, run: &Run, metadata_only: bool) -> Result<&mut Self> {
        self.line("run:");
        self.child().line(&format!("id: {}", run.id));
        if let Some(ic) = &run.default_instrument_configuration_ptr {
            self.child()
                .line(&format!("defaultInstrumentConfigurationRef: {}", ic.id));
        }
        if let Some(s) = &run.sample_ptr {
            self.child().line(&format!("sampleRef: {}", s.id));
        }
        if !run.start_time_stamp.is_empty() {
            self.child()
                .line(&format!("startTimeStamp: {}", run.start_time_stamp));
        }
        self.child().params(&run.params);
        if let Some(sf) = &run.default_source_file_ptr {
            self.child()
                .line(&format!("defaultSourceFileRef: {}", sf.id));
        }
        if let Some(sl) = &run.spectrum_list_ptr {
            self.child().spectrum_list(sl.as_ref(), metadata_only)?;
        }
        if let Some(cl) = &run.chromatogram_list_ptr {
            self.child().chromatogram_list(cl.as_ref(), metadata_only)?;
        }
        Ok(self)
    }

    /// pwiz `operator()(const SpectrumList&, bool metadata_only)`.
    pub fn spectrum_list(
        &mut self,
        sl: &dyn SpectrumList,
        metadata_only: bool,
    ) -> Result<&mut Self> {
        let mut text = format!("spectrumList ({} spectra)", sl.size());
        if !metadata_only {
            text.push(':');
        }
        self.line(&text);
        if let Some(dp) = sl.data_processing_ptr() {
            self.child().data_processing(&dp);
        }
        if !metadata_only {
            for i in 0..sl.size() {
                self.child().spectrum(&*sl.spectrum(i, true)?);
            }
        }
        Ok(self)
    }

    /// pwiz `operator()(const ChromatogramList&, bool metadata_only)`.
    pub fn chromatogram_list(
        &mut self,
        cl: &dyn ChromatogramList,
        metadata_only: bool,
    ) -> Result<&mut Self> {
        let mut text = format!("chromatogramList ({} chromatograms)", cl.size());
        if !metadata_only {
            text.push(':');
        }
        self.line(&text);
        if let Some(dp) = cl.data_processing_ptr() {
            self.child().data_processing(&dp);
        }
        if !metadata_only {
            for i in 0..cl.size() {
                self.child().chromatogram(&*cl.chromatogram(i, true)?);
            }
        }
        Ok(self)
    }

    /// pwiz `operator()(const Spectrum&)`.
    pub fn spectrum(&mut self, s: &Spectrum) -> &mut Self {
        self.line("spectrum:");
        self.child()
            .line(&format!("index: {}", s.identity.index))
            .line(&format!("id: {}", s.identity.id));
        if !s.identity.spot_id.is_empty() {
            self.child()
                .line(&format!("spotID: {}", s.identity.spot_id));
        }
        if let Some(sf) = &s.source_file_ptr {
            self.child().source_file(sf);
        }
        {
            let mut c = self.child();
            c.line(&format!("defaultArrayLength: {}", s.default_array_length));
            if let Some(dp) = &s.data_processing_ptr {
                c.data_processing(dp);
            }
            c.params(&s.params);
        }
        if !s.scan_list.empty() {
            let mut c = self.child();
            c.params(&s.scan_list.params);
            c.list("scanList:", &s.scan_list.scans, |w, scan| {
                w.scan(scan);
            });
        }
        if !s.precursors.is_empty() {
            self.child().list("precursorList: ", &s.precursors, |w, p| {
                w.precursor(p);
            });
        }
        for a in &s.binary_data_array_ptrs {
            self.child().data_array(
                &a.params,
                &a.data,
                |v| format_g(*v, 12),
                &a.data_processing_ptr,
            );
        }
        for a in &s.integer_data_array_ptrs {
            self.child().data_array(
                &a.params,
                &a.data,
                |v| v.to_string(),
                &a.data_processing_ptr,
            );
        }
        self
    }

    /// pwiz `operator()(const Chromatogram&)`.
    pub fn chromatogram(&mut self, c: &Chromatogram) -> &mut Self {
        self.line("chromatogram:");
        {
            let mut w = self.child();
            w.line(&format!("index: {}", c.identity.index))
                .line(&format!("id: {}", c.identity.id))
                .line(&format!("defaultArrayLength: {}", c.default_array_length));
            if let Some(dp) = &c.data_processing_ptr {
                w.data_processing(dp);
            }
            w.params(&c.params);
        }
        if !c.precursor.empty() {
            self.child().precursor(&c.precursor);
        }
        if !c.product.empty() {
            self.child().product(&c.product);
        }
        for a in &c.binary_data_array_ptrs {
            self.child().data_array(
                &a.params,
                &a.data,
                |v| format_g(*v, 12),
                &a.data_processing_ptr,
            );
        }
        for a in &c.integer_data_array_ptrs {
            self.child().data_array(
                &a.params,
                &a.data,
                |v| v.to_string(),
                &a.data_processing_ptr,
            );
        }
        self
    }

    fn scan(&mut self, scan: &Scan) -> &mut Self {
        self.line("scan:");
        if !scan.spectrum_id.is_empty() {
            self.child()
                .line(&format!("spectrumID: {}", scan.spectrum_id));
        }
        if !scan.external_spectrum_id.is_empty() {
            self.child().line(&format!(
                "externalSpectrumID: {}",
                scan.external_spectrum_id
            ));
        }
        if let Some(sf) = &scan.source_file_ptr {
            self.child().source_file(sf);
        }
        if let Some(ic) = &scan.instrument_configuration_ptr {
            self.child().instrument_configuration(ic);
        }
        self.child().params(&scan.params);
        if !scan.scan_windows.is_empty() {
            self.child()
                .list("scanWindowList: ", &scan.scan_windows, |w, window| {
                    w.line("scanWindow:");
                    for p in &window.params.cv_params {
                        w.child().cv_param(p);
                    }
                });
        }
        self
    }

    fn data_array<V>(
        &mut self,
        a: &ParamContainer,
        data: &[V],
        fmt: impl Fn(&V) -> String,
        dp: &Option<Arc<DataProcessing>>,
    ) -> &mut Self {
        let empty = dp.as_ref().is_none_or(|d| d.empty()) && data.is_empty() && a.empty();
        if empty {
            return self;
        }
        let mut oss = format!("[{}] ", data.len());
        for v in data.iter().take(self.array_example_count) {
            oss.push_str(&fmt(v));
            oss.push(' ');
        }
        if data.len() > self.array_example_count {
            oss.push_str("...");
        }
        self.line("binaryDataArray:");
        self.child().params(a);
        if let Some(d) = dp
            && !d.empty()
        {
            self.child().data_processing(d);
        }
        if !data.is_empty() {
            self.child().line(&format!("binary: {oss}"));
        }
        self
    }

    fn precursor(&mut self, p: &Precursor) -> &mut Self {
        self.line("precursor:");
        self.child()
            .line(&format!("spectrumRef: {}", p.spectrum_id))
            .params(&p.params);
        if !p.isolation_window.empty() {
            self.child().line("isolationWindow:");
            self.child().child().params(&p.isolation_window.params);
        }
        if !p.selected_ions.is_empty() {
            self.child()
                .list("selectedIons:", &p.selected_ions, |w, si| {
                    w.line("selectedIon:");
                    w.child().params(&si.params);
                });
        }
        if !p.activation.empty() {
            self.child().line("activation:");
            self.child().child().params(&p.activation.params);
        }
        self
    }

    fn product(&mut self, p: &Product) -> &mut Self {
        self.line("product:");
        if !p.isolation_window.empty() {
            self.child().line("isolationWindow:");
            self.child().child().params(&p.isolation_window.params);
        }
        self
    }
}
