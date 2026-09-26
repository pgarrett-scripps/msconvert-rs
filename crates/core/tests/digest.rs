#[test]
fn bundle_hashing_fits_a_small_worker_stack() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    std::fs::create_dir_all(root.join("AcqData/nested")).unwrap();
    std::fs::write(root.join("AcqData/nested/data.bin"), b"source data").unwrap();
    let digest = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || msconvert_rs_core::convert::input_digest(&root).unwrap())
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(
        digest,
        msconvert_rs_core::convert::input_digest(dir.path()).unwrap()
    );
    std::fs::write(dir.path().join("AcqData/nested/data.bin"), b"changed data").unwrap();
    assert_ne!(
        digest,
        msconvert_rs_core::convert::input_digest(dir.path()).unwrap()
    );
}
