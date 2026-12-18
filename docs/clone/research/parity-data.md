# msconvert-rs parity data and oracle plan

Researched 2026-12-15. Pinned target: ProteoWizard 3.0.26121, commit
`ed8dc8ae3592fc6e5372a8eeb8acb2332c5ed35d` (2026-05-01), the commit baked into the local docker oracle.

Scratch evidence (tree listing, downloaded tarballs, test sources, oracle outputs):
`/tmp/claude-1000/s/147380099009/scratchpad/` (session scratch, may be cleared).

## 1. ProteoWizard's own vendor test corpus

### Where it lives

- Path: `pwiz/data/vendor_readers/<Vendor>/Reader_<Vendor>_Test.data/` in https://github.com/ProteoWizard/pwiz.
- Some vendors also have a `Reader_<Vendor>_Test.data.tar.bz2` next to the directory. The build unpacks it into the
  same directory, so the full corpus is the tarball plus the files committed loose.
- No git LFS. `.gitattributes` only marks `**/Reader*Test.data/** binary` and `*.mzML diff`. Plain
  `https://raw.githubusercontent.com/ProteoWizard/pwiz/<sha>/<path>` works, and so does the contents API.
- **Pin to `ed8dc8a`.** Current master has replaced the C++ readers with C# ones (for example `Sciex/` replaces `ABI/`,
  with `*.cs` readers). Reference mzMLs on master can therefore drift away from 3.0.26121.
- Total size at `ed8dc8a`: about 218 MB, 502 tracked paths, 139 committed reference `.mzML`, plus more inside the
  tarballs. Approximate size per vendor: Agilent 71, Bruker 41, Waters 40, ABI 32, UNIFI 12 (references only),
  Thermo 9, Mobilion 7, Shimadzu 7, UIMF 0.1 MB.
- Fetch recipe: either a sparse clone

  ```
  git clone --filter=blob:none --no-checkout https://github.com/ProteoWizard/pwiz && cd pwiz
  git sparse-checkout set pwiz/data/vendor_readers/Thermo pwiz/data/vendor_readers/Bruker ...
  git checkout ed8dc8a
  ```

  or a per-file `curl` from raw.githubusercontent at that SHA. The largest single file is 14.7 MB
  (`7600ZenoTOFMSMS_EAD_TestData.wiff.scan`). The largest tarball is 9.7 MB (Bruker).

### Inputs per vendor

