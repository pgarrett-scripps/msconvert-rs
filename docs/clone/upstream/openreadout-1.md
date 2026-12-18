# BAF: `parse_strings` stops at the first empty string and drops the acquisition software

**Status: fixed in sage-plus-baf fix/baf-string-table c2f13f2 (unreleased, 2026-12-17). Apex software name "Apex Control", its version, the method and the sample are all read.**

**Crate:** openreadout-bruker-tims 0.5.0 (also 0.4.0), module `baf`

**Fixture:** pwiz test corpus `pwiz/data/vendor_readers/Bruker/Reader_Bruker_Test.data.tar.bz2`, member `CsI_Pos_0_G1_000003.d`
(apex-Qe FT-ICR, BAF), header string table of `analysis.baf`.

**Expected:** every slot of the string table, with an empty string where a slot's offset is 0. Bruker's
BAF2SQL reports the acquisition software "Apex Control", its version, the method and the sample name from
this table.

**Actual:** `[<source path>, "apex-Qe"]`. The operator slot of this file is empty (offset 0), and the loop
stops there, so every later string is lost.

**Code:** `crates/openreadout-bruker-tims/src/baf/records.rs`, `parse_strings` (line 212 at v0.5.0):

```rust
let off = le_u32(rec, p).unwrap_or(0) as usize;
if off == 0 || off >= rec.len() {
    break;
}
```

**Suggested fix:** treat `off == 0` as an empty string and keep going; end the table only at the header size
or at an offset outside the sub-record:

```rust
if off >= rec.len() {
    break;
}
out.push(if off == 0 { String::new() } else { cstr(rec, off, rec.len()) });
```

Consumers that index the table by slot (software name, version, operator) then keep their positions.
