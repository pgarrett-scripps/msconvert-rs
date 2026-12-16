// Ported from ProteoWizard pwiz/data/msdata/mzmlb/Connection_mzMLb.cpp at ed8dc8a
// (Apache-2.0). See NOTICE.

//! `Connection_mzMLb`: the HDF5 file behind an mzMLb document.
//!
//! - The mzML XML lives in the 1-D `char` dataset `mzML` (chunked by `--mzMLbChunkSize`,
//!   deflated by `--mzMLbCompressionLevel` when > 0, fletcher32), with the attribute
//!   `version` = `"mzMLb 1.0"` (10-byte NUL-terminated string).
//! - Every other dataset is a stream of one element type that grows as arrays are appended;
//!   its chunk is `chunk_size / element bytes` elements, with shuffle (elements wider than one
//!   byte) and deflate when the level is > 0, and fletcher32 always.

use crate::h5::{self, Dataset, DatasetCreate, File, Hid};
use hdf5_sys::h5i::hid_t;
use msc_io::{Error, Result};
use std::collections::BTreeMap;
use std::ffi::c_void;

/// pwiz `CURRENT_VERSION`.
pub const CURRENT_VERSION: &str = "mzMLb 1.0";

/// Name of the dataset holding the mzML XML.
pub const MZML_DATASET: &str = "mzML";

#[derive(Debug, Default)]
struct Stream {
    dataset: Option<Dataset>,
    pos: u64,
}

/// An mzMLb file opened for writing or reading.
#[derive(Debug)]
pub struct ConnectionMzMLb {
    file: File,
    chunk_size: u64,
    compression_level: u32,
    opaque: Hid,
    mzml: Stream,
    binary: BTreeMap<String, Stream>,
}

impl ConnectionMzMLb {
    /// pwiz `Connection_mzMLb(filename, chunk_size, compression_level)`: create (truncate)
    /// `path` for writing.
    pub fn create(path: &str, chunk_size: i32, compression_level: i32) -> Result<Self> {
        if chunk_size <= 0 {
            return Err(Error::User(format!(
                "[Connection_mzMLb] --mzMLbChunkSize must be positive (got {chunk_size})"
            )));
        }
        if !(0..=9).contains(&compression_level) {
            return Err(Error::User(format!(
                "[Connection_mzMLb] --mzMLbCompressionLevel must be 0-9 (got {compression_level})"
            )));
        }
        let chunk_size = chunk_size as u64;
        let file = File::create(path, chunk_size as usize, None, 1.0).map_err(|_| {
            Error::Io(std::io::Error::other(
                "[Connection_mzMLb::Connection_mzMLb()] Could not open or create mzMLb file for writing.",
            ))
        })?;
        let dcpl = DatasetCreate {
            chunk: Some(chunk_size),
            shuffle: false,
            deflate: (compression_level > 0).then_some(compression_level as u32),
            fletcher32: true,
        };
        let dataset = file.create_dataset(MZML_DATASET, h5::t_schar(), 0, None, &dcpl)?;
        dataset.write_string_attribute("version", CURRENT_VERSION, 10)?;
        Ok(ConnectionMzMLb {
            file,
            chunk_size,
            compression_level: compression_level as u32,
            opaque: h5::opaque_type()?,
            mzml: Stream {
                dataset: Some(dataset),
                pos: 0,
            },
            binary: BTreeMap::new(),
        })
    }

