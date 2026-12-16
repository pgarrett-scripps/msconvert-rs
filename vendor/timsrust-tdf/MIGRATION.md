# Consumer processing adapter

Source: MannLabs/timsrust, crates.io timsrust-tdf 0.6.6, Apache-2.0. The published crate records upstream commit `80e235a331057e0ef922eb3c784b7a631c9b9666`, path `crates/timsrust-tdf`. The Apache-2.0 license is retained in LICENSE. This adapter is not publishable.

This consumer-owned adapter preserves upstream DDA and DIA spectrum processing, window splitting, smoothing, centroiding and range-based converters. Its SQL metadata facade uses sage-plus-tdf MetadataDatabase, converting its typed SQLite rows to JSON for the upstream serde row types (a non-finite REAL fails the table, as before; a BLOB value also fails the table, where the previous reader produced a JSON byte array), and its raw frame reader uses sage-plus-tdf TdfReader. No reader source is copied here.

The existing generic reader contract uses shared references. A mutex serializes raw frame decoding, while spectrum processing retains its existing parallelism. Reader errors remain in the error source chain. miniTDF and unrelated formats keep their original readers.

The reader owns bounds, decompression and read-only database validation. Processing policy remains with the consumer. The original compression modules remain solely for public error-type compatibility and are not constructed by the adapter.

The frame reader rejects a frame whose decoded scan count differs from `Frames.NumScans`. sage-plus-tdf 0.2 takes the LZF scan count from the frame header and accepts such frames; the previous reader rejected them, and ProteoWizard LZF fixtures (Hela_QC_PASEF, Thyroglob) were must-fail cases.
