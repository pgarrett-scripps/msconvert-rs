# Local lossless compression benchmark

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

Measured on September 25, 2026, using one existing 35.5 MB Thermo acquisition with 5,445 scans. Each configuration had one warmup and three measured runs with warm filesystem caches. No other conversion benchmark ran concurrently. Build and host details, binary hashes, source hashes and individual samples are recorded in the linked JSON reports.

| Configuration | Median elapsed time | Maximum RSS, median | Output size |
|---|---:|---:|---:|
| Previous binary, default zlib | 6.225 s | 34,320 KiB | 53,117,890 bytes |
| Previous binary, no zlib | 1.767 s | 34,192 KiB | 72,692,593 bytes |
| New binary, zlib level 1 | 2.519 s | 34,320 KiB | 53,913,536 bytes |
| New binary, zlib level 6 | 4.026 s | 34,452 KiB | 53,218,055 bytes |
| New binary, zlib level 9 | 6.275 s | 34,196 KiB | 53,117,922 bytes |

The previous writer used maximum zlib compression, effectively level 9. The new default level 6 reduces measured elapsed time by **35.33%** while increasing file size by **0.189%** on this acquisition. Explicit level 1 reduces elapsed time another **37.44%** relative to level 6, at a **1.307%** size increase. Level 1 is **59.54%** faster than the prior binary's default, at a **1.498%** size increase.

This supports exposing compression effort and choosing a balanced default. It does not justify bypassing validation, reducing numeric precision or removing source-integrity checks. Peak values are unchanged. Exact semantic comparison checks every native spectrum identity, all decoded arrays and the documented metadata scope across compression levels and against the previous binary. Representation-independent comparison is necessary because compression settings and recorded provenance make byte hashes differ.

These are measurements of MSConvert RS against its prior binary, not against ProteoWizard. No claim is made about other instruments, biological search sensitivity, cold-cache performance, network storage or aggregate process-tree RSS. The maximum RSS metric comes from GNU `time` and is not summed across processes. Host load and normal run-to-run variation explain the small difference between old maximum compression and new level 9.

Evidence:

- [Prior binary baseline](benchmark-baseline-2026-09-25.json)
- [Explicit compression levels](benchmark-compression-2026-09-25.json)
- [Decoded scientific-content equivalence](compression-equivalence-2026-09-25.json)
- [Reproduction commands and comparison scope](QUALIFICATION-TOOLS.md)
