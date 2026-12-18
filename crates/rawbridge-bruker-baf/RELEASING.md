# Releasing

Every release needs Ty's approval, given through the sageplus lead. Then:

1. Set `version` in the root `Cargo.toml` and add a `## [X.Y.Z] - date` section to
   `CHANGELOG.md` (moving the Unreleased entries into it).
2. Land on `main`, then push the tag `vX.Y.Z`. `.github/workflows/release.yml` checks that the
   tag matches the Cargo version and that the CHANGELOG section exists, runs clippy and the
   tests on Linux, macOS and Windows, publishes to crates.io (Trusted Publishing, or the
   `CARGO_REGISTRY_TOKEN` secret for the first release) and creates the GitHub release.
