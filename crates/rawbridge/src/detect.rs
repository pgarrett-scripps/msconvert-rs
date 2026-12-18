//! Format detection from the content of a path, not its extension.

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

/// An input format `open` can detect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Format {
    /// Thermo Fisher `.raw` (a single file starting with the Finnigan header).
    Thermo,
    /// Waters MassLynx `.raw` (a directory holding `_FUNC*.DAT`).
    Waters,
    /// Bruker timsTOF `.d` with `analysis.tdf`.
    BrukerTdf,
    /// Bruker timsTOF `.d` with `analysis.tsf` (no ion mobility, e.g. MALDI or timsTOF fleX).
    BrukerTsf,
    /// Bruker `.d` with `analysis.baf` (or the older FID/YEP/U2 layouts the BAF reader handles).
    BrukerBaf,
    /// Agilent MassHunter `.d` (a directory holding `AcqData/`).
    Agilent,
    /// SCIEX `.wiff` (an OLE compound file with a `SampleSubtree` storage).
    SciexWiff,
    /// SCIEX `.wiff2`.
    SciexWiff2,
    /// Shimadzu LabSolutions `.lcd` (an OLE compound file with Shimadzu raw-data storages).
    Shimadzu,
    /// mzML (plain XML, `<mzML` or `<indexedmzML`).
    MzML,
    /// mzMLb (HDF5 with an `mzML` dataset).
    MzMLb,
    /// Mascot Generic Format (`BEGIN IONS`).
    Mgf,
}

impl Format {
    /// The rawbridge cargo feature that reads this format.
    pub fn feature(self) -> &'static str {
        match self {
            Format::Thermo => "thermo",
            Format::Waters => "waters",
            Format::BrukerTdf | Format::BrukerTsf | Format::BrukerBaf => "bruker",
            Format::Agilent => "agilent",
            Format::SciexWiff | Format::SciexWiff2 => "sciex",
            Format::Shimadzu => "shimadzu",
            Format::MzML => "mzml",
            Format::MzMLb => "mzmlb",
            Format::Mgf => "mgf",
        }
    }

    /// The vendor section of [`crate::Settings`] that applies to this format, if any.
    pub fn vendor(self) -> Option<&'static str> {
        match self {
            Format::Thermo => Some("thermo"),
            Format::Waters => Some("waters"),
            Format::BrukerTdf | Format::BrukerTsf | Format::BrukerBaf => Some("bruker"),
            Format::Agilent => Some("agilent"),
            Format::SciexWiff | Format::SciexWiff2 => Some("sciex"),
            Format::Shimadzu => Some("shimadzu"),
            Format::MzML | Format::MzMLb | Format::Mgf => None,
        }
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Format::Thermo => "Thermo RAW",
            Format::Waters => "Waters RAW",
            Format::BrukerTdf => "Bruker TDF",
            Format::BrukerTsf => "Bruker TSF",
            Format::BrukerBaf => "Bruker BAF",
            Format::Agilent => "Agilent MassHunter",
            Format::SciexWiff => "SCIEX WIFF",
            Format::SciexWiff2 => "SCIEX WIFF2",
            Format::Shimadzu => "Shimadzu LCD",
            Format::MzML => "mzML",
            Format::MzMLb => "mzMLb",
            Format::Mgf => "MGF",
        })
    }
}

const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const HDF5_MAGIC: [u8; 8] = [0x89, b'H', b'D', b'F', b'\r', b'\n', 0x1A, b'\n'];
/// Bytes read from the start of a file to sniff text formats.
const TEXT_HEAD: usize = 64 * 1024;

fn io_error(path: &Path, source: std::io::Error) -> Error {
    Error::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn unknown(path: &Path, reason: impl Into<String>) -> Error {
    Error::UnknownFormat {
        path: path.to_path_buf(),
        reason: reason.into(),
    }
}

/// The path a reader should be given: a Bruker `analysis.tdf`/`.tsf`/`.baf` file is replaced by
/// its `.d` directory; anything else is returned unchanged.
pub(crate) fn normalise(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase());
    match (name.as_deref(), path.parent()) {
        (Some("analysis.tdf" | "analysis.tsf" | "analysis.baf"), Some(parent))
            if !parent.as_os_str().is_empty() =>
        {
            parent.to_path_buf()
        }
        _ => path.to_path_buf(),
    }
}

/// Detect the format of `path` from its content.
///
/// Directories: `_FUNC*.DAT` is Waters; `AcqData/` is Agilent; `analysis.tdf`, `analysis.tsf`
/// and `analysis.baf` are Bruker (also accepted as the file itself). Files: the Finnigan header is
/// Thermo; an OLE compound file is SCIEX WIFF or Shimadzu LCD by its storages; the HDF5 signature
/// is mzMLb; `<mzML`/`<indexedmzML` is mzML; `BEGIN IONS` is MGF. Only `.wiff2`, which has no
/// fixed signature, is recognised by its extension.
pub fn detect(path: impl AsRef<Path>) -> Result<Format> {
    let path = normalise(path.as_ref());
    let meta = std::fs::metadata(&path).map_err(|e| io_error(&path, e))?;
    if meta.is_dir() {
        return detect_dir(&path);
    }
    let mut file = std::fs::File::open(&path).map_err(|e| io_error(&path, e))?;
    let mut head = Vec::with_capacity(TEXT_HEAD);
    file.by_ref()
        .take(TEXT_HEAD as u64)
        .read_to_end(&mut head)
        .map_err(|e| io_error(&path, e))?;
    detect_file(&path, &head)
}

