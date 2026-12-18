//! The parts of `openreadout-core` (OpenReadout v0.5.0, MIT OR Apache-2.0) that the Agilent
//! reader needs, vendored so this crate builds on its own. Modules the reader does not use
//! (batch, cfb, envelope, gzip, measure, series, session, trace, xml, zip and others) were
//! left out; the rest is upstream's code with `crate::core::` paths moved under `crate::core::core::`.
//!
//! [`FormatReader`] recognises and opens a file, [`Dataset`] is an opened file, [`model`] is
//! the normalized metadata, and [`Error`] carries a stable code and process exit code:
//!
//! | code | meaning | [`Error`] variant |
//! | --- | --- | --- |
//! | 0 | success | |
//! | 1 | other error | [`Error::Other`] |
//! | 2 | bad arguments or impossible request | [`Error::Usage`] |
//! | 3 | unrecognised file format | [`Error::UnknownFormat`] |
//! | 4 | corrupt or truncated file | [`Error::Corrupt`] |
//! | 5 | I/O error | [`Error::Io`] |
//! | 6 | known format, unsupported feature | [`Error::Unsupported`] |
#![deny(missing_docs)]

pub mod acquisition_mode;
pub mod assurance;
pub mod bytes;
pub mod error;
pub mod experiment;
pub mod flow;
pub mod live;
pub mod model;
pub mod output;
pub mod parallel;
pub mod pixel;
pub mod plate;
pub mod provenance;
pub mod reader;
pub mod region;
pub mod scans;
pub mod select;
pub mod source;
pub mod stats;
pub mod strict;
pub mod time;
pub mod transitions;
pub mod vocab;
pub mod xmljson;

pub use error::{Error, Result};
pub use experiment::{Experiment, InfoOutput};
pub use model::*;
pub use pixel::{PixelType, Plane};
pub use provenance::{Confidence, ProvenanceMap, Source};
pub use reader::{Dataset, Detection, FormatReader, PlaneIndex, Registry, SpectrumView};
pub use region::{Region, ResolutionLevel};
pub use scans::{ScanFilter, ScanHeader, ScanList};
pub use source::{ByteSource, DirSource, Fs, Input, SourceFile};
