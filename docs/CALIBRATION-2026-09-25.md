# Bruker source calibration

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

Frame export now reads the physical calibration coefficients stored in each acquisition. It follows each frame's `MzCalibration` and `TimsCalibration` links instead of treating all frames as sharing one calibration. The raw TOF and mobility scan arrays remain present in mzML.

The previous TimsRust 0.6.6 default converters interpolate the acquisition boundaries. Those converters are explicitly named `UncalibratedTof2MzConverter` and `UncalibratedScan2ImConverter` upstream. The discrepancy was not a rounding problem.

## Supported models

For m/z, this implementation supports `MzCalibration.ModelType=1` with zero `dC2`, `C2`, `C3` and `C4`. Let `i` be the raw TOF index and `T1_frame` the recorded frame temperature:

```text
t = i * DigitizerTimebase + DigitizerDelay - C0
scale = C1 * (1 + dC1 * (T1 - T1_frame) / 1000000)
mz = scale * t * t / 1000000000000
```

For inverse reduced mobility, it supports `TimsCalibration.ModelType=2` and `C5=1`:

```text
slope = (C3 - C2) / C1
offset = C2 - slope * (C4 + C0)
one_over_k0 = 1 / (C6 + C7 / (offset + slope * scan_index))
```

These source-based equations are described and implemented by [timsrust-calibration 0.1.1](https://github.com/jspaezp/timsrust-calibration/tree/efa829df14980d525965542fa23d52d202d2d4e9), published under Apache-2.0. No coefficients are fitted to the reference mzML. A small local adapter uses the existing SQLite and TimsRust versions, avoiding a second incompatible TimsRust core and database engine.

Finite coefficients, positive scales, nondegenerate mobility ranges and frame calibration references are checked before export. Missing referenced rows and invalid supported models fail. Absent calibration tables and unsupported m/z or mobility model layouts fail closed by default. `--allow-experimental --allow-approximate-calibration` explicitly permits the prior approximation for raw-coordinate investigation, with the reason recorded on every segment. This includes synthetic acquisitions with no calibration tables.

## Qualification boundary

Every segment records its m/z method, mobility method and experimental calibration status. Static mobility does not implement pressure compensation. Nonzero second-temperature or higher-order m/z coefficients are not silently discarded. The older DDA fixture uses these terms and is blocked unless approximate calibration is explicitly requested. The collapsed TDF path also needs that opt-in because it still uses the stock approximate m/z converter.

A matching model number does not establish qualification for an entire instrument family. The strict unqualified-calibration loss policy therefore remains conservative for TDF, including acquisitions using the corrected subset.

## Independent numerical results

| Acquisition | Compared ions | Old median m/z error | New median m/z error | New maximum mobility error |
|---|---:|---:|---:|---:|
| Real timsTOF SCP DIA, 363 segments | 4,469,756 | 5.7644 ppm | 0.0000000024 ppm | 4.44e-16 |
| Older DDA, first 11 vendor segments | 345,021 | 191.8469 ppm | Unchanged, unsupported m/z model | 4.44e-16 |

The DIA maximum m/z discrepancy is 0.0000000289 ppm. Both source models therefore agree numerically with this independent reference to floating-point precision. Its corrected export also passes mzML 1.1.0 schema validation. Source-ion and isolation-window conservation remain unchanged.

**The older DDA approximation is unsuitable for accurate-mass analysis.** The independent comparison reveals a maximum m/z discrepancy of 1235.0639 ppm. This existing error was not repaired by silently dropping unsupported coefficients. The new default blocks that path, and only an explicit approximation opt-in enables raw-coordinate investigation. The source mobility model improves this DDA subset from a median absolute error of 0.01711 and maximum 0.07593 to floating-point agreement.

Machine-readable evidence is in [DIA comparison](calibration-dia-2026-09-25.json) and [DDA comparison](calibration-dda-2026-09-25.json). The DDA reference uses `--filter "index 0-10"`. This is a second acquisition for mobility qualification, not whole-run DDA or downstream identification qualification.

## Reproducing the reference comparison

Use `scripts/calibration_acceptance.py` with `--native`, `--reference`, `--source` and `--out`. Optional `--baseline` reports the old approximation. `--max-mz-ppm` and `--max-mobility-error` make numeric mismatches fail the command.

The comparison joins source frame and mobility scan interval, requires equal point counts and compares points ordered by mobility and m/z within those intervals. It assumes rank correspondence within a mobility scan. It records source and output hashes. It is separate from the source-ion and isolation-window conservation tests.

The reference converter runs in the existing pinned ProteoWizard image with the source parent directory mounted read-only and networking disabled. Mounting the acquisition itself as a separate Docker bind mount appears as a Wine junction and the vendor reader rejects it, so the parent directory is mounted instead.
