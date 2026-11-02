use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture {
    root: String,
    now: DateTime<Utc>,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "badrow-u1-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let now = DateTime::parse_from_rfc3339("2026-11-02T02:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let s = Self {
            root: root.to_string_lossy().into_owned(),
            now,
        };
        // Real reviewed 18-row seed; only page evidence is synthesized offline.
        let (_, mut seed) = crate::candle_store::kis_reimport::initial_bad_row_seed().unwrap();
        let rows: Vec<Value> = seed["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["raw_row"].clone())
            .collect();
        let raw = serde_json::to_string(&json!({"output2":rows})).unwrap();
        let sha = crate::candle_csv::sha(raw.as_bytes());
        let reference = format!("candle-ingestion/provider-raw/{sha}.json");
        crate::candle_provenance::immutable(&Path::new(&s.root).join(&reference), &raw).unwrap();
        for e in seed["entries"].as_array_mut().unwrap() {
            e["source_evidence"]["response_sha256"] = json!(sha);
            e["source_evidence"]["raw_response_ref"] = json!(reference);
        }
        let hash = crate::candle_csv::sha(&serde_json::to_vec(&seed).unwrap());
        migrate(&s.root, &hash, &seed, now).unwrap();
        s
    }
    fn item(&self) -> Item {
        load(&self.root)
            .unwrap()
            .items
            .into_values()
            .next()
            .unwrap()
    }
    fn mutation(&self, item: &Item, id: &str) -> Mutation {
        Mutation {
            items: vec![Selection {
                id: item.id.clone(),
                revision: item.revision,
                raw_row_sha256: item.observation.raw_row_sha256.clone(),
            }],
            reason: "operator test".into(),
            ledger_request_id: id.into(),
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn reviewed_seed_and_restart_preserve_18_decisions() {
    let (hash, seed) = crate::candle_store::kis_reimport::initial_bad_row_seed().unwrap();
    assert_eq!(
        hash,
        "adb954f7a52726fc373db83afed28e6534382baae9abe0a932bf525367c6b505"
    );
    assert_eq!(seed["entries"].as_array().unwrap().len(), 18);
    let f = Fixture::new();
    let first = std::fs::read(path(&f.root)).unwrap();
    ensure_migrated(&f.root).unwrap();
    ensure_migrated(&f.root).unwrap();
    assert_eq!(first, std::fs::read(path(&f.root)).unwrap());
    let doc = load(&f.root).unwrap();
    assert_eq!(doc.items.len(), 18);
    assert_eq!(doc.events.len(), 18);
    assert!(doc
        .items
        .values()
        .all(|i| !i.observation.problem_fields.is_empty()
            && i.observation.parsed_ohlcv["open"].is_number()));
    let item = f.item();
    mutate(&f.root, "revoke", &f.mutation(&item, "op-revoke"), f.now).unwrap();
    ensure_migrated(&f.root).unwrap();
    assert_eq!(
        load(&f.root).unwrap().items[&item.id].status,
        Status::DetectedUnhandled
    );
    // Marker cannot silently resurrect a missing state or a corrupt snapshot.
    std::fs::remove_file(path(&f.root)).unwrap();
    assert!(ensure_migrated(&f.root).is_err());
    std::fs::write(path(&f.root), "{broken").unwrap();
    assert!(ensure_migrated(&f.root).is_err());
    assert!(summary(&f.root, &Filter::default(), f.now).is_err());
}

#[test]
fn observation_replay_and_changed_raw_preserve_approval_history() {
    let f = Fixture::new();
    let first = f.item();
    let same = record(
        &f.root,
        first.observation.clone(),
        f.now + Duration::days(1),
    )
    .unwrap();
    assert_eq!(same.status, Status::ApprovedExcluded);
    assert_eq!(same.revision, first.revision);
    assert_eq!(same.seen_count, 2);
    assert_eq!(load(&f.root).unwrap().events.len(), 18);
    let mut changed = same.observation.clone();
    changed.raw_row["stck_hgpr"] = json!("1");
    changed.raw_row_sha256 = row_hash(&changed.raw_row, &changed.row_hash_version).unwrap();
    let raw = serde_json::to_string(&json!({"output2":[changed.raw_row]})).unwrap();
    changed.response_sha256 = crate::candle_csv::sha(raw.as_bytes());
    changed.raw_response_ref = format!(
        "candle-ingestion/provider-raw/{}.json",
        changed.response_sha256
    );
    crate::candle_provenance::immutable(&Path::new(&f.root).join(&changed.raw_response_ref), &raw)
        .unwrap();
    let reopened = record(&f.root, changed, f.now + Duration::days(2)).unwrap();
    assert_eq!(reopened.status, Status::DetectedUnhandled);
    assert!(reopened.decision.is_none());
    assert_eq!(reopened.observation_revision, 2);
    assert_eq!(
        load(&f.root).unwrap().events[0].item.status,
        Status::ApprovedExcluded
    );
    assert_eq!(
        reopened.last_checked_at,
        Some(time(f.now + Duration::days(2)))
    );
    assert!(
        mutate(&f.root, "approve", &f.mutation(&first, "op-stale"), f.now)
            .unwrap_err()
            .to_string()
            .contains("item_changed")
    );
}

#[test]
fn atomic_failure_before_snapshot_and_restart_after_commit() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let item = f.item();
    let request = f.mutation(&item, "op-atomic");
    let before = std::fs::read(path(&f.root)).unwrap();
    let parent = path(&f.root).parent().unwrap().to_path_buf();
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o500)).unwrap();
    let result = mutate(&f.root, "revoke", &request, f.now);
    std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        result.is_err(),
        "fixture requires an unprivileged test process"
    );
    assert_eq!(before, std::fs::read(path(&f.root)).unwrap());
    let after = mutate(&f.root, "revoke", &request, f.now).unwrap();
    assert_eq!(after.items[&item.id].status, Status::DetectedUnhandled);
    ensure_migrated(&f.root).unwrap();
    let restarted = load(&f.root).unwrap();
    assert_eq!(restarted.events.last().unwrap().kind, "operator_unapproved");
    let replay = mutate(&f.root, "revoke", &request, f.now).unwrap();
    assert_eq!(replay.revision, after.revision);
}

