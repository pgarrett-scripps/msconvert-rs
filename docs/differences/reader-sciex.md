# reader-sciex

SCIEX WIFF input (`crates/reader-sciex`, package `msc-reader-sciex`).

pwiz reads `.wiff` and `.wiff2` through the SCIEX WIFF SDK. The clone reads `.wiff` + `.wiff.scan` with the
open OpenReadout decoder (`openreadout-sciex` and `openreadout-core` 0.4.0 from crates.io, MIT OR
Apache-2.0: compound-file reader and stream layouts) and reconstructs what the SDK reports from the file's
streams and from msconvert 3.0.26121 output. No vendor binary, SDK or vendor API source was consulted. The
pwiz glue (`Reader_ABI`, `Reader_ABI_Detail`, `SpectrumList_ABI`, `ChromatogramList_ABI`) is ported line by
line. `crates/reader-sciex/src/wiff.rs` holds every reconstructed rule, each gated to the conditions it was
observed under.

Decoder choice: OpenReadout is the only open decoder with validated MRM decoding (QTRAP 6500/6500+ and a
2007 ten-sample Analyst file, which is the pwiz Enolase fixture); MS-Simulation/sciexwiff covers the
ZenoTOF token codec only, and nothing ZenoTOF is verified here, so it is not used. The decoder's own
`Dataset` API (one spectrum per cycle and Q1) does not match pwiz's model, so the reader uses its
`layout` parsers and compound-file reader directly and applies pwiz's model on top.

## Supported (verified against oracle fixtures)

Unscheduled, single-period, single-experiment, positive MRM acquisitions from Analyst on QTRAP
instruments, with the `.wiff.scan` beside the `.wiff` (name matched case-insensitively), any number of
samples. Output: TIC, BPC, one SRM chromatogram per transition, LC pressure and flow-rate traces; with
`--srmAsSpectra` one SRM spectrum per non-empty cycle; `--simAsSpectra` and `--acceptZeroLengthSpectra`
(both without effect on these files); `globalChromatogramsAreMs1Only` (pwiz reference only, the 3.0.26121
command line rejects the option).

## Reconstructed SDK behaviour (evidence)

Fixtures: **E** = pwiz-sciex-enolase-srm (`Enolase_repeats_AQv1.4.2.wiff`, Analyst 1.4.2, 4000 QTRAP,
10 samples, 6 transitions, `MassRange` layout); **P** = pwiz-sciex-pressuretrace-srm (`PressureTrace1.wiff`,
Analyst 1.7.0, QTRAP 6500, 1 sample, 33 transitions, `MassRangeEx` layout, two LC devices).

- **Runs.** One run per `SampleSubtree/SampleN`; sample name = first string of `SampleDABE/DATA` (E, P).
  Run id per pwiz (`<basename>-<sample name>`; E `Enolase_repeats_AQv1.4.2-20070918_En_01`, P
  `PressureTrace1-6500SysSuit1269`).
- **Start time.** `SampleTable`: u16 sample count at 0x2A, 30-byte records from 0x30, u16 sample number at
  +0, u32 local clock as Unix seconds at +0x0E, written as that clock with `Z` (all 10 samples of E, P).
  OpenReadout gives sample 1 only.
- **Instrument.** Model from `Component ID` of the mass-spectrometer line of the sample `Log`
  (`4000 Q TRAP` -> 4000 QTRAP, E; `QTRAP 6500` -> QTRAP 6500, P), serial from `Serial Number` of the same
  line. Source is always ESI (pwiz passes IonSpray). Other Component IDs fail closed.
- **Targets.** Q1/Q3 as the shortest decimal of the stored f32 (580.31; isolation window targets, ids, SRM
  m/z arrays, E and P); CE as the f32 widened to f64 (`26.39999961853`, P). The record's fourth value:
  `MassRange` layout -> start = end = value, dwell -1 ms (E: `start=100 end=100`, `MS_dwell_time` -0.001);
  unscheduled `MassRangeEx` layout -> dwell in ms, no start/end (P: 20 -> 0.02). Unnamed transitions in the
  `MassRange` layout are named `Q1 / Q3` to one decimal (E: `580.3 / 674.4`).
- **Cycles.** `MassRange` cycles hold n values (E); `MassRangeEx` cycles hold 2n values, the first n zero (P,
  zero-run encoded). Any other count, or a non-zero leading half, fails closed.
- **TIC** = scan index TIC (E: equals the sum of the cycle); **BPC** = largest transition value of the cycle
  (E, P); `ms level` 1; times = index ms / 60000.
- **SRM chromatograms.** `MassRangeEx`: every cycle (P). `MassRange`: the zero cycles before the first
  non-zero value are dropped; a series whose first value is non-zero instead drops the zero cycles after its
  last non-zero value (E: 60 transitions, 58 of the first kind, 2 of the second, s1 t1 and s8 t1). An
  all-zero series fails closed.
- **SRM spectra** (`--srmAsSpectra`). One per cycle with a non-zero value, id
  `sample=S period=1 cycle=C experiment=1`, MS level 1, scan window 0-0, centroid, no precursor, all
  transitions (zeros included) with m/z = Q3, base peak m/z = position of the first largest value,
  TIC = sum (E all samples, P).
