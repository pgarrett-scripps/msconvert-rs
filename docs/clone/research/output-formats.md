# msconvert 3.0.26121 output formats: what a comparator must check

Reference: ProteoWizard 3.0.26121, git ed8dc8ae3592fc6e5372a8eeb8acb2332c5ed35d (MSVC/Windows build, vendor DLLs enabled). All paths below are relative to the pwiz repository root. Line numbers refer to that commit.

## 0. Behaviour shared by all writers

| Item | Rule | Source |
| --- | --- | --- |
| Format selection | `--mzML` (default), `--mzXML`, `--mgf`, `--text`, `--ms1`, `--cms1`, `--ms2`, `--cms2`, `--mz5`, `--mzMLb`. Only text/mzML/mzXML/MGF/MS2/CMS2/mz5/mzMLb count toward "Multiple format flags specified"; `--ms1`/`--cms1` slip through and the last assignment wins in the order text, mzML, mzXML, MGF, MS1, CMS1, MS2, CMS2, mz5, mzMLb. | `pwiz_tools/commandline/msconvert.cpp:623-634` |
| Output path | `outdir / (base + ext)`. base = `--outfile` or `run.id` (not the input filename; falls back to the input basename if run.id is empty), a known extension is stripped from base, illegal chars `\ / * : ? < > \| "` and control chars become `_`. ext = `-e` verbatim, or the format extension plus `.gz` with `-g`. | `msconvert.cpp:82-118, 639-686` |
| Line endings | Files are opened in binary mode on Windows, so every writer emits `\n`, never `\r\n`. | `pwiz/data/msdata/MSDataFile.cpp:openFile` |
| Whole-file gzip (`-g`) | boost `gzip_compressor(9)` over the stream. mzML/mzXML index offsets are positions in the uncompressed stream. Not applied to mz5/mzMLb (their extension still gets `.gz`) or to `-o -`. Compare decompressed bytes; the gzip header (mtime/OS byte) is not meaningful. | `MSDataFile.cpp:openFile, write` |
| Spectrum order | Output order is spectrum list order after all filters. Worker threads never reorder. | `pwiz/data/msdata/SpectrumWorkerThreads.cpp` |
| Source-file SHA-1 | Before writing, every sourceFile whose location starts with `file://` and points at an existing regular file gets cvParam MS:1000569 "SHA-1" = lowercase hex SHA-1 of the file. Directories, such as Bruker `.d` and Waters `.raw`, are skipped. Results are cached per path. It is computed BEFORE `--stripLocationFromSourceFiles`. | `MSDataFile.cpp:calculateSourceFileSHA1` |
| Reader-added metadata | The open-format readers (mzML, mzXML, MGF, MS1/MS2, mzMLb) call `fillInCommonMetadata`. It appends a sourceFile (id = name = file name, location = `file:///` + absolute parent dir; on Windows this is like `file:///C:\data`), resets `cvList` to the default MS+UO list, adds software `pwiz_<ver>` (MS:1000615 ProteoWizard software, version `3.0.26121`) unless one with that version exists, and sets dataProcessing `pwiz_Reader_conversion` (one method, MS:1000544 "Conversion to mzML", softwareRef pwiz) as the spectrum/chromatogram list default. Vendor readers use their own ids: Thermo software `Xcalibur` + `pwiz`, dp `pwiz_Reader_Thermo_conversion`, sourceFile id `RAW1`; Bruker dp `pwiz_Reader_Bruker_conversion`, software `pwiz_Reader_Bruker` + `TIMS_SDK`/`BAF2SQL`/`CompassXtract`. | `pwiz/data/msdata/DefaultReaderList.cpp:60-108`, `pwiz/data/vendor_readers/*/Reader_*.cpp` |
| Command line in output | `msd.dataProcessingPtrs[0]->processingMethods[0]` gets MS:1001885 "command-line parameters" = argv[1..] joined by spaces, with an argument quoted in `"` if it contains space, tab, `,`, `;`, `=` or `&`. Not done with `--merge`. With an mzML input this lands on the input file's first dataProcessing (and replaces an existing MS:1001885), not on `pwiz_Reader_conversion`. | `msconvert.cpp:1059-1060, 1172-1178` |
| Normalise before comparing | sourceFile `location` (absolute path; Windows vs Linux), software `version` (unless `--stripVersionFromSoftware`), MS:1001885 value (paths and the executable's arguments differ), SHA-1 of inputs (stable, but only if the input bytes are identical), MS1/MS2/CMS headers (`CreationDate` from `ctime()`, local time). Recommend running the reference with `--stripLocationFromSourceFiles --stripVersionFromSoftware`. | |

### Number formatting (load-bearing for byte equality)

- `ParamContainer::set(cvid, double)` uses `pwiz::util::toString(double)`: boost karma real generator with at most 12 fractional digits in auto notation (trailing zeros trimmed). `CVParam(cvid, double)` construction instead uses `boost::lexical_cast<string>` (17 significant digits). Which path a value took depends on the reader or filter that created it. Values read from mzML are passed through as the original strings. Source: `pwiz/utility/misc/String.cpp:33-130`, `pwiz/data/common/ParamTypes.hpp:50-90`.
- `valueFixedNotation()` re-renders a value only if it contains `e` or `E` (karma fixed notation, 12 fractional digits); otherwise the stored string is used verbatim. Source: `ParamTypes.cpp:82-88`.
- Integer attributes (`index`, `count`, `defaultArrayLength`, `encodedLength`) are plain decimal.

## 1. mzML (default)

Writers: `pwiz/data/msdata/Serializer_mzML.cpp` (wrapper, index, checksum), `pwiz/data/msdata/IO.cpp` (all elements), `pwiz/utility/minimxml/XMLWriter.cpp` (layout), `pwiz/data/msdata/BinaryDataEncoder.cpp` (arrays).

Layout (XMLWriter):
- First line `<?xml version="1.0" encoding="utf-8"?>` then `\n`.
- Indentation is 2 spaces per open element. Each start tag, end tag and empty element is on its own line ending in `\n`. Empty elements are written `<x .../>`.
- Attribute order is exactly the order of `attributes.add` calls in IO.cpp. Attribute values escape `& " ' < >` as `&amp; &quot; &apos; &lt; &gt;`. Text escapes `& < >`.
- `<binary>`, `<offset>`, `<indexListOffset>` and `<fileChecksum>` are inline (`<binary>BASE64</binary>` on one line). An empty array gives `<binary></binary>`; check the base64 of an empty array.

Element sequence (`IO.cpp:3370-3410`):
1. When indexed (default): `<indexedmzML xmlns="http://psi.hupo.org/ms/mzml" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:schemaLocation="http://psi.hupo.org/ms/mzml http://psidev.info/files/ms/mzML/xsd/mzML1.1.2_idx.xsd">`.
2. `<mzML xmlns=... xmlns:xsi=... xsi:schemaLocation="http://psi.hupo.org/ms/mzml http://psidev.info/files/ms/mzML/xsd/mzML1.1.0.xsd" [accession=...] id="<msd.id>" version="1.1.0">`.
3. `cvList count=2` (MS, UO, with id, fullName, version and URI from pwiz's compiled CV; copy from a reference output), `fileDescription` (fileContent, sourceFileList, contacts), `referenceableParamGroupList`, `sampleList`, `softwareList`, `scanSettingsList`, `instrumentConfigurationList`, `dataProcessingList`, `run`. The `writeList` helpers omit empty lists.
4. If there is no instrumentConfiguration, a synthetic `<instrumentConfiguration id="IC">` with MS:1000031 "instrument model" is written and run@defaultInstrumentConfigurationRef = `IC`.
5. `dataProcessingList` = `msd.allDataProcessingPtrs()`: file-level ones plus the spectrum/chromatogram list defaults, which filters extend (see filters.json `data_processing_record`).
6. `<run id defaultInstrumentConfigurationRef [sampleRef] [startTimeStamp] [defaultSourceFileRef]>`. `spectrumList` is written only if it has spectra; `chromatogramList` only if it has chromatograms.
7. `<spectrumList count="N" defaultDataProcessingRef="...">`. With `--continueOnError`, the count stays the pre-skip count.
8. `<spectrum index id [spotID] defaultArrayLength [dataProcessingRef] [sourceFileRef]>`, then cvParams/userParams in stored order, `scanList`, `precursorList`, `productList`, `binaryDataArrayList count=(binary+integer arrays)`.
9. `binaryDataArray` attributes: `arrayLength` only for non-primary arrays (anything except m/z, time and intensity), then `encodedLength` (base64 length), then `[dataProcessingRef]`. cvParam order: precision term (MS:1000521 32-bit float / MS:1000523 64-bit float; integer arrays MS:1000519/MS:1000522), only when not numpress; prediction term (mzMLb only); compression term; numpress terms; then the array's own params (e.g. MS:1000514 m/z array with units). See `IO.cpp:1866-2070`.
10. Index (`Serializer_mzML.cpp:242-271`): `<indexList count="2">`, then `<index name="spectrum">` with `<offset idRef="<id>" [spotID]>BYTEPOS</offset>` per written spectrum, then `<index name="chromatogram">` in the same form. Both are always written, even when empty. Then `<indexListOffset>POS</indexListOffset>` and `<fileChecksum>SHA1</fileChecksum>`.
   - Offsets are absolute byte positions of the `<` of `<spectrum`/`<chromatogram` (`XMLWriter::positionNext` adds the indentation). Offsets count uncompressed bytes.
   - indexListOffset is the position of `<indexList`.
   - fileChecksum is the lowercase hex SHA-1 of every byte written from the start of the file through the `<fileChecksum>` start tag inclusive (SHA1OutputObserver sees each chunk before it is written).
11. `--noindex`: no indexedmzML wrapper, so `<mzML` is at indentation 0 and there is no index or checksum.

### Binary array encoding defaults and options

| Setting | Default in this build | Notes |
| --- | --- | --- |
| Precision | global 64, m/z 64, intensity 32, time (chromatograms) 64, other arrays 64 | `msconvert.cpp:707-740`. `--32` makes all of them 32. |
| Compression | zlib ON (MS:1000574) | `bool zlib = true` with no default_value (`msconvert.cpp:259, 389, 752`). Disable with `--zlib=off`, which writes MS:1000576 "no compression". |
| Byte order | little-endian | Big-endian is an error for mzML. |
| Zstd variants | `--zstd` MS:1003780; `--mzShuffleZstd` MS:1003781 on m/z+time; `--dictZstd` MS:1003782 on m/z and ion-mobility arrays, with byte-shuffled zstd on time | Codec from pwiz's `mzd` helpers. Byte equality requires the same zstd level/version; compare decoded arrays. |
| Numpress | linear MS:1002312, pic MS:1002313, slof MS:1002314. With zlib they become MS:1002746/1002747/1002748; with zstd MS:1003783/1003784/1003785. A numpress array also carries MS:1000521 32-bit float (or 32-bit integer) after the compression term. | Per array: if the decoded error exceeds the tolerance, numpress is dropped for that array and it is written normally, with its precision term. Linear fixed point: `MSNumpress::optimalLinearFixedPoint` (or `optimalLinearFixedPointMass` with `--numpressLinearAbsTol`). Port `pwiz/data/msdata/MSNumpress.cpp` bit-exactly; it is a small, deterministic integer codec. |
| zlib stream | zlib format (2-byte header + deflate + adler32) from boost `zlib_compressor` with default params (Z_DEFAULT_COMPRESSION). | Rust `flate2` at level 6 normally gives identical bytes for the same zlib; if not, compare decoded arrays and the declared terms. |
| Base64 | standard alphabet with padding, no line breaks | `pwiz/utility/misc/Base64.cpp` |

## 2. mzMLb (`--mzMLb`)

Writer: `MSDataFile.cpp:226-240`, `pwiz/data/msdata/mzmlb/Connection_mzMLb.cpp`, `IO.cpp:1620-1860`, `Serializer_mzML.cpp:198-241`.
- HDF5 file. The mzML XML (non-indexed form, no indexedmzML wrapper) is in the 1-D char dataset `mzML`. It is chunked (`--mzMLbChunkSize`, default 1048576), deflated (`--mzMLbCompressionLevel`, default 4; 0 with zlib on is forced to 4) and has fletcher32. Dataset attribute `version` is a 10-byte null-terminated string `mzMLb 1.0`.
- Arrays go into per-type datasets named `spectrum_` or `chromatogram_` + array accession with `:` replaced by `_` + `_float`, `_double` or `_int64` (or `_numpress_linear`/`_pic`/`_slof` as opaque bytes), for example `spectrum_MS_1000514_double`. Each binaryDataArray has `encodedLength="0"`-style attributes (arrayLength 0 for non-primary arrays) and cvParams MS:1002841 external HDF5 dataset, MS:1002843 external array length and MS:1002842 external offset, with an empty `<binary/>`.
- Index datasets: `mzML_spectrumIndex` (int64 offsets into the XML, with one extra trailing entry), `mzML_spectrumIndex_idRef` (NUL-separated ids), `mzML_spectrumIndex_spotID` (optional), `mzML_chromatogramIndex`, `mzML_chromatogramIndex_idRef`.
- Truncation (`--mzTruncation/--intenTruncation`) and prediction (`--mzDelta/--mzLinear/--intenDelta/--intenLinear`) are applied only here. Prediction adds MS:1003089 or MS:1003090.
- Comparator: semantic only. Compare the XML text in `mzML` (after normalisation) and the decoded arrays. Never compare HDF5 bytes.

## 3. mz5 (`--mz5`)

Writer: `pwiz/data/msdata/Serializer_mz5.cpp`, `pwiz/data/msdata/mz5/*`.
- HDF5 compound datasets: ControlledVocabulary, CVReference, CVParam, UserParam, RefParam, FileContent, Contact, ParamGroups, SourceFiles, Samples, Software, ScanSetting, InstrumentConfiguration, DataProcessing, Run, SpectrumMetaData, SpectrumListBinaryData, ChromatogramList, ChromatogramListBinaryData, ChromatogramIndex, SpectrumIndex, SpectrumMZ, SpectrumIntensity, ChomatogramTime (sic), ChromatogramIntensity, FileInformation.
- m/z, intensity and time types follow the precision overrides (float/double). With zlib (the default) the datasets use deflate level 1 and m/z delta "translating"; without zlib there is no compression. Chunk sizes: spectrum data 5000, chromatogram data 1000, metadata 2000, CVParam 5000, UserParam 100.
- Cannot be written to stdout (runtime error). Semantic comparison only. Candidate for "documented unsupported" in v1.

## 4. mzXML (`--mzXML`)

Writer: `pwiz/data/msdata/Serializer_mzXML.cpp`.
- `<?xml version="1.0" encoding="ISO-8859-1"?>`. Root `<mzXML xmlns="http://sashimi.sourceforge.net/schema_revision/mzXML_3.2" xmlns:xsi=... xsi:schemaLocation="... mzXML_idx_3.2.xsd">` with attributes on multiple lines; continuation lines are indented to align after the element name.
- `<msRun scanCount="<spectrum list size>" startTime="PT<sec>S" endTime="PT<sec>S">`. Times come from `ostringstream << double` (6 significant digits, `%g`), for example `PT1234.57S`. startTime falls back to `PT0`. scanCount is the full list size, even if scans are skipped later.
- `parentFile fileName="<location>/<name>" fileType="RAWData|processedData" fileSha1=...`: one per sourceFile with a known file format and nativeID format that maps to a run id.
- `msInstrument` (msInstrumentID 1..n), `dataProcessing` (centroided="1" if a peak picking method exists, deisotoped, chargeDeconvoluted, intensityCutoff from thresholding), software and processingOperation children.
- Scans are flat (no nesting). `num` = scan number from the nativeID (`translateNativeIDToScanNumber`); MGF-style `index=` ids use index+1; ids with no number use index+1. Thermo spectra not from `controllerType=0 controllerNumber=1` are SKIPPED, as are spectra whose sourceFile is not the run default. Attributes in order: num, scanType (Full/SIM/SRM/CRM/Q1/Q3), filterLine, centroided (0/1), msLevel, peaksCount, polarity (+/-), retentionTime, collisionEnergy, lowMz, highMz, startMz, endMz, basePeakMz, basePeakIntensity, totIonCurrent, compensationVoltage, msInstrumentID. Values are the cvParam strings verbatim.
- `precursorMz` attributes: precursorScanNum, precursorIntensity (always present, `0` if unknown), precursorCharge, activationMethod, windowWideness, CCS.
- `<peaks compressionType="zlib|none" compressedLen="<bytes or 0>" precision="32|64" byteOrder="network" contentType="m/z-int">` holds interleaved m/z,intensity pairs, big-endian, base64. Precision is the GLOBAL precision (default 64, so mzXML defaults to 64-bit pairs); per-array overrides and numpress are ignored. An empty spectrum gets `xsi:nil="true"`. Zstd is not representable (it is mislabelled "none"; treat as unsupported).
- With an index: `<index name="scan">` + `<offset id="num">POS</offset>` (position of `<scan`), `<indexOffset>POS</indexOffset>`; then always `<sha1>` = SHA-1 of all bytes through the `<sha1>` start tag.

## 5. MGF (`--mgf`)

Writer: `pwiz/data/msdata/Serializer_MGF.cpp:58-200`.
- Only spectra with ms level > 1, at least one precursor and at least one selected ion. No file header.
- Per spectrum:
  - `BEGIN IONS`
  - `TITLE=<value>`. Value precedence: MS:1000796 spectrum title (set by `titleMaker`), then for a Thermo nativeID source file `<basename of sourceFile[0].name>.<scan>.<scan>.<charge state value or empty>`, then the nativeID. If a CCS value exists the line is followed by `, ccs=<value>`.
  - `RTINSECONDS=<scan start time in s>` (only if present; ostream with setprecision(10), `%.10g`).
  - `PEPMASS=<selected ion m/z, fixed notation>[ <peak intensity>]`.
  - `ION_MOBILITY=<selected m/z> <inverse reduced ion mobility>`, only when the scan has 1/K0. **The newline after the ION_MOBILITY block is unconditional, so every spectrum without 1/K0 gets an EMPTY LINE after PEPMASS.** This is a 3.0.26121 quirk; replicate it.
  - `CHARGE=<z>+` or `-` for negative scans. Without a charge state, all possible charge states are joined with ` and ` (`CHARGE=2+ and 3+`). No line if neither exists.
  - Peaks `<m/z> <intensity>`: m/z with `%.10g`, intensity with karma fixed notation and up to 10 fractional digits, trailing zeros trimmed.
  - `END IONS`
- Warnings (stderr, once): empty list, or "no MS2+ spectra".

## 6. MS1 / MS2 text (`--ms1`, `--ms2`)

Writer: `pwiz/data/msdata/Serializer_MSn.cpp:86-253, 437-510`.
- Header:
  - `H\tCreationDate <ctime()>`. ctime already ends in `\n` and gives local time, so it is non-deterministic and must be masked.
  - `H\tExtractor\tProteoWizard`
  - `H\tExtractor version\t<softwarePtrs[0].id or unknown>`, e.g. `pwiz_3.0.26121`, `Xcalibur`, or the input mzML's first software id.
  - `H\tSource file\t<sourceFilePtrs[0].name or unknown>`
- MS1 files take ms level == 1 only. MS2 files take ms level == 2 only (MS3+ are dropped) that have a precursor with a selected ion.
- Stream precision is `setprecision(7)` (`%.7g`) for all doubles.
- Per spectrum:
  - `S\t<scan>\t<scan>[\t<isolation window target m/z>]`. MS2 uses the isolation target, not the selected ion. scan = number from the nativeID, else index+1.
  - `I\tNativeID\t<id>`
  - `I\tRTime\t<minutes>` if the start time is non-zero.
  - If there are peaks: `I\tBPI`, `I\tBPM`, `I\tTIC` when those cvParams exist.
  - MS2: `I\tEZ\t<z>\t<mass>\t<precursor RT min>\t<precursor peak intensity string>` only if a userParam "accurate mass" exists.
  - MS2: `Z\t<z>\t<[M+H]+ = mz*z - (z-1)*1.00727646688>` per charge or possible charge, over all selected ions.
  - Peaks `<mz> <intensity>`.

## 7. CMS1 / CMS2 binary (`--cms1`, `--cms2`)

Same selection as MS1/MS2.
- File header: int32 filetype (CMS1 = 2, CMS2 = 4, from enum MSn_Type), int32 version = 3, and a 2048-byte MSnHeader (16 lines of 128 chars, sprintf'd CreationDate, Extractor, Extractor version and Source file lines).
- Per spectrum, little-endian: int32 scan, int32 scan, f64 precursor m/z (isolation target, 0 for MS1), f32 RT (minutes), f32 base peak intensity, f64 base peak m/z, f64 convA = 0, f64 convB = 0, f64 TIC, f32 IIT = 0, int32 nCharge, int32 nEZ, int32 nPeaks, then nCharge × (int32 z, f64 mass), then EZ × (int32 z, f64 mass, f32 0, f32 0), then int32 compressed m/z length, int32 compressed intensity length, zlib `compress()` of the f64 m/z array, zlib of the f32 intensity array.
- The header contains ctime, so mask header bytes 8..2055 when comparing.

## 8. text (`--text`)

`pwiz/data/msdata/TextWriter.hpp`: indented human-readable dump of MSData (`TextWriter(os, 0, -1)` writes all spectra with all data). Debug only; implement last, compare loosely.

## 9. NativeID formats the comparator will see

| Source | nativeID format CV | id template | Scan number used by mzXML/MS2/scanNumber filter |
| --- | --- | --- | --- |
| Thermo RAW | MS:1000768 Thermo nativeID | `controllerType=0 controllerNumber=1 scan=N` | N (only controller 0/1) |
| Bruker TDF | MS:1002818 Bruker TDF nativeID | `frame=F scan=S` (one spectrum per frame/scan entry, S = scanStart); with `--combineIonMobilitySpectra`: `merged=<index> frame=F scanStart=a scanEnd=b` | none (index+1) |
| Bruker TSF | MS:1003283 Bruker TSF nativeID | `frame=F` | F |
| Bruker BAF/YEP | Bruker BAF/YEP nativeID | `scan=N` | N |
| Waters RAW | Waters nativeID | `function=F process=P scan=S`; combined IM `merged=M function=F block=B` | none |
| SCIEX WIFF | WIFF nativeID | `sample=1 period=1 cycle=C experiment=E` | none |
| Agilent .d | Agilent MassHunter | `scanId=N` (IM: `merged=N frame=F`) | N |
| Shimadzu | Shimadzu Biotech QTOF | vendor-specific | none |
| UIMF | UIMF nativeID | `frame=F scan=S frameType=T` | none |
| Mobilion MBI | Mobilion MBI | `merged=…` | none |
| mzXML input | MS:1000776 scan number only | `scan=N` | N |
| MGF input | MS:1000774 multiple peak list | `index=I` (0-based) | I (mzXML uses I+1) |
| MS1/MS2 input | scan number only | `scan=N` | N |
| mzML input | as recorded in its sourceFile | unchanged | by declared format |

Sources: `pwiz/data/msdata/MSData.cpp:525-600` (translation) and the `generate(sink, ...)` calls in `pwiz/data/vendor_readers/*/SpectrumList_*.cpp`.

## 10. Comparator checklist (per format)

1. mzML: structural XML diff with ordered children and attributes. Masked fields: sourceFile@location, software@version, MS:1001885 value, `<fileChecksum>`, offsets (recompute and validate them independently instead of diffing). Binary arrays: decode and compare values exactly (same precision), check that the declared encoding terms match, and optionally compare base64 bytes when zlib is byte-identical.
2. mzXML: the same, plus scan `num`, the Thermo controller skip, the 64-bit default, the interleaved big-endian payload, and `PT..S` formatting.
3. MGF/MS1/MS2: line-by-line text diff after masking `H\tCreationDate`. This needs exact `%g`/karma number formatting.
4. CMS1/CMS2: byte diff after masking the 2048-byte header and with zlib streams decompressed.
5. mz5/mzMLb: semantic comparison through a reader (h5py, pwiz, or the clone's own reader).
