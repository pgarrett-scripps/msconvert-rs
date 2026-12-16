//! mzMLb (`--mzMLb`): mzML XML and binary arrays in one HDF5 file. pwiz:
//! `pwiz/data/msdata/mzmlb/Connection_mzMLb`, the mzMLb branches of `Serializer_mzML`,
//! `IO` and `Index_mzML`, and `Reader_mzMLb`.

pub mod connection;
pub mod read;
pub mod write;

pub use connection::ConnectionMzMLb;
pub use read::{ChromatogramListMzMLb, ReaderMzMLb, SpectrumListMzMLb, read_mzmlb};
pub use write::{write_mzmlb, write_mzmlb_with_log};
