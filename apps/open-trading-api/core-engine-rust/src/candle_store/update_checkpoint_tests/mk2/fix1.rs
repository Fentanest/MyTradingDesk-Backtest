use super::*;

struct Cleanup(String);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test(start_paused = true)]
async fn mk2_fix1_coordinate_publications_do_not_rewrite_full_snapshot() {
    let root = temp_data_root("mk2-fix1-incremental");
    let _cleanup = Cleanup(root.clone());
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 3);
    let initial = std::fs::read(update_progress_path(&root)).unwrap();
    let mut exec = ParallelFixture::new(&root, 2);
    exec.hold_first = true;
    assert!(tokio::time::timeout(
        StdDuration::from_millis(200),
        parallel_update::run(
            &root,
            &mut p,
            &tasks,
            &exec,
            &fixture_timing(),
            Instant::now()
        )
    )
    .await
    .is_err());
    assert_eq!(
        std::fs::read(update_progress_path(&root)).unwrap(),
        initial,
        "per-coordinate progress must not rewrite the full snapshot"
    );
    let mut disk = current_update_progress(&root);
    assert_eq!((disk.done, disk.settled_count), (0, 2));
    // Fold records into the snapshot, then load with the same old files present.
    save_update_progress(&root, &disk).unwrap();
    disk = current_update_progress(&root);
    assert_eq!((disk.done, disk.settled_count), (0, 2));
    exec.hold_first = false;
    parallel_update::run(
        &root,
        &mut disk,
        &tasks,
        &exec,
        &fixture_timing(),
        Instant::now(),
    )
    .await
    .unwrap();
    assert_eq!((disk.done, disk.settled_count), (3, 3));
    assert_eq!(exec.calls.lock().unwrap().len(), 4); // only interrupted A repeated
}

#[tokio::test]
async fn mk2_fix1_fifo_waiters_prevent_campaign_reacquisition_and_cancel_cleanly() {
    let root = temp_data_root("mk2-fix1-fifo");
    let _cleanup = Cleanup(root.clone());
    let (state, _, _, server) = provider(&root, 1).await;
    let mut campaign: Vec<_> = (0..4)
        .map(|_| collection_gate::try_enter(&root, "D", 4, 4).unwrap())
        .collect();
    let mut first = Box::pin(collection_gate::enter(
        &state,
        "D",
        Some(Instant::now() + StdDuration::from_secs(2)),
    ));
    let mut second = Box::pin(collection_gate::enter(
        &state,
        "1m",
        Some(Instant::now() + StdDuration::from_secs(2)),
    ));
    assert!(
        tokio::time::timeout(StdDuration::from_millis(20), &mut first)
            .await
            .is_err()
    );
    assert!(
        tokio::time::timeout(StdDuration::from_millis(20), &mut second)
            .await
            .is_err()
    );
    campaign.pop();
    assert!(
        collection_gate::try_enter(&root, "D", 1, 4).is_none(),
        "campaign must yield to the queued ingestion consumer"
    );
    let one = tokio::time::timeout(StdDuration::from_millis(100), first)
        .await
        .unwrap()
        .unwrap();
    assert!(
        tokio::time::timeout(StdDuration::from_millis(10), &mut second)
            .await
            .is_err()
    );
    drop(one);
    let two = tokio::time::timeout(StdDuration::from_millis(100), second)
        .await
        .unwrap()
        .unwrap();
    drop(two);
    drop(campaign);
    let held: Vec<_> = (0..4)
        .map(|_| collection_gate::try_enter(&root, "D", 4, 4).unwrap())
        .collect();
    assert!(collection_gate::enter(
        &state,
        "D",
        Some(Instant::now() + StdDuration::from_millis(10))
    )
    .await
    .is_none());
    drop(held);
    assert!(collection_gate::try_enter(&root, "D", 1, 4).is_some());
    server.abort();
}

