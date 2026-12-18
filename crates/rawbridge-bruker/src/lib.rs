//! Bruker readers for rawbridge, one cargo feature per file family (both on by default):
//!
//! - `tdf`: timsTOF TDF and TSF acquisitions, and ProteoScape miniTDF spectra with the
//!   `minitdf` feature ([`tdf`], the rawbridge-bruker-tdf crate, formerly sage-plus-tdf).
//! - `baf`: BAF acquisitions ([`baf`], the rawbridge-bruker-baf crate, formerly sage-plus-baf).
//!
//! The two decoders live in separate crates because they carry different licences
//! (rawbridge-bruker-tdf is `Apache-2.0 AND MIT`, rawbridge-bruker-baf `MIT OR Apache-2.0`) and
//! a crate has one licence field. This crate only re-exports them.

#[cfg(feature = "baf")]
pub use rawbridge_bruker_baf as baf;
#[cfg(feature = "tdf")]
pub use rawbridge_bruker_tdf as tdf;
