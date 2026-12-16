# mzMLb and mz5 (S5-hdf5, crate `msc-hdf5fmt`)

Port of pwiz `pwiz/data/msdata/mzmlb/*`, `pwiz/data/msdata/mz5/*`, `Serializer_mz5`,
`SpectrumList_mz5`, `ChromatogramList_mz5`, `Reader_mzMLb`, `Reader_mz5` and the mzMLb
branches of `Serializer_mzML`, `IO` and `Index_mzML` at ed8dc8a.

## Parity

Comparator: semantic only (the harness has no mzMLb/mz5 comparator). The test
`crates/hdf5fmt/tests/oracle_parity.rs` covers 4 pwiz corpus mzML inputs (BSA-FT-ETD,
DDA_IsolationWindow, Enolase SRM, Hela PASEF 6 frames) × 9 flag sets:
`--mzMLb`, `--mzMLb --mzMLbCompressionLevel 0 --mzMLbChunkSize 4096`, `--mzMLb --32 -z`,
`--mzMLb --mzTruncation 7 --intenTruncation 3 --mzLinear --intenDelta`,
`--mzMLb --zlib=off --mzMLbCompressionLevel 0`, `--mzMLb --numpressAll`, `--mz5`,
`--mz5 --32 -z`, `--mz5 --zlib=off`. Oracle outputs: `~/.cache/msconvert-rs/oracle-hdf5/`
(scripts in `scripts/`).

Per cell, with source file locations, SHA-1s and the MS:1001885 value masked:

1. oracle file and candidate file (written through the msconvert driver), both read with
   this crate's reader: strict msc-diff equal. **36/36 tier A.**
2. this crate's reading of the oracle file versus pwiz's reading of it (`wine msconvert x.mzMLb
   --mzML`): strict msc-diff equal. **36/36.**
3. pwiz's reading of the candidate file versus pwiz's reading of the oracle file (both
   converted to mzML by the oracle, `scripts/candidate_back.sh` through ajs): strict msc-diff
   equal. **36/36.**
4. mzMLb: the embedded `mzML` XML text is byte-identical to the oracle's for every
   non-numpress cell (18/18), and so are all HDF5 datasets' values.

HDF5 file bytes are not compared: the HDF5 library versions differ (pwiz links HDF5 1.x;
this crate builds HDF5 2.3), so object headers, B-trees and free space differ.

## Deliberate or inherited differences

| What | pwiz | here | Why |
| --- | --- | --- | --- |
| numpress payload bytes in mzMLb | zlib stream from zlib 1.x | zlib stream from `msc-numcodec` (flate2/zlib-rs) | Same decompressed bytes and decoded values; the encoded length (`encodedLength`, external offsets) can differ by a few bytes. Owned by `msc-numcodec`; tier A unaffected. |
| mz5 `FileInformation.deltaMZ/translateInten` without zlib | `doTranslating_` is uninitialised in `Configuration_mz5::init` when compression is off; the reference build writes 26 (true) | 1 | Both mean "translated"; readers test for non-zero. Data are written translated in both. |
| mz5 writer, m/z and intensity arrays of different lengths | writes them, giving a corrupt index | fails with an error naming the spectrum | Fail closed. |
| mz5 nested param groups | a group referenced from inside another group gets the same index as its parent (index collision) | the parent's slot is reserved first | pwiz bug; not reachable from mzML inputs without nested `referenceableParamGroupRef`. |
| mz5 file names with non-ASCII characters | Windows build: 8.3 short-name workaround or "MZ5 does not support Unicode in filepaths" | accepted | No such limit in this build. |
| mzMLb reader index | `mzML_spectrumIndex` / `mzML_chromatogramIndex` datasets (the XML has no `<indexList>`) | offsets from a scan of the XML (msc-mzml's reader) | Same elements for files written by pwiz or this crate. pwiz's `mzML_spectrumIndex_spotID` handling assigns every spot ID to the last index entry (bug); not reproduced, spot IDs come from the spectra. |
| mzMLb reader, integer array with prediction or numpress | undefined (pwiz's `predict()` dereferences the float array) | error | Fail closed; pwiz never writes such files. |
| `msc_io::Writer::write` (stream) for mzMLb/mz5 | pwiz writes to the file path only | writes to a temporary file in `$TMPDIR`, then copies it to the stream | The stream interface cannot seek into HDF5; see the proposed extension below. |

What pwiz's mz5 format itself loses (reproduced, not a difference): arrays other than m/z +
intensity (spectra) and time + intensity (chromatograms); cvParam values past 127 bytes and
userParam name/value/type past 255/127/63 bytes; scanSettings params; product params other
than the isolation window; unreferenced param groups; `spectrumRef`s to later spectra; terms
whose accession is not `PREFIX:` + 7 digits. On reading, contacts appear twice and components
come back grouped as sources, analyzers, detectors.

## Proposed msc-io extension (coordinator)

```rust
/// Write directly to `path` (formats that cannot stream, such as mz5 and mzMLb).
/// `None`: not supported, use `write`.
fn write_path(
    &self,
    msd: &MSData,
    path: &std::path::Path,
    config: &WriteConfig,
    progress: &mut dyn Progress,
) -> Option<Result<()>> {
    let _ = (msd, path, config, progress);
    None
}
```

`msc-convert`'s `write_file` would call it with its sibling temporary path before falling back
to the stream (keeping its write-then-rename behaviour). `MzMLbWriter` and `Mz5Writer` would
return `Some(msc_hdf5fmt::write_to_path(...))`.
