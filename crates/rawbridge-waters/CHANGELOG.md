# Changelog

All notable changes to sage-plus-waters are recorded here. Versions follow semantic versioning.

## [Unreleased]

### Fixed

- `_CHROMS.INF`: the analog channel count is the number of records that tile the file after
  the header, not the u16 at byte 2. QC_LCMS2-2_23_268-1-1.raw (pwiz test data) has 1 there
  and four records, so channels 2-4 were named `CHRO002`-`CHRO004` with no unit. A table whose
  records do not tile the file is ignored.

### Added

- `WatersRawDataset::raw_points(function, scan) -> Result<RawPoints>`: one scan's points in
  storage order (stored mass, calibrated m/z, intensity, 12-byte point flags), for callers that
  apply their own lock-mass correction. `WatersRawDataset` and `RawPoints` are now documented.

- Fork of OpenReadout v0.5.0 (`f529b57`): `openreadout-waters` as `sage-plus-waters`, with the
  parts of `openreadout-core` it uses vendored as `sage_plus_waters::openreadout_core`.
