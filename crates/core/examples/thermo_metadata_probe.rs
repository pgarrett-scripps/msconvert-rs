fn main() -> anyhow::Result<()> {
    for path in std::env::args().skip(1) {
        let raw = sage_plus_raw::RawFileReader::open_path_with(
            &path,
            sage_plus_raw::OpenOptions::with_records(),
        )?;
        println!(
            "FILE {path} VERSION {} RANGE {}..{}",
            raw.version,
            raw.run_header.sample_info.first_scan_number,
            raw.run_header.sample_info.last_scan_number
        );
        println!(
            "EVENT_BOUNDS {} {}",
            raw.run_header.scan_trailer_addr + 4,
            raw.run_header.scan_params_addr
        );
        for index in 0..raw.num_scans {
            let record = sage_plus_raw::scan_metadata(&raw, index).unwrap();
            println!("RECORD {record:#?}");
            println!("EVENT {:#?}", raw.scan_events[index as usize]);
            println!("PARAMS {:#?}", raw.scan_parameters(record.scan_number));
        }
    }
    Ok(())
}
