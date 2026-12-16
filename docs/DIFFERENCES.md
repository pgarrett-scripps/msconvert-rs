# Differences from msconvert 3.0.26121 (ed8dc8a)

Every parity cell below tier C, with its cause, and every mode that fails closed.

- **Full cell list:** [differences/matrix-cells.md](differences/matrix-cells.md), generated from the last full matrix by `parity/parity report-differences MATRIX --out docs/differences/matrix-cells.md`. Regenerate it after every full run. A cell no rule explains appears there under "Unclassified".
- **Tiers:** C byte-exact, B canonical text, A semantic (the acceptance bar), E both fail identically, UB oracle undefined behaviour. Definitions are in [parity/README.md](../parity/README.md#tiers).
- **Detail:** each area keeps its measured differences in its own file under `differences/` (list at the end).

## Last full matrix

Matrix of 2026-12-16 (candidate `8d1f812ee385`, 1084 cells), with its 54 Thermo RAW cells rerun on sage-plus-raw 0.3.0 the same day: 42 C, 833 B, 35 A, 106 E, 12 UB, 56 fail. The two LTQ Velos conversion cells moved from fail to B; no cell regressed. The candidate binary predates the last Waters change (679cea5), which makes the 4 HDMSe `peakPicking vendor` cells fail closed instead of differing.

**zlib bytes.** The matrix candidate was built with the whole workspace including the since-retired legacy crates, which switched flate2 to C zlib. The `msconvert` crate now enables flate2's C zlib backend itself (crates/app/Cargo.toml, commit 79fa8f0), so `cargo build -p msconvert` reproduces pwiz's zlib streams byte for byte and zlib cells reach B/C. A crate built without `msconvert` in the graph (for example msc-numcodec alone, or the fuzz targets) uses zlib-rs, whose streams differ from pwiz (same values; `encodedLength` differs). The CI mini parity test masks zlib payloads for this reason.

## Causes below tier C

| Cause | Tier | Cells | Why | Detail |
| --- | --- | --- | --- | --- |
| Input location | B | 785 | `sourceFile/@location` names the input directory: `file:///Z:\in` under the oracle's Wine, the real directory natively. Index offsets and checksums shift with it. Everything else is byte-identical, zlib streams included. | [parity README](../parity/README.md#tiers) |
| `CreationDate` header | B | 48 | MS1/MS2/CMS1/CMS2 headers hold the conversion time. | [ms12](differences/ms12.md) |
| Array values, last bits | A | 25 | Vendor calibration arithmetic is reconstructed, not ported, so some m/z or intensity values differ in the last bits (for example 1464.872770320205 vs 1464.8727703202057). Payloads and `encodedLength` change with them. Within the fixture tolerance. | [thermo](differences/reader-thermo.md), [bruker](differences/reader-bruker.md), [bruker-baf](differences/reader-bruker-baf.md), [waters](differences/reader-waters.md), [agilent](differences/reader-agilent.md), [shimadzu](differences/reader-shimadzu.md) |
| Metadata value, last digit | A | 10 | A float metadata value (CCS, ion mobility limits, lowest observed m/z, msprefix score) prints with a different last digit (1-4 ulp). | [bruker](differences/reader-bruker.md), [thermo](differences/reader-thermo.md), [precursor](differences/filters-precursor.md) |
| Oracle error reproduced | E | 106 | The oracle exits non-zero without output; the candidate gives the same exit code and stderr. A pass. | [parity README](../parity/README.md#tiers) |
| Oracle undefined behaviour | UB | 12 | The oracle crashes or writes uninitialised memory (turbocharger divide by zero, MS2Denoise on ion mobility data, zeroSamples `addMissing` heap reads, demux `overlap_only` on MSX). The candidate fails cleanly. | [fixtures.toml](../parity/fixtures.toml), [demux](differences/filters-demux.md) |
| Thermo: fails closed on unverified scan modes | fail | 16 | Turbo scan rate, source CID, vendor centroiding of ion-trap profile scans. | [thermo](differences/reader-thermo.md) |
| Thermo: non-MS controller chromatograms | fail | 4 | sage-plus-raw reads only the MS controller, so `Pump Pressure` chromatograms are missing. Spectra match. | [thermo](differences/reader-thermo.md) |
| Waters: MassLynx centroider | fail | 8 | `peakPicking vendor` on profile spectra fails closed. | [waters](differences/reader-waters.md) |
| Waters HDMSe: picking on drift spectra | fail | 4 | Drift-bin m/z differ by up to 2e-7 relative, so local maximum picking differs. Fails closed since 679cea5. | [waters](differences/reader-waters.md) |
| Bruker TSF: profile spectra | fail | 6 | sage-plus-tdf 0.2.4 decodes TSF line spectra only. | [bruker](differences/reader-bruker.md) |
| Bruker TDF: truncated corpus file | fail | 6 | The corpus copy of Hela_QC_PASEF truncates `analysis.tdf_bin`; the SDK reads a partial frame, sage-plus-tdf rejects it. | [bruker](differences/reader-bruker.md) |
| Bruker diaPASEF: `WindowGroup` last digit | fail | 6 | 1 of 64 numbers in a text userParam differs by 1 ulp. Spectra match. | [bruker](differences/reader-bruker.md) |
| Bruker TSF: `Pressure` trace unit | fail | 3 | The oracle labels the trace's intensity array `pounds per square inch`; the candidate writes no unit. | [peakPicking](differences/filters-peakpicking.md) |
| Bruker BAF: vendor centroiding | fail | 3 | Unverified, so it fails closed. | [bruker-baf](differences/reader-bruker-baf.md) |

## Known unsupported (fails closed)

Each of these fails with an error naming the mode; none writes unverified output. Detail and the full list per reader are in the linked file.

| Reader or filter | Fails closed on | Unlocked by |
| --- | --- | --- |
| Thermo RAW ([thermo](differences/reader-thermo.md)) | turbo scan rate; source CID; SIM scans as spectra (`--simAsSpectra`); vendor centroiding of ion-trap profile scans; SRM/CRM/Q1/Q3 and TSQ flat-peak data; supplemental activation (EThcD, ETciD); MSn chains above MS2 without SPS in RAW formats 65-66; neutral loss/gain and parent scans; non-MS controllers other than pump pressure; RAW versions other than 64-66 | sage-plus-raw release after 0.3.0: source CID energy, controller table and InstID API; oracle fixtures for turbo scans and `--simAsSpectra`. SIM chromatograms and ion-trap profiles were unlocked by 0.3.0 |
| Bruker TDF/TSF ([bruker](differences/reader-bruker.md)) | TSF profile spectra; truncated frames; `--passEntireDiaPasefFrame`; per-scan spectra after an empty frame; TDF schema above 3.x | sage-plus-tdf release after 0.2.4: TSF profile decoding, partial-frame reads |
| Bruker BAF ([bruker-baf](differences/reader-bruker-baf.md)) | instruments other than apex (micrOTOF, maXis, impact, compact, solariX); TOF calibrations; MS/MS; `peakPicking vendor`; YEP, FID, U2 | OpenReadout: released flex/FID reader; TOF oracle fixtures. Defects to file (WORKBOARD): `records::parse_strings` stops at the first empty string; FT-ICR scan window missing |
| Waters ([waters](differences/reader-waters.md)) | `peakPicking vendor` on profile and ion mobility spectra; `--ddaProcessing`; `lockmassRefiner` with a reference m/z; `--srmAsSpectra` on MRM; SIR functions; `--reportSonarBins` | MassLynx centroider and lockmass reconstruction (no open source). Defect to file: openreadout-waters 0.4.0 `parse_chroms` returns 1 of 4 records |
| SCIEX ([sciex](differences/reader-sciex.md)) | `.wiff2` (encrypted); every experiment type except MRM; scheduled MRM; negative polarity; `peakPicking vendor` | `.wiff2`: none (encryption). Others: oracle fixtures. Defect to file: openreadout-sciex 0.4.0 misreads the 4th transition value and the start time of samples after the first |
| Agilent ([agilent](differences/reader-agilent.md)) | SIM scans; ion mobility (6560); TOF profile data; scan types other than MS1, MRM, product ion, neutral loss; device signals other than DAD | oracle fixtures for each mode. OpenARaw 2.0.0 cannot open the corpus (not a dependency) |
| Shimadzu ([shimadzu](differences/reader-shimadzu.md)) | files without `QTFL RawData` (IT-TOF, GC-MS, triple and single quadrupole, PDA only); data-dependent MS/MS; more than one scan event | oracle fixtures. OpenSZRaw 0.4.0 does not apply the TOF calibration (not a dependency) |
| demultiplex ([demux](differences/filters-demux.md)) | `optimization=overlap_only` on MSX data (pwiz reads outside its matrix) | none: pwiz output is undefined |
| diaUmpire ([diaumpire](differences/filters-diaumpire.md)) | `ExportPrecursorPeak`/`ExportFragmentPeak`; params without `WindowType`; windows with no peak curves | none: pwiz behaviour undefined or hangs |
| mzRefiner ([mzrefiner](differences/filters-mzrefiner.md)) | gzip-compressed identification files; protXML | reader support in a later unit |
| lockmassRefiner ([lockmass](differences/filters-lockmass.md)) | Waters lockmass correction with a reference m/z | as Waters above |
| mzXML writer ([mzxml](differences/mzxml.md)) | zstd and numpress compression (pwiz writes unreadable mzXML) | none: deliberate |
| mz5/mzMLb ([hdf5](differences/hdf5.md)) | mz5 arrays of different lengths; mzMLb integer arrays with prediction or numpress | none: pwiz writes corrupt files |

## Per-area files

[cli](differences/cli.md), [convert](differences/convert.md), [diff](differences/diff.md), [model](differences/model.md), [numcodec](differences/numcodec.md), [mzml-read](differences/mzml-read.md), [mzml-write](differences/mzml-write.md), [mzxml](differences/mzxml.md), [mgf](differences/mgf.md), [ms12](differences/ms12.md), [text](differences/text.md), [hdf5](differences/hdf5.md), [filters](differences/filters.md), [filters-f1](differences/filters-f1.md), [filters-f2](differences/filters-f2.md), [filters-f4](differences/filters-f4.md), [peakPicking](differences/filters-peakpicking.md), [precursor](differences/filters-precursor.md), [turbocharger](differences/filters-turbo.md), [demux](differences/filters-demux.md), [diaUmpire](differences/filters-diaumpire.md), [lockmass](differences/filters-lockmass.md), [mzRefiner](differences/filters-mzrefiner.md), [thermo](differences/reader-thermo.md), [bruker](differences/reader-bruker.md), [bruker-baf](differences/reader-bruker-baf.md), [waters](differences/reader-waters.md), [sciex](differences/reader-sciex.md), [agilent](differences/reader-agilent.md), [shimadzu](differences/reader-shimadzu.md), [matrix cells (generated)](differences/matrix-cells.md).