fn detect_dir(path: &Path) -> Result<Format> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(path).map_err(|e| io_error(path, e))? {
        let entry = entry.map_err(|e| io_error(path, e))?;
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    let has = |want: &str| names.iter().any(|n| n.eq_ignore_ascii_case(want));
    if names.iter().any(|n| {
        let n = n.to_ascii_uppercase();
        n.starts_with("_FUNC") && n.ends_with(".DAT")
    }) {
        return Ok(Format::Waters);
    }
    if let Some(acq) = names.iter().find(|n| n.eq_ignore_ascii_case("AcqData"))
        && path.join(acq).is_dir()
    {
        return Ok(Format::Agilent);
    }
    if has("analysis.tdf") {
        return Ok(Format::BrukerTdf);
    }
    if has("analysis.tsf") {
        return Ok(Format::BrukerTsf);
    }
    if has("analysis.baf") || has("fid") || has("Analysis.yep") || has("analysis.yep") {
        return Ok(Format::BrukerBaf);
    }
    Err(unknown(
        path,
        "a directory without _FUNC*.DAT (Waters), AcqData/ (Agilent) or analysis.tdf/.tsf/.baf (Bruker)",
    ))
}

fn detect_file(path: &Path, head: &[u8]) -> Result<Format> {
    if is_thermo(head) {
        return Ok(Format::Thermo);
    }
    if head.starts_with(&CFB_MAGIC) {
        return detect_cfb(path);
    }
    if head.starts_with(&HDF5_MAGIC) || head.get(512..520) == Some(&HDF5_MAGIC[..]) {
        return Ok(Format::MzMLb);
    }
    if head.starts_with(&[0x1F, 0x8B]) {
        return Err(Error::Unsupported {
            path: path.to_path_buf(),
            format: None,
            reason: "gzip-compressed input; decompress it first".into(),
        });
    }
    let text = String::from_utf8_lossy(head);
    if text.contains("<indexedmzML") || text.contains("<mzML") {
        return Ok(Format::MzML);
    }
    if text.lines().any(|l| l.trim() == "BEGIN IONS") {
        return Ok(Format::Mgf);
    }
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("wiff2"))
    {
        return Ok(Format::SciexWiff2);
    }
    Err(unknown(path, "no known signature in the first 64 KiB"))
}

/// `01 A1` then `Finnigan` in UTF-16LE.
fn is_thermo(head: &[u8]) -> bool {
    let finnigan: Vec<u8> = "Finnigan"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    head.len() >= 2 + finnigan.len()
        && head[..2] == [0x01, 0xA1]
        && head[2..2 + finnigan.len()] == finnigan[..]
}

fn detect_cfb(path: &Path) -> Result<Format> {
    let file = cfb::open(path).map_err(|e| io_error(path, e))?;
    let names: Vec<String> = file
        .read_root_storage()
        .map(|e| e.name().to_string())
        .collect();
    let has = |want: &str| names.iter().any(|n| n == want);
    if has("SampleSubtree") || has("MethodSubtree") || has("SampleTable") {
        return Ok(Format::SciexWiff);
    }
    if has("GUMM_Information") || names.iter().any(|n| n.ends_with("Raw Data")) {
        return Ok(Format::Shimadzu);
    }
    Err(unknown(
        path,
        format!(
            "an OLE compound file that is neither SCIEX WIFF nor Shimadzu LCD (root storages: {})",
            names.join(", ")
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thermo_header() {
        let mut head = vec![0x01, 0xA1];
        head.extend("Finnigan".encode_utf16().flat_map(u16::to_le_bytes));
        assert!(is_thermo(&head));
        assert!(!is_thermo(&head[..10]));
    }

    #[test]
    fn text_formats() {
        let p = Path::new("x.dat");
        assert_eq!(
            detect_file(p, b"<?xml version=\"1.0\"?>\n<indexedmzML xmlns=").unwrap(),
            Format::MzML
        );
        assert_eq!(
            detect_file(p, b"COM=x\nBEGIN IONS\nTITLE=a\n").unwrap(),
            Format::Mgf
        );
        assert!(matches!(
            detect_file(p, b"hello"),
            Err(Error::UnknownFormat { .. })
        ));
    }

    #[test]
    fn bruker_file_maps_to_directory() {
        assert_eq!(
            normalise(Path::new("/a/b.d/analysis.tdf")),
            PathBuf::from("/a/b.d")
        );
        assert_eq!(normalise(Path::new("/a/b.raw")), PathBuf::from("/a/b.raw"));
    }
}
