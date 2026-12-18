# Batch recovery and enforceable loss policies

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

## Durable acquisition-level checkpoints

```sh
msconvert-rs --filelist acquisitions.txt -o converted --jobs 2 --checkpoint batch.json --json
msconvert-rs --filelist acquisitions.txt -o converted --jobs 2 --checkpoint batch.json --resume --json
```

A checkpoint is atomically replaced and synced after each completed acquisition, including failures. Resume reuses a successful result only when the canonical input/output paths, conversion options, converter version and executable hash agree. Source and output hashes are verified again, and the source is checked a second time after output verification. The output must be a regular file of the recorded size. These checks run in isolated workers with the configured resource limits and cancellation handling.

Successful reuse is reported as `status: success` with `resumed: true`. Failed and unfinished acquisitions are retried. Incomplete acquisitions start again from their beginning. Jobs and execution deadlines can change between attempts. Conversion options, including preservation requirements and decoding limits, must remain identical. The overwrite permission is excluded from the conversion identity so an explicit repair can use `--resume --overwrite`.

Changed or corrupt existing outputs are never silently accepted or replaced. Without `--overwrite`, they cause an output conflict. Changed source files similarly invalidate recorded success. A changed recipe or executable requires a new checkpoint. Checkpoints contain local paths and reports and should be treated as local provenance, not authenticated evidence from an untrusted party.

A persistent adjacent `.lock` file provides an OS-managed exclusive lock. Its existence alone does not mean a job is running. The OS releases the lock when the owning process closes it or exits. The lock file is intentionally retained to avoid a split-lock race. Manifest and lock files cannot alias a batch input, output or report, and special files and symlinks are rejected.

Publication and checkpoint persistence are separate atomic operations. A machine failure after output publication but before checkpoint persistence can leave a valid output without a success record. Resume refuses to adopt it automatically. Reconcile it explicitly or rerun with overwrite consent. Hard termination may also leave a hidden worker staging directory. Source hashes detect changes during verification, but they do not provide a filesystem snapshot or prevent changes after verification.

## Required metadata

```sh
msconvert-rs sample.mzML -o converted --require-field precursor-isolation --require-field polarity
msconvert-rs sample.d --allow-experimental --require-field precursor-target --require-field collision-energy --dry-run --preflight-full --json
```

Requirements apply to every retained spectrum after ordered filters and output MS-level selection. Polarity applies to every retained spectrum. Precursor fields apply to MS2 and higher spectra. MS1 spectra do not need precursor metadata.

| Field | Requirement |
| --- | --- |
| `polarity` | Known positive or negative polarity and an output capable of retaining it |
| `precursor-target` | A positive finite source isolation target for each precursor |
| `precursor-isolation` | A complete positive bilateral isolation window around the target |
| `collision-energy` | Explicit finite nonnegative collision energy, including a recorded zero |
| `precursor-charge` | Known nonzero charge for every selected precursor ion |

Agilent nominal transition targets can satisfy `precursor-target`. They cannot satisfy `precursor-isolation` because numeric isolation widths are not decoded. No window is invented to satisfy the requirement.

## Forbidden losses

```sh
msconvert-rs input.mzML -o converted --forbid-loss precision-reduction --forbid-loss chromatogram-loss
msconvert-rs sample.d --allow-experimental --bruker-frames --forbid-loss unqualified-calibration --dry-run --json
```

| Loss | Enforced scope |
| --- | --- |
| `unqualified-calibration` | Reject TDF readers and retained TDF experimental calibration provenance, including subsequent mzML conversion |
| `precision-reduction` | Reject requested 32-bit peak-array encoding. This is not a guarantee of exact metadata serialization |
| `mobility-collapse` | Reject explicit precursor aggregation and observed mobility metadata being discarded by text export |
| `chromatogram-loss` | Reject text export, filter recipes that regenerate summaries, and native readers that do not preserve every source chromatogram |
| `reduced-text-metadata` | Reject reduced text output formats |
| `experimental-processing` | Reject processing algorithms that require experimental consent |

Policies name supported checks, not a complete archival-fidelity specification. For example, upstream isolation metadata uses f32 fields and can round source values even when peak arrays remain exact. The biological qualification report quantifies this limitation.

The JSON recipe stores policies under `options.loss_policy` with `deny` and `require` arrays. Unknown names, fields and types fail. Both preflight and conversion enforce the same checks, and conversion evaluates every retained spectrum before publishing an output. A sampled preflight remains a sampled check. `LOSS_POLICY_VIOLATION` identifies a policy refusal in machine-readable errors.

Supported source-calibration formulas are still experimental across arbitrary TDF acquisitions, so the strict unqualified-calibration policy blocks even the numerically matched DIA subset. Unsupported calibration models require the separate `--allow-approximate-calibration` flag together with `--allow-experimental`. This opt-in is for investigation with retained raw coordinates, not accurate-mass analysis. It cannot override a forbidden-loss policy.

Spectarr accepts the same policy object in native recipe parameters, retains it in the immutable recipe and preflight/conversion provenance, and refuses nonempty native policies on the legacy backend. Acquisition watching and managed job scheduling remain Spectarr responsibilities.
