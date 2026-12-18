# Biological conversion validation

**Historical.** This describes the retired `msconvert-rs` prototype, removed on 2026-12-16 ([retirement record](clone/RETIREMENT.md)). Its commands, flags and paths (`crates/core`, `crates/cli`, `vendor/`, removed scripts) no longer exist; the product is the single `msconvert` binary.

The paired runner evaluates a real biological acquisition with identical Sage configuration, database and executable on both sides. It qualifies the supplied conversion recipe and acquisition. It does not infer independently measured false discovery rates or broad sensitivity from one dataset.

## Dataset and scope

Schilling, Sigloch and Tholen deposited a tryptic HEK cell lysate mixture with light and heavy K6R6 SILAC measured on a Thermo QExactive. The public mzML was produced using ProteoWizard and retains only 2,000 to 3,000 seconds of the original acquisition. The local file exactly matches its published MD5, `ea052bdef279d872bb86e98244beebdc`. The primary archive identifies the source license as CC-BY-4.0. See [the original dataset](https://zenodo.org/records/1051552).

The existing local `human-reviewed.fasta` has UniProt accessions. Its exact historical release and retrieval date remain unverified. Its 14 MB content is pinned by SHA-256 in the corpus manifest and all reports. No acquisitions or FASTA files are bundled in this repository.

This is an attributable biological mzML roundtrip comparison. It does not validate Thermo RAW decoding, native centroiding, DIA processing, LFQ accuracy, or cross-instrument identification sensitivity. The existing negative-polarity RAW fixture has no established peptide-sample provenance and was deliberately excluded from peptide searching.

## Reproduction

The runner requires Python and local converter and Sage binaries. It copies both executables into the new output directory before execution, so a concurrent rebuild cannot mix executable versions during the experiment. Source, reference, FASTA and effective configuration identities are recorded. Output directories must be new. Source and configuration changes during evaluation fail the run.

```bash
python3 scripts/corpus.py tests/corpus/biological-corpus.json \
  --root /path/to/biological-corpus

python3 scripts/biological_acceptance.py \
  --converter target/release/msconvert-rs \
  --sage /path/to/sage \
  --source /path/to/biological-corpus/HEK_SILAC-K6R6.mzML \
  --fasta /path/to/biological-corpus/human-reviewed.fasta \
  --config tests/corpus/biological-sage.json \
  --provenance tests/corpus/biological-provenance.json \
  --repeats 3 \
  --out /tmp/biological-acceptance-new
```

To fetch the public mzML, add `--fetch --max-download-bytes 220000000` to the corpus command. The exact local FASTA has no independently verified download URL, so it must be supplied separately. A different FASTA creates a new experiment and cannot reproduce the pinned result exactly.

For a future RAW experiment, supply a real biological RAW file as `--source` and its independently generated mzML as `--reference`. Conversion arguments can be supplied as a JSON array with `--conversion-options`. The current runner expects a single mzML output. A JSON provenance file is recorded as a caller statement, not independently verified by the runner.

## Search design and gates

The committed configuration uses a reviewed human database with generated decoys, tryptic specificity, one missed cleavage, carbamidomethyl cysteine, variable K6/R6 and methionine oxidation, 10 ppm precursor tolerance and 20 ppm fragment tolerance. These settings are a fixed conversion comparison, not an optimized SILAC analysis. Independent K/R variable modifications do not enforce a completely light or completely heavy channel.

Every search uses the same effective config, including one reported PSM per scan and all q values retained for comparison. Three reference and three native searches are interleaved with two Rayon threads. The default gates require at least 100 target PSMs per condition at the selected q threshold, identical rank-one scan sets, identical peptide/charge/target-decoy assignments, identical accepted-target sets and paired numerical differences no larger than 0.000001. Repeated searches within each condition must meet the same gates. These are computational repeats of one acquisition, not independent biological or instrument replicates.

The report includes target PSM counts, unique modified peptides among those PSMs, accepted-set intersections and Jaccard values, absolute precursor-error distributions, retention times in minutes, and paired differences in precursor error, retention time, score, matched peaks and q value. Unique peptide counts here are not counts at peptide-level 1% FDR. Reported spectrum q values are Sage estimates, not externally measured FDR.

Run the independent `semantic_compare.py` alongside searching. Search equality cannot prove preservation of metadata that Sage does not consume. Exact array and metadata comparisons and any separately declared tolerance must remain visible in the qualification evidence.

## Metadata defect discovered

The initial biological comparison found that mzML precursor intensity units were discarded on read and rewritten as detector counts. This changed percent-of-base-peak intensity into a different physical interpretation without changing the number. The reader now retains the source intensity parameter and the writer preserves its unit and f64 value. An absent source unit remains absent. If processing changes the scalar intensity, the writer emits the changed value with the retained unit. The source parameter is not duplicated.

A regression covers percent of base peak, counts per second, missing units, source precision and subsequent scalar modification. Search agreement alone would not have exposed this defect.

The current mzdata isolation-window model still stores target and bounds as f32. Exact roundtrip equivalence therefore remains limited for isolation metadata. Qualification reports retain the exact failure report alongside a separately bounded comparison. No tolerance is applied to the exact peak-array comparison.

## Executed result, September 25, 2026

The final three reference and three native searches passed every search gate. Each search returned 4,840 rank-one matches and 3,268 target PSMs at reported spectrum q <= 0.01, representing 2,235 unique modified peptide strings among accepted PSMs. Every rank-one scan had the same peptide, charge and target/decoy assignment. Accepted-target Jaccard and recovery were 1.0 for every paired comparison and every computational repeat.

For matched assignments, the maximum absolute differences in precursor ppm, retention time, hyperscore, matched peaks and q value were all zero. Accepted PSMs had median absolute precursor error 0.954941165 ppm and 95th percentile 6.0684175 ppm on both sides. Source, FASTA, configuration and pinned executable hashes remained unchanged.

Independent decoding matched all 8,098 spectrum identities, all decoded peak arrays, MS levels, polarity and retention times exactly. Exact metadata equivalence still fails for precursor isolation values. There are 7,327 differing isolation targets with maximum absolute deviation 0.000110089520 m/z and four differing upper offsets with maximum deviation 0.000061 m/z. A 0.0001 absolute tolerance still fails nine targets. A separately reported 0.0002 absolute tolerance passes the compared spectrum metadata. This declared tolerance does not erase the exact comparison failure or claim archival equivalence.

The source mzML is already a depositor-generated subset, and only one acquisition has been evaluated. The result establishes biological open-format interoperability and computational reproducibility for this recipe. Vendor RAW decoding and native peak picking need independent, attributable biological RAW/reference pairs before those paths can inherit this qualification.

Evidence:

- [Paired Sage results and immutable input identities](biological-hek-search-2026-09-25.json)
- [Exact spectrum comparison with retained isolation differences](biological-hek-semantic-exact-2026-09-25.json)
- [Comparison at the insufficient 0.0001 absolute tolerance](biological-hek-semantic-1e-4-2026-09-25.json)
- [Comparison at the declared 0.0002 absolute tolerance](biological-hek-semantic-bounded-2026-09-25.json)
- [Full isolation precision measurement](biological-hek-isolation-precision-2026-09-25.json)
- [Corpus checksum verification](biological-corpus-verification-2026-09-25.json)

The independent spectrum comparator requires `lxml`. Reproduce the exact and bounded reports with:

```bash
python3 scripts/semantic_compare.py \
  /tmp/biological-acceptance-new/converted/HEK_SILAC-K6R6.mzML \
  /path/to/biological-corpus/HEK_SILAC-K6R6.mzML

python3 scripts/semantic_compare.py \
  /tmp/biological-acceptance-new/converted/HEK_SILAC-K6R6.mzML \
  /path/to/biological-corpus/HEK_SILAC-K6R6.mzML \
  --absolute-tolerance 0.0002
```

The exact comparator returns a nonzero exit status for the documented isolation differences. The biological search runner does not replace this independent metadata check.