    /// pwiz `Connection_mzMLb(filename, identifyOnly)`: open for reading. Fails unless the
    /// file has an `mzML` dataset with a `version` attribute; unless `identify_only`, the
    /// version must be `"mzMLb 1.0"`.
    pub fn open(path: &str, identify_only: bool) -> Result<Self> {
        let file = File::open_read(path, None).map_err(|_| {
            Error::Malformed(
                "[Connection_mzMLb::open()] Could not open mzMLb file for reading.".into(),
            )
        })?;
        if !file.exists(MZML_DATASET) {
            return Err(Error::Malformed(
                "[Connection_mzMLb::open()] Could not open mzML dataset for reading.".into(),
            ));
        }
        let dataset = file.open_dataset(MZML_DATASET, true).map_err(|_| {
            Error::Malformed(
                "[Connection_mzMLb::open()] Could not open mzML dataset for reading.".into(),
            )
        })?;
        match dataset.read_string_attribute("version", identify_only) {
            None => {
                return Err(Error::Malformed(
                    "[Connection_mzMLb::open()] This does not look like an mzMLb file.".into(),
                ));
            }
            Some(Err(e)) => return Err(e),
            Some(Ok(version)) => {
                if !identify_only && version != CURRENT_VERSION {
                    return Err(Error::Unsupported(format!(
                        "[Connection_mzMLb::open()] Cannot read this version of mzMLb: \"{version}\" (or version is not fixed-length string); only {CURRENT_VERSION} is supported"
                    )));
                }
            }
        }
        Ok(ConnectionMzMLb {
            file,
            chunk_size: 0,
            compression_level: 0,
            opaque: h5::opaque_type()?,
            mzml: Stream {
                dataset: Some(dataset),
                pos: 0,
            },
            binary: BTreeMap::new(),
        })
    }

    /// Size of the `mzML` dataset in bytes.
    pub fn mzml_size(&self) -> u64 {
        self.mzml.dataset.as_ref().map_or(0, |d| d.size())
    }

    /// Append XML text to the `mzML` dataset (pwiz `write(const char*, n)`).
    pub fn write_mzml(&mut self, s: &[u8]) -> Result<()> {
        let st = &mut self.mzml;
        let d = st.dataset.as_mut().expect("mzML dataset");
        let n = s.len() as u64;
        if st.pos + n > d.size() {
            d.extend(st.pos + n)?;
        }
        unsafe { d.write_raw(h5::t_schar(), st.pos, n, s.as_ptr() as *const c_void)? };
        st.pos += n;
        Ok(())
    }

    /// Read `buf.len()` bytes of the `mzML` dataset at `pos` (clamped to its end); returns
    /// the number of bytes read.
    pub fn read_mzml(&self, pos: u64, buf: &mut [u8]) -> Result<usize> {
        let d = self.mzml.dataset.as_ref().expect("mzML dataset");
        let n = (buf.len() as u64).min(d.size().saturating_sub(pos));
        unsafe { d.read_raw(h5::t_schar(), pos, n, buf.as_mut_ptr() as *mut c_void)? };
        Ok(n as usize)
    }

    /// pwiz `exists(id)`.
    pub fn exists(&self, id: &str) -> bool {
        self.file.exists(id)
    }

    /// pwiz `size(id)`: number of elements of dataset `id`.
    pub fn size(&mut self, id: &str) -> Result<u64> {
        Ok(self
            .open_stream(id)?
            .dataset
            .as_ref()
            .map_or(0, |d| d.size()))
    }

    /// pwiz `seek(id, 0, cur)` as the writer uses it: the current element position of a
    /// stream (0 for a stream not yet written).
    pub fn tell(&mut self, id: &str) -> u64 {
        self.binary.entry(id.to_string()).or_default().pos
    }

    /// pwiz `seek(id, off, beg)`.
    pub fn seek(&mut self, id: &str, pos: u64) {
        self.binary.entry(id.to_string()).or_default().pos = pos;
    }

    fn open_stream(&mut self, id: &str) -> Result<&mut Stream> {
        let s = self.binary.entry(id.to_string()).or_default();
        if s.dataset.is_none() {
            s.dataset = Some(self.file.open_dataset(id, true).map_err(|e| {
                Error::Malformed(format!(
                    "[Connection_mzMLb::read()] Could not open dataset {id} for reading. ({e})"
                ))
            })?);
        }
        Ok(s)
    }

    /// Typed read of `n` elements at the stream position, advancing it.
    fn read_typed<T: Copy + Default>(&mut self, id: &str, t: hid_t, n: usize) -> Result<Vec<T>> {
        let s = self.open_stream(id)?;
        let d = s.dataset.as_ref().expect("opened");
        let v = d.read_vec::<T>(t, s.pos, n).map_err(|e| {
            Error::Malformed(format!(
                "[Connection_mzMLb::read()] dataset {id}: {e} (array of {n} at {})",
                s.pos
            ))
        })?;
        s.pos += n as u64;
        Ok(v)
    }

