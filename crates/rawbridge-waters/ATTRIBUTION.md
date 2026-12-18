# Credits

## Upstream OpenReadout

This independently maintained fork derives from [OpenReadout](https://github.com/openreadout/openreadout), by The OpenReadout Authors (the contributors recorded in its version-control history). The Waters reader (`openreadout-waters`) and the parts of `openreadout-core` it uses were taken at tag `v0.5.0`, commit `f529b57`, with their history. OpenReadout's copyright and MIT OR Apache-2.0 licensing are retained; see NOTICE, LICENSE-MIT and LICENSE-APACHE. The fork does not own the OpenReadout name, registry identities or website.

Upstream's provenance for the Waters format (public MetaboLights and PRIDE acquisitions compared with their depositors' mzML conversions; rainbow's public documentation pages for the 2-, 6- and 8-byte value layouts; no vendor library) is upstream's `docs/provenance/waters-raw.md`.

## Test data

Qualification uses publicly distributed ProteoWizard Waters test acquisitions (`pwiz/data/vendor_readers/Waters/Reader_Waters_Test.data`) at the revision recorded in `scripts/public-fixtures.json`. They are downloaded and hash-checked during tests, not redistributed.

## Defect reports

The fixes in this fork were first found by the msconvert-rs parity work against ProteoWizard msconvert.
