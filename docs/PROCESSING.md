# Filtering and experimental native centroiding

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

The filter registry is returned by `--help-filter all` and capabilities. Filters run in command order on each input spectrum before output indexing. Spectrum selection never substitutes input index for an unknown native scan number. Native identity is unchanged by `titleMaker`.

## Selection and threshold policies

- `msLevel`, `index`, `scanNumber` and `chargeState` accept inclusive integer sets such as `1,3-5,8-` and bracket ranges such as `[1,3]`. Index is zero based. Native scan number requires an unambiguous `scan=` token. Signed charge ranges such as `-3--1` are supported.
- `scanTime [60,120]` uses seconds. An absent time causes an error, because treating absence as zero would silently select unknown data. Existing two-argument range syntax remains supported.
- `polarity positive`, `negative` and `unknown` distinguish source metadata. Charge does not silently determine polarity.
- `activation` matches an explicit source CV method, including CID, HCD, ETD, ECD, PQD and UVPD. Missing activation does not match.
- `precursorMz [400,800]` selects any matching selected ion. `isolationWindow [400,800]` selects a known complete window with inclusive overlap. A missing precursor or window does not match.
- `minPeakCount N` applies to the current peak arrays, so place it after peak filtering if that is the intended contract.
- `threshold count N` retains exactly N peaks or all available peaks. Equal intensities use original peak order. Output retains its input order.
- `threshold count-after-ties N` also retains every peak tied at the Nth intensity. `topN` is an alias for `count`.
- `threshold bpi-relative FRACTION` uses a fraction of the largest intensity. `tic-relative` uses a fraction of total intensity. `tic-cutoff` selects the smallest deterministic prefix of intensity-ranked peaks reaching the requested TIC fraction. Fractions must be in `[0,1]`. Summation is scaled to avoid finite input values overflowing a raw sum. Count and relative modes reject negative intensities.
- `titleMaker` supports `<NativeID>`, `<Index>`, `<ScanNumber>`, `<ChargeState>` and `<PrecursorMZ>`. Metadata required by a token must be present. The title is an MGF output field, stored separately from the native spectrum ID. Unsupported tokens and multiline titles fail.

Peak transformations reject additional point arrays, such as per-peak mobility, rather than leaving those arrays misaligned. The pipeline records typed filters in its processing provenance and report. These documented policies define the supported compatibility subset. They do not claim all ProteoWizard syntax and edge cases are equivalent.

## Three separate representation operations

1. Default Thermo profile reading preserves observed stored samples. It does not synthesize the extra zero samples present in the ProteoWizard reference conversion.
2. `--stored-centroids` reads stored Thermo centroid lists. It is not an algorithmic centroiding request.
3. `--allow-experimental --filter "peakPicking native-local-max"` runs `native-local-max-v1` on profile spectra. Existing centroid spectra pass through. Unknown representation fails.

No operation assumes a uniform m/z grid or reconstructs missing profile zero padding. Native sample coordinates matter, especially for frequency-domain instrument data. Vendor and CWT peak-picking requests remain explicit errors.

## Algorithm and evidence

`native-local-max-v1` detects bounded positive local maxima on finite, strictly increasing observed m/z samples. A single-sample maximum with positive neighbors is fitted by a parabola in log intensity, using the actual unequal coordinate spacing. The fit must be concave and its vertex within the neighboring samples. Adjacent spacing ratios above 4, zero neighbors and flat apex plateaus fall back to an observed apex. Plateau ties choose the lower central sample. Positive unbounded endpoints are not treated as complete peaks and their count is recorded. Intensity is the observed apex height, not fitted amplitude or integrated area.

Per-spectrum provenance records the algorithm identity, minimum intensity, fit count, fallback count, endpoint count and profile policy. The explicit minimum intensity is optional and defaults to zero. No noise model or minimum signal-to-noise estimate is claimed.

Synthetic known-answer tests cover an off-grid Gaussian on nonuniform coordinates with centroid error below `1e-12` m/z, separated peaks, minimum intensity selection, plateau ties, input corruption, duplicate coordinates, asymmetric gaps and truncated endpoints. These are algorithmic unit qualifications. They do not establish instrument or search-performance equivalence.

The reproducible `centroid_probe` example compares a real Thermo profile acquisition to that acquisition's stored centroid list. Its nearest-mass statistics are descriptive. They permit multiple native peaks to match the same stored peak and must not be interpreted as a one-to-one identification score. The local 10-spectrum angiotensin fixture produced 1,706 native peaks versus 1,707 stored centroids. Every native peak had a nearest stored m/z within 2.62 ppm, with per-spectrum median errors between 0.047 and 0.059 ppm. One scan differed in peak count. See `centroid-qualification.json` for every scan and the source SHA-256. This small fixture does not qualify broad instrument support or search equivalence.

## Upstream evaluation

The downloaded official Cargo source for [mzsignal 1.1.12](https://crates.io/crates/mzsignal/1.1.12) was inspected. `PeakPicker::discover_peaks` and `pick_peaks` take f64 m/z arrays but f32 intensity arrays. It provides richer peak fitting and signal processing, including quadratic and Lorentzian fitting. Adopting it directly would introduce an intensity narrowing policy into this converter. The initial implementation instead exposes a small f64 algorithm under its own experimental identity. This is not a claim that the small algorithm is more scientifically capable.

Before broader qualification, evaluate an explicit mzsignal backend with declared precision, baseline estimation and signal-to-noise policies. Compare known-answer peak shapes, integrated signal interpretation, low-intensity behavior, overlapping peaks, instrument-specific profile gaps and downstream search results. A sparse three-point fit cannot recover omitted shoulders, distinguish arbitrary missing chunks from true sampling, resolve overlapping peaks reliably or replicate vendor processing. Keep it experimental until those requirements have independent evidence.

## Reproduction

```bash
cargo test -p msconvert-rs-core --lib
cargo run -p msconvert-rs-core --example centroid_probe -- /path/to/angiotensin.raw
```