    /// pwiz `read(id, double*, n)` (the dataset's type is converted to double).
    pub fn read_f64(&mut self, id: &str, n: usize) -> Result<Vec<f64>> {
        self.read_typed(id, h5::t_double(), n)
    }

    /// pwiz `read(id, long long*, n)`.
    pub fn read_i64(&mut self, id: &str, n: usize) -> Result<Vec<i64>> {
        self.read_typed(id, h5::t_llong(), n)
    }

    /// pwiz `read(id, char*, n)`.
    pub fn read_chars(&mut self, id: &str, n: usize) -> Result<Vec<u8>> {
        let v: Vec<i8> = self.read_typed(id, h5::t_schar(), n)?;
        Ok(v.into_iter().map(|c| c as u8).collect())
    }

    /// pwiz `read_opaque(id, buf, n)`.
    pub fn read_opaque(&mut self, id: &str, n: usize) -> Result<Vec<u8>> {
        let t = self.opaque.id();
        self.read_typed(id, t, n)
    }

    /// pwiz `write(path, buf, n, native_format, format, bytes)`: append to stream `id`,
    /// creating the dataset on first use.
    fn write_typed(
        &mut self,
        id: &str,
        t: hid_t,
        bytes: u64,
        buf: *const c_void,
        n: u64,
    ) -> Result<()> {
        let (chunk_size, level) = (self.chunk_size, self.compression_level);
        let stream = self.binary.entry(id.to_string()).or_default();
        match stream.dataset.as_mut() {
            None => {
                let chunk = chunk_size / bytes;
                if chunk == 0 {
                    return Err(Error::User(format!(
                        "[Connection_mzMLb] --mzMLbChunkSize {chunk_size} is smaller than one {bytes}-byte element"
                    )));
                }
                let dcpl = DatasetCreate {
                    chunk: Some(chunk),
                    shuffle: level > 0 && bytes > 1,
                    deflate: (level > 0).then_some(level),
                    fletcher32: true,
                };
                stream.dataset = Some(self.file.create_dataset(id, t, n, None, &dcpl)?);
            }
            Some(d) => {
                if stream.pos + n > d.size() {
                    d.extend(stream.pos + n)?;
                }
            }
        }
        let d = stream.dataset.as_ref().expect("created");
        unsafe { d.write_raw(t, stream.pos, n, buf)? };
        stream.pos += n;
        Ok(())
    }

    /// pwiz `write(id, const float*, n)`.
    pub fn write_f32(&mut self, id: &str, v: &[f32]) -> Result<()> {
        self.write_typed(
            id,
            h5::t_float(),
            4,
            v.as_ptr() as *const c_void,
            v.len() as u64,
        )
    }
    /// pwiz `write(id, const double*, n)`.
    pub fn write_f64(&mut self, id: &str, v: &[f64]) -> Result<()> {
        self.write_typed(
            id,
            h5::t_double(),
            8,
            v.as_ptr() as *const c_void,
            v.len() as u64,
        )
    }
    /// pwiz `write(id, const long long*, n)`.
    pub fn write_i64(&mut self, id: &str, v: &[i64]) -> Result<()> {
        self.write_typed(
            id,
            h5::t_llong(),
            8,
            v.as_ptr() as *const c_void,
            v.len() as u64,
        )
    }
    /// pwiz `write(id, const char*, n)`.
    pub fn write_chars(&mut self, id: &str, v: &[u8]) -> Result<()> {
        self.write_typed(
            id,
            h5::t_schar(),
            1,
            v.as_ptr() as *const c_void,
            v.len() as u64,
        )
    }
    /// pwiz `write_opaque(id, buf, n)`.
    pub fn write_opaque(&mut self, id: &str, v: &[u8]) -> Result<()> {
        let t = self.opaque.id();
        self.write_typed(id, t, 1, v.as_ptr() as *const c_void, v.len() as u64)
    }

    /// Flush the file (pwiz closes it, which flushes).
    pub fn close(self) -> Result<()> {
        self.file.flush()
    }
}
