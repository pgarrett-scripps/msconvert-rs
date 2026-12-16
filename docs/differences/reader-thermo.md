# Thermo RAW reader (crates/reader-thermo, unit S4-thermo)

Port of pwiz `Reader_Thermo`, `SpectrumList_Thermo`, `ChromatogramList_Thermo` and
`Reader_Thermo_Detail` at ed8dc8a onto sage-plus-raw 0.2.0. pwiz's vendor_api layer (the
RawFileReader calls) is not ported; `src/raw.rs` and `src/filter.rs` reimplement what it returns
from black-box study of RAW files against oracle output.

## Parity measured (2026-12-16)

Cells `default` and `32-zlib-noindex`, compared with the parity harness at 1e-2 (Thermo) and,
for the pwiz corpus, with the image's `msdiff` (equal on every tier-A cell).

| Fixture | Spectra | Result |
| --- | --- | --- |
| pwiz-thermo-bsa-ft-hcd | 1 | tier A, both cells |
| pwiz-thermo-bsa-ft-etd | 1 | tier A, both cells |
| pwiz-thermo-ft-hcd-msx | 1 | tier A, both cells (MSX precursors) |
| pwiz-thermo-it-hcd-sps | 1 | tier A, both cells (SPS MS3 precursors) |
| pwiz-thermo-isolation-offset | 1 | tier A, both cells |
| pwiz-thermo-source-cid | 3 | fails closed: source CID energy not readable (below) |
| pwiz-thermo-ltqvelos | 85 | fails closed: SIM scans do not decode (below). With the SIM chromatogram data left empty (test build), all 85 spectra and the TIC match; the TIC with `globalChromatogramsAreMs1Only` matches pwiz's reference file. |
| local-thermo-velos-dda | 6363 | tier A, both cells |
| local-thermo-hcdot-phospho | 7465 | tier A, both cells |
| local-thermo-lumos-dia | 61061 | tier A, both cells |
| local-thermo-qehf-dda | 3252 | fail: every spectrum and the TIC match; 2 pump pressure chromatograms missing |
| local-thermo-lumos-dda | 1053 | fail: every spectrum and the TIC match; 2 pump pressure chromatograms missing |

`peakPicking vendor`: `SpectrumListThermo::spectrum_centroided` reproduces the arrays of pwiz's
own `*-centroid.mzML` references (made with `peakPicking true 1-`) for every FT spectrum of
BSA-FT-HCD, BSA-FT-ETD, FT-HCD-MSX and IsolationMzOffset. `SpectrumList_PeakPicker` (crates/filters)
does not call it yet: it has to downcast its inner list to `SpectrumListThermo`, as pwiz does with
`dynamic_cast<SpectrumList_Thermo*>`.

Not run: local-thermo-astral-dia (no cached oracle output).

## Differences and gaps

- **Chromatograms of non-MS controllers are not produced.** pwiz writes "Pump Pressure n", "UV n"
  and "CAD n" chromatograms from A/D card, analog and UV controllers. sage-plus-raw reads only
  the MS controller, so these are missing (qehf-dda and lumos-dda: 2 each). Spectra are
  unaffected.
- **Fails closed** (precise error, no output) on:
  - TSQ/SRM flat-peak scan data, SRM/CRM/Q1/Q3 scan types, SRM chromatograms.
  - PDA controllers (pwiz writes their spectra and an absorption chromatogram).
  - Multiple MS controllers.
  - Supplemental activation (a reaction without precursor m/z: EThcD, ETciD) and activation
    codes other than CID, MPD, ECD, PQD, ETD and HCD.
  - Neutral loss, neutral gain and parent scans (MS order not readable).
  - RAW format versions other than 64-66.
  - Source CID switched on (preamble byte 8) without a readable energy: sage-plus-raw does not
    expose the event's source fragmentation values (source_cid_test_3scans: oracle sid=10.00 and
    20.00).
  - SIM scans of format 66 (sage-plus-raw exposes one scan range per format-66 event) and SIM
    scans that do not decode (all 14 SIM scans of the LTQ Velos fixture, format 64).
  - Vendor centroiding of a profile scan without a stored centroid list (ion trap): RawFileReader
    centroids those itself.
- **Reimplemented from observation, not ported** (vendor_api is not opened):
  - Instrument model parsing: model string matched against PSI-MS term names, synonyms and
    observed strings (exact, then longest prefix). An unmatched string gives "Thermo Electron
    instrument model" plus an "instrument model" userParam, as pwiz does for an unknown model;
    pwiz may recognise strings this table does not.
  - Filter strings: tokens for analyzer, polarity, data type, ionization, `sid=`, `t`, `d`, `cv=`,
    scan type, `msx`, MS order, precursors with activation and energy, and scan ranges. Tokens
    whose source is unknown (enhanced `E`, wideband `w`, ultra `u`, `lock`, and others) are never
    written, so a file using them gives a different filter string.
  - Profile arrays include the zero-intensity points RawFileReader adds (see `pad_profile`), and
    ion-trap profile bins sit one step higher than sage-plus-raw's bin positions.
  - The primary precursor's isolation width without an `MSn Isolation Width:` trailer value
    comes from the instrument method's "Isolation Width:" for the scan event (LTQ Velos).
  - Precursor charge is reported for MS2 only (the oracle reports none for MS3 even when the
    trailer has one).
  - "Multi Inject Info:" values that pwiz's parser cannot read (`IT=15;15;15;15`) give no
    MultiFillTime, as in the oracle.
  - Negative-polarity SIM chromatogram ids use the prefix "- " (not observed).
- **`adjustUnknownTimeZonesToHostTimeZone`** has no effect: the start time stamp is the file's
  local creation time marked `Z`, which is what the oracle writes on its UTC host.
- **`ignoreZeroIntensityPoints`** is not used by pwiz's Thermo reader and has no effect here
  either.
