//! The parts of `openreadout-core` (OpenReadout v0.5.0) that the SCIEX reader needs, vendored
//! as a module so this crate builds and publishes on its own.
//!
//! Module bodies are upstream's, with `crate::` paths rewritten to `crate::openreadout_core::`.
//! Modules no SCIEX code path reaches (images, zip, gzip, batch, trace, envelopes and others)
//! are left out. Upstream: <https://github.com/openreadout/openreadout>, MIT OR Apache-2.0.

pub mod acquisition_mode;
pub mod assurance;
pub mod bytes;
pub mod cfb;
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

pub use error::{Error, Result};
pub use experiment::{Experiment, InfoOutput};
pub use model::*;
pub use pixel::{PixelType, Plane};
pub use provenance::{Confidence, ProvenanceMap, Source};
pub use reader::{Dataset, Detection, FormatReader, PlaneIndex, Registry, SpectrumView};
pub use region::{Region, ResolutionLevel};
pub use scans::{ScanFilter, ScanHeader, ScanList};
pub use source::{ByteSource, DirSource, Fs, Input, SourceFile};
