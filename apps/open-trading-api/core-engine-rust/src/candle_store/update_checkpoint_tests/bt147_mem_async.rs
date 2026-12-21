//! BT #147: worker blocking work runs off the Tokio runtime while task-local
//! provenance and collection-intent context survives the blocking hop.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone)]
struct ParallelExecutor {
    root: String,
    hook: Arc<MergeBlockingHook>,
    peers_during_block: Arc<AtomicUsize>,
}

impl UpdateExecutor for ParallelExecutor {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn fixture_keys(&self) -> usize {
        4
    }
    fn target_row_stored(&self, _: &str, _: &UpdateTask, _: &str) -> bool {
        true
    }
    fn execute<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        _provider: UpdateProvider,
        _target_date: &'a str,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = std::result::Result<
                        UpdateProviderSuccess,
                        UpdateAttemptError,
                    >,
                > + Send
                + 'a,
        >,
    > {
        let root = self.root.clone();
        let hook = self.hook.clone();
        let peers_during_block = self.peers_during_block.clone();
        let venue = task.venue.clone();
        let period = task.period.clone();
        let code = task.code.clone();
        Box::pin(async move {
            if code != "000001" {
                loop {
                    let entered = hook.state.lock().unwrap().entered;
                    if entered {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                }
            }
            let ts = NaiveDate::parse_from_str("2026-09-04", "%Y-%m-%d")
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp();
            let candle = Candle::new(ts, 100., 101., 99., 100., 10.);
            merge_write(&root, &venue, &period, &code, &[candle])
                .await
                .map_err(|error| classify_attempt_error(UpdateProvider::Kis, error))?;
            if code != "000001" {
                let mut state = hook.state.lock().unwrap();
                if state.active && !state.finished {
                    state.peers_done += 1;
                    peers_during_block.fetch_add(1, Ordering::SeqCst);
                }
            }
            Ok(UpdateProviderSuccess::Complete {
                rows: 1,
                proof_ids: vec![],
            })
        })
    }
}

#[tokio::test(flavor = "current_thread")]
async fn bt147_four_parallel_workers_keep_running_while_one_blocks_in_offloaded_merge() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt147-mem-async-parallel");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    write_master(&root, &["000001", "000002", "000003", "000004"]);
    crate::collection_targets::test_admit(
        &root,
        &["000001", "000002", "000003", "000004"],
        &[],
    );
    use_real_writer_ledger(&root);
    std::fs::create_dir_all(Path::new(&root).join("candle-store/krx/D")).unwrap();
    let tasks = vec![
        task("krx:000001:D"),
        task("krx:000002:D"),
        task("krx:000003:D"),
        task("krx:000004:D"),
    ];
    let mut progress = UpdateProgress {
        campaign_id: "bt147-mem-async-parallel".into(),
        target_date: "2026-09-04".into(),
        periods: vec!["D".into()],
        ..Default::default()
    };
    parallel_update::migrate(&mut progress, &tasks, 0);
    let (hook, _hook_guard) = install_merge_blocking_hook(&root, "000001");
    let peers_during_block = Arc::new(AtomicUsize::new(0));
    let executor = ParallelExecutor {
        root: root.clone(),
        hook: hook.clone(),
        peers_during_block: peers_during_block.clone(),
    };
    parallel_update::run(
        &root,
        &mut progress,
        &tasks,
        &executor,
        &fixture_timing(),
        std::time::Instant::now(),
    )
    .await
    .unwrap();
    let state = hook.state.lock().unwrap();
    assert!(
        state.entered && state.finished,
        "the blocking merge path must have been entered and released"
    );
    assert_eq!(
        state.peers_done_at_release, 3,
        "all three peer workers must finish while worker 1 still blocks its OS thread"
    );
    assert_eq!(peers_during_block.load(Ordering::SeqCst), 3);
    assert_eq!(progress.done, 4);
}

#[tokio::test]
async fn bt147_kis_merge_propagation_preserves_provenance_and_collection_intent() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt147-mem-async-context");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    let ts = NaiveDate::parse_from_str("2026-09-04", "%Y-%m-%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let rows = vec![Candle::new(ts, 100., 101., 99., 100., 10.)];
    let raw = serde_json::to_string(&rows).unwrap();
    let proof = crate::candle_ingestion::ProviderProof {
        provider: "kis".into(),
        endpoint_tr: "FHKST03010100".into(),
        request_hash: crate::candle_csv::sha(b"bt147-mem-async-context-fixture"),
        response_hash: crate::candle_csv::sha(raw.as_bytes()),
        raw_response: raw,
        response_at: fixture_now().to_rfc3339(),
        http_status: 200,
        ..Default::default()
    };
    let intent = "bt147-mem-async-kis-context".to_string();
    let result = crate::candle_provenance::scope(async {
        crate::candle_provenance::capture(proof);
        with_collection_scope(
            intent.clone(),
            merge_write_kis(&root, "krx", "D", "000001", &rows),
        )
        .await
    })
    .await;
    assert_eq!(result.unwrap(), 1);
    let path = csv_path(&root, "krx", "D", "000001");
    let stored = crate::candle_csv::read(&path).unwrap();
    assert_eq!(stored.len(), 1);
    assert!(
        !stored[0].proof_id.is_empty(),
        "row provenance must be captured through the blocking merge"
    );
    let coordinate = crate::candle_wal::coordinate(&root, &path).unwrap();
    crate::candle_provenance::verify(&root, &coordinate, &stored).unwrap();
    assert!(
        crate::candle_wal::collection_committed(&root, &path, &intent).unwrap(),
        "the WAL commit transaction must carry the requested collection intent"
    );
}
