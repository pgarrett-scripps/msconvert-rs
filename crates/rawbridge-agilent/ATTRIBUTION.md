# Credits

## Upstream OpenReadout

This fork derives from [OpenReadout](https://github.com/openreadout/openreadout) (tag v0.5.0,
commit f529b57666f8dc3f4d7c31942245f30e3b55ec51), by The OpenReadout Authors, the contributors
recorded in its version-control history. The crate `openreadout-agilent-ms`, the parts of
`openreadout-core` it uses, and the LZF decoder of `openreadout-codecs` were extracted with
`git filter-repo`, keeping the history of those files. Copyright and the MIT OR Apache-2.0
licensing are retained; see NOTICE, LICENSE-MIT and LICENSE-APACHE. The fork does not own the
OpenReadout name, crates or website.

Defects fixed here were found by comparing against ProteoWizard msconvert on the public
ProteoWizard Agilent test corpus (`Reader_Agilent_Test.data`); each fix names its fixture.
