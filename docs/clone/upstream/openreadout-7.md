# Agilent: DAD signal descriptor device id does not match Devices.xml

**Crate:** openreadout-agilent-ms 0.5.0 (also 0.4.0)

**Fixture:** `TOFsulfasMS4GHzDualMode+DADSpectra+UVSignal272-NoProfile.d` (pwiz test corpus,
`Reader_Agilent_Test.data`), `AcqData/DAD1.cd`.

**Expected:** the DAD trace is attributed to the DAD device, which `Devices.xml` lists as `DeviceID` 3.

**Actual:** `signal_directory` reads device id 4 from `DAD1.cd`, no device in `Devices.xml` has id 4, so the
signal gets no device name.

**Code:** `crates/openreadout-agilent-ms/src/layout.rs`, `signal_directory` (line 1222 at v0.5.0, the
`le_i32(b, at + 4)` read), and `crates/openreadout-agilent-ms/src/dataset.rs` around line 409 (lookup by
`d.id == device_id`).

**Suggested fix:** unclear from one file: the field may be an ordinal or a device type rather than the
`DeviceID`. Matching by the `.cd` file stem against the device's name or type (DAD1 → DAD) would attribute
it correctly here.
