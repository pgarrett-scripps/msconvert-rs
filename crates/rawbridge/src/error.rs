//! Typed errors. Every failure names the path and fails closed: nothing is guessed.

use crate::Format;
use std::path::PathBuf;

/// What can go wrong opening or reading a run.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The path could not be read.
    #[error("{}: {source}", path.display())]
    Io {
        /// The path.
        path: PathBuf,
        /// The I/O error.
        #[source]
        source: std::io::Error,
    },
    /// The content matches no format rawbridge knows.
    #[error("{}: not a recognised mass spectrometry file: {reason}", path.display())]
    UnknownFormat {
        /// The path.
        path: PathBuf,
        /// What was looked for.
        reason: String,
    },
    /// The format was recognised but its cargo feature is not compiled in.
    #[error(
        "{}: {format} support is not compiled in; enable the rawbridge cargo feature `{feature}`",
        path.display()
    )]
    FeatureDisabled {
        /// The path.
        path: PathBuf,
        /// The detected format.
        format: Format,
        /// The feature that reads it.
        feature: &'static str,
    },
    /// The format, or a mode inside the file, is not supported.
    #[error("{}: {}not supported: {reason}", path.display(), format.map(|f| format!("{f}: ")).unwrap_or_default())]
    Unsupported {
        /// The path.
        path: PathBuf,
        /// The detected format, if any.
        format: Option<Format>,
        /// What is unsupported.
        reason: String,
    },
    /// The reader rejected the file or a spectrum in it.
    #[error("{}: {format}: {message}", path.display())]
    Reader {
        /// The path.
        path: PathBuf,
        /// The format.
        format: Format,
        /// The reader's message.
        message: String,
    },
    /// A spectrum could not be read.
    #[error("{}: spectrum {index}: {message}", path.display())]
    Spectrum {
        /// The path.
        path: PathBuf,
        /// The spectrum index.
        index: usize,
        /// The reader's message.
        message: String,
    },
    /// `Run::get` was given an index past the end.
    #[error("spectrum index {index} is out of range: the run has {len} spectra")]
    IndexOutOfRange {
        /// The index asked for.
        index: usize,
        /// The number of spectra.
        len: usize,
    },
}

/// Result alias.
pub type Result<T> = std::result::Result<T, Error>;
