# rawbridge consolidation, phase 1: history import

Seven reader repos were imported with full history into `vendor-import/<name>/` on branch
`consolidate` (brief: agent-teams `projects/sageplus/audits/task-rawbridge-consolidation.md`).
Nothing was restructured, renamed or deduplicated; that is phase 2.

Method, per repo: fresh `git clone` of `github.com/pgarrett-scripps/<name>` at `main`,
`git filter-repo --to-subdirectory-filter vendor-import/<name>`, then
`git fetch --no-tags` and `git merge --allow-unrelated-histories` into `consolidate`.
Tags were not imported (they would clash across repos). The merge message names the source
repo and commit.

The root workspace has `exclude = ["vendor-import"]` (cargo's exclude is a path prefix, not a
glob), so the root build is unchanged. Each imported repo keeps its own `Cargo.toml`,
`Cargo.lock` and, where it had one, `rust-toolchain.toml`.

## Imports

| Repo | Source commit (origin/main) | Commits | Imported path |
|---|---|---|---|
| sage-plus-raw | 7bfe8380e3abca922004d12f8744ed78b20699a7 | 269 | vendor-import/sage-plus-raw |
| sage-plus-tdf | 505e3c167d38f4b3addb59bffbe9c3634ae3543d | 437 | vendor-import/sage-plus-tdf |
| sage-plus-waters | be395f824ca997afc99872b8a12f4cf790c330c7 | 184 | vendor-import/sage-plus-waters |
| sage-plus-sciex | 8df0d1beb14f553c70ce495459234a6cf94348a0 | 116 | vendor-import/sage-plus-sciex |
| sage-plus-agilent | dbd2c3d1f60ff583e22197bf3476c9387a1cc929 | 129 | vendor-import/sage-plus-agilent |
| sage-plus-baf | 511767e1f7692f353db45e899a5a1304b96fb8be | 49 | vendor-import/sage-plus-baf |
| sage-plus-shimadzu | 1b790905737895fb7f48a1be9e68a1bc9b16ef11 | 7 | vendor-import/sage-plus-shimadzu |

## Licence files kept (paths relative to the imported directory)

| Repo | Files |
|---|---|
| sage-plus-raw | ATTRIBUTION.md, LICENSE, NOTICE, crates/sage-plus-raw/LICENSE, crates/sage-plus-raw/NOTICE |
| sage-plus-tdf | LICENSE, LICENSE-APACHE, LICENSE-MIT-SAGE, LICENSE-MIT-TDFPY, NOTICE.md |
| sage-plus-waters | ATTRIBUTION.md, LICENSE-APACHE, LICENSE-MIT, NOTICE, crates/sage-plus-waters/{LICENSE-APACHE, LICENSE-MIT, NOTICE} |
| sage-plus-sciex | LICENSE-APACHE, LICENSE-MIT, NOTICE |
| sage-plus-agilent | ATTRIBUTION.md, LICENSE-APACHE, LICENSE-MIT, NOTICE, crates/sage-plus-agilent/{LICENSE-APACHE, LICENSE-MIT, NOTICE} |
| sage-plus-baf | LICENSE-APACHE, LICENSE-MIT, NOTICE, crates/sage-plus-baf/{LICENSE-APACHE, LICENSE-MIT, NOTICE} |
| sage-plus-shimadzu | LICENSE, NOTICE |

## Test baseline (phase 2 must keep these passing)

`cargo test --manifest-path vendor-import/<name>/Cargo.toml --workspace`, run through ajs on
2026-12-17. No public corpus was present, so corpus-gated tests are ignored, not failed.

| Repo | Passed | Failed | Ignored | Ignored because |
|---|---|---|---|---|
| sage-plus-raw | 229 | 0 | 20 | downloaded public fixtures (THERMO_PUBLIC_CORPUS, PXD/MTBLS files) |
| sage-plus-tdf | 68 | 0 | 0 | |
| sage-plus-waters | 109 | 0 | 2 | public corpus (scripts/fetch_public_fixtures.py) |
| sage-plus-sciex | 105 | 0 | 3 | SCIEX_PUBLIC_CORPUS |
| sage-plus-agilent | 107 | 0 | 3 | AGILENT_PUBLIC_CORPUS |
| sage-plus-baf | 23 | 0 | 2 | BAF_PUBLIC_CORPUS |
| sage-plus-shimadzu | 6 | 0 | 6 | public fixtures (scripts/fetch_public_fixtures.py) |
| root workspace | 645 | 0 | 4 | unchanged by the import |

Note: sage-plus-tdf, -sciex and -shimadzu have no `[workspace]` table of their own. In a git
worktree nested inside another msconvert-rs checkout, cargo walks past the excluded root up to
the outer checkout's `Cargo.toml` and refuses to build. Their baselines were therefore run from
a non-nested worktree of the same commit. In a normal clone they build in place.
