# Waters: `parse_chroms` returns 1 of 4 `_CHROMS.INF` records

**Status: fixed in sage-plus-waters fix/chroms-record-count 12a30135 (unreleased, 2026-12-17): the count comes from the records, and all 4 analog channels are named.**

**Crate:** openreadout-waters 0.5.0 (also 0.4.0)

**Fixture:** `QC_LCMS2-2_23_268-1-1.raw` (pwiz test corpus, `Reader_Waters_Test.data`), `_CHROMS.INF`.

**Expected:** 4 analog chromatogram channels. The file has a 128-byte header and four 85-byte records that
tile bytes 128–468 exactly; pwiz msconvert 3.0.26121 reports 4 analog chromatograms.

**Actual:** 1 record. The count is taken from the u16 at byte 2, which is 1 in this file.

**Code:** `crates/openreadout-waters/src/layout.rs`, `parse_chroms` (line 626 at v0.5.0):

```rust
let count = le_u16(b, 2).unwrap_or(0) as usize;
```

**Suggested fix:** take the count from the records that tile the file after the header,
`(b.len() - hlen) / rlen`, and reject the file when that does not divide evenly (or use the larger of the
two counts if the u16 means something in other files).
