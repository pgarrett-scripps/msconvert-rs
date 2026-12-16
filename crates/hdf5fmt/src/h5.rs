//! Thin, checked wrapper over the HDF5 C API (`hdf5-metno-sys`), with exactly the calls the
//! pwiz mzMLb and mz5 code uses.
//!
//! The bundled HDF5 build is not thread-safe, so every call runs under
//! [`hdf5_sys::LOCK`] (a reentrant mutex shared with any other user of the sys crate).
//! Identifiers are owned by [`Hid`], which closes them on drop (under the lock).

use hdf5_sys::h5::{herr_t, hsize_t};
use hdf5_sys::h5d::*;
use hdf5_sys::h5e::{H5E_DEFAULT, H5Eclear2, H5Eset_auto2};
use hdf5_sys::h5f::*;
use hdf5_sys::h5i::{H5Idec_ref, hid_t};
use hdf5_sys::h5l::H5Lexists;
use hdf5_sys::h5p::*;
use hdf5_sys::h5s::*;
use hdf5_sys::h5t::*;
use msc_io::{Error, Result};
use std::ffi::{CString, c_void};
use std::sync::Once;

pub(crate) use hdf5_sys::LOCK;

static INIT: Once = Once::new();

/// Takes the library lock, initialising the library (and silencing its automatic error
/// printing, as pwiz does with `H5Eset_auto(H5E_DEFAULT, NULL, NULL)`) on first use.
pub(crate) fn lock() -> parking_lot::ReentrantMutexGuard<'static, ()> {
    let g = LOCK.lock();
    INIT.call_once(|| unsafe {
        hdf5_sys::h5::H5open();
        H5Eset_auto2(H5E_DEFAULT, None, std::ptr::null_mut());
    });
    g
}

/// The innermost message of the current HDF5 error stack.
fn error_stack_message() -> String {
    use hdf5_sys::h5e::{H5E_direction_t, H5E_error2_t, H5Ewalk2};
    unsafe extern "C" fn walk(
        n: std::ffi::c_uint,
        err: *const H5E_error2_t,
        data: *mut c_void,
    ) -> herr_t {
        if n == 0 && !err.is_null() {
            let out = unsafe { &mut *(data as *mut String) };
            let e = unsafe { &*err };
            let text = |p: *const std::ffi::c_char| {
                if p.is_null() {
                    String::new()
                } else {
                    unsafe { std::ffi::CStr::from_ptr(p) }
                        .to_string_lossy()
                        .into_owned()
                }
            };
            *out = format!("{}: {}", text(e.func_name), text(e.desc));
        }
        0
    }
    let mut msg = String::new();
    unsafe {
        H5Ewalk2(
            H5E_DEFAULT,
            H5E_direction_t::H5E_WALK_UPWARD,
            Some(walk),
            &mut msg as *mut String as *mut c_void,
        )
    };
    msg
}

fn fail(what: &str) -> Error {
    let detail = error_stack_message();
    unsafe { H5Eclear2(H5E_DEFAULT) };
    if detail.is_empty() {
        Error::Malformed(format!("[HDF5] {what} failed"))
    } else {
        Error::Malformed(format!("[HDF5] {what} failed ({detail})"))
    }
}

fn check(r: herr_t, what: &str) -> Result<()> {
    if r < 0 { Err(fail(what)) } else { Ok(()) }
}

fn cstr(s: &str) -> Result<CString> {
    CString::new(s).map_err(|_| Error::Malformed(format!("[HDF5] name contains NUL: {s:?}")))
}

/// An owned HDF5 identifier, released with `H5Idec_ref` on drop.
#[derive(Debug)]
pub(crate) struct Hid(hid_t);

impl Hid {
    fn new(id: hid_t, what: &str) -> Result<Hid> {
        if id < 0 { Err(fail(what)) } else { Ok(Hid(id)) }
    }
    pub fn id(&self) -> hid_t {
        self.0
    }
}

impl Drop for Hid {
    fn drop(&mut self) {
        let _g = lock();
        unsafe { H5Idec_ref(self.0) };
    }
}

/// A predefined (library-owned) type id.
pub(crate) fn native(t: &'static hid_t) -> hid_t {
    let _g = lock();
    *t
}

