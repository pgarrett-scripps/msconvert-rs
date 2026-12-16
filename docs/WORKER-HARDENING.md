# Worker isolation and resource limits

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

Conversion, inspect and validation run in child processes. The parent supplies bounded requests through stdin, reads a structured JSONL protocol and publishes successful conversion outputs from a private staging directory.

## Enforced contracts

- Internal requests are at most 1 MiB and must deserialize to a known operation with validated options. Experimental processing cannot bypass opt-in through a direct worker request.
- Protocol messages contain exactly one event, result or error envelope. There must be exactly one terminal result and no following data. Lines are limited to 8 MiB, progress events to 64 KiB and the whole stream to 64 MiB.
- Only 32 progress events are queued. When consumers fall behind, intermediate progress events are dropped and their count is reported. Terminal reports are kept separately, so queue pressure cannot block a terminal result.
- Stderr is drained but retained diagnostics are capped at 64 KiB. Parent protocol errors stop the child instead of leaving a blocked writer running.
- Linux workers have separate process groups. Cancellation and deadlines kill the group before joining pipe readers. Windows workers enter a job before receiving stdin, with kill-on-close enabled for the worker and descendants. Unexpected child exit also triggers descendant cleanup.
- Memory budgets use Linux address-space limits or Windows per-process committed-memory job limits. These are different metrics. Other platforms reject a nonzero process-memory limit rather than silently claiming enforcement.
- Temporary storage is monitored during work and checked again before publication. This is a sampled budget, so a fast write may temporarily exceed it. Kernel quotas remain necessary for a strict instantaneous filesystem budget.
- Source/output aliases, symlink output targets and output directories within an input acquisition are rejected before work and before publication. Staged output must be a regular file with the reported length.
- No-overwrite publication uses Linux `renameat2(RENAME_NOREPLACE)`, macOS `renamex_np(RENAME_EXCL)` or Windows `MoveFileExW` without the replace flag. Unsupported Unix filesystems may use a hard-link publication fallback. If neither atomic operation is supported, publication fails visibly.

These are reliability boundaries, not a full operating-system security sandbox. Workers inherit the user's filesystem access. A parser that deliberately escapes a Unix process group is outside the current containment model.

## Local evidence

Five worker unit tests cover malformed/oversized protocols, bounded progress queues, no-clobber publication and cleanup of a descendant retaining stdout. Seven CLI integration tests cover oversized requests, option validation, competing publishers, preserving an existing output after conversion failure, memory-budget failure, cancellation after the worker reaches hashing and timeout of an explicitly stopped worker.

The deadline test uses Linux `SIGSTOP` after observing worker progress, then verifies parent timeout and cleanup. It does not assume that a fixture takes a particular duration to decode. Cancellation waits for a hashing event before sending SIGINT. Failure paths leave no completed artifact or staging directory.

The Linux tests were run locally. Windows and macOS runtime tests are provided by CI and remain pending until the workflow executes on those hosts. The CI workflow also checks Rust 1.88, locked dependency builds, formatting, strict Clippy and advisory findings. Adding a workflow is not proof that the platform matrix or advisory scan passed.

## Fuzzing

The `fuzz` workspace provides bounded `filters` and `open_formats` targets. Filter grammar and typed filter deserialization are exercised independently. The open-format target feeds bounded MGF and mzML bytes into the shared validator with decompression and peak limits. It treats rejection as normal and exposes panics to libFuzzer.

```bash
cargo install cargo-fuzz --locked
cargo +nightly fuzz run filters -- -max_total_time=60 -max_len=65536
cargo +nightly fuzz run open_formats -- -max_total_time=60 -max_len=1048576
```

Long fuzz campaigns, vendor-binary fuzz targets, disk-full fault injection, filesystem-specific publication qualification remain separate qualification work. A small Sage search comparison is recorded separately in the delivery report.
