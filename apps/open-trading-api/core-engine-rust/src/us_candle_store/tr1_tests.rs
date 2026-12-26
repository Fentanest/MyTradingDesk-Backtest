use super::*;

#[tokio::test]
async fn tr1_all_us_writer_entries_reject_previous_security() {
    let temp = crate::us_ticker_identity::tests::TempRoot::new();
    let root = temp.0.path().to_path_buf();
    let _owner = crate::series_ledger_store::test_owner(&root);
    let root = root.to_str().unwrap();
    let fresh = [
        Candle::new(86400, 10., 11., 9., 10., 100.),
        Candle::new(1786060800, 20., 21., 19., 20., 100.),
    ];
    for period in ["D", "1m", "W", "M", "Y"] {
        merge_write(root, period, "GPRO", &fresh).await.unwrap();
        let stored = read_candles(root, period, "GPRO");
        assert_eq!(stored.len(), 1, "{period} stored previous security");
        assert_eq!(stored[0].close, 20.);
    }
    for replace in [false, true] {
        write_period(root, "GPRO", "W", &fresh, replace)
            .await
            .unwrap();
        assert_eq!(read_candles(root, "W", "GPRO").len(), 1);
    }
    merge_write_source(root, "D", "GPRO", &fresh, "kis", true)
        .await
        .unwrap();
    assert_eq!(read_candles(root, "D", "GPRO").len(), 1);
}