pub(crate) fn t_schar() -> hid_t {
    native(H5T_NATIVE_SCHAR)
}
pub(crate) fn t_float() -> hid_t {
    native(H5T_NATIVE_FLOAT)
}
pub(crate) fn t_double() -> hid_t {
    native(H5T_NATIVE_DOUBLE)
}
pub(crate) fn t_llong() -> hid_t {
    native(H5T_NATIVE_LLONG)
}
pub(crate) fn t_ushort() -> hid_t {
    native(H5T_NATIVE_USHORT)
}
/// `unsigned long` of the reference build (Windows, LLP64): 32 bits.
pub(crate) fn t_ulong() -> hid_t {
    native(H5T_NATIVE_UINT)
}

/// `H5Tcreate(H5T_OPAQUE, 1)`.
pub(crate) fn opaque_type() -> Result<Hid> {
    let _g = lock();
    Hid::new(
        unsafe { H5Tcreate(H5T_class_t::H5T_OPAQUE, 1) },
        "H5Tcreate(opaque)",
    )
}

/// Variable-length C string type (`StrType(PredType::C_S1, H5T_VARIABLE)`).
pub(crate) fn vstring_type() -> Result<Hid> {
    let _g = lock();
    let t = Hid::new(unsafe { H5Tcopy(*H5T_C_S1) }, "H5Tcopy(C_S1)")?;
    check(unsafe { H5Tset_size(t.0, H5T_VARIABLE) }, "H5Tset_size")?;
    Ok(t)
}

/// Fixed-length C string type (`StrType(PredType::C_S1, len)`, NUL-terminated).
pub(crate) fn fstring_type(len: usize) -> Result<Hid> {
    let _g = lock();
    let t = Hid::new(unsafe { H5Tcopy(*H5T_C_S1) }, "H5Tcopy(C_S1)")?;
    check(unsafe { H5Tset_size(t.0, len) }, "H5Tset_size")?;
    Ok(t)
}

/// Builder for a compound type (`CompType`).
pub(crate) struct Compound(Hid);

impl Compound {
    pub fn new(size: usize) -> Result<Compound> {
        let _g = lock();
        Ok(Compound(Hid::new(
            unsafe { H5Tcreate(H5T_class_t::H5T_COMPOUND, size) },
            "H5Tcreate(compound)",
        )?))
    }
    pub fn member(self, name: &str, offset: usize, t: hid_t) -> Result<Compound> {
        let _g = lock();
        let n = cstr(name)?;
        check(
            unsafe { H5Tinsert(self.0.0, n.as_ptr(), offset, t) },
            "H5Tinsert",
        )?;
        Ok(self)
    }
    pub fn build(self) -> Hid {
        self.0
    }
}

/// `VarLenType(base)`.
pub(crate) fn vlen_type(base: hid_t) -> Result<Hid> {
    let _g = lock();
    Hid::new(unsafe { H5Tvlen_create(base) }, "H5Tvlen_create")
}

/// Size of a datatype in bytes.
pub(crate) fn type_size(t: hid_t) -> usize {
    let _g = lock();
    unsafe { H5Tget_size(t) }
}

/// An open HDF5 file.
#[derive(Debug)]
pub(crate) struct File(Hid);

impl File {
    /// `H5Fcreate(path, H5F_ACC_TRUNC)` with the metadata/raw-data cache pwiz sets
    /// (`nbytes = max(default, cache_bytes)`, `w0 = w0`; `rdcc_nslots` when given).
    pub fn create(path: &str, cache_bytes: usize, slots: Option<usize>, w0: f64) -> Result<File> {
        let _g = lock();
        let p = cstr(path)?;
        let fapl = Hid::new(unsafe { H5Pcreate(*H5P_CLS_FILE_ACCESS) }, "H5Pcreate")?;
        set_cache(&fapl, cache_bytes, slots, w0)?;
        let f = Hid::new(
            unsafe { H5Fcreate(p.as_ptr(), H5F_ACC_TRUNC, H5P_DEFAULT, fapl.0) },
            "H5Fcreate",
        )
        .map_err(|_| Error::Io(std::io::Error::other(format!("could not create {path}"))))?;
        Ok(File(f))
    }

