# Agilent: MRM transition summary counts fewer transitions than the method holds

**Status: withdrawn (2026-12-17).** Not a reader defect. The sage-plus-agilent fork audit (sageplus team `audits/fork-agilent-2026-12.md`) found the method lists 2 MRM compounds, and pwiz's extra chromatograms are the same transition split at product m/z about 0.0016 apart (Thyrxox: 16 vs 8, the same way). Do not file.

**Crate:** openreadout-agilent-ms 0.5.0 (also 0.4.0)

**Fixtures (pwiz test corpus, `Reader_Agilent_Test.data.tar.bz2`):** `GFb_4Scan_TimeSegs_1530_100ng.d` and
`Thyrxox 5 TS Diff Scan B.d`.

**Expected:** 3 MRM transitions for GFb and 16 for Thyrxox, as Agilent MHDAC (and pwiz msconvert 3.0.26121)
reports.

**Actual:** the `info()` transition summary counts 2 for GFb and 8 for Thyrxox. It appears to merge
transitions that share a precursor and differ only in product m/z.

**Code:** `crates/openreadout-agilent-ms/src/dataset.rs` around line 1406 (call of `transition_summary`),
and `crates/openreadout-core/src/transitions.rs`, `transition_summary` (line 70 at v0.5.0).

**Suggested fix:** key transitions on (precursor m/z, product m/z, time segment) rather than precursor only.
Low impact: the per-scan transition lists are correct; only the summary is affected.