#[test]
fn batch_all_or_none_and_public_neighbors_summary() {
    let f = Fixture::new();
    let first = f.item();
    let mut req = f.mutation(&first, "op-group");
    let other = load(&f.root)
        .unwrap()
        .items
        .into_values()
        .find(|i| i.observation.date != first.observation.date)
        .unwrap();
    req.items.push(Selection {
        id: other.id,
        revision: other.revision,
        raw_row_sha256: other.observation.raw_row_sha256,
    });
    let before = std::fs::read(path(&f.root)).unwrap();
    assert!(mutate(&f.root, "revoke", &req, f.now).is_err());
    assert_eq!(before, std::fs::read(path(&f.root)).unwrap());
    let mut req = f.mutation(&first, "op-limit");
    req.items = vec![req.items[0].clone(); 21];
    assert!(mutate(&f.root, "revoke", &req, f.now).is_err());
    let o = &first.observation;
    let ts = o.timestamp.unwrap();
    let rows: Vec<_> = (-4..=4)
        .filter(|d| *d != 0)
        .map(|d| {
            crate::candle_csv::Row::legacy(crate::candle::Candle::new(
                ts + d * 86400,
                10.,
                11.,
                9.,
                10.,
                1.,
            ))
        })
        .collect();
    let file = Path::new(&f.root)
        .join("candle-store/krx/D")
        .join(format!("{}.csv", o.symbol));
    crate::backfill_util::write_atomic(&file, &rows.iter().map(|r| r.encode()).collect::<String>())
        .unwrap();
    let n = neighbors(&f.root, &first).unwrap();
    assert_eq!(n["before"].as_array().unwrap().len(), 3);
    assert_eq!(n["after"].as_array().unwrap().len(), 3);
    let filter = Filter {
        symbol: Some(o.symbol.clone()),
        ..Default::default()
    };
    let list = list(&f.root, &filter).unwrap();
    assert!(list["total"].as_u64().unwrap() > 0);
    assert!(list["items"][0].get("raw_row").is_none());
    assert!(list["items"][0].get("decision").is_none());
    mutate(&f.root, "revoke", &f.mutation(&first, "op-old"), f.now).unwrap();
    let s = summary(&f.root, &filter, f.now + Duration::days(8)).unwrap();
    assert_eq!(s["old_unhandled_count"], 1);
    assert_eq!(s["unhandled_gap_count"], 1);
    assert_eq!(s["refetch"]["worker_active"], false);
}

#[test]
fn refetch_skeleton_guards_never_register_work() {
    let f = Fixture::new();
    let item = f.item();
    let selected = f.mutation(&item, "op-refetch").items;
    let mut doc = load(&f.root).unwrap();
    refetch_guard(&doc, &selected, f.now).unwrap();
    doc.items.get_mut(&item.id).unwrap().refetch = Some(Refetch {
        request_id: "refetch-test".into(),
        state: "failed".into(),
        last_attempt_at: Some(time(f.now)),
    });
    assert_eq!(
        refetch_guard(&doc, &selected, f.now)
            .unwrap_err()
            .to_string(),
        "refetch_cooldown"
    );
    refetch_guard(&doc, &selected, f.now + Duration::seconds(60)).unwrap();
    doc.items
        .get_mut(&item.id)
        .unwrap()
        .refetch
        .as_mut()
        .unwrap()
        .state = "running".into();
    assert_eq!(
        refetch_guard(&doc, &selected, f.now)
            .unwrap_err()
            .to_string(),
        "refetch_busy"
    );
    assert!(refetch_guard(&doc, &vec![selected[0].clone(); 21], f.now).is_err());
    assert!(load(&f.root)
        .unwrap()
        .items
        .values()
        .all(|i| i.refetch.is_none()));
}