    /// `H5Fopen(path, H5F_ACC_RDONLY)`, optionally with pwiz's mz5 cache settings.
    pub fn open_read(path: &str, cache: Option<(usize, usize)>) -> Result<File> {
        let _g = lock();
        let p = cstr(path)?;
        let fapl = Hid::new(unsafe { H5Pcreate(*H5P_CLS_FILE_ACCESS) }, "H5Pcreate")?;
        if let Some((bytes, slots)) = cache {
            let (mut nelemts, mut nslots, mut nbytes, mut w0) = (0, 0usize, 0usize, 0f64);
            check(
                unsafe { H5Pget_cache(fapl.0, &mut nelemts, &mut nslots, &mut nbytes, &mut w0) },
                "H5Pget_cache",
            )?;
            check(
                unsafe { H5Pset_cache(fapl.0, nelemts, slots, bytes, w0) },
                "H5Pset_cache",
            )?;
        }
        let f = Hid::new(
            unsafe { H5Fopen(p.as_ptr(), H5F_ACC_RDONLY, fapl.0) },
            "H5Fopen",
        )?;
        Ok(File(f))
    }

    pub fn id(&self) -> hid_t {
        self.0.0
    }

    /// `H5Lexists`.
    pub fn exists(&self, name: &str) -> bool {
        let _g = lock();
        let Ok(n) = cstr(name) else { return false };
        let r = unsafe { H5Lexists(self.0.0, n.as_ptr(), H5P_DEFAULT) } > 0;
        unsafe { H5Eclear2(H5E_DEFAULT) };
        r
    }

    /// `H5Dopen(name)`, with a chunk cache of at least one chunk and `w0 = 1` when the
    /// dataset is chunked (pwiz's mzMLb reader).
    pub fn open_dataset(&self, name: &str, chunk_cache: bool) -> Result<Dataset> {
        let _g = lock();
        let n = cstr(name)?;
        let dapl = Hid::new(unsafe { H5Pcreate(*H5P_CLS_DATASET_ACCESS) }, "H5Pcreate")?;
        if chunk_cache {
            let probe = Hid::new(
                unsafe { H5Dopen2(self.0.0, n.as_ptr(), H5P_DEFAULT) },
                "H5Dopen(probe)",
            )?;
            let dcpl = Hid::new(
                unsafe { H5Dget_create_plist(probe.0) },
                "H5Dget_create_plist",
            )?;
            let mut chunk: hsize_t = 0;
            unsafe { H5Pget_chunk(dcpl.0, 1, &mut chunk) };
            unsafe { H5Eclear2(H5E_DEFAULT) };
            let (mut nslots, mut nbytes, mut w0) = (0usize, 0usize, 0f64);
            check(
                unsafe { H5Pget_chunk_cache(dapl.0, &mut nslots, &mut nbytes, &mut w0) },
                "H5Pget_chunk_cache",
            )?;
            let nbytes = nbytes.max(chunk as usize);
            check(
                unsafe { H5Pset_chunk_cache(dapl.0, nslots, nbytes, 1.0) },
                "H5Pset_chunk_cache",
            )?;
        }
        let d = Hid::new(unsafe { H5Dopen2(self.0.0, n.as_ptr(), dapl.0) }, "H5Dopen")?;
        Dataset::from_hid(d)
    }

    /// `H5Dcreate` of a rank-1 dataset of `size` elements (`max` = None: unlimited).
    pub fn create_dataset(
        &self,
        name: &str,
        t: hid_t,
        size: u64,
        max: Option<u64>,
        dcpl: &DatasetCreate,
    ) -> Result<Dataset> {
        let _g = lock();
        let n = cstr(name)?;
        let dims = [size];
        let maxdims = [max.unwrap_or(H5S_UNLIMITED)];
        let space = Hid::new(
            unsafe { H5Screate_simple(1, dims.as_ptr(), maxdims.as_ptr()) },
            "H5Screate_simple",
        )?;
        let pl = dcpl.build()?;
        let d = Hid::new(
            unsafe {
                H5Dcreate2(
                    self.0.0,
                    n.as_ptr(),
                    t,
                    space.0,
                    H5P_DEFAULT,
                    pl.0,
                    H5P_DEFAULT,
                )
            },
            "H5Dcreate",
        )
        .map_err(|_| Error::Malformed(format!("could not create dataset {name}")))?;
        Dataset::from_hid(d)
    }

