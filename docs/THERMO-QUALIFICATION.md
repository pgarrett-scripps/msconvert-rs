# Additional public Thermo fixture review

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

The six small ProteoWizard RAW fixtures under the local public corpus were inspected against their independently supplied mzML references. None establishes a newly qualified Thermo acquisition mode. Two fixtures exposed silent metadata loss and now fail before conversion.

| Fixture | Observation | Current behavior |
|---|---|---|
| FT-HCD-MSX | Reference has four separate precursor windows around 522.99, 698.07, 502.98 and 768.10, each with a 2.5 m/z half width. OpenTFRaw exposes only the first reaction with aggregate width 270.1205 | Reject multiplexed isolation metadata outside the qualified single-reaction layout |
| IT-HCD-SPS | Trailer explicitly records SPS masses 677.31, 734.33, 833.40 and 996.46. OpenTFRaw exposes only the first reaction and an MS3 level | Reject SPS and unqualified MS3+ precursor chains |
| BSA-FT-ETD | Singleton scan is numbered 1 but the trailer points to original parent 3163. Upstream activation also disagrees with the independent ETD reference | Reject missing source parent identity. No guessed remapping or activation repair |
| BSA-FT-HCD | Singleton scan 1 points to original parent 3163 | Reject missing source parent identity |
| IsolationMzOffset-ReportedMassOffset | Singleton scan 1 points to original parent 1416 and contains a nonzero isolation offset | Reject missing source parent identity. This does not qualify offset semantics |
| source_cid_test_3scans | Nondependent MS2 acquisition. Later upstream event decoding has shifted preamble fields and an implausible reaction m/z near 2e-317 | Reject unqualified nondependent MS2 acquisition before publication |

The nondependent-MS2 gate admits a narrowly qualified fixed-isolation v66 layout. Every event must occupy exactly 288 bytes, contain one validated reaction and a complete calibration block, and retain the same isolation target and width throughout the acquisition. The entire event stream must be consumed and agree exactly with upstream decoded reaction fields. This distinguishes the previously qualified direct-infusion fixture from the 448-byte, four-reaction MSX event without using file names or hashes. It does not infer an acquisition mode from the dependency flag. Other nondependent layouts, cycling windows, SPS and MS3+ remain blocked.

The reader also rejects multiple reaction records and source parent references outside the acquisition range. Qualified dependent MS1/MS2 acquisitions continue through the existing metadata consistency checks. These gates apply during Reader::open, so native inspection and dry-run preflight receive the same refusal as conversion.

Reproduce the public fixture test:

```sh
MSCONVERT_PUBLIC_THERMO_FIXTURES=/tmp/msconvert-corpus/pwiz-thermo \
  cargo test -p msconvert-rs-core --test thermo_qualification -- --ignored
```

The test verifies all six failures and confirms the independent MSX reference contains four precursors. `thermo_metadata_probe` is a developer example for inspecting the upstream event and trailer metadata. It does not use the converter's repaired event decoder and must not be treated as a conversion result.


The fixed-isolation regression compares all ten scans against the independent vendor reference. Native IDs, MS levels, retention times, isolation bounds and every nonzero peak pair match. A modified second event with a changed isolation target is rejected, and all six unsupported public fixtures still fail. Set `MSCONVERT_ANGIOTENSIN_FIXTURE` and `MSCONVERT_ANGIOTENSIN_REFERENCE` when running that ignored test.
