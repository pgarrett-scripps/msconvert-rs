# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

- Forked from OpenReadout `v0.5.0` (`f529b57`): the `baf` module of `openreadout-bruker-tims` and
  the parts of `openreadout-core` it uses, with their history. Standalone crate `sage-plus-baf`;
  `BafDataset` offers OpenReadout's `Dataset` methods as inherent methods (`read_plane` dropped;
  `visit_scan_headers` passes a `Spectrum` header), `FileInfo::format` is the format id.
- The header string table keeps every slot: a slot whose offset is 0 is an empty string, not
  the end of the table. The apex-Qe file `CsI_Pos_0_G1_000003.d` (pwiz test data) now reports
  its acquisition software (`Apex Control`), version, method and sample name, as msconvert
  does; before, only the source path and instrument were read.
- FT-ICR spectra get a scan window. When a spectrum's segment has no `Mode_ScanBegin`/
  `Mode_ScanEnd`, `scan_window_mz` comes from the `MW_low`/`MW_high` acquisition variables (the
  spectrum's own, then its segment list's), as stored. The apex-Qe file `CsI_Pos_0_G1_000003.d`
  now has 346.508-2000.0 (Bruker's BAF2SQL reports 347.0-2000.0); before, it had none.
  TOF files are unchanged.