    /// `H5Fflush(H5F_SCOPE_LOCAL)`.
    pub fn flush(&self) -> Result<()> {
        let _g = lock();
        check(
            unsafe { H5Fflush(self.0.0, H5F_scope_t::H5F_SCOPE_LOCAL) },
            "H5Fflush",
        )
    }
}

fn set_cache(fapl: &Hid, cache_bytes: usize, slots: Option<usize>, w0: f64) -> Result<()> {
    let (mut nelemts, mut nslots, mut nbytes, mut _w0) = (0, 0usize, 0usize, 0f64);
    check(
        unsafe { H5Pget_cache(fapl.0, &mut nelemts, &mut nslots, &mut nbytes, &mut _w0) },
        "H5Pget_cache",
    )?;
    let nbytes = nbytes.max(cache_bytes);
    check(
        unsafe { H5Pset_cache(fapl.0, nelemts, slots.unwrap_or(nslots), nbytes, w0) },
        "H5Pset_cache",
    )
}

/// Dataset creation properties: chunking and the filter pipeline, applied in pwiz's order
/// (shuffle, deflate, fletcher32).
#[derive(Clone, Debug, Default)]
pub(crate) struct DatasetCreate {
    pub chunk: Option<u64>,
    pub shuffle: bool,
    pub deflate: Option<u32>,
    pub fletcher32: bool,
}

impl DatasetCreate {
    fn build(&self) -> Result<Hid> {
        let pl = Hid::new(unsafe { H5Pcreate(*H5P_CLS_DATASET_CREATE) }, "H5Pcreate")?;
        if let Some(c) = self.chunk {
            let dims = [c];
            check(
                unsafe { H5Pset_chunk(pl.0, 1, dims.as_ptr()) },
                "H5Pset_chunk",
            )?;
        }
        if self.shuffle {
            check(unsafe { H5Pset_shuffle(pl.0) }, "H5Pset_shuffle")?;
        }
        if let Some(level) = self.deflate {
            check(unsafe { H5Pset_deflate(pl.0, level) }, "H5Pset_deflate")?;
        }
        if self.fletcher32 {
            check(unsafe { H5Pset_fletcher32(pl.0) }, "H5Pset_fletcher32")?;
        }
        Ok(pl)
    }
}

/// An open rank-1 dataset.
#[derive(Debug)]
pub(crate) struct Dataset {
    id: Hid,
    size: u64,
}

impl Dataset {
    fn from_hid(id: Hid) -> Result<Dataset> {
        let space = Hid::new(unsafe { H5Dget_space(id.0) }, "H5Dget_space")?;
        let mut dims = [0 as hsize_t; 1];
        let mut maxdims = [0 as hsize_t; 1];
        let rank =
            unsafe { H5Sget_simple_extent_dims(space.0, dims.as_mut_ptr(), maxdims.as_mut_ptr()) };
        if rank < 0 {
            return Err(fail("H5Sget_simple_extent_dims"));
        }
        let size = if rank == 0 { 1 } else { dims[0] };
        Ok(Dataset { id, size })
    }

    /// Number of elements.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// `H5Dset_extent` to grow the dataset to `size` elements.
    pub fn extend(&mut self, size: u64) -> Result<()> {
        let _g = lock();
        let dims = [size];
        check(
            unsafe { H5Dset_extent(self.id.0, dims.as_ptr()) },
            "H5Dset_extent",
        )?;
        self.size = size;
        Ok(())
    }

    /// Write `count` elements of memory type `t` from `buf` at element offset `pos`.
    ///
    /// # Safety
    /// `buf` must point to `count` valid elements of memory type `t`.
    pub unsafe fn write_raw(
        &self,
        t: hid_t,
        pos: u64,
        count: u64,
        buf: *const c_void,
    ) -> Result<()> {
        if count == 0 {
            return Ok(());
        }
        let _g = lock();
        let fspace = Hid::new(unsafe { H5Dget_space(self.id.0) }, "H5Dget_space")?;
        let start = [pos];
        let cnt = [count];
        check(
            unsafe {
                H5Sselect_hyperslab(
                    fspace.0,
                    H5S_seloper_t::H5S_SELECT_SET,
                    start.as_ptr(),
                    std::ptr::null(),
                    cnt.as_ptr(),
                    std::ptr::null(),
                )
            },
            "H5Sselect_hyperslab",
        )?;
        let mspace = Hid::new(
            unsafe { H5Screate_simple(1, cnt.as_ptr(), cnt.as_ptr()) },
            "H5Screate_simple",
        )?;
        check(
            unsafe { H5Dwrite(self.id.0, t, mspace.0, fspace.0, H5P_DEFAULT, buf) },
            "H5Dwrite",
        )
    }

