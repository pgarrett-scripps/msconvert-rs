//! mzMLb and mz5 readers and writers (owner: S5-hdf5). Ports of pwiz
//! `pwiz/data/msdata/mzmlb/*` and `pwiz/data/msdata/mz5/*` (+ `Serializer_mz5`,
//! `SpectrumList_mz5`, `ChromatogramList_mz5`, `Reader_mzMLb`, `Reader_mz5`) at ed8dc8a.
//!
//! | pwiz | here |
//! | --- | --- |
//! | `Reader_mzMLb` | [`ReaderMzMLb`] (`msc_io::Reader`, type `"mzMLb"`) |
//! | `Reader_mz5` | [`ReaderMz5`] (`msc_io::Reader`, type `"mz5"`) |
//! | `MSDataFile::write`, `Format_mzMLb` | [`MzMLbWriter`], [`mzmlb::write_mzmlb`] |
//! | `MSDataFile::write`, `Format_MZ5` (`Serializer_mz5::write`) | [`Mz5Writer`], [`mz5::write_mz5`] |
//!
//! # HDF5 library
//!
//! The crate links the HDF5 C library through `hdf5-metno-sys` (MIT OR Apache-2.0) with the
//! `static` and `zlib` features: HDF5 (BSD-3-Clause-style licence) and zlib are built from the
//! bundled sources at build time, so the build needs CMake and a C compiler but no system
//! `libhdf5-dev`. Pure-Rust HDF5 crates were evaluated first (2026-12): `hdf5-pure` 0.48 reads
//! everything needed but cannot write variable-length members inside compound types, which
//! every mz5 metadata dataset uses (vlen strings and vlen sequences of compounds), and the
//! younger crates (`rust-hdf5`, `hdf5-rust`) have no libhdf5 compatibility record for those
//! features. Using libhdf5 itself also gives the same chunking, filter pipeline (shuffle,
//! deflate, fletcher32) and datatype conversion behaviour as pwiz. All HDF5 calls are
//! serialised on `hdf5_metno_sys::LOCK` (the bundled build is not thread-safe).
//!
//! # Paths versus streams
//!
//! HDF5 writes to a file, not a stream. [`write_to_path`] (and [`mzmlb::write_mzmlb`],
//! [`mz5::write_mz5`]) write to a path, as pwiz's `MSDataFile::write` does. The
//! [`msc_io::Writer`] implementations, whose interface is a stream, write to a temporary file
//! (in `$TMPDIR`) and copy it into the stream. The driver should prefer the path API (see the
//! proposed `Writer::write_path` in `docs/differences/hdf5.md`).

pub(crate) mod h5;
pub mod mz5;
pub mod mzmlb;

pub use mz5::ReaderMz5;
pub use mzmlb::ReaderMzMLb;

use msc_io::{Error, Format, Progress, Result, WriteConfig, Writer};
use msc_model::MSData;
use std::io::Write;

/// Writes `msd` to `path` in `config.format` (mzMLb or mz5), as pwiz's
/// `MSDataFile::write(msd, filename, config)` does for these formats. Whole-file gzip
/// (`config.gzipped`) is ignored, as in pwiz.
pub fn write_to_path(
    msd: &MSData,
    path: &str,
    config: &WriteConfig,
    progress: &mut dyn Progress,
) -> Result<()> {
    match config.format {
        Format::MzMLb => mzmlb::write_mzmlb(msd, path, config, progress),
        Format::Mz5 => mz5::write_mz5(msd, path, config, progress),
        f => Err(Error::Unsupported(format!(
            "[msc-hdf5fmt] cannot write format {f}"
        ))),
    }
}

/// Writes to a temporary file with `f`, then copies it into `out`.
fn via_temp_file(
    out: &mut dyn Write,
    suffix: &str,
    f: impl FnOnce(&str) -> Result<()>,
) -> Result<()> {
    let dir = match std::env::var_os("TMPDIR") {
        Some(d) if !d.is_empty() => std::path::PathBuf::from(d),
        _ => std::env::temp_dir(),
    };
    let tmp = tempfile::Builder::new()
        .prefix(".msc-hdf5-")
        .suffix(suffix)
        .tempfile_in(dir)?;
    let path = tmp.path().to_string_lossy().into_owned();
    f(&path)?;
    let mut file = std::fs::File::open(tmp.path())?;
    std::io::copy(&mut file, out)?;
    out.flush()?;
    Ok(())
}

/// The mzMLb writer (`--mzMLb`).
#[derive(Clone, Copy, Debug, Default)]
pub struct MzMLbWriter;

impl Writer for MzMLbWriter {
    fn format(&self) -> Format {
        Format::MzMLb
    }

    fn write(
        &self,
        msd: &MSData,
        out: &mut dyn Write,
        config: &WriteConfig,
        progress: &mut dyn Progress,
    ) -> Result<()> {
        if config.format != Format::MzMLb {
            return Err(Error::Unsupported(format!(
                "[MzMLbWriter] cannot write format {}",
                config.format
            )));
        }
        via_temp_file(out, ".mzMLb", |p| {
            mzmlb::write_mzmlb(msd, p, config, progress)
        })
    }
}

/// The mz5 writer (`--mz5`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Mz5Writer;

impl Writer for Mz5Writer {
    fn format(&self) -> Format {
        Format::Mz5
    }

    fn write(
        &self,
        msd: &MSData,
        out: &mut dyn Write,
        config: &WriteConfig,
        progress: &mut dyn Progress,
    ) -> Result<()> {
        if config.format != Format::Mz5 {
            return Err(Error::Unsupported(format!(
                "[Mz5Writer] cannot write format {}",
                config.format
            )));
        }
        via_temp_file(out, ".mz5", |p| mz5::write_mz5(msd, p, config, progress))
    }
}

#[cfg(test)]
mod tests;
