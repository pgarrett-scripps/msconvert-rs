# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

- Forked from OpenReadout `v0.5.0` (`f529b57`): the `baf` module of `openreadout-bruker-tims` and
  the parts of `openreadout-core` it uses, with their history. Standalone crate `sage-plus-baf`;
  `BafDataset` offers OpenReadout's `Dataset` methods as inherent methods (`read_plane` dropped;
  `visit_scan_headers` passes a `Spectrum` header), `FileInfo::format` is the format id.
