# Instrument qualification

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

The native readers remain qualified by fixture and representation, not by manufacturer name alone. No vendor SDK or .NET runtime is used.

## Expanded Thermo scope

The additional independent-reference corpus exposed silent metadata loss in upstream MSX and SPS decoding. The adapter now rejects explicit SPS trailers, nondependent MS2 outside the strictly validated fixed-isolation v66 layout, and MS3+ precursor chains. Ordinary MS1, dependent MS2 and the qualified fixed-isolation layout remain supported within the tested fixtures. Trimmed acquisitions whose original parent scan identities are absent fail explicitly, without guessing a new parent. These checks intentionally narrow advertised support where source meaning cannot yet be preserved.

## Thermo v66 Orbitrap layout

The 5,445-scan `large-vendor.raw` fixture exposed an OpenTFRaw 1.6.0 event alignment error. Its event stream contains 3,445 primary events of 232 bytes and 2,000 dependent events of 288 bytes. The upstream size inference selected 344-byte dependent events. That moved every event after the first MS2 scan away from its actual boundary. The upstream primary-event calibration offset was also wrong for this layout.

The local decoder recognizes a narrow, structurally validated v66 layout. It checks record counts, MS levels, dependency flags, analyzer, reaction count, mass range, seven finite calibration coefficients, reserved fields, and the exact end of the event stream. It reads isolation and calibration fields from their actual record positions. It does not infer scan metadata from a guessed acquisition cycle or silently repair unknown variants.

The isolation center comes from the event reaction. OpenTFRaw's monoisotopic-mass fallback is not an isolation center. Explicitly disabled FAIMS no longer creates a 0 V mobility annotation.

Independent comparison against the pinned ProteoWizard mzML reference found:

- All 5,445 scans present, including 3,445 MS1 and 2,000 MS2 scans.
- All 2,754,412 nonzero profile samples identical in m/z and intensity.
- Retention times, MS levels, polarity, filter strings, parent references, charges and collision energies consistent with the reference.
- Isolation values represented by the mzdata f32 metadata model. The 2,000 lower and 2,000 upper offsets each differ by at most 0.0000487881 m/z, explicitly reported by the comparison script.
- Four selected-ion masses retain the explicitly stored monoisotopic trailer value where ProteoWizard selects a different mass. These differences are reported, not hidden by an inferred isotope-selection rule.

Profile output contains stored samples. Synthetic zero padding around and between signal chunks is not reconstructed. This is recorded in both the conversion warning and spectrum metadata. Algorithms using spacing or fitting must account for that representation. Zero-padding reconstruction remains unsupported pending a separately qualified algorithm. The native centroid algorithm is distinct from vendor centroiding.

Run the independent comparator with `python3 scripts/qualify_thermo.py output.mzML reference.mzML.gz`. It requires lxml and decodes mzML arrays independently. Count, native-ID, nonzero-peak or parent-reference differences fail the command. Other metadata differences are reported rather than filtered out.

## Bruker DDA-PASEF frames

The collapsed precursor mode uses the source `AverageMz` when `MonoisotopicMz` is NULL, with a per-spectrum provenance annotation and report count. The fixture contains 52 such precursors. An absent or invalid usable source mass fails explicitly.

`--allow-experimental --bruker-frames --mzML` exports raw frame ions, including MS1, with per-point inverse reduced mobility. It is distinct from `--mobility-collapse`, which exports precursor-associated, processed MS2 spectra.

Each frame is split at the source quadrupole boundaries. All intervals, including gaps without a recorded isolation window, are retained. m/z, intensity, mobility, original TOF index and original mobility-scan index remain aligned when sorted by m/z. Empty segments are retained. Isolation windows, collision energy, selected precursor metadata, parent-frame references and polarity come from read-only TDF SQLite tables. Invalid or overlapping intervals fail explicitly.

The fixture contains 710 frames, including 65 MS1 frames, with 26,086,520 raw ions. The output has 9,976 segments. Both complete Thermo and Bruker frame exports pass independent mzML XSD, index-offset and file-checksum checks. Tests compare every exported raw-count, TOF-index and scan-index tuple against the original decoded frame segment and reconcile the full count against SQLite `NumPeaks`.

Intensity is the original integer detector count. Accumulation-time correction is not applied, and its source correction factor remains recorded as metadata. Pure Rust m/z and mobility calibration remain experimental and have not been qualified against vendor calibration across instruments. This mode does not claim numerical equivalence to processed precursor aggregation or a different mobility-slicing representation.

Experimental DIA-PASEF frame export is now implemented for discrete source windows. Mixed DDA/DIA and invalid or overlapping intervals fail. See the expansion qualification report for the new synthetic and real fixtures, reference comparisons and remaining calibration limits.

## Reproducible fixture tests

```bash
MSCONVERT_INSTRUMENT_FIXTURES=/path/to/release-acceptance \
  cargo test -p msconvert-rs-core --test instruments -- --ignored
```

The fixture directory must contain `large-vendor.raw` and `example-dda.d`. The tests only read source data. Fixtures are not redistributed by this repository.
