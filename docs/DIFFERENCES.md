# Differences from the oracle

Append-only. One entry per measured difference that cannot reach tier A, with its cause.

- **CLI filemasks and output names (S0-cli):** on non-Windows the clone follows pwiz's POSIX code path (case-sensitive glob with `[...]`, `/` separators, `:` not a drive), so `--outfile a:b*c?.mzXML` gives `a_b_c_.mzML` where the Windows oracle gives `b_c_.mzML`; asserted in `crates/cli-msconvert/tests/oracle_contract.rs` (`output_names_match_oracle`).