    /// Read `count` elements at `pos` into `buf` (memory type `t`).
    ///
    /// # Safety
    /// `buf` must have room for `count` elements of memory type `t`.
    pub unsafe fn read_raw(&self, t: hid_t, pos: u64, count: u64, buf: *mut c_void) -> Result<()> {
        if count == 0 {
            return Ok(());
        }
        if pos.checked_add(count).is_none_or(|end| end > self.size) {
            return Err(Error::Malformed(format!(
                "[HDF5] read of {count} elements at {pos} is beyond the dataset size {}",
                self.size
            )));
        }
        let _g = lock();
        let fspace = Hid::new(unsafe { H5Dget_space(self.id.0) }, "H5Dget_space")?;
        let start = [pos];
        let cnt = [count];
        check(
            unsafe {
                H5Sselect_hyperslab(
                    fspace.0,
                    H5S_seloper_t::H5S_SELECT_SET,
                    start.as_ptr(),
                    std::ptr::null(),
                    cnt.as_ptr(),
                    std::ptr::null(),
                )
            },
            "H5Sselect_hyperslab",
        )?;
        let mspace = Hid::new(
            unsafe { H5Screate_simple(1, cnt.as_ptr(), cnt.as_ptr()) },
            "H5Screate_simple",
        )?;
        check(
            unsafe { H5Dread(self.id.0, t, mspace.0, fspace.0, H5P_DEFAULT, buf) },
            "H5Dread",
        )
    }

    /// Typed read of `n` elements at `pos`.
    pub fn read_vec<T: Copy + Default>(&self, t: hid_t, pos: u64, n: usize) -> Result<Vec<T>> {
        let mut v = vec![T::default(); n];
        unsafe { self.read_raw(t, pos, n as u64, v.as_mut_ptr() as *mut c_void)? };
        Ok(v)
    }

    /// `H5Treclaim` (vlen memory) for `n` elements of memory type `t` in `buf`.
    ///
    /// # Safety
    /// `buf` must hold `n` elements of `t` filled by a read of this library.
    pub unsafe fn reclaim(t: hid_t, n: u64, buf: *mut c_void) {
        if n == 0 {
            return;
        }
        let _g = lock();
        let dims = [n];
        let space = unsafe { H5Screate_simple(1, dims.as_ptr(), std::ptr::null()) };
        if space >= 0 {
            unsafe {
                H5Treclaim(t, space, H5P_DEFAULT, buf);
                H5Idec_ref(space);
            }
        }
    }

    /// Write a fixed-length, NUL-terminated string attribute (`H5T_C_S1` of `size` bytes).
    pub fn write_string_attribute(&self, name: &str, value: &str, size: usize) -> Result<()> {
        let _g = lock();
        let n = cstr(name)?;
        let space = Hid::new(unsafe { H5Screate(H5S_class_t::H5S_SCALAR) }, "H5Screate")?;
        let t = Hid::new(unsafe { H5Tcopy(*H5T_C_S1) }, "H5Tcopy")?;
        check(unsafe { H5Tset_size(t.0, size) }, "H5Tset_size")?;
        check(
            unsafe { H5Tset_strpad(t.0, H5T_str_t::H5T_STR_NULLTERM) },
            "H5Tset_strpad",
        )?;
        let a = Hid::new(
            unsafe {
                hdf5_sys::h5a::H5Acreate2(
                    self.id.0,
                    n.as_ptr(),
                    t.0,
                    space.0,
                    H5P_DEFAULT,
                    H5P_DEFAULT,
                )
            },
            "H5Acreate",
        )?;
        let mut buf = value.as_bytes().to_vec();
        buf.resize(size.max(buf.len() + 1), 0);
        check(
            unsafe { hdf5_sys::h5a::H5Awrite(a.0, t.0, buf.as_ptr() as *const c_void) },
            "H5Awrite",
        )
    }

