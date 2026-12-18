//! The pieces of `openreadout-core` 0.5.0 the BAF reader uses: byte helpers, the error type,
//! the file-source abstraction, provenance tags and the spectrum model.

pub mod bytes;
pub mod error;
pub mod model;
pub mod provenance;
pub mod source;
pub mod zlib;

pub use error::{Error, Result};
pub use model::{
    CheckReport, FileInfo, Finding, InstrumentInfo, LsEntry, Severity, SpectraInfo, Spectrum,
    SpectrumView,
};
pub use provenance::{Confidence, ProvenanceMap, Source};
pub use source::{Fs, Input, SourceFile};
