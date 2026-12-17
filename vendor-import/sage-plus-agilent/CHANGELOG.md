# Changelog

All notable changes to sage-plus-agilent. Versions follow Semantic Versioning.

## [Unreleased]

- Forked from OpenReadout v0.5.0 (f529b57): `openreadout-agilent-ms`, the `openreadout-core`
  modules it uses (now `sage_plus_agilent::core`) and the LZF decoder.
- Tests: `scripts/fetch_public_fixtures.py` downloads the public ProteoWizard Agilent fixtures
  (pwiz 699dd48, SHA-256 checked); `tests/public_fixtures.rs` runs on them with `--ignored`.