    /// Read a fixed-length string attribute (`None` when absent). With `type_only`, only
    /// checks that the attribute and its type can be opened (pwiz's identify path).
    pub fn read_string_attribute(&self, name: &str, type_only: bool) -> Option<Result<String>> {
        let _g = lock();
        let n = cstr(name).ok()?;
        let a = unsafe { hdf5_sys::h5a::H5Aopen(self.id.0, n.as_ptr(), H5P_DEFAULT) };
        if a < 0 {
            unsafe { H5Eclear2(H5E_DEFAULT) };
            return None;
        }
        let a = Hid(a);
        let ft = match Hid::new(unsafe { hdf5_sys::h5a::H5Aget_type(a.0) }, "H5Aget_type") {
            Ok(t) => t,
            Err(e) => return Some(Err(e)),
        };
        if type_only {
            return Some(Ok(String::new()));
        }
        let class = unsafe { H5Tget_class(ft.0) };
        let is_variable = unsafe { H5Tis_variable_str(ft.0) } > 0;
        if class != H5T_class_t::H5T_STRING || is_variable {
            return Some(Ok(String::new()));
        }
        let size = unsafe { H5Tget_size(ft.0) };
        let mt = match Hid::new(
            unsafe { H5Tget_native_type(ft.0, H5T_direction_t::H5T_DIR_ASCEND) },
            "H5Tget_native_type",
        ) {
            Ok(t) => t,
            Err(e) => return Some(Err(e)),
        };
        let mut buf = vec![0u8; size.max(1)];
        if let Err(e) = check(
            unsafe { hdf5_sys::h5a::H5Aread(a.0, mt.0, buf.as_mut_ptr() as *mut c_void) },
            "H5Aread",
        ) {
            return Some(Err(e));
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        Some(Ok(String::from_utf8_lossy(&buf[..end]).into_owned()))
    }
}

/// Names of the objects in the root group, in index order (`getObjnameByIdx`).
pub(crate) fn root_names(file: &File) -> Result<Vec<String>> {
    use hdf5_sys::h5::{H5_index_t, H5_iter_order_t};
    use hdf5_sys::h5l::H5Lget_name_by_idx;
    let _g = lock();
    let dot = cstr(".")?;
    let mut info: hdf5_sys::h5g::H5G_info_t = unsafe { std::mem::zeroed() };
    check(
        unsafe { hdf5_sys::h5g::H5Gget_info(file.id(), &mut info) },
        "H5Gget_info",
    )?;
    let mut out = Vec::with_capacity(info.nlinks as usize);
    for i in 0..info.nlinks {
        let len = unsafe {
            H5Lget_name_by_idx(
                file.id(),
                dot.as_ptr(),
                H5_index_t::H5_INDEX_NAME,
                H5_iter_order_t::H5_ITER_INC,
                i,
                std::ptr::null_mut(),
                0,
                H5P_DEFAULT,
            )
        };
        if len < 0 {
            return Err(fail("H5Lget_name_by_idx"));
        }
        let mut buf = vec![0u8; len as usize + 1];
        unsafe {
            H5Lget_name_by_idx(
                file.id(),
                dot.as_ptr(),
                H5_index_t::H5_INDEX_NAME,
                H5_iter_order_t::H5_ITER_INC,
                i,
                buf.as_mut_ptr() as *mut std::ffi::c_char,
                buf.len(),
                H5P_DEFAULT,
            )
        };
        buf.truncate(len as usize);
        out.push(String::from_utf8_lossy(&buf).into_owned());
    }
    Ok(out)
}

/// HDF5 superblock signature (`\x89HDF\r\n\x1a\n`), the identification check pwiz's
/// `Reader_mzMLb` and `Reader_mz5` start with.
pub const HDF5_SIGNATURE: [u8; 8] = [0x89, 0x48, 0x44, 0x46, 0x0d, 0x0a, 0x1a, 0x0a];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deflate_shuffle_fletcher_are_available() {
        let _g = lock();
        for f in [1, 2, 3] {
            assert!(
                unsafe { hdf5_sys::h5z::H5Zfilter_avail(f) } > 0,
                "filter {f}"
            );
        }
    }
}
