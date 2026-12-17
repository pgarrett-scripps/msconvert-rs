# Clone workboard

The coordinator updates this file. Statuses: queued, active, review, merged, blocked.

## S0. Foundations

| Unit | Owns | Branch | Status | Notes |
| --- | --- | --- | --- | --- |
| S0-model | crates/cv, crates/model | clone/s0-model | queued | Freezes at end of S0 |
| S0-numcodec | crates/numcodec | clone/s0-numcodec | queued | Freezes at end of S0 |
| S0-cli | crates/cli-msconvert | clone/s0-cli | queued | Argv, config, help, exit codes; conversion wired in S1 |
| S0-parity | parity/ | clone/s0-parity | queued | Oracle cache, fixture manifest, tier A comparator, matrix |

Gate: model round-trips 20 pwiz corpus mzML files through the S1 reader stub or a test parser; numcodec passes ported pwiz tests; CLI argv contract tests pass; the harness produces a matrix for 10 fixtures.

## S1 to S6

Queued after S0. See docs/CLONE-PLAN.md section 6.

## Follow-ups (coordinator tracked)

- DONE (F-lexical): diff text writer deduped onto msc-text.
- DONE (F-lexical): MSVC tie rounding consolidated in msc-model lexical.

## Upstream reports to file (third-party repos: need Ty's go-ahead before opening issues)
- OpenReadout 0.5.0 check (2026-12-16; not adopted: we stay on crates.io 0.4.0 until the sage-plus-<vendor> forks land): 0.5.0 is tagged on GitHub (v0.5.0, f529b57) but not on crates.io. It fixes none of the defects below: openreadout-agilent-ms, -sciex and -waters are unchanged from 0.4.0, and the bruker-tims BAF change only adds zlib float32 profiles. Parity on the Agilent, BAF, SCIEX and Waters vendor fixtures is unchanged (28 cells). Ready-to-file drafts: docs/clone/upstream/openreadout-1..7.md (not filed).
- sage-plus-raw (Thermo, reported to sageplus-lead): fixed in 0.3.0 and re-enabled 2026-12-16 (branch clone/sage-plus-raw-0.3): multi-range SIM scans, ion-trap profile bin positions, Astral analyzer code 7. Still pending upstream API: source CID energy (source_cid_test_3scans: oracle sid=10.00 and 20.00), controller table (device types), InstID block (model, serial number, software version), filter mass precision. Consumer-side parses of these stay in crates/reader-thermo/src/raw.rs.
- sage-plus-tdf (Bruker TDF/TSF): 0.3.0 adopted 2026-12-17 (branch clone/sage-plus-tdf-0.3). TSF profile spectra (`read_profile_spectrum`) and truncated LZF frames (`read_frame_allow_truncation`, used up to `Frames.NumScans`) re-enabled; urine, MALDI and pasef-6frames cells pass (15 Bruker cells fail -> A/B, none regressed). No open defect: every profile point and the 100 kept scans of the truncated frame equal the oracle. `Polarity` is exhaustive (`Unknown` writes no polarity, as before). Nothing pending upstream.
- openreadout-bruker-tims 0.4.0, still open in 0.5.0 (CsI_Pos_0_G1_000003.d scan=1; drafts openreadout-1, -2): `records::parse_strings` stops at the first empty string (loses acquisition software name/version); FT-ICR scan window missing (no Mode_ScanBegin/End; oracle uses MW_low/MW_high 347–2000). Both worked around consumer-side in crates/reader-bruker-baf.
- openreadout-sciex 0.4.0, still open in 0.5.0 (drafts openreadout-3, -4): 4th transition value misread (new layout: read as expected_rt_min 20.0, oracle = dwell 0.02 s, PressureTrace1 all 33 transitions; old layout: read as dwell_ms 100, oracle = start=end=100, dwell -0.001 s, Enolase); acquisition start only for sample 1 (Enolase sample 2 oracle 2007-09-18T22:56:59Z). Worked around in crates/reader-sciex.
- parity manifest: add PressureTrace1 fixture + `sciex-srm` cellset (TOML in docs/differences/reader-sciex.md).
- OpenSZRaw 0.4.0 (pwiz-shimadzu-qtof-neg scan=1 peak 3): m/z 529.496444447541 vs oracle 126.9055 (TOF calibration (a+b·t)² not applied), intensity 103848 vs 6577 (needs ×100/1579 Mass Parameters scaling); no Profile Data decoder. We use our own decoder in crates/reader-shimadzu.
- openreadout-waters 0.4.0, still open in 0.5.0 (draft openreadout-5): layout::parse_chroms on QC_LCMS2-2_23_268-1-1.raw _CHROMS.INF returns 1 record (u16 at byte 2 = 1) while four 85-byte records fill bytes 128–468; oracle has 4 analog chromatograms. Worked around in crates/reader-waters. (OpenWRaw 5.0.0, not a dependency: drops zero-intensity points; refuses DDA_IsolationWindow "_extern.inf: Lteff field not found".)
- OpenARaw 2.0.0 (not a dependency): fails to open all 8 Agilent tarball fixtures ("Cannot determine record stride", MSScan layouts 4/5). openreadout-agilent-ms 0.4.0 notes (unused paths), still open in 0.5.0 (drafts openreadout-6, -7): transition summary counts 2 for GFb (pwiz 3) and 8 for Thyrxox (pwiz 16); DAD1.cd device id 4 vs Devices.xml 3.
