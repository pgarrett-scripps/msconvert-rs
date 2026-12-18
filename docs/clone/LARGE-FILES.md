# Large-file tests (production-size inputs)

Candidate: `msconvert` built from `origin/clone/integration` 3046175 (release). Oracle: pwiz 3.0.26121
(`ed8dc8a`) in the docker image, run as `wine msconvert` with the parity harness mount layout. Date 2026-12-17.
The run was stopped early by decision; this records what finished. Scripts: `scripts/large-files/`
(`run_one.sh` one conversion with wall time and peak RSS, `compare.sh` harness tier A compare plus
`msc-msdiff --strict` with and without `-i`, `submit.sh` ajs helpers). All mzML outputs were deleted;
reports were kept under `~/.cache/msconvert-rs/large/reports/` (not committed).

Measurement notes:
- Ours: `/usr/bin/time -v` maximum RSS; ajs `--exclusive` jobs. "contended" = ajs flagged interference;
  those timings are not valid. The interference on the QE default run came from untracked oracle probes run
  outside ajs, and its rerun was cancelled when the test was stopped.
- Oracle: peak RSS is the largest `VmHWM` of any `msconvert.exe` process on the host, sampled every second.
  When two oracle containers overlapped it picks up the other one. The repeated 7139 MB value comes from the
  PRM oracle run and is therefore not attributed to other files. Oracle runs were not exclusive (2 cpus).
- Full timsTOF and Waters conversions do not fit the disk budget (40 GB+ per output), so they were streamed
  with `-o -`, counted and discarded. Parity was checked on `scanTime` or `index` slices.

## Per-file results

| Vendor | Instrument | Input | Size | Spectra | Ours time / RSS | Oracle time / RSS | Verdict |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Thermo | Q Exactive | PXD001468 b1945_293T_proteinID_09B_QE3_122212.raw | 3.9 GB | 49,861 | default `-z`: **fails** in 0.4 s (defect 1); with `--ignoreUnknownInstrumentError`: 381 s / 292 MB (contended) | 373 s / 4,445 MB | All 49,861 spectra and the chromatogram are tier A. The only failures are the instrument metadata from defect 1. |
| Thermo | Q Exactive, `peakPicking true 1-` | same | 3.9 GB | 49,861 | 34.5 s / 282 MB | 54.6 s / 4,327 MB | Same as default: msdiff `-i` finds 0 spectrum differences; only the defect 1 metadata differs |
| Thermo | Orbitrap Astral (FAIMS, DIA) | PXD066701 CW0710_OldFAIMS_10ng__RA4_rep1_ch1_DIA10ng.raw | 1.7 GB | 73,067 | 59.2 s / 603 MB | 93.0 s / 2,898 MB | **Tier A**; `msc-msdiff --strict` equal |
| Thermo | Q Exactive HF-X | PXD028735 LFQ_Orbitrap_DDA_Condition_A_Sample_Alpha_01.raw | 3.5 GB | n/a | **fails**: "cannot locate the controller table" (defect 2) | converts (probe, 101 spectra) | Fail closed, oracle succeeds |
| Thermo | Orbitrap Exploris 480 | deephela GradientAmount_HeLa_2ug_240min_R01.raw | 3.3 GB | n/a | **fails**: same as above (defect 2) | converts (probe, 101 spectra) | Fail closed, oracle succeeds |
| Bruker | timsTOF HT (MS1) | rapidms1 20260508_2h_100_B_1_S5-C10_1_2794.d | 5.2 GB | 6,106,736 | full, stdout: 1,044 s / 865 MB (contended), 43.5 GB output, no crash | skipped (decision; cancelled after 33 min) | Slice `scanTime [330,360]`: 265,264 spectra and 5 chromatograms on both sides, output sizes within 29 kB. The compare did not run (outputs were deleted first). Ours 67.6 s / 444 MB, oracle 203 s. |
| Bruker | timsTOF HT, `peakPicking true 1-` | same, slice | | 265,264 | 61.6 s / 440 MB | cancelled | Ours only; no crash |
| Bruker | timsTOF Ultra 2 (diaPASEF) | dnoise LFQ_Ultra2_diaPASEF_5min_50ng_Condition_A_REP1.d | 3.3 GB | 7,116,120 | full, stdout: 667 s / 772 MB, 41.7 GB output, no crash | failed after 40 min (broken stdout pipe when the run was stopped) | Ours only. The slice compare was cancelled. |
| Bruker | timsTOF fleX (prm, "timsON") | MassIVE iprm 250321_JB182_Pen12.d | 2.9 GB | n/a | **fails**: "intensity scaling unverified: RampTime 200.024 != AccumulationTime 201.872 ms" (defect 3) | converts (probe: 200k spectra, 46 s, 7.2 GB RSS) | Fail closed, oracle succeeds |
| SCIEX | ZenoTOF 7600 (SWATH) | PXD080115 T24_WT_1_cj.wiff + .wiff.scan | 0.53 GB | 64,943 (oracle) | cancelled before it ran | 335 s, 4.97 GB output | Not tested on our side |
| Waters | Synapt XS (HDDDA, IMS) | PXD073126 250501_ZMM_KMI_sFtsk_2.raw | 2.0 GB | 1,842,200 (oracle) | cancelled | full stdout 779 s, 8.3 GB output; slice `index 500000-599999` 45.8 s | Not tested on our side |
| Agilent | 6545XT (G6549A), auto MS/MS | PXD080540 3T3-L1_LD.d | 0.95 GB | 1,934 (oracle) | cancelled | 558 s, 4.2 GB output | Not tested on our side |

