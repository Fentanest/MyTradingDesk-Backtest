use super::*;

fn io() -> BTreeMap<String, u64> {
    std::fs::read_to_string("/proc/self/io")
        .unwrap()
        .lines()
        .map(|line| {
            let (k, v) = line.split_once(':').unwrap();
            (k.into(), v.trim().parse().unwrap())
        })
        .collect()
}
#[tokio::test]
#[ignore = "8612-coordinate durable IO measurement; run alone"]
async fn mk2_fix1_campaign_write_measurement() {
    let root_dir = crate::test_temp::TestTempDir::new("mk2-fix1-io");
    let root = root_dir.to_path_buf();
    let root = root.to_str().unwrap();
    let mut tasks = Vec::new();
    'outer: for venue in ["krx", "nxt"] {
        for period in ["D", "W", "M", "Y", "1m"] {
            for i in 0..900 {
                if tasks.len() == 8612 {
                    break 'outer;
                }
                tasks.push(UpdateTask {
                    venue: venue.into(),
                    code: format!("{i:06}"),
                    period: period.into(),
                    key: format!("{venue}:{i:06}:{period}"),
                    catch_up: None,
                });
            }
        }
    }
    let tasks = Arc::new(tasks);
    let mut p = UpdateProgress {
        campaign_id: "kr-equity-2026-09-27-1790502904855".into(),
        target_date: "2026-09-25".into(),
        total: tasks.len(),
        started_at: Utc::now().to_rfc3339(),
        ..Default::default()
    };
    p.frozen_work_ref = crate::candle_due::freeze_work(root, &*tasks).unwrap();
    migrate(&mut p, &tasks, 0);
    save_update_progress(root, &p).unwrap();
    let queued_bytes = serde_json::to_vec(&p).unwrap().len();
    let shared = Arc::new(Mutex::new(p.clone()));
    let start = std::time::Instant::now();
    let before = io();
    for task in tasks.iter() {
        let id = coordinate_id(&p, task);
        let mut local = UpdateProgress {
            campaign_id: p.campaign_id.clone(),
            target_date: p.target_date.clone(),
            ..Default::default()
        };
        let mut state = p.coordinates[&id].clone();
        state.execution_state = UpdateExecutionState::LsInflight;
        state.commit_intent = Some(crate::candle_wal::tx_id());
        state.ls_attempts = 1;
        local.coordinates.insert(id.clone(), state);
        let worker = Worker {
            task: task.clone(),
            tasks: tasks.clone(),
            shared: shared.clone(),
            fallback: RefCell::new(Default::default()),
            scheduler_wait: std::time::Duration::ZERO,
        };
        WORKER
            .scope(worker, async {
                save_update_progress(root, &local).unwrap();
                let state = local.coordinates.get_mut(&id).unwrap();
                state.execution_state = UpdateExecutionState::Settled;
                state.coverage_state = UpdateCoverageState::CompleteLs;
                state.source = "ls".into();
                state.last_seen_at = Utc::now().to_rfc3339();
                state.resolved_at = Some(state.last_seen_at.clone());
                state.proof_ids = vec![hex::encode(Sha256::digest(task.key.as_bytes()))];
                save_update_progress(root, &local).unwrap();
            })
            .await;
    }
    let final_progress = shared.lock().unwrap().clone();
    save_update_progress(root, &final_progress).unwrap();
    let after = io();
    let written = after["wchar"] - before["wchar"];
    let kernel_written = after["write_bytes"] - before["write_bytes"];
    let writes = after["syscw"] - before["syscw"];
    let reads = after["syscr"] - before["syscr"];
    let settled_bytes = serde_json::to_vec(&final_progress).unwrap().len();
    println!("FIX1 IO coords={} queued_bytes={queued_bytes} settled_bytes={settled_bytes} measured_written_bytes={written} kernel_written_bytes={kernel_written} write_syscalls={writes} read_syscalls={reads} bytes_per_coord={} writes_per_coord={:.4} reads_per_coord={:.4} elapsed_ms={} old_two_full_writes_estimate_bytes={}",tasks.len(),written/tasks.len() as u64,writes as f64/tasks.len() as f64,reads as f64/tasks.len() as f64,start.elapsed().as_millis(),(queued_bytes+settled_bytes)*tasks.len());
    assert!(written < 2_000_000_000);
    assert!(writes < 2 * tasks.len() as u64 + 150);
    assert!(reads < 10); // /proc measurement only, no checkpoint read per coordinate
    let disk = load(root).unwrap();
    assert_eq!((disk.done, disk.settled_count), (8612, 8612));
    assert_eq!(disk.coordinates.len(), 8612);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn d573_execution_cap_doubled_and_worker_guard_still_returns_cap_reached() {
    assert_eq!(kis_pages::EXECUTION_CAP, 131_072);
    let root_dir = crate::test_temp::TestTempDir::new("d573-cap-guard");
    let root = root_dir.to_path_buf();
    let root = root.to_str().unwrap();
    let tasks = Arc::new(vec![UpdateTask {
        venue: "krx".into(),
        code: "005930".into(),
        period: "D".into(),
        key: "krx:005930:D".into(),
        catch_up: None,
    }]);
    let mut p = UpdateProgress {
        campaign_id: "d573-cap-guard".into(),
        target_date: "2026-12-22".into(),
        ..Default::default()
    };
    migrate(&mut p, &tasks, 0);
    let id = coordinate_id(&p, &tasks[0]);
    let stale = p.clone();
    p.coordinates.insert(
        "peer".into(),
        UpdateCoordinateState {
            kis_physical_calls: kis_pages::EXECUTION_CAP as u32,
            ..Default::default()
        },
    );
    let shared = Arc::new(Mutex::new(p));
    let worker = Worker {
        task: tasks[0].clone(),
        tasks: tasks.clone(),
        shared: shared.clone(),
        fallback: RefCell::new(Default::default()),
        scheduler_wait: std::time::Duration::ZERO,
    };
    WORKER
        .scope(worker, async {
            let mut local = stale;
            local.coordinates.get_mut(&id).unwrap().kis_physical_calls = 1;
            assert!(save_worker(root, &local)
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("cap_reached"));
            assert_eq!(
                shared.lock().unwrap().coordinates[&id].kis_physical_calls,
                0
            );
        })
        .await;
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn kh1_worker_reservations_share_execution_cap() {
    let root_dir = crate::test_temp::TestTempDir::new("kh1-budget");
    let root = root_dir.to_path_buf();
    let root = root.to_str().unwrap();
    let tasks = Arc::new(vec![UpdateTask {
        venue: "krx".into(),
        code: "005930".into(),
        period: "D".into(),
        key: "krx:005930:D".into(),
        catch_up: None,
    }]);
    let mut p = UpdateProgress {
        campaign_id: "kh1-budget".into(),
        target_date: "2026-09-30".into(),
        ..Default::default()
    };
    migrate(&mut p, &tasks, 0);
    let id = coordinate_id(&p, &tasks[0]);
    // Other finished coordinates used the run budget; this worker's local
    // snapshot predates those publications.
    let stale = p.clone();
    p.coordinates.insert(
        "peer".into(),
        UpdateCoordinateState {
            kis_physical_calls: kis_pages::EXECUTION_CAP as u32,
            ..Default::default()
        },
    );
    let shared = Arc::new(Mutex::new(p));
    let worker = Worker {
        task: tasks[0].clone(),
        tasks: tasks.clone(),
        shared: shared.clone(),
        fallback: RefCell::new(Default::default()),
        scheduler_wait: std::time::Duration::ZERO,
    };
    WORKER
        .scope(worker, async {
            let mut local = stale;
            local.coordinates.get_mut(&id).unwrap().kis_physical_calls = 1;
            assert!(save_worker(root, &local)
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("cap_reached"));
            assert_eq!(
                shared.lock().unwrap().coordinates[&id].kis_physical_calls,
                0
            );
        })
        .await;
}
