//! BT #148: the scheduled boot catch-up belongs to its fire date, while the
//! existing BT-DEGATE contract still stores a forming provider daily row.
use super::super::kis_pages;
use super::*;

struct KisAt<'a> {
    state: &'a Arc<EngineState>,
    now: DateTime<Utc>,
}

impl UpdateExecutor for KisAt<'_> {
    fn execute<'a>(
        &'a mut self,
        _task: &'a UpdateTask,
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
        Box::pin(async {
            Err(UpdateAttemptError {
                kind: UpdateErrorKind::Deterministic,
                error_class: "provider_response_invalid".into(),
                message: "fixture uses execute_kis".into(),
                retry_after_secs: None,
                proof_ids: vec![],
                basis_change: None,
            })
        })
    }

    fn execute_kis<'a>(
        &'a mut self,
        task: &'a UpdateTask,
        target: &'a str,
        progress: &'a mut UpdateProgress,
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
        Box::pin(async move {
            kis_pages::collect(self.state, task, target, self.now, progress, true)
                .await
                .map_err(|error| classify_attempt_error(UpdateProvider::Kis, error))
        })
    }
}

#[derive(Clone)]
struct ForkFixture {
    keys: usize,
    calls: Arc<Mutex<Vec<String>>>,
}

impl ForkFixture {
    fn new(keys: usize) -> Self {
        Self {
            keys,
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl UpdateExecutor for ForkFixture {
    fn fork(&self) -> Option<Self> {
        Some(self.clone())
    }
    fn fixture_keys(&self) -> usize {
        self.keys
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
        Box::pin(async move {
            self.calls.lock().unwrap().push(task.key.clone());
            Ok(UpdateProviderSuccess::Complete {
                rows: 1,
                proof_ids: vec![task.code.clone()],
            })
        })
    }
}

fn utc(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .unwrap()
        .with_timezone(&Utc)
}

fn forming_progress() -> UpdateProgress {
    UpdateProgress {
        running: true,
        campaign_id: "bt148-forming".into(),
        target_date: "2026-12-15".into(),
        venues: vec!["krx".into()],
        periods: vec!["D".into()],
        total: 1,
        daily_targets: BTreeMap::from([(
            "krx".into(),
            DailyTarget {
                date: "2026-12-15".into(),
                basis: "test".into(),
                today: "forming".into(),
            },
        )]),
        ..Default::default()
    }
}

fn stored_days(root: &str) -> Vec<String> {
    read_candles(root, "krx", "D", "000001")
        .iter()
        .map(|c| {
            DateTime::from_timestamp(c.ts, 0)
                .unwrap()
                .date_naive()
                .to_string()
        })
        .collect()
}

async fn prepare(root: &str, dates: Vec<String>) -> (KisGateway, Arc<EngineState>) {
    let gateway = kis_gateway(dates).await;
    let state = fixture_engine_with_gateway(root, None, &gateway.url);
    (gateway, state)
}

/// 4dde0125 behavior pinned: BT-DEGATE stores the provider's forming daily row
/// in canonical storage and settles the coordinate normally.
#[tokio::test]
async fn forming_day_kis_row_is_stored_and_coordinate_is_complete() {
    let root_dir = temp_data_root("bt148-forming-stored");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    use_real_writer_ledger(&root);
    crate::provider_bad_rows::tests::initialize(&root);
    let (gateway, state) = prepare(
        &root,
        vec!["20261214".into(), "20261215".into()],
    )
    .await;
    let task = task("krx:000001:D");
    let mut progress = forming_progress();
    let mut executor = KisAt {
        state: &state,
        now: utc("2026-12-15T06:08:00Z"), // 15:08 KST, boundary Forming
    };
    let disposition = run_one_update_task(
        &root,
        &mut progress,
        &task,
        &mut executor,
        &fixture_timing(),
        std::time::Instant::now(),
    )
    .await
    .unwrap();
    assert!(matches!(disposition, TaskDisposition::Settled));
    let id = coordinate_id(&progress, &task);
    let coordinate = &progress.coordinates[&id];
    assert_eq!(coordinate.coverage_state, UpdateCoverageState::CompleteKis);
    assert!(coordinate.coverage_state.is_complete());
    assert_ne!(coordinate.last_error_class, "settlement_pending");
    assert_eq!(progress.coverage_counts.get("complete_kis").copied(), Some(1));
    assert_eq!(stored_days(&root), vec!["2026-12-14", "2026-12-15"]);
    gateway.server.abort();
}

#[tokio::test]
async fn boot_catchup_krx_then_nxt_merge_one_campaign_with_fire_target() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt148-boot-merge");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    write_nxt_roster(&root, "20261215", &["000001"]);
    let mut executor = ForkFixture::new(4);
    let mut admitted = false;
    let fire = Some(NaiveDate::from_ymd_opt(2026, 12, 14).unwrap());
    let first = run_update_admitted(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        utc("2026-12-14T19:20:01Z"),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        fire,
    )
    .await
    .unwrap();
    assert_eq!(first.target_date, "2026-12-14");
    assert_eq!(first.venues, vec!["krx"]);
    let first_id = first.campaign_id.clone();
    let second = run_update_admitted(
        &root,
        vec!["nxt".into()],
        vec!["D".into()],
        0,
        utc("2026-12-14T19:40:01Z"),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        fire,
    )
    .await
    .unwrap();
    assert_eq!(second.campaign_id, first_id, "NXT joins the KRX campaign");
    assert_eq!(second.target_date, "2026-12-14");
    assert_eq!(second.venues, vec!["krx", "nxt"]);
    assert_eq!(second.daily_targets["krx"].date, "2026-12-14");
    assert_eq!(second.daily_targets["nxt"].date, "2026-12-14");
    assert_eq!(second.total, 3);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn manual_krx_then_prior_fire_nxt_keeps_target_consistent() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt148-manual-then-prior-fire");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001", "000002"]);
    write_nxt_roster(&root, "20261215", &["000001"]);
    let mut executor = ForkFixture::new(4);
    let mut admitted = false;
    let manual = run_update_admitted(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        utc("2026-12-15T00:30:00Z"),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        None,
    )
    .await
    .unwrap();
    assert_eq!(manual.target_date, "2026-12-15");
    let next = run_update_admitted(
        &root,
        vec!["nxt".into()],
        vec!["D".into()],
        0,
        utc("2026-12-15T00:40:00Z"),
        fixture_timing(),
        &mut executor,
        &mut admitted,
        Some(NaiveDate::from_ymd_opt(2026, 12, 14).unwrap()),
    )
    .await
    .unwrap();
    let id_date = next
        .campaign_id
        .strip_prefix("kr-equity-")
        .and_then(|rest| rest.get(..10))
        .expect("campaign id date");
    assert_eq!(next.target_date, id_date);
    for (venue, target) in &next.daily_targets {
        assert_eq!(
            target.date, next.target_date,
            "daily_targets[{venue}] mixed with campaign target"
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn boot_catchup_at_0420_kst_freezes_previous_settled_date_as_target() {
    let _serial = crate::test_update_gate::kr().await;
    let root_dir = temp_data_root("bt148-boot-target");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    write_master(&root, &["000001"]);
    let now = utc("2026-12-14T19:20:01Z"); // 2026-12-15 04:20:01 KST
    let kst_now = now.with_timezone(&crate::util::kst_offset()).naive_local();
    assert_eq!(kst_now.date().to_string(), "2026-12-15");
    let paused = UpdateProgress {
        target_date: "2026-12-14".into(),
        venues: vec!["krx".into()],
        stopped_because: "collectors_paused".into(),
        ..Default::default()
    };
    let fire = scheduled_boot_fire(&paused, "krx", kst_now, (20, 10));
    assert_eq!(fire, NaiveDate::from_ymd_opt(2026, 12, 14));
    let mut executor = FixtureExecutor::default();
    let mut admitted = false;
    let progress = run_update_admitted(
        &root,
        vec!["krx".into()],
        vec!["D".into()],
        0,
        now,
        fixture_timing(),
        &mut executor,
        &mut admitted,
        fire,
    )
    .await
    .unwrap();
    assert_eq!(progress.target_date, "2026-12-14");
    assert_eq!(progress.daily_targets["krx"].date, "2026-12-14");
    assert!(progress
        .campaign_id
        .starts_with("kr-equity-2026-12-14-"));
    assert_eq!(
        decision_kind(&progress.boundary_plans["krx"].decisions["D"]),
        "due"
    );
    std::fs::remove_dir_all(root).unwrap();
}
