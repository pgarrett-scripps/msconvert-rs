# Performance: msconvert-rs vs pwiz msconvert 3.0.26121 (S6-perf)

Measured 2026-12-16 on `origin/clone/integration` at `679cea5`, release build (`cargo build --release --bin
msconvert`), against the oracle image `proteowizard/pwiz-skyline-i-agree-to-the-vendor-licenses:3.0.26121-ed8dc8a`
run through docker + wine. Machine: Intel i7-12700H (20 logical CPUs), 62 GB RAM, NVMe, Linux 7.0, Docker 28.4.

Values are medians of 3 repeats. "Corrected" oracle wall time subtracts the median wall time of an oracle no-op
(`wine msconvert --help` in the same docker command, 0.78 to 0.81 s raw, 0.53 s of it inside wine) recorded at
the start of the same job; corrected CPU subtracts the no-op's CPU (0.75 s). Speed-up = oracle wall / candidate wall.

## Results

| Cell | Candidate wall s | Candidate CPU s | Candidate RSS MB | Oracle wall s raw / corrected | Oracle CPU s raw / corrected | Oracle RSS MB | Speed-up raw / corrected | Output MB |
|---|---|---|---|---|---|---|---|---|
| **Open formats (mzML input)** | | | | | | | | |
| pwiz-mzml-thermo-ltqvelos, mzML | 0.26 | 0.26 | 12 | 1.16 / 0.38 | 1.15 / 0.39 | 139 | 4.5x / 1.5x | 3.3 |
| pwiz-mzml-thermo-ltqvelos, --mzXML | 0.45 | 0.44 | 13 | 1.34 / 0.56 | 1.33 / 0.57 | 139 | 3.0x / 1.2x | 3.7 |
| pwiz-mzml-thermo-ltqvelos, --mgf | 0.13 | 0.11 | 12 | 0.96 / 0.18 | 0.94 / 0.18 | 127 | 7.4x / 1.4x | 2.6 |
| pwiz-mzml-bruker-pasef-6frames, mzML | 0.08 | 0.07 | 11 | 1.04 / 0.25 | 1.02 / 0.26 | 130 | 13.0x / 3.2x | 5.6 |
| pwiz-mzml-bruker-pasef-6frames, --mzXML | 0.07 | 0.06 | 12 | 0.96 / 0.18 | 0.96 / 0.20 | 129 | 13.8x / 2.6x | 1.2 |
| pwiz-mzml-bruker-pasef-6frames, --mgf | 0.06 | 0.05 | 10 | 0.89 / 0.11 | 0.88 / 0.12 | 138 | 14.9x / 1.8x | 0.1 |
| pwiz-mzml-waters-mse-short, mzML | 0.23 | 0.22 | 15 | 1.05 / 0.27 | 1.06 / 0.30 | 141 | 4.6x / 1.2x | 1.6 |
| pwiz-mzml-waters-mse-short, --mzXML | 0.36 | 0.35 | 21 | 1.26 / 0.48 | 1.23 / 0.47 | 145 | 3.5x / 1.3x | 2.3 |
| pwiz-mzml-waters-mse-short, --mgf | 0.10 | 0.08 | 15 | 0.90 / 0.12 | 0.89 / 0.13 | 140 | 9.0x / 1.2x | 1.8 |
| **Vendor input, default mzML** | | | | | | | | |
| local-thermo-velos-dda (18.5 MB .raw) | 0.53 | 0.52 | 34 | 3.20 / 2.41 | 3.51 / 2.76 | 241 | 6.0x / 4.6x | 28.7 |
| local-thermo-lumos-dia (197 MB .raw) | 10.51 | 10.30 | 280 | 27.27 / 26.49 | 29.59 / 28.84 | 787 | 2.6x / 2.5x | 427 |
| local-bruker-ht-ddapasef, `--filter "index 0-49999"` | 0.88 | 0.82 | 67 | 8.53 / 7.74 | 14.72 / 13.96 | 2734 | 9.7x / 8.8x | 140 |
| local-bruker-ht-ddapasef, `--combineIonMobilitySpectra` | 17.76 | 17.38 | 69 | 40.98 / 40.17 | 160.69 / 159.92 | 270 | 2.3x / 2.3x | 671 |
| pwiz-waters-mse-short (.raw) | 0.22 | 0.21 | 17 | 1.08 / 0.28 | 1.06 / 0.31 | 143 | 4.9x / 1.3x | 1.6 |
| pwiz-agilent-tof-dad (.d) | 0.05 | 0.04 | 13 | 1.82 / 1.02 | 2.03 / 1.28 | 185 | 36.3x / 20.5x | 2.5 |
| **Filters (mzML input)** | | | | | | | | |
| pwiz-mzml-thermo-ltqvelos, `peakPicking cwt msLevel=1-` | 0.90 | 0.88 | 17 | 1.83 / 1.02 | 1.85 / 1.10 | 144 | 2.0x / 1.1x | 0.7 |
| pwiz-mzml-thermo-ltqvelos, `scanSumming` | 0.28 | 0.27 | 13 | 1.38 / 0.56 | 1.37 / 0.62 | 140 | 4.9x / 2.0x | 3.2 |
| pwiz-demux-overlap (OverlapTest.mzML), `demultiplex` | 5.95 | 5.94 | 20 | 4.52 / 3.71 | 4.68 / 3.93 | 126 | **0.8x / 0.6x** | 3.5 |

