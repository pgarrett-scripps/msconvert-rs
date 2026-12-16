//! Composition root registries. Owner: coordinator. One line per reader/writer, in pwiz
//! `ExtendedReaderList` identification order for readers.

use msc_io::{ReaderList, Writer};

/// Readers in pwiz identification order.
pub fn readers() -> ReaderList {
    #[allow(unused_mut)]
    let mut list = ReaderList::new();
    // mzML reader: registered when S1-mzml-read lands.
    list
}

/// Writers, one per output format.
pub fn writers() -> Vec<Box<dyn Writer>> {
    vec![Box::new(msc_mzml::write::MzMLWriter)]
}
