#[test]
fn processing_adapter_rejects_native_frame_extent_before_processing() {
    let temp = tempfile::tempdir().unwrap();
    let db = rusqlite::Connection::open(temp.path().join("analysis.tdf")).unwrap();
    db.execute_batch("CREATE TABLE GlobalMetadata(Key TEXT, Value TEXT);
        INSERT INTO GlobalMetadata VALUES('TimsCompressionType','2');
        CREATE TABLE Frames(Id INTEGER, Time REAL, MsMsType INTEGER, NumScans INTEGER, NumPeaks INTEGER, TimsId INTEGER);
        INSERT INTO Frames VALUES(1,1.0,0,1,0,100);").unwrap();
    drop(db);
    std::fs::write(temp.path().join("analysis.tdf_bin"), [0u8; 8]).unwrap();
    let error =
        timsrust::tdf::TdfFrameReader::without_metadata(temp.path().to_str().unwrap(), 2, 1)
            .unwrap_err();
    assert!(
        matches!(error, timsrust::tdf::FrameReaderError::Native(_)),
        "{error:?}"
    );
    // The rejection must come from the frame extent check, not from failing
    // to open the acquisition directory.
    assert!(
        !format!("{error:?}").contains("expected a local .d directory"),
        "{error:?}"
    );
}