#[tokio::test]
async fn mk2_fix1_capabilities_singleflight_ttl_and_health_recovery() {
    let requests = Arc::new(AtomicUsize::new(0));
    let health = Arc::new(AtomicUsize::new(0));
    let seen = requests.clone();
    let keys = health.clone();
    let app = axum::Router::new().route("/v2/capabilities", axum::routing::get(move || {
        let seen = seen.clone(); let keys = keys.clone(); async move {
            seen.fetch_add(1, Ordering::SeqCst);
            let n = keys.load(Ordering::SeqCst);
            axum::Json(serde_json::json!({"key_pool":"v1","trs":{"t8451":{"healthy_keys":n,"unique_keys":2},"t8452":{"healthy_keys":n,"unique_keys":2}}}))
        }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let ls = crate::ls_rest::LsAuth::test_fixture_at(&format!("http://{address}"));
    let (a, b) = tokio::join!(
        ls.healthy_collection_keys("t8451"),
        ls.healthy_collection_keys("t8452")
    );
    assert_eq!((a, b), (0, 0));
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    health.store(2, Ordering::SeqCst);
    assert_eq!(ls.healthy_collection_keys("t8451").await, 0);
    tokio::time::sleep(StdDuration::from_millis(1050)).await;
    assert_eq!(ls.healthy_collection_keys("t8451").await, 2);
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    server.abort();
}

#[derive(Clone)]
struct Exhausted;
impl UpdateExecutor for Exhausted {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn fixture_keys(&self) -> usize {
        2
    }
    fn target_row_stored(&self, _: &str, _: &UpdateTask, _: &str) -> bool {
        true
    }
    fn execute<'a>(
        &'a mut self,
        _: &'a UpdateTask,
        provider: UpdateProvider,
        _: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = std::result::Result<UpdateProviderSuccess, UpdateAttemptError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            if provider == UpdateProvider::Kis {
                Err(fixture_error(
                    UpdateErrorKind::Transient,
                    "provider_transient",
                    "fixture LS exhaustion",
                ))
            } else {
                Ok(UpdateProviderSuccess::Complete {
                    rows: 1,
                    proof_ids: vec!["kis-proof".into()],
                })
            }
        })
    }
}
#[tokio::test]
async fn mk2_fix1_transient_breaker_and_window_keep_existing_alert_contract() {
    for breaker in [true, false] {
        let root = temp_data_root("mk2-fix1-alerts");
        let _cleanup = Cleanup(root.clone());
        let _owner = crate::series_ledger_store::test_owner(&root);
        write_master(
            &root,
            &[
                "000001", "000002", "000003", "000004", "000005", "000006", "000007", "000008",
            ],
        );
        let p = if breaker {
            run_update_with_executor(
                &root,
                vec!["krx".into()],
                vec!["W".into()],
                0,
                fixture_now(),
                fixture_timing(),
                &mut Exhausted,
            )
            .await
            .unwrap()
        } else {
            run_update_with_executor(
                &root,
                vec!["krx".into()],
                vec!["W".into()],
                0,
                fixture_now(),
                UpdateTiming {
                    window: Some(StdDuration::from_millis(30)),
                    ..fixture_timing()
                },
                &mut ParallelFixture::new(&root, 0),
            )
            .await
            .unwrap()
        };
        assert_eq!(
            p.stopped_because,
            if breaker {
                "provider_breaker"
            } else {
                "window_exceeded"
            }
        );
        if breaker {
            let alerts: Vec<_> = p
                .alerts
                .values()
                .filter(|a| a.error_class == "provider_transient")
                .collect();
            assert_eq!(alerts.len(), 2);
            assert_eq!(alerts[0].severity, "error");
            assert_eq!(alerts[0].count, 4); // Three KIS transient attempts plus terminal breaker alert.
            assert!(p.coordinates.contains_key(&alerts[0].coordinate));
        }
        let summary = p.summary_alert.as_ref().expect("stopped campaign summary");
        assert_eq!(summary.error_class, "unresolved_summary");
        assert_eq!(summary.count, p.unresolved_count as u64);
        assert_eq!(summary.key, format!("{}:unresolved_summary", p.campaign_id));
        assert_eq!(
            current_update_progress(&root).summary_alert.unwrap().count,
            summary.count
        );
    }
}

#[tokio::test]
#[ignore = "8 second CPU measurement; run alone with --ignored --nocapture"]
async fn mk2_fix1_zero_health_cpu_8612() {
    let root = temp_data_root("mk2-fix1-cpu");
    let _cleanup = Cleanup(root.clone());
    let _owner = crate::series_ledger_store::test_owner(&root);
    let (mut p, tasks) = setup(&root, 8612);
    let exec = ParallelFixture::new(&root, 0);
    fn cpu() -> f64 {
        let s = std::fs::read_to_string("/proc/self/stat").unwrap();
        let f: Vec<_> = s.rsplit(')').next().unwrap().split_whitespace().collect();
        (f[11].parse::<f64>().unwrap() + f[12].parse::<f64>().unwrap()) * 10.0
    }
    let before = cpu();
    let start = Instant::now();
    parallel_update::run(
        &root,
        &mut p,
        &tasks,
        &exec,
        &UpdateTiming {
            window: Some(StdDuration::from_secs(8)),
            ..fixture_timing()
        },
        start,
    )
    .await
    .unwrap();
    let wall = start.elapsed().as_millis() as f64;
    let used = cpu() - before;
    println!(
        "FIX1 zero_health coords=8612 wall_ms={wall} cpu_ms={used} cores={:.4} sends={}",
        used / wall,
        exec.calls.lock().unwrap().len()
    );
    assert!(exec.calls.lock().unwrap().is_empty());
    assert!(
        used / wall < 0.08,
        "idle campaign should consume nearly zero CPU"
    );
}
