use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT: AtomicU64 = AtomicU64::new(0);
pub(crate) fn initialize(root:&str) {
    let (_,mut seed)=crate::candle_store::kis_reimport::initial_bad_row_seed().unwrap();
    let rows=seed["entries"].as_array().unwrap().iter().map(|e|e["raw_row"].clone()).collect::<Vec<_>>();
    let raw=json!({"output2":rows}).to_string();let sha=crate::candle_csv::sha(raw.as_bytes());
    let reference=format!("candle-ingestion/provider-raw/{sha}.json");
    crate::candle_provenance::immutable(&Path::new(root).join(&reference),&raw).unwrap();
    for entry in seed["entries"].as_array_mut().unwrap() {
        entry["source_evidence"]["raw_response_ref"]=json!(reference);
        entry["source_evidence"]["response_sha256"]=json!(sha);
    }
    let hash=crate::candle_csv::sha(&serde_json::to_vec(&seed).unwrap());
    migrate(root,&hash,&seed,Utc::now()).unwrap();
}

#[test]
fn unit2_raw_classification_preserves_bad_oldest_target_and_all_bad() {
    for market in ["kr","us"] {
        for all_bad in [false,true] {
            let f=Fixture::new();
            let rows=(0..3).map(|n| {
                let bad=all_bad || n==0;
                if market=="kr" {json!({"stck_bsop_date":format!("2003010{}",n+2),"stck_oprc":if bad {"broken"} else {"100"},"stck_hgpr":"110","stck_lwpr":"90","stck_clpr":"105","acml_vol":"1"})}
                else {json!({"date":format!("2003010{}",n+2),"open":if bad {json!("broken")} else {json!(100)},"high":110,"low":90,"close":105,"volume":1})}
            }).collect::<Vec<_>>();
            let raw=if market=="kr" {json!({"rt_cd":"0","output2":rows})} else {json!({"rsp_cd":"00000","g3204OutBlock1":rows})}.to_string();
            let mut proof=crate::candle_ingestion::ProviderProof{provider:if market=="kr" {"kis"} else {"ls"}.into(),endpoint_tr:if market=="kr" {"FHKST03010100"} else {"g3204"}.into(),response_hash:crate::candle_csv::sha(raw.as_bytes()),raw_response:raw.clone(),response_at:time(f.now),http_status:200,..Default::default()};
            let c=ingestion::Coordinate{market,venue:if market=="kr" {"krx"} else {"us"},session:if market=="kr" {"J"} else {"regular"},symbol:if market=="kr" {"005930"} else {"AAPL"},period:"D"};
            let page=ingestion::classify(&f.root,"unit2-raw",&c,&mut proof,None,|ts|Ok(Some(ts)),f.now,false).unwrap();
            assert_eq!(page.rows.len(),if all_bad {0} else {2});assert_eq!(page.labels.len(),3);
            assert_eq!(std::fs::read_to_string(Path::new(&f.root).join(&proof.raw_response_ref)).unwrap(),raw);
            assert_eq!(page.oldest(),page.labels.iter().map(|l|l.timestamp).min());
            let doc=load(&f.root).unwrap();
            for label in page.labels.iter().filter(|l|l.bad_item_id.is_some()) {
                let item=&doc.items[label.bad_item_id.as_ref().unwrap()];
                assert_eq!(item.observation.row_index,Some(label.source.row_index.unwrap()));
                assert_eq!(item.last_checked_at,Some(time(f.now)));assert_eq!(item.status,Status::DetectedUnhandled);
                assert!(item.observation.parsed_ohlcv.open.is_none());
            }
            assert_eq!(ingestion::gaps(&f.root,market,c.venue,c.symbol,"D",None).unwrap().unhandled,if all_bad {3} else {1});
        }
    }
}

#[test]
fn unit2_due_uses_actual_observation_time_and_unknown_dates_never_send() {
    let f=Fixture::new();let checked=f.now-Duration::days(8);
    let date=(f.now-Duration::days(10)).format("%Y%m%d").to_string();
    let row=json!({"stck_bsop_date":date,"stck_cntg_hour":"093000","stck_oprc":"0","stck_hgpr":"110","stck_lwpr":"90","stck_prpr":"105","cntg_vol":"1"});
    let raw=json!({"output2":[row]}).to_string();
    let mut proof=crate::candle_ingestion::ProviderProof{provider:"kis".into(),endpoint_tr:"FHKST03010230".into(),response_hash:crate::candle_csv::sha(raw.as_bytes()),raw_response:raw,response_at:time(checked),http_status:200,..Default::default()};
    let c=ingestion::Coordinate{market:"kr",venue:"krx",session:"J",symbol:"005930",period:"1m"};
    let page=ingestion::classify(&f.root,"due-old-minute",&c,&mut proof,None,|ts|Ok(Some(ts+60)),f.now,false).unwrap();
    let id=page.labels[0].bad_item_id.as_ref().unwrap();
    let item=load(&f.root).unwrap().items[id].clone();
    assert_eq!(item.last_checked_at,Some(time(checked)));assert!(recheck::due(&item,f.now));
    let mut unknown=item.clone();unknown.observation.timestamp=None;unknown.observation.date=None;
    assert!(!recheck::due(&unknown,f.now));
    let mut normal=page.labels[0].source.raw_row.clone();normal["stck_oprc"]=json!("100");
    let raw=json!({"output2":[normal]}).to_string();
    proof.raw_response=raw;proof.response_hash=crate::candle_csv::sha(proof.raw_response.as_bytes());proof.response_at=time(f.now);
    ingestion::classify(&f.root,"due-observed-minute",&c,&mut proof,None,|ts|Ok(Some(ts+60)),f.now,false).unwrap();
    let item=load(&f.root).unwrap().items[id].clone();
    assert_eq!(item.last_checked_at,Some(time(f.now)));assert!(!recheck::due(&item,f.now));
    assert_eq!(item.status,Status::DetectedUnhandled);assert!(item.correction.is_none(),"receiving a normal row alone cannot resolve it");
}

#[test]
fn unit2_operational_policy_pin_ignores_telemetry_and_rejects_revocation() {
    let f=Fixture::new();let item=f.item();let before=policy::current(&f.root).unwrap();
    assert_eq!(before.count().unwrap(),18);
    let guard=before.lock_coordinate(&f.root,&item.observation.venue,&item.observation.symbol,&item.observation.period).unwrap();
    assert!(LOCK.try_lock().is_err());drop(guard);
    record(&f.root,item.observation.clone(),f.now+Duration::hours(1)).unwrap();
    assert_eq!(before.approval_snapshot_sha256,policy::current(&f.root).unwrap().approval_snapshot_sha256);
    mutate(&f.root,"revoke",&f.mutation(&item,"op-policy-revoke"),f.now+Duration::hours(2)).unwrap();
    let after=policy::current(&f.root).unwrap();assert_eq!(after.count().unwrap(),17);
    assert_ne!(before.approval_snapshot_sha256,after.approval_snapshot_sha256);
    let o=&item.observation;
    assert_eq!(before.check_coordinate(&f.root,&o.venue,&o.symbol,&o.period).unwrap_err().to_string(),"approval_changed");
}
struct Fixture {
    root: String,
    now: DateTime<Utc>,
}

