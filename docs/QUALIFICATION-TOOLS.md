# Reproducible corpus and comparison tools

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

The qualification tools use Python 3.10 or later and its standard library. The benchmark additionally requires Linux and GNU `time`. They are development tools, not a replacement for the converter's validation command or a full PSI semantic validator.

## Acquisition manifests

`tests/corpus/public-corpus.json` pins complete files by HTTPS source, byte length and SHA-256. It records source attribution, reference origin and redistribution uncertainty. The corpus includes two tiny upstream TimsRust fixtures, a real Waters Q-TOF acquisition, a real ten-second timsTOF SCP DIA-PASEF idle-flow acquisition, six small ProteoWizard Thermo RAW fixtures with adjacent mzML references, and Agilent QQQ MRM and QTOF acquisitions. The Agilent MRM format 3 fixture is admitted experimentally after exact stored-peak comparison. The QTOF fixture is a negative test and must be rejected because upstream calibration differs from the independent vendor reference. Only manifests are committed. Acquisitions stay outside the repository.

```bash
python3 scripts/corpus.py tests/corpus/public-corpus.json --root /tmp/msconvert-corpus --fetch
python3 scripts/corpus.py tests/corpus/public-corpus.json --root /tmp/msconvert-corpus
python3 scripts/corpus.py tests/corpus/local-corpus.json --root /path/to/existing/private-fixtures
```

The downloader verifies existing files without overwriting mismatches. Downloads and selected ZIP members have pinned sizes and checksums. Temporary files are published without replacement only after verification. Archive members are mapped to explicit relative destinations, with path traversal and symlink escapes rejected. Each downloaded file and extracted member has a default 100 MB budget. The helper does not claim protection against a malicious process concurrently replacing the destination directory tree.

The real SCP acquisition provenance is documented by its [original contributor](https://github.com/jspaezp/timsrust_pyo3/blob/e856cccc785f4335c3a8a35a0be8ee702bed6c13/tests/data/README.md). It is an idle-flow acquisition, not a biological identification benchmark. The biological AlphaTims DIA dataset considered during this pass is 1.90 GB and was not downloaded. An independent mzML reference was subsequently generated using the pinned ProteoWizard vendor-reader container. Its checksum and command are recorded in the corpus manifest. The comparison supports raw-ion conservation and window structure, but exposes m/z and mobility calibration differences. Native export retains 411 ions outside the quadrupole windows that the reference omits. It is not vendor-equivalent calibration qualification.

Public download availability does not establish permission to redistribute acquisition files. The manifests distinguish repository software licenses from unverified dataset-specific terms.

## Semantic comparison

```bash
python3 scripts/semantic_compare.py actual.mzML reference.mzML.gz
python3 scripts/semantic_compare.py actual.mzML reference.mzML --ignore-zero-padding --absolute-tolerance 0.000001
```

The JSON result uses schema version 1. Exit code 0 means equivalent within the explicitly recorded policy, 1 means differences, and 2 means a comparison error. Native spectrum identity drives matching. Input order is ignored. Duplicate identities fail. Referenceable parameter groups are expanded. A temporary SQLite database holds the reference acquisition to avoid loading all spectra into memory.

Compared content includes:

- Primary and auxiliary numeric arrays, including per-point mobility and raw ion arrays.
- MS level, polarity and profile or centroid representation.
- Scan retention times normalized to seconds, preserving missing values.
- Selected scan mobility terms, including FAIMS compensation voltage.
- Precursor structure, references, isolation windows, selected ions and activation metadata.

Default comparison is exact. Absolute and relative tolerances are opt-in and recorded. Removing zero-intensity padding is also opt-in and reports how many points were excluded. The first few field-level differences include actual and reference values. Missing arrays, missing scans, nonfinite values, malformed binary arrays and unsupported compression do not silently pass.

Chromatograms, instrument configuration, complete scan metadata and archival metadata are outside this command's current scope. Numpress and Zstandard arrays require an external decoder. The tool reports its scope in every result. It is not a universal mzML validator.

The comparison uncovered a meaningful existing issue in the expanded corpus: initial MSX and SPS exports collapsed multiple precursor windows into one. The issue was reported for correction or explicit rejection. Other initial failures on cropped Thermo fixtures exposed parent-reference assumptions. See the dated probe evidence and the main delivery report for the final disposition. Exact peak matches alone are insufficient qualification.

## Benchmarking

```bash
python3 scripts/benchmark.py --binary target/release/msconvert-rs --config tests/corpus/benchmark-compression.json --root /path/to/local-fixtures --out /tmp/msconvert-benchmark --warmups 1 --repeats 3
```

The output directory must be new. The report records binary hash and version, platform, processor count, source file hashes, exact flags, warmups, individual samples, medians and output hashes. Timing ends when the converter process finishes, before artifact hashing. Source and executable hashes are checked for changes. The output reports maximum process RSS from GNU `time`, which is not the sum of all concurrently resident process memory. Runs use warm filesystem caches and do not evict system caches. The tool asks the converter to apply its own worker deadline and forwards interruption before using forced termination as a fallback.

The checked-in measurements compare the prior binary with explicit compression levels on one 5,445-scan Thermo acquisition. They are not a general speed claim against ProteoWizard. Filesystem, CPU load, hardware, reader and acquisition structure can change the result substantially.

Run the tool regression tests with:

```bash
python3 -m unittest discover -s scripts -p test_qualification_tools.py
```