| Vendor | Input (size) | Instrument / mode | Where |
|---|---|---|---|
| Thermo | 090701-LTQVelos-unittest-01.raw (2.1 MB) | LTQ Velos, DDA, profile+centroid mix | tar |
| Thermo | BSA-FT-ETD.raw (349 KB), BSA-FT-HCD.raw (351 KB) | FT ETD / HCD MS2 | loose |
| Thermo | FT-HCD-MSX.raw (78 KB) | MSX multiplexed DIA | loose |
| Thermo | IT-HCD-SPS.raw (286 KB) | SPS MS3 (TMT) | loose |
| Thermo | IsolationMzOffset-ReportedMassOffset.raw (99 KB) | isolation-offset edge case | loose |
| Thermo | source_cid_test_3scans.raw (297 KB) | in-source CID | loose |
| Bruker | Hela_QC_PASEF_Slot1-first-6-frames.d (749 KB) | timsTOF TDF ddaPASEF, 6 frames | tar |
| Bruker | ThyroglobMRM000003.d (1.8 MB) | TDF PRM/MRM-PASEF | tar |
| Bruker | diaPASEF.d (1.0 MB) | TDF diaPASEF | loose |
| Bruker | timsTOF_autoMSMS_Urine_50s_neg.d (1.2 MB) | TSF (no IMS), negative, autoMSMS | loose |
| Bruker | 20percLaser_100fold_1_0_H6_MS.d (283 KB) | TSF MALDI | loose |
| Bruker | CsI_Pos_0_G1_000003.d (3.9 MB) | BAF (analysis.baf + fid) | tar |
| Bruker | Sample_1-A,1_01_985.d (637 KB) | YEP (old esquire/HCT ion trap) | tar |
| Bruker | "100 fmol BSA" (6.2 MB) | MALDI fid/LIFT (FlexAnalysis) | tar |
| Agilent | GFb_4Scan_TimeSegs_1530_100ng.d (11 MB) | Q-TOF, time segments | tar |
| Agilent | ImsSynthAllIons.d, ImsSynthCCS.d, ImsSynth_Chrom.d (0.4-1.6 MB) | 6560 IM-QTOF (MIDAC), All Ions | tar |
| Agilent | MRM Neg C5.d (1.1 MB) | QQQ MRM (chromatograms) | tar |
| Agilent | RS080806_APCI_PIscan_CE35.d, RS080806_NL_448.2_001.d, RS080906_MMI_PIscan_CE35_250ms.d (4-8 MB) | QQQ precursor-ion / neutral-loss scans | tar |
| Agilent | reserpine-MS2sim-010.d (285 KB) | MS2 SIM | tar |
| Agilent | Thyrxox 5 TS Diff Scan B.d (8.7 MB) | time-segment scan | tar |
| Agilent | TOFsulfasMS4GHzDualMode+DADSpectra+UVSignal272-NoProfile.d (1.2 MB) | TOF + DAD UV | loose |
| ABI/SCIEX | Enolase_repeats_AQv1.4.2.wiff (+.scan) (3.9 MB) | QTRAP, 10 samples, SRM | loose |
| ABI/SCIEX | PressureTrace1.wiff (+.scan) (0.4 MB) | 6500, pressure traces | loose |
| ABI/SCIEX | swath.api.wiff2 + .wiff.scan (4.9 MB) | TripleTOF SWATH, wiff2 | loose |
| ABI/SCIEX | 7600ZenoTOFMSMS_EAD_TestData.wiff2 + .wiff.scan (15.7 MB) | ZenoTOF 7600 EAD | loose |
| ABI T2D | cptac-study1-4800 (293 KB) | 4800 MALDI TOF/TOF | `ABI/T2D/*.tar.bz2` |
| Waters | 13 `.raw` dirs, 1 KB to 2.8 MB: MSe_Short, HDMSe_Short_noLM, HDDDA_Short_noLM, HDMRM_Short_noLM, SONAR_Short, ATEHLSTLSEK_profile, ATEHLSTLSEK_LM_*, Minimal_DDA, DDA_IsolationWindow, 091204_NFDM_008, 160109_Mix1_calcurve_070, QC_LCMS2-2_23_268-1-1 | MSe, HDMSe (IMS), HDDDA, HDMRM, SONAR, lockmass, DDA, MRM | loose |
| Shimadzu | 10nmol_Negative_MS_ID_ON_055.lcd (2.4 MB), 20140312_六mix_column_1 (scheduled) 一个试.lcd (1.8 MB) | Q-TOF DDA; QQQ scheduled MRM (unicode filename) | loose |
| Mobilion | ExampleTuneMix_binned5.mbi (2.9 MB), 2024-02-16-16.02.20-CCS Calibration_02.mbi (1.9 MB) | MOBIE SLIM IMS | loose |
| UIMF | BSA_10ugml_CID.UIMF (90 KB) | PNNL IMS | tar |
| UNIFI | reference mzML only; input is remote (`urls.txt`, Waters demo servers) | MSe/HDMSe/Vion | n/a |

### How the reference mzMLs are generated

Source: `pwiz/utility/misc/VendorReaderTestHarness.cpp` (`generate()`, `ReaderTestConfig::resultFilename`) and
each vendor's `Reader_<V>_Test.cpp`. Running `Reader_X_Test --generate-mzML <rawpath>` writes the references.

- Write config: `indexed=false`, **32-bit** arrays (64-bit only when `config.doublePrecision`, as in the Bruker
  TSF/TDF tests), **zlib**, `adjustUnknownTimeZonesToHostTimeZone=false`, SHA-1 of the source file filled in.
- The output name is `<run.id>.mzML`, with characters `\/*:?<>|"` replaced by `_`. A suffix is added per flag, in
  this order:

| Flag (ReaderConfig / harness) | Suffix | msconvert CLI equivalent |
|---|---|---|
| simAsSpectra | `-simSpectra` | `--simAsSpectra` |
| srmAsSpectra | `-srmSpectra` | `--srmAsSpectra` |
| acceptZeroLengthSpectra | `-acceptZeroLength` | `--acceptZeroLengthSpectra` |
| ignoreZeroIntensityPoints | `-ignoreZeros` | `--ignoreMissingZeroSamples` (same config field) |
| combineIonMobilitySpectra | `-combineIMS` | `--combineIonMobilitySpectra` |
| preferOnlyMsLevel=N | `-msN` | none: reader-config only (Skyline API), no msconvert CLI flag in 3.0.26121 |
| allowMsMsWithoutPrecursor=false | `-noMsMsWithoutPrecursor` | none: reader-config only |
| peakPicking | `-centroid` | `--filter "peakPicking true 1-"` (vendor centroiding) |
| peakPickingCWT | `-centroid-cwt` | `--filter "peakPicking cwt msLevel=1-"` |
| isolationMzAndMobilityFilter | `-mzMobilityFilter` | none: reader-config only |
| globalChromatogramsAreMs1Only | `-globalChromatogramsAreMs1Only` | none: reader-config only |
| ddaProcessing | `-ddaProcessing` | `--ddaProcessing` |
| ignoreCalibrationScans | `-ignoreCalibrationScans` | same name |

  `indexRange` (filter `index a-b`) and `thresholdCount` do not change the name. The CLI spellings were checked against
  `msconvert --help` in the image. References whose flags have no CLI equivalent can only be reproduced through
  pwiz's reader API, so they are Tier A (semantic) oracles only.
- Configs per vendor:
  - Thermo: default and `peakPicking`, with `diffPrecision=1e-2`. Also a `globalChromatogramsAreMs1Only` case for
    LTQVelos.
  - Bruker: `sortAndJitter`, default. TSF/TDF then run `peakPicking`+`doublePrecision` with `-ms1`/`-ms2`, `-combineIMS`
    variants, `-noMsMsWithoutPrecursor` on PASEF, and diaPASEF `mzMobilityFilter(895.9496, 1.12, 0.055)`.
  - Agilent: default, `combineIMS`, `ignoreZeros`, `mzMobilityFilter(40,1)`, `globalChromatogramsAreMs1Only`.
  - Waters: `diffPrecision=1e-5`, `combineIMS`, `ddaProcessing`, `ignoreCalibrationScans`, CWT centroiding.
  - Shimadzu: default, `centroid`, and `srmSpectra` with index 1240-1260.
  - Mobilion: CWT centroiding, `combineIMS`, `ignoreZeros`, index 0-100.
  - ABI: `srmAsSpectra` on Enolase, `globalChromatogramsAreMs1Only` on PressureTrace, index subsets on the wiff2 files.
- **The comparison is semantic, not byte-level.** The harness diffs with `pwiz::msdata::Diff`. `BaseDiffConfig`
  precision defaults to 1e-6, a relative/significant-figure compare in `diff_std.hpp`. Before diffing it mangles the
  pwiz software version (`manglePwizSoftware`: "a pwiz version change isn't worth regenerating the test data").
  As a result, committed references were written by **older pwiz builds** (for example BSA-FT-HCD.mzML says
  `3.0.23188`, psi-ms 4.1.117).

### Licence and redistribution

- The repo is **Apache-2.0** (root `LICENSE`). No test-data-specific licence or README exists anywhere under
  `vendor_readers`. The `EULA.<Vendor>.txt` files cover vendor DLLs, not the data.
- In practice the data is publicly redistributed inside an Apache-2.0 repo, but its provenance is unstated: files
  were contributed by labs and vendors.
- Recommendation: fetch at test time from the pinned SHA, with checksums in a manifest, rather than committing copies
  into msconvert-rs. This is consistent with PLAN.md's "keep redistribution-restricted fixtures out of the public repo".
- sage-plus-raw already vendors the 6 small Thermo files plus references (`~/Repos/sage-plus-raw/corpus/public/`),
  so that precedent exists.

### Filter and spectrum-processing unit tests (expected behaviour)

At `ed8dc8a`, all paths under `pwiz/analysis/`:

- `spectrum_processing/`:
  - `SpectrumListFactoryTest.cpp` (34 KB; the filter-string grammar and wrap behaviour for every `--filter`)
  - `SpectrumList_FilterTest.cpp`, `SpectrumList_PeakFilterTest.cpp` (threshold, mzWindow, zero-sample filters)
  - `SpectrumList_SorterTest.cpp`, `SpectrumList_MZWindowTest.cpp`, `SpectrumList_MetadataFixerTest.cpp`
  - `SpectrumList_ChargeStateCalculatorTest.cpp`, `SpectrumList_ChargeFromIsotopeTest.cpp`
  - `SpectrumList_PrecursorRecalculatorTest.cpp` (+ .data), `PrecursorRecalculatorDefaultTest.cpp` (+ .data/*.b64),
    `SpectrumList_PrecursorRefineTest.cpp`
  - `SpectrumList_MZRefinerTest.cpp` (+ .data mzML/mzid)
  - `SpectrumList_LockmassRefinerTest.cpp` (+ .data: ATEHLSTLSEK profile, centroid, cwt and ddaProcessing references)
  - `SpectrumList_DemuxTest.cpp` (+ MsxTest.mzML, OverlapTest.mzML)
  - `SpectrumList_DiaUmpireTest.cpp` (+ .data)
  - `SpectrumList_ScanSummerTest.cpp`, `SpectrumList_IonMobility_Test.cpp`, `SpectrumList_3D_Test.cpp`
  - `MS2DeisotoperTest.cpp`
- `chromatogram_processing/`: `ChromatogramListFactoryTest`, `ChromatogramList_FilterTest`,
  `ChromatogramList_LockmassRefinerTest`, `ChromatogramListWrapperTest`, `SavitzkyGolaySmootherTest`.
- `common/` (peak-picking and zero-handling numerics, with large inline expected arrays):
  - `CwtPeakDetectorTest.cpp` (54 KB)
  - `ZeroSampleFillerTest.cpp` (83 KB)
  - `ExtraZeroSamplesFilterTest.cpp` (80 KB)
  - `LocalMaximumPeakDetectorTest.cpp`
  - `SavitzkyGolaySmootherTest.cpp` (184 KB)
  - `WhittakerSmootherTest.cpp`
- `demux/`: `DemuxHelpersTest`, `DemuxSolverTest`, `PrecursorMaskCodecTest`, `SpectrumPeakExtractorTest`,
  `CubicHermiteSplineTest`, `MatrixIOTest`, `DemuxDebugReadWriteTest` (+ `DemuxTestData.cpp`).
- Also useful:
  - `pwiz/data/msdata/BinaryDataEncoderTest.cpp` (encoding, numpress, zlib edge cases)
  - `example_data/` (`tiny.pwiz.1.1.mzML`, `small.RAW` with `small.pwiz.1.1.mzML`, `small_zlib.pwiz.1.1.mzML`,
    and `small.msconvert.mzXML`, a Thermo-to-mzXML reference)
  - `pwiz_tools/commandline/msconvert-help.txt` (CLI surface)

## 2. Other public reference corpora

| Source | What | Size / notes |
|---|---|---|
| ThermoRawFileParser (compomics, Apache-2.0) | `ThermoRawFileParserTest/Data/small.RAW` (1.5 MB, same file as pwiz `example_data/small.RAW`), `small2.RAW` (2.3 MB) | Second independent Thermo converter. A TRFP 1.4.5 docker image is already local: `quay.io/biocontainers/thermorawfileparser:1.4.5--ha8f3691_0` |
| timsrust (MannLabs, MIT) | `tests/test.d` (20 KB tdf, 377 B tdf_bin), `tests/dia_test.d` (24 KB + 91 KB) | **Simulated** TDFs from `tdf_simulator.ipynb`. Bruker's timsdata.dll may not read them, so use them for reader unit tests, not oracle parity |
| alphatims (MannLabs) | Sample `.d` via `https://datashare.biochem.mpg.de/s/JlVKCvLHdQjsVZU` | Full HeLa run, expected well over 50 MB; not downloaded |
| OpenMS (BSD-3) | `src/tests/topp/*.mzML` (about 250 files) | mzML reader edge cases. Schemas: `share/OpenMS/SCHEMAS/mzML_1_10.xsd`, `mzML_idx_1_10.xsd`, `mzXML_idx_3.1.xsd`, `mzXML_3.1_mod.xsd`. Mapping: `share/OpenMS/MAPPING/ms-mapping.xml` |
| HUPO-PSI/mzML | `schema/schema_1.1/mzML1.1.0.xsd` (58 KB), `mzML1.1.2_idx.xsd` | msconvert 3.0.26121 output references `mzML1.1.2_idx.xsd` (indexed wrapper) and `mzML1.1.0.xsd` (inner). Semantic validator mapping: `validator/src/main/resources/ms-mapping.xml` |
| psi-ms CV | 3.0.26121 embeds **psi-ms.obo data-version 4.1.232** (2026-01-16) and **unit.obo `releases/2026-01-16`** | Tag `v4.1.232` in HUPO-PSI/psi-ms-CV. Copies sit in pwiz at `pwiz/data/common/psi-ms.obo` and `unit.obo` at `ed8dc8a`. Note the UO URI in output is `.../unit-ontology/master/uo.obo` |
| mzXML | `mzXML_idx_3.2.xsd` (TPP/sashimi) | OpenMS ships 3.1. msconvert writes mzXML 3.2 |
| PRIDE **PXD028735** (Van Puyvelde 2022 LFQ benchmark) | **Multi-vendor, same samples**: Q Exactive HF `.raw`, timsTOF Pro `.d.zip`, TripleTOF 5600/6600 `.wiff`+`.scan`, Synapt XS `.raw.zip`; DDA, DIA/SWATH/AIF, GPF | Smallest files: Synapt `LFQ_SynaptXS_GP_Ecoli_1100_1200.raw.zip` 200 MB; TTOF5600 `LFQ_TTOF5600_GP_Ecoli_400_500.wiff` pair 239 MB; timsTOF `LFQ_timsTOFPro_PASEF_QC_09.d.zip` 1.06 GB; Orbitrap 467 MB. FTP: `ftp://ftp.pride.ebi.ac.uk/pride/data/archive/2022/02/PXD028735/`. Orbitrap DDA and AIF subsets are already local |

Do not download any of the above to `~/Data` (97% full, 70 GB free). Use `/home` (287 GB free).

## 3. Local inventory (listed, not copied)

Scan: `find -L ~/Data -maxdepth 7` plus `~/Repos` to depth 6, with the TDF sqlite opened read-only (`immutable=1`).

| Format | Count | Total |
|---|---|---|
| Thermo `.raw` | 532 | 446 GB |
| Bruker `.d` (TDF) | 248 | 402 GB |
| `.mzML` / `.mzML.gz` | 506 / 423 | 367 / 109 GB |
| `.mgf` | 71 | 11 GB |
| Bruker TSF | only tiny fixtures (`~/Repos/sage-plus-tdf/tests/fixtures/tsf.d`, `sage-plus/.../example_tsf.d`) | |
| **Bruker BAF, Agilent, SCIEX wiff, Waters, Shimadzu, Mobilion, UIMF** | **0** | |

For every vendor other than Thermo and timsTOF, the pwiz test corpus (plus PXD028735 for SCIEX and Waters) is the
only fixture source.

Bruker TDF acquisition modes found:
- ddaPASEF (MsMsType 0+8) on timsTOF HT, SCP, Pro, Pro 2, Ultra and Ultra 2.
- diaPASEF (0+9), Ultra 2 only, 3.2 GB or larger.
- MS1-only on HT (602 MB) and fleX (2.9 GB).

The local mzML files include **160 already made by exactly 3.0.26121**. Examples: `PXD061934/mzml/plain/*.mzML`
(peakPicking vendor, zlib, 32-bit; raws are local in `PXD061934/`) and `PXD028735/mzml/*.mzML` (raws local).
These are free large-scale oracle outputs, but the exact CLI args must be inferred from the dataProcessing section.

### Proposed small local parity fixtures (all under 500 MB)

| Vendor / mode | Path (under ~/Data unless absolute) | Size |
|---|---|---|
| Thermo Velos Pro, DDA | `Mario/ChemDigest/raw/20250520_HEK_stdNTCB_3.raw` | 19 MB |
| Thermo Q Exactive HF, DDA | `PXD015669/QEHF1_09762_JB.raw` | 41 MB |
| Thermo Lumos, DDA | `MS1/PXD033350/raw/20211102-1722_LUM2_1000461_FKJ_JB_Ecoli_UPS_8_03.raw` | 91 MB |
| Thermo Lumos, DIA | `Natalie/Histones/raw/argc_p_urea_dia/ArgC_P_Urea_DIA_04.raw` | 197 MB |
| Thermo phospho HCD-OT library | `phospho_validation/PXD007058/SF_200217_pPeptideLibrary_pool1_HCDOT_rep1.raw` | 202 MB |
| Thermo Astral, DIA (FAIMS) | `PXD066701_Astral/raw/CW0710_OldFAIMS_200pg__RA9_rep3_ch1_DIA200pg.raw` | 332 MB |
| Thermo (ETD/EThcD, Lumos) | `etd_benchmark/B191108_09_Lumos_AB_DE_165_Ec_dualHCD_ETD_1.raw` | 604 MB (over the cap; only ETD source) |
| timsTOF HT, ddaPASEF | `dnoise/data/platforms/raw/AD_MS_036_A1_S5-A1_1_3812.d` | 132 MB |
| timsTOF SCP, ddaPASEF | `dnoise/data/platforms/raw/HeLa_Con7_156pg_R2_I50_L25_Slot1-46_1_3164.d` | 268 MB |
| timsTOF Ultra 2, ddaPASEF | `dnoise/data/dda_5min/denoised_msms/LFQ_Ultra2_PASEF_5min_50ng_Condition_C_REP3.d` | 214 MB (dnoise-processed; raw REP1 is 879 MB) |
| timsTOF HT, MS1-only | `rapidms1/20260508_2h_100_B_1_S5-C10_1_2794_dnoise.d` | 602 MB (over the cap) |
| diaPASEF | none small locally; use pwiz `diaPASEF.d` (1 MB) | |
| Tiny Thermo set | `/home/patrick-garrett/Repos/sage-plus-raw/corpus/public/` (the 6 pwiz Thermo raws + references) | under 1 MB each |

## 4. Oracle tooling (docker)

- Image: `proteowizard/pwiz-skyline-i-agree-to-the-vendor-licenses:3.0.26121-ed8dc8a` (6.74 GB). Wine 10.6 staging,
  Ubuntu 20.04, `WINEPREFIX=/wineprefix64`, `WINEPATH=C:\pwiz;C:\pwiz\skyline`, workdir `/data`.
- Version string: `ProteoWizard release: 3.0.26121 (ed8dc8a)`, build date May 1 2026.
- Tools in `C:\pwiz`:
  - Converters: **msconvert**, **msdiff** (semantic diff, `-p precision`, `-i` ignore metadata)
  - Inspection: **msaccess** (metadata, run_summary, spectrum_table, binary, tic, sic, slice), msdir
  - Other: mscat, msistats, msbenchmark, mspicture, peakaboo, qtofpeakpicker, txt2mzml, ThermoRawMetaDump,
    idconvert, idcat, chainsaw, pepcat, pepsum, sldout, seems, MSConvertGUI
  - Skyline: SkylineCmd under `skyline/`
- Vendor DLLs present:

| Vendor | DLLs |
|---|---|
| Thermo | `ThermoFisher.CommonCore.RawFileReader.dll` (+ `EULA.RawFileReader`) |
| Bruker | `timsdata.dll` (TDF/TSF, + `EULA.TimsSDK`), `baf2sql_c.dll` (BAF), `CompassXtractMS.dll` + `BDal.*` (YEP/FID) |
| SCIEX | `Clearcore2.*` (wiff), `Clearcore2.Data.Wiff2.dll`, `SCIEX.Apis.Data.v1.dll`, `Sciex.*`, `OFX.Core.Contracts.dll` (wiff2) |
| Agilent | `MassSpecDataReader.dll`, `MIDAC.dll` (IM), `BaseDataAccess.dll`, `agtsampleinforw.dll` (+ `EULA.MHDAC`) |
| Waters | `MassLynxRaw.dll` |
| Shimadzu | `Shimadzu.LabSolutions.IO.IoModule.dll` |
| Mobilion | `MBI_SDK.dll` |
| UIMF | `UIMFLibrary.dll` |

- Invocation (from `~/.cache/mzml_ms1im/convert.sh`):

  ```
  docker run --rm --cpus 1 -e WINEDEBUG=-all -v IN:/in:ro -v OUT:/out IMG wine msconvert /in/X.raw -o /out --outfile Y.mzML [opts]
  ```

  The output directory must be writable by root inside the container (files come out root-owned).
- Timing: a 351 KB Thermo raw (BSA-FT-HCD) takes **about 1.6 s wall time** with `--cpus 1`, container start included.
  `msconvert --help` takes 1.2 s and `msdiff` 3 s. Wine startup dominates, so batch many files per `docker run`.
- **Determinism verified:** two default runs produced byte-identical files (same SHA-1, including the `fileChecksum`).
  The output name is not embedded in the file.
- Path leakage: `sourceFile location="file:///Z:\in"`. Wine maps `/` to `Z:`, so the location depends on the mount
  point. Always mount at the same path, for example `/in`.
- Spot check against a pwiz reference: `msconvert BSA-FT-HCD.raw --32 --zlib --noindex` vs the committed
  `BSA-FT-HCD.mzML` differ only in 4 lines: cv versions, sourceFile location, software version, and the CV term name
  for MS:1000079 (renamed in obo 4.1.232). Spectra and binary payloads are byte-identical. The committed references
  are therefore valid semantic oracles, but **byte oracles must be regenerated with the docker image**.
- Useful msconvert flag: `--stripVersionFromSoftware` (removes version attributes so cross-version diffs are clean).

## 5. Comparison methodology

Use three tiers. A fixture passes tier N only if it passes all lower tiers.

### Tier A: semantic (required for every fixture)

- Parse both files to a normalised model and compare. Use the msconvert-rs model or `scripts/semantic_compare.py`,
  which already exists in the repo.
  - Spectra: count, order, `id`, `index`, `defaultArrayLength`, every cvParam/userParam (accession, value, unit) on
    the spectrum, scan, scanWindow, precursor, isolationWindow, selectedIon and activation, plus referenceable
    paramGroup expansion.
  - Chromatograms: same checks.
  - Metadata: fileContent, instrumentConfiguration, dataProcessing chain.
  - Arrays: decode to float64, then compare length exactly and values within tolerance.
- Tolerances, matching pwiz's own harness: relative 1e-6 by default; 1e-2 for Thermo and 1e-5 for Waters
  (`diffPrecision` in the vendor tests).
  - 32-bit arrays: allow 1 ULP of float32 after the round trip.
  - Retention time and scan start time: 1e-6 relative.
  - Mobility (1/K0) arrays: 1e-6.
  - Vendor-centroided output: identical peak count required; values within the tolerances above.
- Cross-check with the oracle's own `msdiff -p 1e-6 a.mzML b.mzML` (and `-i` for a data-only check). Treat `msdiff`
  as ground truth for "pwiz considers these equal".

### Tier B: canonical-text (the goal for "indistinguishable")

Canonicalise both files, then require identical bytes.

1. Strip the index wrapper: drop `<indexList>`, `<indexListOffset>` and `<fileChecksum>`. Validate them separately
   (offsets point at `<spectrum`/`<chromatogram`; SHA-1 is over the bytes up to and including `<fileChecksum>`).
2. Normalise volatile attributes:
   - `software/@version` for pwiz (or use `--stripVersionFromSoftware` on both sides)
   - `sourceFile/@location`
   - the `cv/@version` lines, only when deliberately comparing across obo versions
3. Keep everything else: attribute order, indentation (pwiz uses 2 spaces), `value=""` on empty cvParams,
   `encodedLength`, and base64 text.
   - zlib streams must match byte-for-byte. pwiz uses zlib default level and strategy, so use the same deflate
     parameters (a miniz/zlib-rs level-6 stream can differ from zlib's).
   - Float formatting in attributes must match pwiz: `lexical_cast` with up to 15 significant digits for double,
     shortest round-trip in some places.

### Tier C: byte-exact (default flags only)

- Full file SHA-1 equal to the docker output with the same flags, input mount path and obo.
- This is achievable: the oracle is deterministic and has no timestamps beyond the vendor `startTimeStamp`.
- Gate it per vendor and per flag combination.

### Diff hygiene

- Pretty-diff on failure: split tags onto lines (`sed 's/></>\n</g'`), then decode the differing `<binary>` to
  print the first differing index and value.
- Run the oracle once per fixture and flag set. Store outputs plus `sha1` plus the exact command in a manifest
  (`fixtures.toml`: source URL/SHA, size, vendor, mode, msconvert args, oracle SHA-1).
- Cache oracle outputs on `/home`, not `~/Data`.
- Flag matrix per fixture:
  - default
  - `--32 --zlib --noindex` (the pwiz reference mode)
  - `--mzML --64 --zlib`
  - `--filter "peakPicking vendor msLevel=1-"`
  - vendor-relevant flags: `--combineIonMobilitySpectra`, `--ddaProcessing`, `--simAsSpectra`/`--srmAsSpectra`,
    `--ignoreZeroIntensityPoints`
  - `--mzXML`, `--mgf`
- For mzML conformance, validate the XSD against `mzML1.1.2_idx.xsd` + `mzML1.1.0.xsd`, and check CV terms against
  psi-ms 4.1.232 with `ms-mapping.xml`. Oracle output is the arbiter where the mapping rules and pwiz disagree.

## Open items

- Vendor DLL versions inside the image were not extracted (timsdata, RawFileReader). Read PE version resources if
  needed.
- The alphatims sample size was not checked.
