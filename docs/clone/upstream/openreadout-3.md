# SCIEX WIFF: the 4th value of a transition record is mislabelled in both layouts

**Status (2026-12-17):** sage-plus-sciex fix/wiff-defects 8df0d1b (unreleased) applies only the MassRangeEx unscheduled case (value = dwell ms). For the old MassRange layout the fork keeps the value as dwell: cycle time 6 × (100 + 5) ms matches the measured 0.630 s, so pwiz's "target time" label is the error. A fork test pins this. For parity, msconvert reproduces pwiz's label in crates/reader-sciex, not in the reader.

**Crate:** openreadout-sciex 0.5.0 (also 0.4.0)

**Fixtures:**
- `MassRangeEx` layout: `PressureTrace1.wiff` (pwiz test corpus, `Reader_ABI_Test.data`), unscheduled MRM
  (`sMRM` flag 0), all 33 transitions.
- `MassRange` layout: `Enolase_repeats_AQv1.4.2.wiff` (Enolase SRM, pwiz test corpus `Reader_ABI_Test.data`), sample 1.

**Expected (pwiz msconvert 3.0.26121 through the SCIEX API):**
- `MassRangeEx`: the value (20.0 on every transition) is the dwell time in ms: `MS_dwell_time` 0.02 s, no
  target start or end time.
- `MassRange`: the value (100 on E) is the target time, reported as start = end = 100 with a dwell time of
  -1 ms (`MS_dwell_time` -0.001 s).

**Actual:**
- `MassRangeEx`: read as `expected_rt_min` = 20.0, which the dataset then uses as a scheduled retention
  time (`dataset.rs` around line 1415, "a transition without an expected time is acquired in every cycle").
- `MassRange`: moved into `parameters` as `dwell_ms` = 100 and `expected_rt_min` set to NaN.

**Code:** `crates/openreadout-sciex/src/layout.rs`, `parse_mass_ranges` and `MassRange::expected_rt_min`
(lines 237 and 261 at v0.5.0); `crates/openreadout-sciex/src/dataset.rs` around line 347 (the `MassRange`
relabelling).

**Suggested fix:** in `MassRangeEx`, name the field dwell (ms) when the experiment is not scheduled; in
`MassRange`, keep it as the target time rather than `dwell_ms`. Only these two fixtures were checked, so
scheduled-MRM files should be checked before generalising.
