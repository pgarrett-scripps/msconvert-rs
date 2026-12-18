# CLAUDE.md

A pure-Rust reader for Bruker BAF acquisitions (`analysis.baf` in a `.d`): no vendor library,
`unsafe_code = "forbid"`, one workspace member `crates/sage-plus-baf` (library `sage_plus_baf`).
A fork of the `baf` module of [OpenReadout](https://github.com/openreadout/openreadout)
(`openreadout-bruker-tims`, tag v0.5.0, `f529b57`) plus the `openreadout-core` pieces it needs
(`src/common/`). It is meant for [sage-plus](https://github.com/pgarrett-scripps/sage-plus), which
would consume it **from crates.io**: nothing here reaches sage-plus until a release is published,
and every release needs Ty.

## Layout

- `src/baf/`: upstream's decoder (`records`, `spectrum`, `calibration`, `dataset`), kept close to
  upstream so fixes can be compared and cherry-picked. `mod.rs` replaces upstream's
  `FormatReader` impl with `BrukerBafReader::{open, open_input, sniff}`.
- `src/common/`: `bytes`, `error`, `source`, `provenance` from `openreadout-core` (only imports
  changed); `model.rs` is upstream's model trimmed to the types BAF fills; `zlib.rs` replaces the
  `openreadout-codecs` dependency.
- Public surface: the crate-root re-exports. `baf::*` parser modules are public but unstable, as
  upstream documents them.

## Upstream

`upstream` is openreadout/openreadout. Its history was rewritten into this layout with
`git filter-repo`, so upstream commits do not apply directly: cherry-pick with the path rename
(`crates/openreadout-bruker-tims/src/baf/` -> `crates/sage-plus-baf/src/baf/`,
`crates/openreadout-core/src/` -> `crates/sage-plus-baf/src/common/`) and say so in the message.
Nothing is sent upstream (issues, PRs) without Ty.

## Running things

MSRV 1.88 (let-chains). `cargo fmt`, `cargo clippy -p sage-plus-baf` and `cargo check` run
directly; `cargo test` goes through `ajs`. Vendor files are never committed: tests that need one
fetch it pinned by SHA-256 (`scripts/fetch_public_fixtures.py`).
