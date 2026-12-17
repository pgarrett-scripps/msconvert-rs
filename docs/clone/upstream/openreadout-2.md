# BAF: FT-ICR spectra have no scan window (`MW_low`/`MW_high` not used)

**Status: fixed in sage-plus-baf fix/baf-ftms-scan-window 511767e (unreleased, 2026-12-17). The scan window now comes from MW_low/MW_high; TOF is unchanged.**

**Crate:** openreadout-bruker-tims 0.5.0 (also 0.4.0), module `baf`

**Fixture:** `CsI_Pos_0_G1_000003.d` (pwiz test corpus, `Reader_Bruker_Test.data.tar.bz2`), spectrum 1.

**Expected:** scan window 347.0–2000.0 m/z, as Bruker's BAF2SQL (and pwiz msconvert 3.0.26121 through it)
reports. The values come from the acquisition variables `MW_low` = 346.5081143496826 and `MW_high` = 2000.0
(the vendor API reports `MW_low` rounded to 347.0).

**Actual:** `scan_window_mz` is `None`. The decoder only reads `Mode_ScanBegin`/`Mode_ScanEnd` from the
segment's variable lists; this apex file's segment has no lists and the header defines neither variable.

**Code:** `crates/openreadout-bruker-tims/src/baf/dataset.rs`, `BafDataset::scan_window` (line 481 at
v0.5.0).

**Suggested fix:** when `Mode_ScanBegin`/`Mode_ScanEnd` are absent, fall back to the spectrum's (then the
header's) `MW_low`/`MW_high` variables. Whether to round `MW_low` up to an integer as BAF2SQL does is a
presentation choice; the raw values are enough for most users.