#[test]
fn us_operational_policy_pin_rejects_revocation() {
    let f = Fixture::new();
    let raw = json!({"rsp_cd":"00000","g3204OutBlock1":[
        {"date":"20030102","open":"broken","high":110,"low":90,"close":105,"volume":1}
    ]}).to_string();
    let mut proof = crate::candle_ingestion::ProviderProof {
        provider: "ls".into(), endpoint_tr: "g3204".into(),
        response_hash: crate::candle_csv::sha(raw.as_bytes()), raw_response: raw,
        response_at: time(f.now), http_status: 200, ..Default::default()
    };
    let c = ingestion::Coordinate { market:"us", venue:"us", session:"regular", symbol:"AAPL", period:"D" };
    let page = ingestion::classify(&f.root, "us-policy-pin", &c, &mut proof, None, |ts| Ok(Some(ts)), f.now, false).unwrap();
    let id = page.labels[0].bad_item_id.as_ref().unwrap();
    let item = load(&f.root).unwrap().items[id].clone();
    let approved = mutate(&f.root, "approve", &f.mutation(&item, "op-us-pin-approve"), f.now).unwrap();
    let before = policy::current(&f.root).unwrap();
    before.check_coordinate(&f.root, "us", "AAPL", "D").unwrap();
    drop(before.lock_coordinate(&f.root, "us", "AAPL", "D").unwrap());
    mutate(&f.root, "revoke", &f.mutation(&approved.items[id], "op-us-pin-revoke"), f.now).unwrap();
    assert_eq!(before.check_coordinate(&f.root, "us", "AAPL", "D").unwrap_err().to_string(), "approval_changed");
    assert_eq!(before.lock_coordinate(&f.root, "us", "AAPL", "D").unwrap_err().to_string(), "approval_changed");
    before.check_coordinate(&f.root, "us", "MSFT", "D").unwrap();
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

/// Production boot: the 18-row raw exists only under the sibling `<root>-kis-reimport/<run>/`.
fn sibling_seed_case(tamper: bool) -> (crate::test_temp::TestTempDir, String, Result<()>, String, Vec<u8>) {
    let base = crate::test_temp::TestTempDir::new("badrow-sib");
    let root = base.join("core");
    std::fs::create_dir_all(&root).unwrap();
    let root_s = root.to_string_lossy().into_owned();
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
    let run = seed["entries"][0]["source_evidence"]["run_id"]
        .as_str()
        .unwrap()
        .to_string();
    for e in seed["entries"].as_array_mut().unwrap() {
        e["source_evidence"]["response_sha256"] = json!(sha);
        e["source_evidence"]["raw_response_ref"] = json!(reference);
    }
    let sibling = base.join("core-kis-reimport").join(&run).join(&reference);
    std::fs::create_dir_all(sibling.parent().unwrap()).unwrap();
    let written = if tamper { format!("{raw} ") } else { raw.clone() };
    std::fs::write(&sibling, &written).unwrap();
    let hash = crate::candle_csv::sha(&serde_json::to_vec(&seed).unwrap());
    let now = DateTime::parse_from_rfc3339("2026-11-02T02:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let result = migrate(&root_s, &hash, &seed, now);
    (base, reference, result, root_s, raw.into_bytes())
}

#[test]
fn migrate_copies_seed_raw_from_sibling_run_path() {
    let (base, reference, result, root, raw) = sibling_seed_case(false);
    result.unwrap();
    assert_eq!(std::fs::read(Path::new(&root).join(&reference)).unwrap(), raw);
    assert!(path(&root).exists());
    assert!(marker(&root).exists());
    assert_eq!(load(&root).unwrap().items.len(), 18);
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn migrate_rejects_tampered_sibling_seed_raw_without_state() {
    let (base, reference, result, root, _) = sibling_seed_case(true);
    assert_eq!(result.unwrap_err().to_string(), "seed_raw_hash_mismatch");
    assert!(!path(&root).exists());
    assert!(!marker(&root).exists());
    assert!(!Path::new(&root).join(&reference).exists());
    let _ = std::fs::remove_dir_all(base);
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
            && i.observation.parsed_ohlcv.open.is_some()));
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
    changed.source_evidence.response_sha256 = changed.response_sha256.clone();
    changed.source_evidence.raw_response_ref = changed.raw_response_ref.clone();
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
    assert_eq!(
        restarted.events.last().unwrap().kind,
        EventKind::OperatorUnapproved
    );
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
    doc.items.get_mut(&item.id).unwrap().refetch =
        Some(refetch_fixture(RefetchState::Failed, f.now, "refetch-test"));
    assert_eq!(
        refetch_guard(&doc, &selected, f.now)
            .unwrap_err()
            .to_string(),
        "refetch_cooldown"
    );
    refetch_guard(&doc, &selected, f.now + Duration::seconds(60)).unwrap();
    doc.items.get_mut(&item.id).unwrap().refetch = Some(refetch_fixture(
        RefetchState::Running,
        f.now,
        "refetch-test",
    ));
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

fn observed(f: &Fixture, date: &str, period: &str) -> Observation {
    let mut o = f.item().observation;
    o.symbol = "005930".into();
    o.period = period.into();
    o.date = Some(date.into());
    o.timestamp = Some(
        NaiveDate::parse_from_str(date, "%Y-%m-%d")
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp(),
    );
    o.raw_row["stck_bsop_date"] = json!(date.replace('-', ""));
    o.raw_row_sha256 = row_hash(&o.raw_row, &o.row_hash_version).unwrap();
    let raw = serde_json::to_string(&json!({"output2":[o.raw_row]})).unwrap();
    o.response_sha256 = crate::candle_csv::sha(raw.as_bytes());
    o.raw_response_ref = format!("candle-ingestion/provider-raw/{}.json", o.response_sha256);
    o.source_evidence.response_sha256 = o.response_sha256.clone();
    o.source_evidence.raw_response_ref = o.raw_response_ref.clone();
    crate::candle_provenance::immutable(&Path::new(&f.root).join(&o.raw_response_ref), &raw)
        .unwrap();
    o
}

#[test]
fn read_cache_reuses_validated_snapshot_and_buckets_until_files_change() {
    let f = Fixture::new();
    let a = observed(&f, "2026-10-20", "D");
    let b = observed(&f, "2026-10-21", "D");
    let mut c = observed(&f, "2026-10-22", "D");
    c.symbol = "000660".into();
    let a_id = record(&f.root, a.clone(), f.now).unwrap().id;
    let b_id = record(&f.root, b.clone(), f.now).unwrap().id;
    record(&f.root, c.clone(), f.now).unwrap();

    let first_file = canonical_path(&f.root, &a).unwrap();
    let second_file = canonical_path(&f.root, &c).unwrap();
    let first_row = format!("{},10,11,9,10,1\n", a.timestamp.unwrap());
    let second_row = format!("{},10,11,9,10,1\n", b.timestamp.unwrap());
    crate::backfill_util::write_atomic(&first_file, &first_row).unwrap();
    crate::backfill_util::write_atomic(
        &second_file, &format!("{},10,11,9,10,1\n", c.timestamp.unwrap()),
    ).unwrap();
    let filter = Filter {
        date_from: a.date.clone(),
        date_to: c.date.clone(),
        ..Default::default()
    };
    let first_coordinate = Filter { symbol: Some(a.symbol.clone()), ..Default::default() };

    SNAPSHOT_VALIDATIONS.with(|count| count.set(0));
    CANONICAL_HASHES.with(|count| count.set(0));
    CANONICAL_VALIDATIONS.with(|count| count.set(0));
    let first = summary(&f.root, &first_coordinate, f.now).unwrap();
    assert_eq!(first["unhandled_gap_count"], 1);
    CANONICAL_HASHES.with(|count| assert_eq!(count.replace(0), 1));
    CANONICAL_VALIDATIONS.with(|count| assert_eq!(count.replace(0), 1));
    SNAPSHOT_VALIDATIONS.with(|count| assert_eq!(count.replace(0), 1));

    assert_eq!(summary(&f.root, &first_coordinate, f.now).unwrap(), first);
    CANONICAL_HASHES.with(|count| assert_eq!(count.replace(0), 1));
    CANONICAL_VALIDATIONS.with(|count| assert_eq!(count.get(), 0));
    SNAPSHOT_VALIDATIONS.with(|count| assert_eq!(count.get(), 0));

    let cold_summary = summary(&f.root, &filter, f.now).unwrap();
    CANONICAL_HASHES.with(|count| assert_eq!(count.replace(0), 2));
    CANONICAL_VALIDATIONS.with(|count| assert_eq!(count.replace(0), 1));
    CANONICAL_CACHE.lock().unwrap().retain(|((file, _), _), _| {
        file != &first_file && file != &second_file
    });
    let cold_list = list(&f.root, &filter).unwrap();
    CANONICAL_HASHES.with(|count| assert_eq!(count.replace(0), 2));
    CANONICAL_VALIDATIONS.with(|count| assert_eq!(count.replace(0), 2));
    assert_eq!(cold_summary["unhandled_count"], 3);
    assert_eq!(cold_summary["unhandled_gap_count"], 1);
    assert_eq!(cold_list["total"], 3);
    let present = |list: &Value, id: &str| {
        list["items"].as_array().unwrap().iter()
            .find(|row| row["id"] == id).unwrap()["canonical_present"].clone()
    };
    assert_eq!(present(&cold_list, &a_id), true);
    assert_eq!(present(&cold_list, &b_id), false);
    assert_eq!(summary(&f.root, &filter, f.now).unwrap(), cold_summary);
    CANONICAL_HASHES.with(|count| assert_eq!(count.replace(0), 2));
    assert_eq!(list(&f.root, &filter).unwrap(), cold_list);
    CANONICAL_HASHES.with(|count| assert_eq!(count.replace(0), 2));
    CANONICAL_VALIDATIONS.with(|count| assert_eq!(count.get(), 0));
    SNAPSHOT_VALIDATIONS.with(|count| assert_eq!(count.get(), 0));

    // An append must validate the new image. Recreating a previously validated
    // image can reuse its buckets after hashing it and checking recovery again.
    use std::io::Write;
    std::fs::OpenOptions::new().append(true).open(&first_file).unwrap()
        .write_all(second_row.as_bytes()).unwrap();
    assert_eq!(summary(&f.root, &filter, f.now).unwrap()["unhandled_gap_count"], 0);
    assert_eq!(present(&list(&f.root, &filter).unwrap(), &b_id), true);
    CANONICAL_VALIDATIONS.with(|count| assert_eq!(count.replace(0), 1));
    std::fs::remove_file(&first_file).unwrap();
    assert_eq!(summary(&f.root, &filter, f.now).unwrap()["unhandled_gap_count"], 2);
    crate::backfill_util::write_atomic(&first_file, &first_row).unwrap();
    assert_eq!(present(&list(&f.root, &filter).unwrap(), &a_id), true);
    CANONICAL_VALIDATIONS.with(|count| assert_eq!(count.get(), 0));

    let d = observed(&f, "2026-10-22", "D");
    record(&f.root, d, f.now).unwrap();
    SNAPSHOT_VALIDATIONS.with(|count| count.set(0));
    let updated = summary(&f.root, &filter, f.now).unwrap();
    assert_eq!(updated["revision"], cold_summary["revision"].as_u64().unwrap() + 1);
    assert_eq!(updated["unhandled_count"], 4);
    assert_eq!(updated["unhandled_gap_count"], 2);
    assert_eq!(list(&f.root, &filter).unwrap()["revision"], updated["revision"]);
    SNAPSHOT_VALIDATIONS.with(|count| assert_eq!(count.replace(0), 1));

    let migration_path = marker(&f.root);
    let original = std::fs::read(&migration_path).unwrap();
    let mut migration: SeedMigration = serde_json::from_slice(&original).unwrap();
    migration.version += 1;
    std::fs::write(&migration_path, serde_json::to_vec(&migration).unwrap()).unwrap();
    assert_eq!(
        summary(&f.root, &filter, f.now).unwrap_err().to_string(),
        "badrow_migration_mismatch"
    );
    SNAPSHOT_VALIDATIONS.with(|count| assert_eq!(count.get(), 1));
    std::fs::write(&migration_path, original).unwrap();

    // Valid CSV shape and row hashes are insufficient when OHLC is invalid.
    let corrupt = format!("{},0,11,9,10,1\n", a.timestamp.unwrap());
    crate::backfill_util::write_atomic(&first_file, &corrupt).unwrap();
    assert_eq!(
        summary(&f.root, &filter, f.now).unwrap_err().to_string(),
        "canonical_integrity_unavailable"
    );
    assert_eq!(
        list(&f.root, &filter).unwrap_err().to_string(),
        "canonical_integrity_unavailable"
    );
    let mut unknown = a;
    unknown.date = None;
    unknown.timestamp = None;
    CANONICAL_HASHES.with(|reads| reads.set(0));
    assert_eq!(CanonicalLookup::default().present(&f.root, &unknown).unwrap(), None);
    CANONICAL_HASHES.with(|reads| assert_eq!(reads.get(), 0));

    let mut doc = load(&f.root).unwrap();
    doc.items.get_mut(&a_id).unwrap().observation.raw_row["stck_bsop_date"] = json!("tampered");
    save(&f.root, &doc).unwrap();
    assert_eq!(summary(&f.root, &filter, f.now).unwrap_err().to_string(), "row_hash_mismatch");
    std::fs::remove_file(path(&f.root)).unwrap();
    assert_eq!(list(&f.root, &filter).unwrap_err().to_string(), "badrow_state_unavailable");
}

#[cfg(target_os = "linux")]
#[test]
fn summary_rejects_mapped_csv_damage_with_unchanged_file_stamp() {
    let f = Fixture::new();
    let o = observed(&f, "2026-10-20", "D");
    record(&f.root, o.clone(), f.now).unwrap();
    let path = canonical_path(&f.root, &o).unwrap();
    let timestamp = o.timestamp.unwrap().to_string();
    let row = format!("{timestamp},10,11,9,10,1\n");
    crate::backfill_util::write_atomic(&path, &row).unwrap();
    let filter = Filter { symbol: Some(o.symbol), ..Default::default() };

    use std::os::fd::AsRawFd;
    let file = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
    let mapping = unsafe {
        libc::mmap(
            std::ptr::null_mut(), row.len(), libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_SHARED, file.as_raw_fd(), 0,
        )
    };
    assert_ne!(mapping, libc::MAP_FAILED);
    // The first store faults in and dirties the page while keeping OHLC valid.
    let open = unsafe { mapping.cast::<u8>().add(timestamp.len() + 1) };
    unsafe { open.add(1).write_volatile(b'1') };
    assert_eq!(summary(&f.root, &filter, f.now).unwrap()["unhandled_gap_count"], 0);
    let before = FileStamp::read(&path).unwrap();
    // The next store changes 11 to 01 without faulting the already dirty page.
    unsafe { open.write_volatile(b'0') };
    assert_eq!(unsafe { libc::munmap(mapping, row.len()) }, 0);
    assert!(before == FileStamp::read(&path).unwrap());
    assert_eq!(
        summary(&f.root, &filter, f.now).unwrap_err().to_string(),
        "canonical_integrity_unavailable"
    );
}

#[test]
fn warm_canonical_cache_still_rejects_damaged_wal() {
    let f = Fixture::new();
    let _owner = crate::series_ledger_store::test_owner(Path::new(&f.root));
    let o = observed(&f, "2026-10-20", "D");
    let file = canonical_path(&f.root, &o).unwrap();
    let row = format!("{},10,11,9,10,1\n", o.timestamp.unwrap());
    crate::backfill_util::write_atomic(&file, &row).unwrap();
    assert_eq!(CanonicalLookup::default().present(&f.root, &o).unwrap(), Some(true));
    let coordinate = crate::candle_wal::coordinate(&f.root, &file).unwrap();
    let wal = crate::candle_wal::wal_path(&f.root, &coordinate);
    crate::backfill_util::write_atomic(&wal, "damaged transaction").unwrap();
    CANONICAL_HASHES.with(|count| count.set(0));
    CANONICAL_VALIDATIONS.with(|count| count.set(0));
    let error = CanonicalLookup::default().present(&f.root, &o).unwrap_err();
    assert!(error.to_string().contains("recovery_conflict"));
    CANONICAL_HASHES.with(|count| assert_eq!(count.get(), 1));
    CANONICAL_VALIDATIONS.with(|count| assert_eq!(count.get(), 0));
}

#[test]
fn reviewer_b1_distinct_provider_labels_remain_current_items() {
    let f = Fixture::new();
    // Newest first, then an older label of the same cross-year ISO week.
    let newest = record(&f.root, observed(&f, "2003-01-02", "W"), f.now).unwrap();
    let older = record(&f.root, observed(&f, "2002-12-30", "W"), f.now).unwrap();
    assert_ne!(
        newest.id, older.id,
        "provider labels must not collapse into a physical gap ID"
    );
    for date in ["2003-01-02", "2002-12-30"] {
        let view = list(
            &f.root,
            &Filter {
                symbol: Some("005930".into()),
                period: Some("W".into()),
                date_from: Some(date.into()),
                date_to: Some(date.into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(view["total"], 1);
    }
    let summary = summary(
        &f.root,
        &Filter {
            symbol: Some("005930".into()),
            period: Some("W".into()),
            ..Default::default()
        },
        f.now,
    )
    .unwrap();
    assert_eq!(summary["unhandled_count"], 2);
    assert_eq!(summary["unhandled_gap_count"], 1);
    let doc = mutate(
        &f.root,
        "approve",
        &f.mutation(&newest, "op-latest-label"),
        f.now,
    )
    .unwrap();
    assert_eq!(
        doc.items[&newest.id].observation.date.as_deref(),
        Some("2003-01-02")
    );
    assert_eq!(doc.items[&older.id].status, Status::DetectedUnhandled);
    // Distinct raw rows at the same provider timestamp stay a current conflict
    // group, rather than being hidden in a historical event.
    let mut other = newest.observation.clone();
    other.raw_row["stck_hgpr"] = json!("1");
    other.raw_row_sha256 = row_hash(&other.raw_row, &other.row_hash_version).unwrap();
    let raw = serde_json::to_string(&json!({"output2":[other.raw_row]})).unwrap();
    other.response_sha256 = crate::candle_csv::sha(raw.as_bytes());
    other.raw_response_ref = format!(
        "candle-ingestion/provider-raw/{}.json",
        other.response_sha256
    );
    other.source_evidence.response_sha256 = other.response_sha256.clone();
    other.source_evidence.raw_response_ref = other.raw_response_ref.clone();
    crate::candle_provenance::immutable(&Path::new(&f.root).join(&other.raw_response_ref), &raw)
        .unwrap();
    let conflict = record_conflict(&f.root, other.clone(), f.now).unwrap();
    assert_eq!(conflict.id, newest.id);
    assert_eq!(conflict.conflicting_observations.len(), 1);
    assert_eq!(conflict.status, Status::DetectedUnhandled);
    let approved = mutate(
        &f.root,
        "approve",
        &f.mutation(&conflict, "op-conflict-group"),
        f.now,
    )
    .unwrap();
    assert_eq!(
        approved.items[&conflict.id]
            .decision
            .as_ref()
            .unwrap()
            .raw_row_sha256s
            .len(),
        2
    );
    let replay = record_conflict(&f.root, other, f.now).unwrap();
    assert_eq!(replay.status, Status::ApprovedExcluded);
    assert_eq!(replay.revision, approved.items[&conflict.id].revision);
    assert_eq!(public_item(&f.root, &replay).unwrap()["conflict_count"], 1);
    assert_eq!(
        load(&f.root).unwrap().items[&older.id]
            .observation
            .date
            .as_deref(),
        Some("2002-12-30")
    );
}

#[test]
fn reviewer_b3_refetch_limits_cover_other_date_of_same_coordinate() {
    let f = Fixture::new();
    let a = record(&f.root, observed(&f, "2026-09-01", "D"), f.now).unwrap();
    let b = record(&f.root, observed(&f, "2026-09-02", "D"), f.now).unwrap();
    let mut doc = load(&f.root).unwrap();
    doc.items.get_mut(&a.id).unwrap().refetch =
        Some(refetch_fixture(RefetchState::Queued, f.now, "r1"));
    let choose = |i: &Item| f.mutation(i, "op-refetch-other-date").items;
    assert!(refetch_guard(&doc, &choose(&a), f.now).is_err());
    let pending = refetch_guard(&doc, &choose(&b), f.now);
    doc.items.get_mut(&a.id).unwrap().refetch =
        Some(refetch_fixture(RefetchState::Failed, f.now, "r1"));
    assert!(refetch_guard(&doc, &choose(&a), f.now).is_err());
    let cooldown = refetch_guard(&doc, &choose(&b), f.now + Duration::seconds(59));
    assert!(
        pending.is_err() && cooldown.is_err(),
        "same-coordinate other-date bypass: {pending:?}, {cooldown:?}"
    );
    refetch_guard(&doc, &choose(&b), f.now + Duration::seconds(60)).unwrap();
}

fn refetch_fixture(state: RefetchState, now: DateTime<Utc>, id: &str) -> Refetch {
    let terminal = matches!(
        state,
        RefetchState::Failed
            | RefetchState::Deferred
            | RefetchState::Completed
            | RefetchState::Unconfirmed
    );
    Refetch {
        observation_revision: 1,
        request_id: id.into(),
        state,
        queued_at: time(now),
        started_at: (state != RefetchState::Queued).then(|| time(now)),
        last_attempt_at: (state != RefetchState::Queued).then(|| time(now)),
        completed_at: terminal.then(|| time(now)),
        next_retry_at: None,
        result: terminal.then(|| RefetchResult {
            outcome: RefetchOutcome::Failed,
            reason: Some(RecheckReason::ProviderUnavailable),
            result_ref: None,
            response_sha256: None,
            provider_document_id: None,
        }),
    }
}

#[test]
fn schema_v2_evidence_states_are_typed_nullable_and_consistent() {
    let f = Fixture::new();
    let original = f.item();
    let view = public_item(&f.root, &original).unwrap();
    for key in ["correction", "resolution", "refetch"] {
        assert!(view[key].is_null());
    }
    let mut doc = load(&f.root).unwrap();
    let evidence = CorrectionEvidence {
        state: CorrectionState::WalPending,
        selected_provider_timestamp: original.observation.timestamp.unwrap(),
        selection_proof_id: "a".repeat(64),
        normal_row_content_sha256: "b".repeat(64),
        row_proof_id: "c".repeat(64),
        response_sha256: "d".repeat(64),
        wal_transaction_id: "1793570400000000000-12345-0".into(),
        wal_receipt_sha256: None,
        stored_at: time(f.now),
        settled_at: None,
        finality: FinalityState::Pending,
        finality_proof_id: None,
    };
    let mut refetch = refetch_fixture(RefetchState::Completed, f.now, "schema-result");
    refetch.result = Some(RefetchResult {
        outcome: RefetchOutcome::NormalStoredWalPending,
        reason: None,
        result_ref: Some(ResultReference {
            request_id: "schema-result".into(),
            artifact_sha256: "e".repeat(64),
        }),
        response_sha256: Some("d".repeat(64)),
        provider_document_id: Some("f".repeat(64)),
    });
    doc.items.get_mut(&original.id).unwrap().correction = Some(evidence.clone());
    doc.items.get_mut(&original.id).unwrap().refetch = Some(refetch.clone());
    save(&f.root, &doc).unwrap();
    let loaded = load(&f.root).unwrap();
    let view = public_item(&f.root, &loaded.items[&original.id]).unwrap();
    assert_eq!(view["correction"]["state"], "wal_pending");
    assert_eq!(
        view["refetch"]["result"]["outcome"],
        "normal_stored_wal_pending"
    );
    assert!(view["resolution"].is_null());
    let mut pending = evidence.clone();
    pending.state = CorrectionState::FinalityPending;
    pending.wal_receipt_sha256 = Some("e".repeat(64));
    pending.settled_at = Some(time(f.now));
    doc.items.get_mut(&original.id).unwrap().correction = Some(pending.clone());
    doc.items
        .get_mut(&original.id)
        .unwrap()
        .refetch
        .as_mut()
        .unwrap()
        .result
        .as_mut()
        .unwrap()
        .outcome = RefetchOutcome::NormalStoredFinalityPending;
    save(&f.root, &doc).unwrap();
    load(&f.root).unwrap();
    let mut final_evidence = pending;
    final_evidence.state = CorrectionState::EligibleSettled;
    final_evidence.finality = FinalityState::Confirmed;
    final_evidence.finality_proof_id = Some("f".repeat(64));
    let item = doc.items.get_mut(&original.id).unwrap();
    item.status = Status::ResolvedByProvider;
    item.correction = Some(final_evidence.clone());
    item.resolution = Some(ResolutionEvidence {
        resolved_at: time(f.now),
        observation_revision: item.observation_revision,
        raw_row_sha256s: current_hashes(item),
        correction: final_evidence,
    });
    item.refetch
        .as_mut()
        .unwrap()
        .result
        .as_mut()
        .unwrap()
        .outcome = RefetchOutcome::ResolvedByProvider;
    save(&f.root, &doc).unwrap();
    load(&f.root).unwrap();
    let summary = summary(&f.root, &Filter::default(), f.now).unwrap();
    assert_eq!(summary["refetch"]["last_completed_at"], time(f.now));
    assert_eq!(summary["refetch"]["worker_status"], "not_connected");
    assert_eq!(summary["refetch"]["worker_active"], false);
    // A newly queued request must not erase the last completed attempt, and a
    // persisted tick is not a liveness certificate for this unconnected Unit.
    doc.recheck_progress = Some(RecheckProgress {
        last_tick_at: Some(time(f.now)),
        last_attempt_at: Some(time(f.now)),
        last_completed_at: Some(time(f.now)),
        last_failure_at: None,
        last_failure: None,
    });
    doc.items.get_mut(&original.id).unwrap().refetch = Some(refetch_fixture(
        RefetchState::Queued,
        f.now + Duration::seconds(60),
        "next-request",
    ));
    save(&f.root, &doc).unwrap();
    load(&f.root).unwrap();
    let summary = super::summary(&f.root, &Filter::default(), f.now).unwrap();
    assert_eq!(summary["refetch"]["last_completed_at"], time(f.now));
    assert_eq!(summary["refetch"]["worker_active"], false);
    let mut invalid = serde_json::to_value(&refetch).unwrap();
    invalid["state"] = json!("arbitrary-state");
    assert!(serde_json::from_value::<Refetch>(invalid).is_err());
    let mut invalid = serde_json::to_value(&original.observation.source_evidence).unwrap();
    invalid["free_bag"] = json!({"final":true});
    assert!(serde_json::from_value::<SourceEvidence>(invalid).is_err());
    let mut invalid = serde_json::to_value(&evidence).unwrap();
    invalid["finality"] = json!("magic-final");
    assert!(serde_json::from_value::<CorrectionEvidence>(invalid).is_err());
    doc.schema_version = 1;
    save(&f.root, &doc).unwrap();
    assert!(load(&f.root).is_err());
}

#[test]
fn reviewer_b2_r1_reopened_result_remains_readable_and_throttled() {
    for state in [
        CorrectionState::EligibleSettled,
        CorrectionState::WalPending,
        CorrectionState::FinalityPending,
    ] {
        let f = Fixture::new();
        let original = record(&f.root, observed(&f, "2026-09-01", "D"), f.now).unwrap();
        let mut item = original.clone();
        let pending_wal = state == CorrectionState::WalPending;
        let resolved = state == CorrectionState::EligibleSettled;
        let correction = CorrectionEvidence {
            state,
            selected_provider_timestamp: item.observation.timestamp.unwrap(),
            selection_proof_id: "d".repeat(64),
            normal_row_content_sha256: "e".repeat(64),
            row_proof_id: "f".repeat(64),
            response_sha256: "a".repeat(64),
            wal_transaction_id: "1793570400000000000-12345-1".into(),
            wal_receipt_sha256: (!pending_wal).then(|| "b".repeat(64)),
            stored_at: time(f.now),
            settled_at: (!pending_wal).then(|| time(f.now)),
            finality: if resolved {
                FinalityState::Confirmed
            } else {
                FinalityState::Pending
            },
            finality_proof_id: resolved.then(|| "c".repeat(64)),
        };
        item.correction = Some(correction.clone());
        if resolved {
            item.status = Status::ResolvedByProvider;
            item.resolution = Some(ResolutionEvidence {
                resolved_at: time(f.now),
                observation_revision: item.observation_revision,
                raw_row_sha256s: current_hashes(&item),
                correction,
            });
        }
        let mut refetch = refetch_fixture(RefetchState::Completed, f.now, "r-resolved");
        refetch.result = Some(RefetchResult {
            outcome: match state {
                CorrectionState::EligibleSettled => RefetchOutcome::ResolvedByProvider,
                CorrectionState::WalPending => RefetchOutcome::NormalStoredWalPending,
                CorrectionState::FinalityPending => RefetchOutcome::NormalStoredFinalityPending,
            },
            reason: None,
            result_ref: Some(ResultReference {
                request_id: "r-resolved".into(),
                artifact_sha256: "e".repeat(64),
            }),
            response_sha256: Some("a".repeat(64)),
            provider_document_id: Some("f".repeat(64)),
        });
        item.refetch = Some(refetch.clone());
        let mut doc = load(&f.root).unwrap();
        doc.items.insert(item.id.clone(), item.clone());
        save(&f.root, &doc).unwrap();
        load(&f.root).expect("valid reviewer source fixture before recurrence");
        let reopened = record(
            &f.root,
            item.observation.clone(),
            f.now + Duration::seconds(1),
        )
        .expect("bad recurrence persisted");
        assert_eq!(reopened.status, Status::DetectedUnhandled);
        assert!(
            reopened.correction.is_none() && reopened.resolution.is_none(),
            "new bad observation must have no normal evidence"
        );
        assert!(reopened.observation_revision > item.observation_revision);
        let after =
            load(&f.root).expect("record must not write a snapshot rejected by its own loader");
        assert_eq!(
            reopened.refetch.as_ref().unwrap().observation_revision,
            item.observation_revision
        );
        assert_eq!(
            public_item(&f.root, &reopened).unwrap()["refetch_is_current"],
            false
        );
        // Keep current-frame guards and require real old-frame evidence.
        let mut bad = after.clone();
        bad.items
            .get_mut(&reopened.id)
            .unwrap()
            .refetch
            .as_mut()
            .unwrap()
            .observation_revision = reopened.observation_revision;
        save(&f.root, &bad).unwrap();
        assert!(load(&f.root).is_err());
        let mut bad = after.clone();
        bad.events
            .retain(|event| event.kind != EventKind::ObservationSuperseded);
        save(&f.root, &bad).unwrap();
        assert_eq!(
            load(&f.root).unwrap_err().to_string(),
            "refetch_history_missing"
        );
        save(&f.root, &after).unwrap();
        assert!(
            after
                .events
                .iter()
                .any(|e| e.item.observation_revision == item.observation_revision
                    && e.item.correction == item.correction
                    && e.item.resolution.as_ref().map(|r| r.resolved_at.as_str())
                        == item.resolution.as_ref().map(|r| r.resolved_at.as_str())
                    && e.item.refetch.as_ref().map(|r| r.request_id.as_str())
                        == Some("r-resolved")),
            "past result and proofs must remain in history"
        );
        ensure_migrated(&f.root).unwrap();
        let filter = Filter {
            symbol: Some("005930".into()),
            date_from: Some("2026-09-01".into()),
            date_to: Some("2026-09-01".into()),
            ..Default::default()
        };
        assert_eq!(list(&f.root, &filter).unwrap()["total"], 1);
        super::summary(&f.root, &filter, f.now).unwrap();
        assert_eq!(
            reopened.refetch.as_ref().unwrap().last_attempt_at,
            Some(time(f.now))
        );
        let other = record(
            &f.root,
            observed(&f, "2026-09-02", "D"),
            f.now + Duration::seconds(2),
        )
        .unwrap();
        let doc = load(&f.root).unwrap();
        assert_eq!(
            refetch_guard(
                &doc,
                &f.mutation(&other, "op-retry").items,
                f.now + Duration::seconds(59)
            )
            .unwrap_err()
            .to_string(),
            "refetch_cooldown"
        );
        refetch_guard(
            &doc,
            &f.mutation(&other, "op-retry").items,
            f.now + Duration::seconds(60),
        )
        .unwrap();
        mutate(
            &f.root,
            "approve",
            &f.mutation(&reopened, "op-after-recurrence"),
            f.now + Duration::seconds(60),
        )
        .unwrap();
        load(&f.root).expect("follow-up mutation stays readable");
    }
}

#[test]
fn wmy_bad_rows_classify_view_approve_revoke_and_queue_without_send() {
    for period in ["W", "M", "Y"] {
        let f = Fixture::new();
        let o = observed(&f, "2025-01-02", period);
        let mut proof = crate::candle_ingestion::ProviderProof {
            provider: "kis".into(), endpoint_tr: "FHKST03010100".into(),
            response_hash: o.response_sha256.clone(),
            raw_response: std::fs::read_to_string(Path::new(&f.root).join(&o.raw_response_ref)).unwrap(),
            response_at: time(f.now), http_status: 200, ..Default::default()
        };
        let coordinate = ingestion::Coordinate { market:"kr", venue:"krx", session:"J", symbol:"005930", period };
        let page = ingestion::classify(&f.root, "wmy-raw", &coordinate, &mut proof, None, |ts| Ok(Some(ts)), f.now, false).unwrap();
        let id = page.labels[0].bad_item_id.as_ref().unwrap();
        let item = load(&f.root).unwrap().items[id].clone();
        let view = list(&f.root, &Filter { period:Some(period.into()), symbol:Some("005930".into()), ..Default::default() }).unwrap();
        assert_eq!(view["total"],1);
        assert_eq!(view["items"][0]["period"],period);
        assert!(page.rows.is_empty(), "invalid rows never become candles");
        let approved = mutate(&f.root,"approve",&f.mutation(&item,"op-wmy-approve"),f.now).unwrap().items[id].clone();
        assert_eq!(approved.status,Status::ApprovedExcluded);
        let revoked = mutate(&f.root,"revoke",&f.mutation(&approved,"op-wmy-revoke"),f.now).unwrap().items[id].clone();
        refetch_guard(&load(&f.root).unwrap(),&f.mutation(&revoked,"op-wmy-recheck").items,f.now).unwrap();
        let _owner=crate::series_ledger_store::test_owner(Path::new(&f.root));
        crate::collection_targets::test_admit(Path::new(&f.root), &["005930"], &[]);
        let state=crate::state::EngineState {
            candles:crate::candle::CandleStore::new(),
            historical_candles:crate::historical_reader::HistoricalCandleCache::new(),
            http:reqwest::Client::new(),ls_auth:None,
            candle_ingestion:std::sync::Arc::new(crate::candle_ingestion::CandleIngestionService::open(&f.root).unwrap()),
            data_root:f.root.clone(),gateway_internal_url:"http://127.0.0.1:1".into(),
            backtest_jobs:crate::backtester::JobStore::new(),
        };
        let registered=recheck::register(&state,&f.mutation(&revoked,"op-wmy-recheck"),false,f.now).unwrap();
        let request_id=registered["items"][0]["request_id"].as_str().unwrap();
        let service=&state.candle_ingestion;
        let requests=service.snapshot();
        assert_eq!(requests[0].key.timeframe,period);
        assert_eq!(requests[0].required_start_ts,o.timestamp);
        assert_eq!(requests[0].required_end_ts,o.timestamp);
        assert_eq!(requests[0].state,crate::candle_ingestion::RequestState::Queued);
        assert!(service.badrow_jobs()[request_id].reservations.is_empty());
    }
}

#[tokio::test]
async fn b26_off_minute_refetch_blocks_queue_and_send_but_replays_pending() {
    use crate::candle_ingestion::{ingest_one, CandleIngestionService, ProviderProof};
    use crate::collection_targets::{self, Market};
    use std::sync::Arc;

    let f = Fixture::new();
    let root = Path::new(&f.root);
    let _owner = crate::series_ledger_store::test_owner(root);
    collection_targets::test_admit(root, &[], &["AAPL"]);
    // This refetch fixture asserts the legacy `{symbol}.csv` coordinate; an
    // existing legacy CSV keeps it on `LegacyV0` (D511 initializes only empty).
    let anchor = root.join("candle-store/us/D/SEED.csv");
    std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
    std::fs::write(&anchor, "1786060800,1,2,0.5,1.5,10\n").unwrap();
    let set_enabled = |enabled| {
        let mut policy = collection_targets::load(&f.root, Market::Us).unwrap();
        policy.schema_version = 2;
        policy.symbol_minute_overrides.insert("AAPL".into(), enabled);
        std::fs::write(collection_targets::path(&f.root, Market::Us), serde_json::to_vec(&policy).unwrap()).unwrap();
    };
    let response = |high: &str| json!({
        "rsp_cd": "00000", "g3203OutBlock": {},
        "g3203OutBlock1": [{"date":"20260909","loctime":"093500","open":"100","high":high,"low":"90","close":"105","exevol":10,"amount":1050}]
    });
    let raw = response("1").to_string();
    let mut proof = ProviderProof {
        provider: "ls".into(), endpoint_tr: "g3203".into(),
        response_hash: crate::candle_csv::sha(raw.as_bytes()), raw_response: raw,
        response_at: time(f.now), http_status: 200, ..Default::default()
    };
    let coordinate = ingestion::Coordinate { market: "us", venue: "us", session: "regular", symbol: "AAPL", period: "5m" };
    let page = ingestion::classify(
        &f.root, "off-minute", &coordinate, &mut proof, None,
        |ts| Ok(Some(ts - 300)), f.now, false,
    ).unwrap();
    let id = page.labels[0].bad_item_id.as_ref().unwrap();
    let mut doc = load(&f.root).unwrap();
    doc.items.get_mut(id).unwrap().next_check_at = Some(time(f.now));
    save(&f.root, &doc).unwrap();
    assert!(recheck::due(&doc.items[id], f.now));
    let mutation = f.mutation(&doc.items[id], "op-off-minute");

    let calls = Arc::new(AtomicU64::new(0));
    let seen = calls.clone();
    let app = axum::Router::new().route("/v2/execute", axum::routing::post(
        move |axum::Json(request): axum::Json<Value>| {
            seen.fetch_add(1, Ordering::SeqCst);
            async move {
                axum::Json(json!({"request_id":request["request_id"], "tr":request["tr"],
                    "status":200, "headers":{"tr_cont":"N"}, "payload":response("110"),
                    "sent_at":Utc::now().to_rfc3339(),"attempts":1,"result":"success",
                    "outcome_unknown":false,"error":null}))
            }
        },
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut state = crate::state::EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(), ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&url)),
        candle_ingestion: Arc::new(CandleIngestionService::open(&f.root).unwrap()),
        data_root: f.root.clone(), gateway_internal_url: url,
        backtest_jobs: crate::backtester::JobStore::new(),
    };
    set_enabled(false);
    let error = recheck::register(&state, &mutation, false, f.now).unwrap_err();
    assert_eq!(crate::collection_targets::not_collected_reason(&error), Some("분봉 수집 꺼짐"));
    recheck::tick_once(&state, f.now).unwrap();
    assert!(state.candle_ingestion.snapshot().is_empty());
    assert!(state.candle_ingestion.badrow_jobs().is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    set_enabled(true);
    recheck::tick_once(&state, f.now).unwrap();
    let request = state.candle_ingestion.dispatch_next().unwrap().unwrap();
    assert!(state.candle_ingestion.badrow_jobs()[&request.request_id].automatic);
    set_enabled(false);
    let error = ingest_one(&state, &request).await.unwrap_err();
    assert_eq!(crate::collection_targets::not_collected_reason(&error), Some("분봉 수집 꺼짐"));
    assert!(state.candle_ingestion.badrow_jobs()[&request.request_id].reservations.is_empty());
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    set_enabled(true);
    assert!(ingest_one(&state, &request).await.unwrap().complete);
    assert!(state.candle_ingestion.badrow_jobs()[&request.request_id].pending.is_some());
    let csv = root.join("candle-store/us/5m/AAPL.csv");
    let before = std::fs::read(&csv).unwrap();
    assert!(!before.is_empty());

    set_enabled(false);
    state.candle_ingestion = Arc::new(CandleIngestionService::open(&f.root).unwrap());
    let replay = state.candle_ingestion.dispatch_next().unwrap().unwrap();
    assert_eq!(replay.request_id, request.request_id);
    assert!(ingest_one(&state, &replay).await.unwrap().complete);
    assert_eq!(std::fs::read(csv).unwrap(), before);
    assert_eq!(state.candle_ingestion.badrow_jobs()[&request.request_id].reservations.len(), 1);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    server.abort();
}

#[test]
fn degate_i_fresh_install_initializes_empty_then_quarantines_observed_bad_row() {
    let root_dir = crate::test_temp::TestTempDir::new("badrow-fresh");
    let root = root_dir.to_path_buf();
    std::fs::create_dir_all(&root).unwrap();
    let r = root.to_str().unwrap();
    ensure_migrated(r).unwrap();
    let doc = load(r).unwrap();
    assert!(doc.items.is_empty() && doc.events.is_empty());
    let (hash, _) = crate::candle_store::kis_reimport::initial_bad_row_seed().unwrap();
    assert_eq!(doc.seed_migration.count, 0);
    assert_eq!(doc.seed_migration.seed_sha256, hash);
    let before = (std::fs::read(path(r)).unwrap(), std::fs::read(marker(r)).unwrap());
    ensure_migrated(r).unwrap();
    assert_eq!(before, (std::fs::read(path(r)).unwrap(), std::fs::read(marker(r)).unwrap()));
    let raw = json!({"rt_cd":"0", "output2":[
        {"stck_bsop_date":"20250303", "stck_oprc":"100", "stck_hgpr":"110", "stck_lwpr":"90", "stck_clpr":"105", "acml_vol":"2"},
        {"stck_bsop_date":"20250305", "stck_oprc":"100", "stck_hgpr":"80", "stck_lwpr":"90", "stck_clpr":"103", "acml_vol":"3"}
    ]}).to_string();
    let now = Utc::now();
    let mut proof = crate::candle_ingestion::ProviderProof { provider:"kis".into(), endpoint_tr:"FHKST03010100".into(),
        response_hash:crate::candle_csv::sha(raw.as_bytes()), raw_response:raw.clone(), response_at:time(now), http_status:200, ..Default::default() };
    let coordinate = ingestion::Coordinate { market:"kr",venue:"krx",session:"J",symbol:"005930",period:"D" };
    let page = ingestion::classify(r,"fresh-install",&coordinate,&mut proof,None,|ts|Ok(Some(ts)),now,false).unwrap();
    assert_eq!((page.rows.len(),page.labels.len()), (1,2));
    assert_eq!(page.rows[0].close,105.);
    let doc = load(r).unwrap();
    assert_eq!(doc.items.len(),1);
    assert_eq!(doc.items.values().next().unwrap().status,Status::DetectedUnhandled);
    assert_eq!(std::fs::read_to_string(root.join(proof.raw_response_ref)).unwrap(),raw);
    let before = (std::fs::read(path(r)).unwrap(),std::fs::read(marker(r)).unwrap());
    ensure_migrated(r).unwrap();
    assert_eq!(before,(std::fs::read(path(r)).unwrap(),std::fs::read(marker(r)).unwrap()));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn degate_i_empty_source_directory_is_fresh_install() {
    let base_dir = crate::test_temp::TestTempDir::new("badrow-empty-source");
    let base = base_dir.to_path_buf();
    let root = base.join("core");
    std::fs::create_dir_all(&root).unwrap();
    // docker-compose bind-mounts the sibling even on a brand-new installation,
    // so its presence alone must not be read as an old reimport.
    std::fs::create_dir_all(base.join("core-kis-reimport")).unwrap();
    let r = root.to_str().unwrap();
    ensure_migrated(r).unwrap();
    let doc = load(r).unwrap();
    assert_eq!(doc.seed_migration.count, 0);
    assert!(doc.items.is_empty());
    assert!(doc.events.is_empty());
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn degate_i_existing_source_directory_missing_seed_file_fails() {
    let base_dir = crate::test_temp::TestTempDir::new("badrow-missing");
    let base = base_dir.to_path_buf();
    let root = base.join("core");
    std::fs::create_dir_all(&root).unwrap();
    // A nonempty source directory is an old reimport; the 18 raw files must be
    // verified and this empty one fails closed.
    std::fs::create_dir_all(base.join("core-kis-reimport/run-1")).unwrap();
    let r = root.to_str().unwrap();
    assert!(ensure_migrated(r).unwrap_err().to_string().contains("seed_raw_unavailable"));
    assert!(!path(r).exists() && !marker(r).exists());
    std::fs::remove_dir_all(base).unwrap();
}

fn us_observed(f: &Fixture, symbol: &str, key: Option<String>, date: &str) -> Observation {
    let mut o = f.item().observation;
    o.market = "us".into();
    o.venue = "us".into();
    o.session = "regular".into();
    o.provider = "ls".into();
    o.tr_id = "g3204".into();
    o.price_basis = "adjusted".into();
    o.symbol = symbol.into();
    o.period = "D".into();
    o.security_key = key;
    o.date = Some(date.into());
    o.timestamp = Some(
        NaiveDate::parse_from_str(date, "%Y-%m-%d")
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp(),
    );
    o.raw_row = json!({"date": date.replace('-', ""), "open": "broken", "high": "110", "low": "90", "close": "105", "volume": "1"});
    o.row_hash_version = "kis-raw-row-strings-v1".into();
    o.raw_row_sha256 = row_hash(&o.raw_row, &o.row_hash_version).unwrap();
    let raw = serde_json::to_string(&json!({"rsp_cd": "00000", "g3204OutBlock1": [o.raw_row]})).unwrap();
    o.response_sha256 = crate::candle_csv::sha(raw.as_bytes());
    o.raw_response_ref = format!("candle-ingestion/provider-raw/{}.json", o.response_sha256);
    o.source_evidence.response_sha256 = o.response_sha256.clone();
    o.source_evidence.raw_response_ref = o.raw_response_ref.clone();
    crate::candle_provenance::immutable(&Path::new(&f.root).join(&o.raw_response_ref), &raw).unwrap();
    o
}

#[test]
fn b33b_s2d_badrow_security_key_isolation_and_prefix_fail_closed() {
    let f = Fixture::new();
    let old_key = "cik-0001500435__sym-GPRO__g-001".to_string();
    let new_key = "cik-0001500435__sym-GPRO__g-002".to_string();
    let old = us_observed(&f, "GPRO", Some(old_key.clone()), "2026-10-20");
    let new = us_observed(&f, "GPRO", Some(new_key.clone()), "2026-10-20");

    // Two lives of one ticker never collapse to one item identity.
    assert_ne!(identity(&old).unwrap(), identity(&new).unwrap());
    assert_ne!(coordinate_key(&old), coordinate_key(&new));
    let old_path = canonical_path(&f.root, &old).unwrap();
    let new_path = canonical_path(&f.root, &new).unwrap();
    assert_ne!(old_path, new_path);
    assert!(old_path
        .to_string_lossy()
        .ends_with(&format!("candle-store/us/by-id/D/{old_key}.csv")));

    let mut overlength = old.clone();
    overlength.security_key = Some(format!("{old_key}{}", "0".repeat(64)));
    assert_eq!(
        validate_observation(&overlength).unwrap_err().to_string(),
        "invalid_security_key"
    );

    let item_old = record(&f.root, old.clone(), f.now).unwrap();
    let item_new = record(&f.root, new.clone(), f.now).unwrap();
    assert_ne!(item_old.id, item_new.id);
    let old_filter = Filter { security_key: Some(old_key.clone()), ..Default::default() };
    let new_filter = Filter { security_key: Some(new_key.clone()), ..Default::default() };
    let old_list = list(&f.root, &old_filter).unwrap();
    let new_list = list(&f.root, &new_filter).unwrap();
    assert_eq!(old_list["total"], 1);
    assert_eq!(old_list["items"][0]["id"], json!(item_old.id));
    assert_eq!(new_list["total"], 1);
    assert_eq!(new_list["items"][0]["id"], json!(item_new.id));
    assert_eq!(new_list["items"][0]["security_key"], json!(new_key));

    // Approving the old life's row cannot touch the new life.
    let approved = mutate(&f.root, "approve", &f.mutation(&item_old, "op-b33b-s2d"), f.now).unwrap();
    assert_eq!(approved.items[&item_old.id].status, Status::ApprovedExcluded);
    let after = load(&f.root).unwrap();
    assert_eq!(after.items[&item_new.id].status, Status::DetectedUnhandled);
    assert_eq!(canonical_path(&f.root, &new).unwrap(), new_path);

    // Under a by-id store a US observation without a key must fail closed.
    let marker = crate::us_ticker_identity::coords::layout_marker_path(&f.root);
    std::fs::create_dir_all(marker.parent().unwrap()).unwrap();
    std::fs::write(
        &marker,
        json!({"schema_version": 1, "layout_marker": "us_by_id_v1", "active_generation": "g1"}).to_string(),
    )
    .unwrap();
    let mut no_key = old.clone();
    no_key.security_key = None;
    assert!(canonical_path(&f.root, &no_key).is_err());
}