All runs exited 0 on both sides, and output sizes agree to within 60 bytes per file (software version strings).
This benchmark does not check content; parity is the harness's job (`parity/README.md`).

Headlines:

- **Faster everywhere except demultiplex.** On real vendor files the candidate is 2.3x to 9.7x faster in wall
  time (Lumos DIA 10.5 s vs 27.3 s; timsTOF HT combineIMS 17.8 s vs 41.0 s; HT first 50k spectra 0.9 s vs 8.5 s).
  On small open-format files most of the raw gap is wine and docker startup; corrected, the candidate is still
  1.2x to 3.2x faster.
- **Demultiplex is the one regression:** 5.95 s vs 3.71 s corrected (both sides single-threaded, so it is
  per-spectrum algorithm cost: the NNLS solve). Worth profiling.
- **Memory:** the candidate peaks at 10 to 280 MB; the oracle's msconvert.exe at 126 MB to 2.7 GB (2.7 GB on the
  timsTOF first-50k cell, 787 MB on Lumos DIA).
- **CPU:** the candidate uses one core (CPU time is about equal to wall time in every cell). The oracle used about 4
  cores on combineIMS (160 CPU-s in 41 s, mostly system time inside the Bruker library under wine) and 1.7 cores on
  the timsTOF first-50k cell.

## Threading

pwiz msconvert writes through `SpectrumWorkerThreads` (`pwiz/data/msdata/SpectrumWorkerThreads.cpp`):
min(16, hardware threads) workers fetch and process spectra ahead of the writer, unless `--singleThreaded`, or the
data are Bruker, Shimadzu, Thermo on wine, or demultiplexed (line 116). The instrument check reads the
instrumentConfiguration, so Thermo- and Bruker-derived mzML input also runs single-threaded on wine; in this
benchmark only the Waters and Agilent cells used pwiz's worker threads. Bruker cells still use several cores
because the vendor library threads internally.

msconvert-rs computes the same decision (`msc_cli::use_worker_threads`, `crates/cli-msconvert/src/run.rs`) and
stores it in `WriteConfig::use_worker_threads` (`crates/io/src/lib.rs`), but no writer reads it: the convert
pipeline (read, filter, encode, write) is single-threaded. Measured CPU time equals wall time in every cell.

