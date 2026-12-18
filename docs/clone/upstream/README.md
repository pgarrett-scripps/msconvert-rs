# Draft upstream issues

Ready-to-file issue drafts for third-party decoders this repo depends on. They are drafts only: filing one
needs the maintainer's go-ahead (docs/clone/WORKBOARD.md, "Upstream reports to file").

All OpenReadout drafts were checked against OpenReadout v0.5.0 (tag `v0.5.0`, commit f529b57, 2026-12-02).
Between v0.4.0 and v0.5.0 `openreadout-agilent-ms`, `openreadout-sciex` and `openreadout-waters` are
unchanged, and `openreadout-bruker-tims` changed only the BAF zlib float32 profile coding and the new flex
reader, so every defect found on 0.4.0 is still open.

| Draft | Crate | Defect |
| --- | --- | --- |
| [openreadout-1](openreadout-1.md) | openreadout-bruker-tims | BAF `parse_strings` stops at the first empty string |
| [openreadout-2](openreadout-2.md) | openreadout-bruker-tims | BAF FT-ICR spectra have no scan window |
| [openreadout-3](openreadout-3.md) | openreadout-sciex | 4th `MassRange`/`MassRangeEx` value mislabelled |
| [openreadout-4](openreadout-4.md) | openreadout-sciex | acquisition start time only for sample 1 |
| [openreadout-5](openreadout-5.md) | openreadout-waters | `parse_chroms` takes the record count from a field that is 1 |
| [openreadout-6](openreadout-6.md) | openreadout-agilent-ms | MRM transition summary merges transitions (withdrawn: not a defect) |
| [openreadout-7](openreadout-7.md) | openreadout-agilent-ms | DAD signal device id does not match Devices.xml (fixed in sage-plus-agilent fix/signal-device 7327fb2, unreleased) |
