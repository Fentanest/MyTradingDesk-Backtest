use super::*;

struct Cleanup(String);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test(start_paused = true)]
async fn mk2_fix1_coordinate_publications_do_not_rewrite_full_snapshot() {
    let root_dir = temp_data_root("mk2-fix1-incremental");
    let root = root_dir.as_str().to_owned();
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
    let root_dir = temp_data_root("mk2-fix1-fifo");
    let root = root_dir.as_str().to_owned();
    let _cleanup = Cleanup(root.clone());
    let (state, _, _, server, _, _) = provider(&root, 1).await;
    let mut campaign: Vec<_> = (0..4)
        .map(|_| collection_gate::try_enter(&root, "D", 4, 4).unwrap())
        .collect();
    let mut first = Box::pin(collection_gate::enter(&state, "D", None));
    let mut second = Box::pin(collection_gate::enter(&state, "1m", None));
    // A poll reaches the actual capacity wait and registers its FIFO ticket.
    assert!(futures::poll!(&mut first).is_pending());
    assert!(futures::poll!(&mut second).is_pending());
    campaign.pop();
    assert!(
        collection_gate::try_enter(&root, "D", 1, 4).is_none(),
        "campaign must yield to the queued ingestion consumer"
    );
    let one = first.await.unwrap();
    assert!(futures::poll!(&mut second).is_pending());
    drop(one);
    let two = second.await.unwrap();
    drop(two);
    drop(campaign);
    let held: Vec<_> = (0..4)
        .map(|_| collection_gate::try_enter(&root, "D", 4, 4).unwrap())
        .collect();
    let mut cancelled = Box::pin(collection_gate::enter(&state, "D", None));
    assert!(futures::poll!(&mut cancelled).is_pending());
    drop(cancelled); // cancellation removes an already queued ticket
    assert!(collection_gate::enter(
        &state,
        "D",
        Some(Instant::now() - StdDuration::from_millis(1))
    )
    .await
    .is_none());
    drop(held);
    assert!(collection_gate::try_enter(&root, "D", 1, 4).is_some());
    server.abort();
}

/// Await loopback HTTP while the paused clock stays put. A running
/// `spawn_blocking` task inhibits Tokio's auto-advance (documented test-util
/// behavior), so neither the 1s health cache nor the 2s request timeout sees
/// virtual time pass during real socket I/O.
async fn frozen_io<F: std::future::Future>(io: F) -> F::Output {
    let (release, held) = std::sync::mpsc::channel::<()>();
    let hold = tokio::task::spawn_blocking(move || {
        let _ = held.recv();
    });
    let out = io.await;
    drop(release);
    hold.await.unwrap();
    out
}

#[tokio::test(start_paused = true)]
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
    let (a, b) = frozen_io(async {
        tokio::join!(
            ls.healthy_collection_keys("t8451"),
            ls.healthy_collection_keys("t8452")
        )
    })
    .await;
    assert_eq!((a, b), (0, 0));
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    health.store(2, Ordering::SeqCst);
    // The TTL boundary is placed on the paused clock, not on how long the
    // test thread happened to be preempted.
    tokio::time::advance(StdDuration::from_millis(999)).await;
    assert_eq!(frozen_io(ls.healthy_collection_keys("t8451")).await, 0);
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    tokio::time::advance(StdDuration::from_millis(1)).await;
    assert_eq!(frozen_io(ls.healthy_collection_keys("t8451")).await, 2);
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
#[tokio::test(start_paused = true)]
async fn mk2_fix1_transient_breaker_and_window_keep_existing_alert_contract() {
    for breaker in [true, false] {
        let root_dir = temp_data_root("mk2-fix1-alerts");
        let root = root_dir.as_str().to_owned();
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
                .filter(|a| {
                    a.error_class == "provider_transient"
                        && p.coordinates
                            .get(&a.coordinate)
                            .is_some_and(|state| {
                                state.execution_state == UpdateExecutionState::Settled
                            })
                })
                .collect();
            // The breaker needs three consecutive exhausted coordinates; a
            // concurrent peer may settle a fourth before the stop is observed,
            // and a drained retry-wait peer may keep its partial warning alert.
            assert!(alerts.len() >= 3, "transient alerts lost: {alerts:?}");
            for alert in &alerts {
                assert_eq!(alert.severity, "error");
                assert_eq!(alert.count, 4); // Three retry attempts plus the final transient alert.
                assert!(p.coordinates.contains_key(&alert.coordinate));
            }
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
    let root_dir = temp_data_root("mk2-fix1-cpu");
    let root = root_dir.as_str().to_owned();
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