Opportunity (not done here; semantics unchanged): a bounded read-ahead pool like pwiz's, producing spectra in
parallel and handing them to the writer in index order, would keep output byte-identical. The best candidates are
the CPU-bound cells: Lumos DIA (10.3 CPU-s), combineIMS (17.4 CPU-s, the ion-mobility merge), demultiplex and
peakPicking cwt. Array encoding (zlib, numpress) and base64 are also per-spectrum and parallelisable. The
order-dependent filters (scanSumming, demultiplex blocks, index filters) need care. Readers must be `Send`, or
each worker needs its own handle.

## Method

- Script: `scripts/bench/s6_perf.sh CHUNK 3` (chunks `open`, `vendor-small`, `vendor-large`, `combineims`,
  `filters`); summary: `python3 scripts/bench/s6_summarize.py docs/clone/perf/s6-runs.tsv`. Raw rows (every run,
  both sides) are in `docs/clone/perf/s6-runs.tsv`.
- Each cell: read the input once into page cache, then 3 repeats, alternating candidate and oracle. Outputs went to
  `~/.cache/msconvert-rs/s6-perf/work/` and were deleted after each run. Inputs under `~/Data` were read in
  place, read-only.
- Candidate: `msconvert in/<name> -o out <args>` from a staging directory whose `in` links to the input's
  directory (as in the harness), under `/usr/bin/time` (wall, user + sys, max RSS).
- Oracle: the harness's docker command (`docker run --rm --cpus N -e WINEDEBUG=-all -w / -v <parent>:/in:ro -v
  <out>:/out IMAGE sh -c 'wine msconvert "$@"' sh in/<name> -o out <args>`), with N = `$AJS_CPU` = 20 because the
  jobs were exclusive. Measured: host wall of `docker run` (raw), wall of the `wine msconvert` call inside the
  container, the container cgroup's `cpu.stat` user + system (includes wineserver), and the msconvert.exe
  process's VmHWM, polled every 0.2 s. Each job begins with one unrecorded warm-up container.
- ajs: exclusive jobs, `--cpu 4 --mem 12G`, chained with `--after-ok`. None was contended and none throttled:

| Job | Chunk | Runtime | Contended | Mean clock (usual) | Peak temp |
|---|---|---|---|---|---|
| 4100 | open | 38 s | no | 3487 MHz (2732) | 90 C |
| 4101 | filters | 49 s | no | 3610 MHz (2732) | 97 C |
| 4102 | combineims | 180 s | no | 3094 MHz (2732) | 99 C |
| 4103 | vendor-small | 25 s | no | 4432 MHz (2732) | 98 C |
| 4104 | vendor-large | 146 s | no | 3323 MHz (2792) | 98 C |

## Caveats

- **Wine and docker overhead.** The oracle pays about 0.8 s per run for docker and wine startup, and wine adds
  overhead throughout (system calls, the file system through Z:). Native Windows msconvert would be faster than these
  oracle numbers. Corrected figures subtract only the measured startup, so they still include wine's
  per-operation overhead.
- **Unequal threading.** The oracle could use all 20 CPUs (`--cpus 20`); the candidate used one. Speed-ups are
  wall-to-wall, not per core.
- **Oracle RSS** is the msconvert.exe process only, polled every 0.2 s, so it can miss a short final peak. It excludes
  wineserver and the wine services (cgroup `memory.peak`, also recorded in the TSV, is 250 MB to 1 GB but
  includes page cache). The no-op's polled RSS is unreliable: `--help` ends before the poll catches it.
- **Contention check.** ajs counts the docker containers as foreign load, because they run outside the job's cgroup;
  even so, every job stayed under the contention threshold.
- **Thermal throttling.** The laptop throttled under load (up to 99 C, minimum 400 MHz samples). ajs did not flag
  any run as throttled, and spread across repeats is under 5 %, but absolute times depend on thermals.
- **Small inputs.** The open-format and filter fixtures are 1.7 to 5.3 MB, so most cells take under 0.5 s. Their raw
  speed-ups mostly measure startup.
