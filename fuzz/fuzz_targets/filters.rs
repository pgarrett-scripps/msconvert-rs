#![no_main]
use libfuzzer_sys::fuzz_target;
use msconvert_rs_core::filters::Filter;

fuzz_target!(|data: &[u8]| {
    if data.len() > 65536 {
        return;
    }
    if let Ok(text) = std::str::from_utf8(data) {
        if let Ok(filter) = Filter::parse(text) {
            let _ = filter.validate();
        }
        if let Ok(filter) = serde_json::from_str::<Filter>(text) {
            let _ = filter.validate();
        }
    }
});
