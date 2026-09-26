# Local compatibility patch

Source: filemanager 0.6.6 from crates.io, upstream commit `80e235a331057e0ef922eb3c784b7a631c9b9666`, <https://github.com/MannLabs/timsrust>.

The package declares Apache-2.0. The repository root at the same commit contains the MIT-style notice preserved verbatim in LICENSE.upstream. Both upstream attribution records are retained.

The only runtime change adds SQLite `COLLATE NOCASE` to the table existence query. SQLite identifiers are case insensitive. The original preflight rejected the valid `GlobalMetaData` table in the upstream DIA fixture when requesting `GlobalMetadata`, before SQLite could resolve the identifier. No source database is changed.

A focused unit test checks table and view lookup under different identifier casing. Remove this patch when a pinned upstream release includes equivalent behavior.
