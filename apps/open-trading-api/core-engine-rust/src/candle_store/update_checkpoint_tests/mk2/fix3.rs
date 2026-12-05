use super::*;

struct Cleanup(String);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn mk2_fix3_checkpoint_locks_isolate_roots_but_serialize_the_same_store() {
    let root_dir = temp_data_root("mk2-fix3-locks");
    let root = root_dir.as_str().to_owned();
    let _cleanup = Cleanup(root.clone());
    std::fs::create_dir_all(&root).unwrap();
    let a = parallel_update::checkpoint_lock(&root);
    let alias = parallel_update::checkpoint_lock(&format!("{root}/."));
    let other = temp_data_root("mk2-fix3-other");
    let b = parallel_update::checkpoint_lock(other.as_str());
    let _held = a.lock().unwrap();
    assert!(Arc::ptr_eq(&a, &alias));
    assert!(alias.try_lock().is_err());
    assert!(b.try_lock().is_ok());
}

// Run alone to compare real/virtual cancellation clocks under a forced stall.
// The baseline experiment used a different root with the old global lock. Now
// explicitly share this store to replay that contention without reintroducing
// cross-test coupling (the root-isolation test above checks the new boundary).
#[test]
#[ignore = "deterministic checkpoint contention experiment; run alone with --ignored --nocapture"]
fn mk2_fix3_checkpoint_contention_is_wall_clock_coupling_not_lost_state() {
    for (label, count, busy, deadline_ms) in [
        ("prefix", 2, false, 150),
        ("busy", 2, true, 150),
        ("snapshot", 3, false, 200),
    ] {
        for paused in [false, true] {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .start_paused(paused)
                .build()
                .unwrap()
                .block_on(async {
                    let root_dir = temp_data_root(&format!("mk2-fix3-{label}-{paused}"));
                    let root = root_dir.as_str().to_owned();
                    let _cleanup = Cleanup(root.clone());
                    let _owner = crate::series_ledger_store::test_owner(&root);
                    let (mut progress, tasks) = setup(&root, count);
                    let initial = std::fs::read(update_progress_path(&root)).unwrap();
                    let mut exec = ParallelFixture::new(&root, if busy { 1 } else { 2 });
                    exec.hold_first = !busy;
                    let coordinate = collection_gate::coordinate_lock(&root, "krx", "D", "000001");
                    let held = if busy {
                        Some(coordinate.lock().await)
                    } else {
                        None
                    };
                    let ready = Arc::new(std::sync::Barrier::new(2));
                    let acquired = ready.clone();
                    let checkpoint = parallel_update::checkpoint_lock(&root);
                    let holder = std::thread::spawn(move || {
                        let _guard = checkpoint.lock().unwrap();
                        acquired.wait();
                        std::thread::sleep(StdDuration::from_millis(300));
                    });
                    assert!(
                        tokio::time::timeout(StdDuration::from_millis(deadline_ms), async {
                            ready.wait(); // contention starts after the timeout clock
                            parallel_update::run(
                                &root,
                                &mut progress,
                                &tasks,
                                &exec,
                                &fixture_timing(),
                                Instant::now(),
                            )
                            .await
                        })
                        .await
                        .is_err()
                    );
                    holder.join().unwrap();
                    let mut disk = current_update_progress(&root);
                    println!(
                        "{label} paused={paused} done={} settled={} expected={}",
                        disk.done,
                        disk.settled_count,
                        count - 1
                    );
                    assert_eq!(disk.done, 0);
                    assert_eq!(disk.settled_count, if paused { count - 1 } else { 0 });
                    assert_eq!(std::fs::read(update_progress_path(&root)).unwrap(), initial);
                    // The wall-clock cancellation left durable inflight state,
                    // not missing/cross-root state. Resume completes every task.
                    drop(held);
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
                    assert_eq!((disk.done, disk.settled_count), (count, count));
                    assert!(disk
                        .coordinates
                        .values()
                        .all(|s| s.proof_ids == vec![s.symbol.clone()]));
                });
        }
    }
}