Speed and memory (uncontended runs, ours vs oracle): QE peak picking 0.63x time and 0.07x RSS. Astral
0.64x time and 0.21x RSS. timsTOF slice 0.33x time. On the full timsTOF files (6-7 M spectra, 40+ GB of
mzML) our RSS stayed under 0.9 GB: peak RSS does not grow with output size and nothing looked quadratic.
Measured rates: 5,900 spectra/s HT (contended), 10,700 spectra/s diaPASEF. Nowhere near the 2x-oracle RSS
limit. No crash and no OOM on any input.

## Defects

1. **Thermo "Q Exactive Orbitrap" model string is not recognised.** Fixture: PXD001468 b1945 (QE). Oracle:
   `MS:1001911 Q Exactive`, componentList `source, analyzer(quadrupole), analyzer(orbitrap), detector`.
   Ours: `MS:1000492 Thermo Electron instrument model`, an extra userParam `instrument model = Q Exactive
   Orbitrap`, and componentList `source, analyzer(FT-ICR), detector`. With the default
   `unknownInstrumentIsError`, a **default conversion fails**: "[Reader_Thermo::fillInMetadata] unable to
   parse instrument model ... model(Q Exactive Orbitrap)". Every Q Exactive file is affected.
   Suspected crate: `reader-thermo`, `detail.rs` `parse_instrument_model_type`. It matches only PSI-MS names
   and synonyms plus `MODEL_ALIASES` (one entry, "Q Exactive HF Orbitrap"). The unit test expects "Q
   Exactive Plus Orbitrap" to be `Unknown`, which should be checked against the oracle too.
2. **Thermo files with a type-5 controller cannot be opened.** Fixtures: PXD028735 HF-X and an Exploris 480
   (deephela). Both have a 4-entry controller table at file offset ~3.3 kB, with device types
   `[2, 2, 5, 0]` (MS last). `read_controller_table` (`reader-thermo/src/raw.rs`) requires every entry's type to
   be <= 4, so the scan never matches and the error is "cannot locate the controller table". Had the table
   matched, type 5 would still be rejected as Unsupported. The oracle converts both files (3 chromatograms).
   Suspected crate: `reader-thermo`. Exploris and HF-X files with extra LC devices are common in production.
3. **timsTOF fleX PRM file fails closed** on the intensity-scaling guard (RampTime != AccumulationTime by
   0.9%). The oracle converts it. Suspected crate: `reader-bruker` (guard documented as unverified, not a crash).

## Not completed (run stopped)

Full-file timing reruns for the two contended runs (QE default, timsTOF HT). The ht-slice compare. Our side
of SCIEX, Waters and Agilent. Oracle full streams for diaPASEF and PRM. Inputs kept in
`~/.cache/msconvert-rs/large/inputs/` (PRIDE): `sciex/` PXD080115 T24_WT_1_cj.wiff(+.scan);
`waters/` PXD073126 250501_ZMM_KMI_sFtsk_2.raw; `agilent/` PXD080540 3T3-L1_LD.d.
