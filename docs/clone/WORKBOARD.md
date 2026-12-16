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

- diff: crates/diff/src/text_writer.rs duplicates crates/text; switch to MSVC tie rounding (`format_g_msvc`) and share one writer.
- model/lexical: the Windows oracle's CRT rounds exact decimal ties away from zero in %g/%.Ng output; Rust rounds to even. msc-text and msc-mgf each carry a local `format_g_msvc`. Move one MSVC-compatible formatter into msc-model `lexical` (and use it in `format_g` paths that pwiz routes through the CRT), then switch text, mgf and diff to it.
