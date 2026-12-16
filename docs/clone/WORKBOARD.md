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
- sage-plus-raw (Thermo, reported to sageplus-lead): fixed in 0.3.0 and re-enabled 2026-12-16 (branch clone/sage-plus-raw-0.3): multi-range SIM scans, ion-trap profile bin positions, Astral analyzer code 7. Still pending upstream API: source CID energy (source_cid_test_3scans: oracle sid=10.00 and 20.00), controller table (device types), InstID block (model, serial number, software version), filter mass precision. Consumer-side parses of these stay in crates/reader-thermo/src/raw.rs.
- openreadout-bruker-tims 0.4.0 (CsI_Pos_0_G1_000003.d scan=1): `records::parse_strings` stops at the first empty string (loses acquisition software name/version); FT-ICR scan window missing (no Mode_ScanBegin/End; oracle uses MW_low/MW_high 347–2000). Both worked around consumer-side in crates/reader-bruker-baf.
- openreadout-sciex 0.4.0: 4th transition value misread (new layout: read as expected_rt_min 20.0, oracle = dwell 0.02 s, PressureTrace1 all 33 transitions; old layout: read as dwell_ms 100, oracle = start=end=100, dwell -0.001 s, Enolase); acquisition start only for sample 1 (Enolase sample 2 oracle 2007-09-18T22:56:59Z). Worked around in crates/reader-sciex.
- parity manifest: add PressureTrace1 fixture + `sciex-srm` cellset (TOML in docs/differences/reader-sciex.md).
- OpenSZRaw 0.4.0 (pwiz-shimadzu-qtof-neg scan=1 peak 3): m/z 529.496444447541 vs oracle 126.9055 (TOF calibration (a+b·t)² not applied), intensity 103848 vs 6577 (needs ×100/1579 Mass Parameters scaling); no Profile Data decoder. We use our own decoder in crates/reader-shimadzu.
- openreadout-waters 0.4.0: layout::parse_chroms on QC_LCMS2-2_23_268-1-1.raw _CHROMS.INF returns 1 record (u16 at byte 2 = 1) while four 85-byte records fill bytes 128–468; oracle has 4 analog chromatograms. Worked around in crates/reader-waters. (OpenWRaw 5.0.0, not a dependency: drops zero-intensity points; refuses DDA_IsolationWindow "_extern.inf: Lteff field not found".)
- OpenARaw 2.0.0 (not a dependency): fails to open all 8 Agilent tarball fixtures ("Cannot determine record stride", MSScan layouts 4/5). openreadout-agilent-ms 0.4.0 notes (unused paths): transition summary counts 2 for GFb (pwiz 3) and 8 for Thyrxox (pwiz 16); DAD1.cd device id 4 vs Devices.xml 3.
