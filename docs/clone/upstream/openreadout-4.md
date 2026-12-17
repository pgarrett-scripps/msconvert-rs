# SCIEX WIFF: acquisition start time is only read for sample 1

**Status: fixed in sage-plus-sciex fix/wiff-defects 8df0d1b (unreleased, 2026-12-17).**

**Crate:** openreadout-sciex 0.5.0 (also 0.4.0)

**Fixture:** `Enolase_repeats_AQv1.4.2.wiff` (Enolase SRM, pwiz test corpus `Reader_ABI_Test.data`, ten samples).

**Expected:** a start time for every sample. pwiz msconvert 3.0.26121 reports sample 2 as
2007-09-18T22:56:59Z, and samples 3–10 likewise.

**Actual:** `started_at` is set for sample 1 and `None` for samples 2–10.

**Code:** `crates/openreadout-sciex/src/dataset.rs`, line 472 at v0.5.0:

```rust
let started_at = (n == 1)
    .then(|| sample_table.as_deref().and_then(|t| le_u32(t, 0x3E)))
```

**Suggested fix:** `SampleSubtree/SampleTable` holds one 30-byte record per sample from offset 0x30 (the
sample count is the u16 at 0x2A). Each record starts with the u16 sample number, and the start time (u32,
local clock as seconds since 1970) is at +0x0E. For sample `n` read `le_u32(t, 0x30 + (n-1)*30 + 0x0E)`,
after checking that the record's sample number is `n`. Sample 1 gives the same 0x3E offset used today.
Verified on all ten Enolase samples.
