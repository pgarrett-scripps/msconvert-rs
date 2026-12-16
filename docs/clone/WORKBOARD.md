# Clone workboard

The coordinator updates this file. Statuses: queued, active, review, merged, blocked.

## S0. Foundations

| Unit | Owns | Branch | Status | Notes |
| --- | --- | --- | --- | --- |
| S0-model | crates/cv, crates/model | clone/s0-model | queued | Freezes at end of S0 |
| S0-numcodec | crates/numcodec | clone/s0-numcodec | queued | Freezes at end of S0 |
| S0-cli | crates/cli-msconvert | clone/s0-cli | queued | Argv, config, help, exit codes; conversion wired in S1 |
| S0-parity | parity/ | clone/s0-parity | queued | Oracle cache, fixture manifest, tier A comparator, matrix |

Gate: model round-trips 20 pwiz corpus mzML files through the S1 reader stub or a test parser; numcodec passes ported pwiz tests; CLI argv contract tests pass; the harness produces a matrix for 10 fixtures.

## S1 to S6

Queued after S0. See docs/CLONE-PLAN.md section 6.

## Follow-ups (coordinator tracked)

- DONE (F-lexical): diff text writer deduped onto msc-text.
- DONE (F-lexical): MSVC tie rounding consolidated in msc-model lexical.