- **LC traces.** `Devices/Device_K/{Channel,DevData}` channels numbered across devices; pressure and flow
  channels written unscaled with pwiz's units (pascal, microliters per minute; the file says psi and nL/min),
  time = index / rate (P: 2 Hz, 1148 and 3508 points).
- **Source files.** `WIFFSCAN` named `<wiff name>.scan` as pwiz does; when the file on disk differs in case
  (E) the reader supplies its SHA-1.

## Fails closed

| Input or mode | Message names |
| --- | --- |
| `.wiff2` (identified as "Sciex WIFF2") | encrypted, not read |
| `.wiff` without `.wiff.scan` (single-file Analyst QS layout) | missing companion |
| more than one period or experiment | period / experiment count |
| any experiment type other than MRM (TOF MS/product ion, Q1/Q3, EMS/EPI, precursor, neutral loss, SIM) | scan type code |
| negative or unknown polarity | polarity code |
| scheduled MRM (`sMRM` flag, `DynaMRM` flag, or `SampleDAM` windows) | scheduled MRM |
| sample storages outside the verified set (e.g. DAD data -> pwiz TWC chromatogram) | the storage path |
| unknown instrument Component ID, or samples naming different instruments | the ID |
| LC channels in other units or rates than psi / nL/min at 2 Hz | channel, unit, rate |
| cycles with no data, truncated index, sample block not where expected in `.wiff.scan` | sample / cycle |
| unnamed `MassRangeEx` transitions, transitions without CE | the transition |
| `srmAsSpectra` with `acceptZeroLengthSpectra` or `ignoreZeroIntensityPoints`; `adjustUnknownTimeZonesToHostTimeZone=false` | the setting |
| `peakPicking vendor` (`SpectrumListABI::spectrum_centroided` with the level selected) | vendor centroiding of SRM spectra |

pwiz's `read(results)` logs a failing sample and continues; here a failing sample fails the input.

## Parity

All cells tier A (msconvert-rs candidate vs oracle, 2026-12-16); the image's `msdiff` agrees on all 75 output
files, and `msc-msdiff --strict` reports no spectrum or chromatogram differences:

| Fixture | default | 32-zlib-noindex | srmAsSpectra | simAsSpectra | acceptZeroLength |
| --- | --- | --- | --- | --- | --- |
| pwiz-sciex-enolase-srm | A | A | A | A | A |
| pwiz-sciex-pressuretrace-srm | A | A | A | A | A |

pwiz-sciex-pressuretrace-srm and the `sciex-srm` cells are not yet in `parity/fixtures.toml` (proposed to
the coordinator):

```toml
[[fixture]]
id = "pwiz-sciex-pressuretrace-srm"
path = "${PWIZ}/pwiz/data/vendor_readers/ABI/Reader_ABI_Test.data/PressureTrace1.wiff"
sha256 = "61c9ddeadc6a6e243a42e071b0b58ad8358a7522b4507643f2ae3722006f2374"
size = 344064
vendor = "sciex"
input_format = "sciex-wiff"
mode = "QTRAP 6500 SRM with LC pressure/flow traces (companion .wiff.scan)"
licence = "Apache-2.0 (ProteoWizard repo at ed8dc8a); data contributed by labs/vendors, provenance unstated; fetched/extracted locally, never committed"
cellsets = ["vendor", "sciex-srm"]
tags = ["pwiz-corpus"]

[cellset.sciex-srm]
cells = [
  { id = "srmAsSpectra", args = ["--srmAsSpectra"] },
  { id = "simAsSpectra", args = ["--simAsSpectra"] },
  { id = "acceptZeroLength", args = ["--acceptZeroLengthSpectra"] },
]
```

(and `"sciex-srm"` added to pwiz-sciex-enolase-srm's cellsets).

Reference tests (`crates/reader-sciex/tests/reference.rs`, port of `Reader_ABI_Test.cpp`) reproduce the pwiz
references for all ten Enolase samples, Enolase sample 4 `srmAsSpectra` (first 101 spectra), PressureTrace1
default and `globalChromatogramsAreMs1Only`. The two `.wiff2` cases (`swath.api.wiff2` with peakPicking,
`7600ZenoTOFMSMS_EAD_TestData.wiff2`) cannot be reproduced and are tested to fail closed.

## Decoder notes (for upstream)

- `MassRangeEx` fourth value: openreadout-sciex 0.4.0 reads it as `expected_rt_min`; on P (unscheduled,
  `sMRM` flag 0) it is 20.0 for all 33 transitions and the oracle reports it as the dwell time
  (`MS_dwell_time` 0.02 s, no start/end).
- `MassRange` fourth value: the decoder labels it `dwell_ms` (100 on E); the oracle reports it as the target
  start and end time (`start=100 end=100`) with dwell -0.001 s.
- Acquisition start: the decoder gives sample 1 only (`started_at`); E samples 2-10 are in `SampleTable`
  records 2-10 (e.g. sample 2: decoder none, oracle 2007-09-18T22:56:59Z).
