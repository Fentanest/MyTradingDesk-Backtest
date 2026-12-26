use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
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

#[cfg(test)]
pub(crate) fn seed_us_period_bad_row(
    root: &str,
    symbol: &str,
    period: &str,
    security_key: Option<&str>,
    date_yyyymmdd: &str,
) {
    let raw = json!({
        "rsp_cd": "00000",
        "g3204OutBlock1": [{
            "date": date_yyyymmdd,
            "open": "broken",
            "high": "110",
            "low": "90",
            "close": "105",
            "volume": "1"
        }]
    })
    .to_string();
    let response_at = format!(
        "{}-{}-{}T20:00:00Z",
        &date_yyyymmdd[0..4],
        &date_yyyymmdd[4..6],
        &date_yyyymmdd[6..8]
    );
    let mut proof = crate::candle_ingestion::ProviderProof {
        provider: "ls".into(),
        endpoint_tr: "g3204".into(),
        response_hash: crate::candle_csv::sha(raw.as_bytes()),
        raw_response: raw,
        response_at,
        http_status: 200,
        ..Default::default()
    };
    let page = ingestion::classify_with_key(
        root,
        "bt138-badrow",
        &ingestion::Coordinate {
            market: "us",
            venue: "us",
            session: "regular",
            symbol,
            period,
        },
        security_key,
        &mut proof,
        None,
        |ts| Ok(Some(ts)),
        Utc::now(),
        false,
    )
    .expect("seed US period bad row");
    assert!(page
        .labels
        .iter()
        .any(|label| label.bad_item_id.is_some()));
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
    _temp: crate::test_temp::TestTempDir,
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
        let temp = crate::test_temp::TestTempDir::new("badrow-u1");
        let root = temp.as_str().to_owned();
        let now = DateTime::parse_from_rfc3339("2026-11-02T02:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let s = Self {
            root,
            now,
            _temp: temp,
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

    clear_snapshot_cache_entry(&f.root);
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
    clear_snapshot_cache_entry(&f.root);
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

fn l9_us_bad_observation(root: &str, symbol: &str, date: &str) -> Observation {
    let raw_row = json!({
        "date": date.replace('-', ""),
        "open": "broken",
        "high": "110",
        "low": "90",
        "close": "105",
        "volume": "1"
    });
    let row_hash_version = KIS_HASH.to_owned();
    let raw_row_sha256 = row_hash(&raw_row, &row_hash_version).unwrap();
    let raw = serde_json::to_string(&json!({"rsp_cd": "00000", "g3204OutBlock1": [raw_row]})).unwrap();
    let response_sha256 = crate::candle_csv::sha(raw.as_bytes());
    let raw_response_ref = format!("candle-ingestion/provider-raw/{response_sha256}.json");
    crate::candle_provenance::immutable(&Path::new(root).join(&raw_response_ref), &raw).unwrap();
    let ts = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let provider_document_id = crate::candle_csv::sha(format!("ls-doc-{symbol}-{date}").as_bytes());
    Observation {
        market: "us".into(),
        venue: "us".into(),
        session: "regular".into(),
        symbol: symbol.into(),
        period: "D".into(),
        provider: "ls".into(),
        tr_id: "g3204".into(),
        price_basis: "adjusted".into(),
        date: Some(date.into()),
        timestamp: Some(ts),
        raw_row,
        row_hash_version,
        raw_row_sha256,
        response_sha256: response_sha256.clone(),
        raw_response_ref: raw_response_ref.clone(),
        provider_document_id: provider_document_id.clone(),
        row_index: Some(0),
        source_evidence: SourceEvidence {
            run_id: None,
            request_id: Some("l9-fixture".into()),
            coordinate_index: None,
            page_index: 0,
            raw_response_ref,
            response_sha256,
            provider_document_id,
        },
        violation_kinds: vec!["invalid_ohlcv".into()],
        problem_fields: vec!["open".into()],
        parsed_ohlcv: ParsedOhlcv {
            open: None,
            high: Some(110.0),
            low: Some(90.0),
            close: Some(105.0),
            volume: Some(1.0),
        },
        security_key: None,
    }
}

#[test]
fn l9_summary_returns_last_confirmed_on_transient_busy_and_never_masks_real_faults() {
    let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    initialize(&root);
    let now = DateTime::parse_from_rfc3339("2026-10-25T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let obs = l9_us_bad_observation(&root, "AAPL", "2026-09-02");
    record(&root, obs.clone(), now).unwrap();
    let csv_path = canonical_path(&root, &obs).unwrap();
    let coord = crate::candle_wal::coordinate(&root, &csv_path).unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 9, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let rows = vec![crate::candle_csv::Row::legacy(crate::candle::Candle::new(
        day, 100.0, 101.0, 99.0, 100.0, 10.0,
    ))];
    {
        let permit = owner.try_new_write().unwrap();
        let lock = crate::backfill_util::file_lock(&csv_path);
        let _csv = lock.try_lock().unwrap();
        crate::candle_wal::commit_new(&permit, &root, &csv_path, &rows).unwrap();
    }
    let filter = Filter {
        market: Some("us".into()),
        ..Default::default()
    };

    // (a) Cold start with parser occupied: no prior confirmed summary -> MUST fail closed.
    {
        let _parse = owner.parse.lock().unwrap();
        assert!(
            summary(&root, &filter, now).is_err(),
            "cold summary under GenerationBusy must fail closed"
        );
    }

    // First confirmed summary populates VERIFIED_COORDINATE_RECEIPTS and LAST_CONFIRMED_SUMMARY.
    crate::candle_wal::VERIFIED_RECEIPT_HITS.with(|c| c.set(0));
    crate::candle_wal::VERIFIED_RECEIPT_MISSES.with(|c| c.set(0));
    let confirmed = summary(&root, &filter, now).unwrap();
    assert_eq!(confirmed["unhandled_count"], 1);
    assert_eq!(confirmed["unhandled_gap_count"], 1);
    // `commit_new` seeds the exact verified receipt for its own committed
    // coordinate, so the first summary either reuses that seeded receipt (hit)
    // or verifies it once (miss); either way exactly one receipt check occurs.
    assert_eq!(
        crate::candle_wal::VERIFIED_RECEIPT_HITS.with(|c| c.get())
            + crate::candle_wal::VERIFIED_RECEIPT_MISSES.with(|c| c.get()),
        1
    );

    // Warm summary hits VERIFIED_COORDINATE_RECEIPTS without reparsing the coordinate JSON.
    crate::candle_wal::VERIFIED_RECEIPT_HITS.with(|c| c.set(0));
    crate::candle_wal::VERIFIED_RECEIPT_MISSES.with(|c| c.set(0));
    assert_eq!(summary(&root, &filter, now).unwrap(), confirmed);
    crate::candle_wal::VERIFIED_RECEIPT_HITS.with(|c| assert_eq!(c.get(), 1));
    crate::candle_wal::VERIFIED_RECEIPT_MISSES.with(|c| assert_eq!(c.get(), 0));

    // Transient GenerationBusy after confirmation -> returns last confirmed summary.
    {
        let _parse = owner.parse.lock().unwrap();
        let fallback = summary(&root, &filter, now).unwrap();
        assert_eq!(fallback, confirmed);
    }

    // 1-byte tampering of series/<xx>/<hash>.json -> SHA-256 misses receipt cache -> Err(recovery_conflict).
    let payload_path = {
        let view = owner.try_read_view().unwrap();
        let entry = view.metadata_entry(&coord).unwrap().unwrap();
        Path::new(&root)
            .join(crate::series_ledger_store::paths::NAMESPACE)
            .join(entry.payload_ref)
    };
    let original_payload = std::fs::read(&payload_path).unwrap();
    let mut tampered = original_payload.clone();
    let idx = tampered
        .iter()
        .position(|&b| b == b'2')
        .unwrap_or(tampered.len() - 1);
    tampered[idx] = if tampered[idx] == b'2' { b'3' } else { b'2' };
    std::fs::write(&payload_path, &tampered).unwrap();
    crate::candle_wal::VERIFIED_RECEIPT_MISSES.with(|c| c.set(0));
    let tamper_err = summary(&root, &filter, now).unwrap_err();
    assert!(
        format!("{tamper_err:#}").contains("recovery_conflict"),
        "tampered coordinate payload must fail with recovery_conflict, got: {tamper_err:#}"
    );
    crate::candle_wal::VERIFIED_RECEIPT_MISSES.with(|c| assert_eq!(c.get(), 1));
    std::fs::write(&payload_path, &original_payload).unwrap();
    assert_eq!(summary(&root, &filter, now).unwrap(), confirmed);

    // B1 regression: stalled/failed projection_pending entries without an active
    // commit guard must fail closed (never masked by LAST_CONFIRMED_SUMMARY),
    // while an actively executing commit guard is treated as transient contention.
    {
        let active_commit = owner.begin_active_commit(&coord);
        owner.set_projection_pending(&coord, Some("projection_incomplete"));
        assert_eq!(summary(&root, &filter, now).unwrap(), confirmed);
        drop(active_commit);
        // Active writer exited leaving projection_incomplete behind -> MUST fail closed.
        let stalled_err = summary(&root, &filter, now).unwrap_err();
        assert!(
            format!("{stalled_err:#}").contains("recovery_pending"),
            "stalled projection_incomplete without active writer must fail closed: {stalled_err:#}"
        );
        owner.set_projection_pending(&coord, None);
        assert_eq!(summary(&root, &filter, now).unwrap(), confirmed);
    }
    for reason in ["projection_incomplete", "writer_busy", "generation_busy"] {
        owner.set_projection_pending(&coord, Some(reason));
        let pending_err = summary(&root, &filter, now).unwrap_err();
        assert!(
            format!("{pending_err:#}").contains("recovery_pending"),
            "inactive {reason} pending state must fail closed, got: {pending_err:#}"
        );
        owner.set_projection_pending(&coord, None);
        assert_eq!(summary(&root, &filter, now).unwrap(), confirmed);
    }

    // (b) Damaged WAL while LAST_CONFIRMED_SUMMARY is warm -> MUST fail with recovery_conflict.
    let wal_file = crate::candle_wal::wal_path(&root, &coord);
    let original_wal = std::fs::read(&wal_file).unwrap();
    std::fs::write(&wal_file, b"damaged wal bytes").unwrap();
    let wal_err = summary(&root, &filter, now).unwrap_err();
    assert!(
        format!("{wal_err:#}").contains("recovery_conflict"),
        "damaged WAL must never be masked by LAST_CONFIRMED_SUMMARY: {wal_err:#}"
    );
    std::fs::write(&wal_file, &original_wal).unwrap();
    assert_eq!(summary(&root, &filter, now).unwrap(), confirmed);

    // (c) Corrupt state.json while LAST_CONFIRMED_SUMMARY is warm -> MUST fail closed.
    std::fs::write(path(&root), b"{not valid json").unwrap();
    assert!(
        summary(&root, &filter, now).is_err(),
        "corrupt state.json must never be masked by LAST_CONFIRMED_SUMMARY"
    );
}

#[test]
fn l9_realistic_scale_us_summary_reuses_read_view_and_receipt_cache() {
    use crate::data_integrity_ledger::{
        EligibilityEvidence, ReconcileLimits, SeriesDateEntry, SeriesDateLedger, SeriesDateState,
        SeriesLedgerSeries, SeriesScanStats,
    };
    const COORD_COUNT: usize = 183;
    const DATES_PER_SERIES: usize = 200;

    let root_dir = crate::test_temp::TestTempDir::new("l9-scale-183");
    let root = root_dir.as_str().to_owned();
    let _owner = crate::series_ledger_store::test_owner(&root);
    initialize(&root);
    let now = DateTime::parse_from_rfc3339("2026-10-25T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);

    let start_date = NaiveDate::from_ymd_opt(2020, 1, 2).unwrap();
    let sample_dates: Vec<SeriesDateEntry> = (0..DATES_PER_SERIES)
        .map(|d| {
            let day = start_date + Duration::days(d as i64);
            let ymd = day.format("%Y%m%d").to_string();
            SeriesDateEntry {
                provider_bad_rows: Vec::new(),
                trading_date: ymd.clone(),
                state: SeriesDateState::Complete,
                expected: true,
                attempt_count: 1,
                next_retry_at: None,
                last_error_class: None,
                proof_id: format!("proof-{ymd}-{}", "a".repeat(24)),
                request_hash: "b".repeat(64),
                calendar_proof_id: format!("cal:us:regular:{ymd}"),
                observed_rows: 1,
                observed_rows_hash: "c".repeat(64),
                proof_kind: "canonical_rows".into(),
            }
        })
        .collect();

    let mut series_list = Vec::with_capacity(COORD_COUNT);
    let mut doc = load(&root).unwrap();
    let csv_day_ts = NaiveDate::from_ymd_opt(2026, 9, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let csv_body = format!("{csv_day_ts},100,101,99,100,10\n");
    let csv_sha = crate::candle_csv::sha(csv_body.as_bytes());
    let mut wal_targets = Vec::with_capacity(COORD_COUNT);

    for i in 0..COORD_COUNT {
        let sym = format!("US{:03}", i);
        let obs = l9_us_bad_observation(&root, &sym, "2026-09-02");
        let id = identity(&obs).unwrap();
        doc.items.insert(
            id.clone(),
            Item {
                id,
                revision: 1,
                observation_revision: 1,
                observation: obs.clone(),
                conflicting_observations: Vec::new(),
                status: Status::DetectedUnhandled,
                decision: None,
                first_detected_at: time(now),
                last_seen_at: time(now),
                seen_count: 1,
                last_checked_at: Some(time(now)),
                next_check_at: None,
                refetch: None,
                correction: None,
                resolution: None,
            },
        );
        let csv_path = canonical_path(&root, &obs).unwrap();
        std::fs::create_dir_all(csv_path.parent().unwrap()).unwrap();
        std::fs::write(&csv_path, &csv_body).unwrap();
        let store_ref = crate::candle_wal::coordinate(&root, &csv_path).unwrap();
        let ident = crate::data_integrity_ledger::series_identity_for_store_ref(&store_ref)
            .expect("valid US store_ref");
        series_list.push(SeriesLedgerSeries {
            asset: ident.asset,
            market: ident.market,
            venue: ident.venue,
            symbol: ident.symbol,
            timeframe: ident.timeframe,
            eligibility: EligibilityEvidence {
                listing_start_date: Some("20200102".into()),
                listing_start_proof: "fixture".into(),
                listing_end_date: None,
                listing_end_proof: String::new(),
                eligibility_start_date: "20200102".into(),
                eligibility_start_proof: "fixture".into(),
                eligibility_end_date: None,
                eligibility_end_proof: String::new(),
            },
            store_ref: store_ref.clone(),
            dates: sample_dates.clone(),
        });
        wal_targets.push(store_ref);
    }
    doc.revision += 1;
    save(&root, &doc).unwrap();

    let ledger = SeriesDateLedger {
        schema_version: 1,
        reconciled_at: time(now),
        window_start: "20200102".into(),
        window_end: "20261231".into(),
        scan_complete: true,
        stats: SeriesScanStats {
            files_discovered: COORD_COUNT,
            series_scanned: COORD_COUNT,
            bytes_read: (COORD_COUNT * csv_body.len()) as u64,
            entries_written: COORD_COUNT * DATES_PER_SERIES,
            limits: ReconcileLimits::from_env(),
        },
        series: series_list,
    };
    crate::series_ledger_store::test_materialize_physical(Path::new(&root), &ledger);
    for store_ref in &wal_targets {
        let tx = format!("synthetic:{store_ref}");
        crate::candle_wal::test_write_settled_wal(&root, store_ref, &tx, &csv_sha);
    }

    let filter = Filter {
        market: Some("us".into()),
        ..Default::default()
    };

    // Cold summary: decodes all 183 multi-hundred-KB series/*.json payloads once.
    crate::series_ledger_store::reader::TEST_READ_VIEW_OPENS.with(|c| c.set(0));
    crate::series_ledger_store::reader::TEST_COORDINATE_DECODES.with(|c| c.set(0));
    crate::candle_wal::VERIFIED_RECEIPT_HITS.with(|c| c.set(0));
    crate::candle_wal::VERIFIED_RECEIPT_MISSES.with(|c| c.set(0));
    let cold_start = std::time::Instant::now();
    let cold = summary(&root, &filter, now).unwrap();
    let cold_elapsed = cold_start.elapsed();
    assert_eq!(cold["unhandled_count"], COORD_COUNT);
    assert_eq!(cold["unhandled_gap_count"], COORD_COUNT);
    crate::candle_wal::VERIFIED_RECEIPT_MISSES.with(|c| assert_eq!(c.get(), COORD_COUNT));
    crate::candle_wal::VERIFIED_RECEIPT_HITS.with(|c| assert_eq!(c.get(), 0));
    let cold_read_view_opens = crate::series_ledger_store::reader::TEST_READ_VIEW_OPENS.with(|c| c.get());
    let cold_coordinate_decodes = crate::series_ledger_store::reader::TEST_COORDINATE_DECODES.with(|c| c.get());
    assert_eq!(cold_read_view_opens, 1, "one ReadView must be shared across all coordinates");
    assert_eq!(cold_coordinate_decodes, COORD_COUNT);

    // Warm summary: 0 full coordinate JSON decodes, 183 streaming SHA-256 receipt hits.
    crate::series_ledger_store::reader::TEST_READ_VIEW_OPENS.with(|c| c.set(0));
    crate::series_ledger_store::reader::TEST_COORDINATE_DECODES.with(|c| c.set(0));
    crate::candle_wal::VERIFIED_RECEIPT_HITS.with(|c| c.set(0));
    crate::candle_wal::VERIFIED_RECEIPT_MISSES.with(|c| c.set(0));
    let warm_start = std::time::Instant::now();
    let warm = summary(&root, &filter, now).unwrap();
    let warm_elapsed = warm_start.elapsed();
    assert_eq!(warm, cold);
    crate::candle_wal::VERIFIED_RECEIPT_HITS.with(|c| assert_eq!(c.get(), COORD_COUNT));
    crate::candle_wal::VERIFIED_RECEIPT_MISSES.with(|c| assert_eq!(c.get(), 0));
    let warm_read_view_opens = crate::series_ledger_store::reader::TEST_READ_VIEW_OPENS.with(|c| c.get());
    let warm_coordinate_decodes = crate::series_ledger_store::reader::TEST_COORDINATE_DECODES.with(|c| c.get());
    assert_eq!(warm_read_view_opens, 1, "warm summary must reuse a single ReadView");
    assert_eq!(warm_coordinate_decodes, 0, "warm summary must not decode full coordinate JSON");
    let total_payload_bytes: u64 = wal_targets
        .iter()
        .map(|store_ref| {
            let rel = crate::series_ledger_store::paths::payload_ref(&"a".repeat(64), store_ref);
            std::fs::metadata(
                Path::new(&root)
                    .join(crate::series_ledger_store::paths::NAMESPACE)
                    .join(rel),
            )
            .unwrap()
            .len()
        })
        .sum();
    eprintln!(
        "l9_realistic_scale_us_summary: coords={COORD_COUNT} dates_per_series={DATES_PER_SERIES} payload_total_bytes={total_payload_bytes} cold_ms={} warm_ms={} cold_read_view_opens={} warm_read_view_opens={} cold_coordinate_decodes={} warm_coordinate_decodes={}",
        cold_elapsed.as_millis(),
        warm_elapsed.as_millis(),
        cold_read_view_opens,
        warm_read_view_opens,
        cold_coordinate_decodes,
        warm_coordinate_decodes,
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn l9_concurrent_us_kr_writes_and_summary_polling_zero_busy_errors() {
    use std::sync::atomic::{AtomicBool, AtomicUsize};

    let (_fixture, _owner, root) = crate::series_ledger_store::test_empty_physical_store();
    initialize(&root);
    let now = DateTime::parse_from_rfc3339("2026-10-25T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let day = NaiveDate::from_ymd_opt(2026, 9, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    // Anchor legacy US path layout so us_candle_store::merge_write writes candle-store/us/D/{sym}.csv.
    let anchor = Path::new(&root).join("candle-store/us/D/SEED.csv");
    std::fs::create_dir_all(anchor.parent().unwrap()).unwrap();
    std::fs::write(&anchor, format!("{day},10,11,9,10,1\n")).unwrap();

    // Seed US bad rows for symbols that will also be concurrently written.
    for i in 0..4 {
        let obs = l9_us_bad_observation(&root, &format!("USW{i}"), "2026-09-02");
        record(&root, obs, now).unwrap();
    }
    // Warm confirmed summaries for both US and KR before concurrent stress.
    let us_filter = Filter {
        market: Some("us".into()),
        ..Default::default()
    };
    let kr_filter = Filter {
        market: Some("kr".into()),
        ..Default::default()
    };
    summary(&root, &us_filter, now).unwrap();
    summary(&root, &kr_filter, now).unwrap();

    let stop = Arc::new(AtomicBool::new(false));
    let summary_errors = Arc::new(AtomicUsize::new(0));
    let summary_polls = Arc::new(AtomicUsize::new(0));

    let poller = {
        let root = root.clone();
        let stop = stop.clone();
        let summary_errors = summary_errors.clone();
        let summary_polls = summary_polls.clone();
        tokio::task::spawn_blocking(move || {
            let us_f = Filter {
                market: Some("us".into()),
                ..Default::default()
            };
            let kr_f = Filter {
                market: Some("kr".into()),
                ..Default::default()
            };
            while !stop.load(Ordering::Relaxed) {
                for f in [&us_f, &kr_f] {
                    summary_polls.fetch_add(1, Ordering::Relaxed);
                    if let Err(err) = summary(&root, f, now) {
                        eprintln!("concurrent summary error: {err:#}");
                        summary_errors.fetch_add(1, Ordering::Relaxed);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        })
    };

    let bars = vec![
        crate::candle::Candle::new(day, 100.0, 105.0, 98.0, 103.0, 50.0),
        crate::candle::Candle::new(day + 86_400, 103.0, 107.0, 101.0, 106.0, 60.0),
    ];

    // 4 concurrent market writers (2 US + 2 KR, exceeding hot_projection_concurrency=2)
    // each persisting 4 brand-new coordinates (= 16 new series total) alongside
    // continuous bad-row summary polling.
    let mut handles = Vec::new();
    for worker in 0..2usize {
        let root = root.clone();
        let bars = bars.clone();
        handles.push(tokio::spawn(async move {
            let mut results = Vec::new();
            for offset in 0..4usize {
                let i = worker * 4 + offset;
                let sym = format!("USW{i}");
                let res = crate::us_candle_store::merge_write(&root, "D", &sym, &bars)
                    .await
                    .map(|count| ("us", sym, count));
                results.push(res);
            }
            results
        }));
    }
    for worker in 0..2usize {
        let root = root.clone();
        let bars = bars.clone();
        handles.push(tokio::spawn(async move {
            let mut results = Vec::new();
            for offset in 0..4usize {
                let i = worker * 4 + offset;
                let code = format!("9000{:02}", i);
                let res = crate::candle_store::merge_write(&root, "krx", "D", &code, &bars)
                    .await
                    .map(|count| ("kr", code, count));
                results.push(res);
            }
            results
        }));
    }

    let mut write_failures = Vec::new();
    for h in handles {
        for res in h.await.unwrap() {
            match res {
                Ok((market, sym, count)) => assert_eq!(count, 2, "{market}/{sym}"),
                Err(err) => write_failures.push(format!("{err:#}")),
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    poller.await.unwrap();

    assert!(
        write_failures.is_empty(),
        "concurrent US+KR writes had failures: {write_failures:?}"
    );
    assert_eq!(
        summary_errors.load(Ordering::Relaxed),
        0,
        "concurrent summary polling had errors"
    );
    let polls = summary_polls.load(Ordering::Relaxed);
    eprintln!(
        "l9_concurrent_us_kr_writes_and_summary_polling: writes=16 (8 US + 8 KR) summary_polls={polls} write_failures=0 summary_errors=0"
    );
    assert!(polls > 0);
    // Verify all 8 US and 8 KR series persisted with zero missing rows.
    for i in 0..8usize {
        let us_csv = Path::new(&root).join(format!("candle-store/us/D/USW{i}.csv"));
        assert_eq!(crate::candle_csv::read(&us_csv).unwrap().len(), 2);
        let kr_csv = Path::new(&root).join(format!("candle-store/krx/D/9000{:02}.csv", i));
        assert_eq!(crate::candle_csv::read(&kr_csv).unwrap().len(), 2);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn l9_recheck_tick_absorbs_transient_generation_busy() {
    let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    initialize(&root);
    let state = crate::state::EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: None,
        candle_ingestion: std::sync::Arc::new(crate::candle_ingestion::CandleIngestionService::open(&root).unwrap()),
        data_root: root.clone(),
        gateway_internal_url: String::new(),
        backtest_jobs: crate::backtester::JobStore::new(),
    };
    let now = DateTime::parse_from_rfc3339("2026-11-02T02:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    // Occupy the parser briefly, as a concurrent ingestion commit does.
    let holder = owner.clone();
    let (held_tx, held_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let thread = std::thread::spawn(move || {
        let _parse = holder.parse.lock().unwrap();
        held_tx.send(()).unwrap();
        // Hold the parser until the sync admission check has run, however loaded the host is.
        release_rx.recv().unwrap();
    });
    held_rx.recv().unwrap();
    assert!(
        recheck::tick_once(&state, now).is_err(),
        "sync admission must still report GenerationBusy while parser is occupied"
    );
    // Same contention: the production async tick retries instead of failing.
    let releaser = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(40));
        release_tx.send(()).unwrap();
    });
    recheck::tick_once_async(&state, now).await.unwrap();
    releaser.join().unwrap();
    thread.join().unwrap();
}

fn l9_commit_us_row(
    owner: &std::sync::Arc<crate::series_ledger_store::StoreHandle>,
    root: &str,
    obs: &Observation,
    price: f64,
) {
    let path = canonical_path(root, obs).unwrap();
    let ts = NaiveDate::from_ymd_opt(2026, 9, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let rows = vec![crate::candle_csv::Row::legacy(crate::candle::Candle::new(
        ts, price, price + 1.0, price - 1.0, price, 10.0,
    ))];
    let permit = owner.try_new_write().unwrap();
    let lock = crate::backfill_util::file_lock(&path);
    let _csv = lock.try_lock().unwrap();
    crate::candle_wal::commit_new(&permit, root, &path, &rows).unwrap();
}

// Root cause of the US summary 503: one reused ReadView pinned every scanned
// coordinate's metadata page and exhausted the metadata budget.
#[test]
fn l9_summary_scan_releases_metadata_pages_between_coordinates() {
    use crate::series_ledger_store::{Caps, StoreHandle};
    const N: usize = 12;
    let (_fixture, handle, root) = crate::series_ledger_store::test_empty_physical_store();
    initialize(&root);
    let now = DateTime::parse_from_rfc3339("2026-10-25T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let mut buckets = HashSet::new();
    let mut observations = Vec::new();
    for value in 0..10_000 {
        let symbol = format!("ZZ{value:05}");
        let obs = l9_us_bad_observation(&root, &symbol, "2026-09-02");
        let path = canonical_path(&root, &obs).unwrap();
        let c = crate::candle_wal::coordinate(&root, &path).unwrap();
        if buckets.insert(crate::candle_csv::sha(c.as_bytes())[..2].to_owned()) {
            observations.push(obs);
        }
        if observations.len() == N {
            break;
        }
    }
    assert_eq!(observations.len(), N);
    for obs in &observations {
        record(&root, obs.clone(), now).unwrap();
        l9_commit_us_row(&handle, &root, obs, 100.0);
    }
    // Measure the fixed footprint with a view open and the footprint with one
    // page pinned, then allow only ~2 pages: N pinned pages cannot fit.
    let view = handle.try_read_view().unwrap();
    let base = handle.memory_usage().0;
    let first = canonical_path(&root, &observations[0]).unwrap();
    view.coordinate(&crate::candle_wal::coordinate(&root, &first).unwrap()).unwrap();
    let per_page = handle.memory_usage().0 - base;
    assert!(per_page > 0);
    drop(view);
    drop(handle);
    let caps = Caps {
        max_metadata_lock_pin_cache_bytes: base + per_page * 2 + per_page / 2,
        ..Caps::default()
    };
    let bounded = StoreHandle::open_owner(
        Path::new(&root),
        &caps,
        std::sync::Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref),
    )
    .unwrap();
    let idle = bounded.memory_usage().0;
    let filter = Filter { market: Some("us".into()), ..Default::default() };
    let result = summary(&root, &filter, now).unwrap();
    assert_eq!(result["unhandled_count"], N);
    assert_eq!(bounded.memory_usage().0, idle, "pages must not stay pinned");
}

#[test]
fn l9_reused_view_still_fails_closed_on_real_damage() {
    let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    initialize(&root);
    let now = DateTime::parse_from_rfc3339("2026-10-25T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let aapl = l9_us_bad_observation(&root, "AAPL", "2026-09-02");
    let msft = l9_us_bad_observation(&root, "MSFT", "2026-09-02");
    for obs in [&aapl, &msft] {
        record(&root, obs.clone(), now).unwrap();
        l9_commit_us_row(&owner, &root, obs, 100.0);
    }
    let filter = Filter { market: Some("us".into()), ..Default::default() };
    summary(&root, &filter, now).unwrap();
    let path = canonical_path(&root, &msft).unwrap();
    let ts = NaiveDate::from_ymd_opt(2026, 9, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    // A validly sealed row that differs from the WAL/ledger image.
    let damaged = crate::candle_csv::Row::legacy(crate::candle::Candle::new(
        ts, 150.0, 151.0, 149.0, 150.0, 10.0,
    ))
    .encode();
    crate::backfill_util::write_atomic(&path, &damaged).unwrap();
    let error = summary(&root, &filter, now).unwrap_err();
    assert!(format!("{error:#}").contains("recovery_conflict"), "{error:#}");
}

fn l9_compute_calls(root: &str) -> usize {
    let key = std::fs::canonicalize(root).unwrap().to_string_lossy().into_owned();
    SUMMARY_COMPUTE_CALLS.lock().unwrap().get(&key).copied().unwrap_or(0)
}

fn l9_cold_store() -> (Box<dyn std::any::Any>, String, DateTime<Utc>, Observation) {
    let (fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    initialize(&root);
    let now = DateTime::parse_from_rfc3339("2026-10-25T00:00:00Z").unwrap().with_timezone(&Utc);
    let obs = l9_us_bad_observation(&root, "AAPL", "2026-09-02");
    record(&root, obs.clone(), now).unwrap();
    (Box::new((fixture, owner)), root, now, obs)
}

#[test]
fn l9_summary_singleflight_four_concurrent_cold_calls_compute_once() {
    let (_guard, root, now, _obs) = l9_cold_store();
    let key = std::fs::canonicalize(&root).unwrap().to_string_lossy().into_owned();
    SUMMARY_LEADER_HOLD.lock().unwrap().insert(key, 3);
    let before = l9_compute_calls(&root);
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let root = root.clone();
            std::thread::spawn(move || {
                let filter = Filter { market: Some("us".into()), ..Default::default() };
                summary(&root, &filter, now).unwrap()
            })
        })
        .collect();
    let results: Vec<Value> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert!(results.iter().all(|v| *v == results[0]));
    assert_eq!(l9_compute_calls(&root) - before, 1);
}

#[test]
fn l9_startup_warmup_is_nonblocking_and_warm_then_fail_closed_on_corruption() {
    let (_guard, root, now, _obs) = l9_cold_store();
    // Before warmup: a cold request already answers 200-equivalent.
    let us = Filter { market: Some("us".into()), ..Default::default() };
    let cold = summary(&root, &us, now).unwrap();
    // spawn_startup_warmup must return immediately (non-blocking) from a runtime.
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
    let started = std::time::Instant::now();
    rt.block_on(async { spawn_startup_warmup(root.clone()) });
    eprintln!("spawn_startup_warmup returned in {:?}", started.elapsed());
    drop(rt); // joins blocking pool: warmup finished
    // After warmup: warm request returns the same confirmed value.
    assert_eq!(summary(&root, &us, now).unwrap()["unhandled_count"], cold["unhandled_count"]);
    assert_eq!(warmup_summaries(&root, now), 3);
}

#[test]
fn l9_warmup_failure_does_not_store_confirmed_summary() {
    let (_guard, root, now, _obs) = l9_cold_store();
    std::fs::remove_file(path(&root)).unwrap();
    // Corrupt/missing state: every warmup leg fails, none panics, nothing is confirmed.
    assert_eq!(warmup_summaries(&root, now), 0);
    let us = Filter { market: Some("us".into()), ..Default::default() };
    assert!(summary(&root, &us, now).is_err());
    let key = SummaryCacheKey::new(&root, &us);
    assert!(!LAST_CONFIRMED_SUMMARY.lock().unwrap().contains_key(&key));
}

struct HoldGuard(String);
impl HoldGuard {
    fn new(root: &str, waiters: usize) -> Self {
        let key = std::fs::canonicalize(root).unwrap().to_string_lossy().into_owned();
        SUMMARY_LEADER_HOLD.lock().unwrap().insert(key.clone(), waiters);
        Self(key)
    }
}
impl Drop for HoldGuard {
    fn drop(&mut self) {
        SUMMARY_LEADER_HOLD.lock().unwrap().remove(&self.0);
    }
}

/// Runs the startup warmup on one thread and the three operator requests
/// (kr, us, all) on another. With hold=1 each leader waits for exactly one
/// follower, so every leg is a deterministic warmup/request overlap.
fn l9_overlap_warmup(root: &str, now: DateTime<Utc>) -> (usize, Vec<Result<Value>>) {
    let warm_root = root.to_owned();
    let warm = std::thread::spawn(move || warmup_summaries(&warm_root, now));
    let results = [Some("kr"), Some("us"), None]
        .into_iter()
        .map(|m| {
            let filter = Filter { market: m.map(str::to_owned), ..Default::default() };
            summary(root, &filter, now)
        })
        .collect();
    (warm.join().unwrap(), results)
}

#[test]
fn l9_first_request_during_warmup_joins_flight_and_computes_once_per_leg() {
    let (_guard, root, now, _obs) = l9_cold_store();
    let _hold = HoldGuard::new(&root, 1);
    let before = l9_compute_calls(&root);
    let (ok, results) = l9_overlap_warmup(&root, now);
    assert_eq!(ok, 3);
    assert!(results.iter().all(|r| r.is_ok()));
    // kr, us, all: one computation each although both callers asked for every leg.
    assert_eq!(l9_compute_calls(&root) - before, 3);
}

#[test]
fn l9_corrupt_coordinate_fails_closed_for_warmup_and_joined_requests() {
    let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    initialize(&root);
    let now = DateTime::parse_from_rfc3339("2026-10-25T00:00:00Z").unwrap().with_timezone(&Utc);
    let obs = l9_us_bad_observation(&root, "AAPL", "2026-09-02");
    record(&root, obs.clone(), now).unwrap();
    l9_commit_us_row(&owner, &root, &obs, 100.0);
    let csv_path = canonical_path(&root, &obs).unwrap();
    let coord = crate::candle_wal::coordinate(&root, &csv_path).unwrap();
    let payload_path = {
        let view = owner.try_read_view().unwrap();
        let entry = view.metadata_entry(&coord).unwrap().unwrap();
        Path::new(&root)
            .join(crate::series_ledger_store::paths::NAMESPACE)
            .join(entry.payload_ref)
    };
    let mut payload = std::fs::read(&payload_path).unwrap();
    let idx = payload.iter().position(|&b| b == b'2').unwrap_or(payload.len() - 1);
    payload[idx] = if payload[idx] == b'2' { b'3' } else { b'2' };
    std::fs::write(&payload_path, &payload).unwrap();

    let _hold = HoldGuard::new(&root, 1);
    let (ok, results) = l9_overlap_warmup(&root, now);
    assert!(ok <= 1, "only the kr leg may succeed, got {ok}");
    for (leg, r) in results.iter().enumerate().skip(1) {
        let error = r.as_ref().expect_err("us/all must fail closed");
        assert!(format!("{error:#}").contains("recovery_conflict"), "leg {leg}: {error:#}");
    }
    let us = Filter { market: Some("us".into()), ..Default::default() };
    assert!(!LAST_CONFIRMED_SUMMARY.lock().unwrap().contains_key(&SummaryCacheKey::new(&root, &us)));
}

fn bt118_kr_day(date: &str, open: &str) -> Value {
    json!({"stck_bsop_date":date,"stck_oprc":open,"stck_hgpr":"110","stck_lwpr":"90","stck_clpr":"105","acml_vol":"1"})
}
fn bt118_proof(rows: Vec<Value>, at: DateTime<Utc>) -> crate::candle_ingestion::ProviderProof {
    let raw = json!({"rt_cd":"0","output2":rows}).to_string();
    crate::candle_ingestion::ProviderProof {
        provider: "kis".into(), endpoint_tr: "FHKST03010100".into(),
        response_hash: crate::candle_csv::sha(raw.as_bytes()), raw_response: raw,
        response_at: time(at), http_status: 200, ..Default::default()
    }
}
const BT118_COORDINATE: ingestion::Coordinate<'static> =
    ingestion::Coordinate { market: "kr", venue: "krx", session: "J", symbol: "005930", period: "D" };

/// Drop only this root's current content-addressed entry so tests that
/// intentionally assert a cold `decode_snapshot` miss stay deterministic
/// after `save` started write-through caching.
fn clear_snapshot_cache_entry(root: &str) {
    let Ok(body) = std::fs::read(path(root)) else {
        return;
    };
    let migration = std::fs::read(marker(root)).ok();
    let key = (
        crate::candle_csv::sha(&body),
        migration.as_deref().map(crate::candle_csv::sha),
    );
    SNAPSHOT_CACHE.lock().unwrap().remove(&key);
}

/// Pads event history (still schema-valid) until state.json is production sized.
fn bt118_pad_state(root: &str, min_bytes: usize) -> usize {
    let mut doc = load(root).unwrap();
    let template = doc.events.last().unwrap().clone();
    let base = serde_json::to_vec(&doc).unwrap().len();
    let each = serde_json::to_vec(&template).unwrap().len() + 1;
    for _ in 0..min_bytes.saturating_sub(base) / each + 1 {
        let mut e = template.clone();
        e.sequence = doc.events.len() as u64 + 1;
        doc.events.push(e);
    }
    save(root, &doc).unwrap();
    std::fs::metadata(path(root)).unwrap().len() as usize
}

#[test]
fn bt118_production_scale_500_row_page_against_3_2mb_state_avoids_per_row_reparse() {
    let f = Fixture::new();
    let size = bt118_pad_state(&f.root, 3_300_000);
    assert!(size >= 3_200_000, "state.json is {size} bytes");
    clear_snapshot_cache_entry(&f.root);
    let _cache_pin = pin_snapshot_cache_root(&f.root);
    let start = NaiveDate::from_ymd_opt(2003, 1, 1).unwrap();
    let rows = (0..500).map(|n| bt118_kr_day(&(start + Duration::days(n)).format("%Y%m%d").to_string(), "100")).collect::<Vec<_>>();
    for (run, validations) in [(0, 1), (1, 0)] {
        let mut proof = bt118_proof(rows.clone(), f.now);
        SNAPSHOT_VALIDATIONS.with(|c| c.set(0));
        SNAPSHOT_LOAD_CACHED_CALLS.with(|c| c.set(0));
        let began = std::time::Instant::now();
        let page = ingestion::classify_with_key(&f.root, &format!("bt118-scale-{run}"), &BT118_COORDINATE, None, &mut proof, None, |ts| Ok(Some(ts)), f.now, false).unwrap();
        let elapsed = began.elapsed();
        assert_eq!(page.labels.len(), 500);
        assert_eq!(page.rows.len(), 500);
        SNAPSHOT_LOAD_CACHED_CALLS.with(|c| assert_eq!(c.get(), 1, "run {run}"));
        SNAPSHOT_VALIDATIONS.with(|c| assert_eq!(c.get(), validations, "run {run}"));
        eprintln!("bt118 run {run} ({}): {} bytes, {:?}", if run == 0 { "cold" } else { "warm" }, size, elapsed);
        if run == 1 {
            assert!(elapsed < std::time::Duration::from_secs(5), "warm page took {elapsed:?}");
        }
    }
}

#[test]
fn bt118_same_page_bad_row_and_target_revision_stay_immediately_visible() {
    let f = Fixture::new();
    // Existing bad item D2 recorded by an earlier page.
    let mut earlier = bt118_proof(vec![bt118_kr_day("20030103", "0")], f.now);
    let first = ingestion::classify(&f.root, "bt118-earlier", &BT118_COORDINATE, &mut earlier, None, |ts| Ok(Some(ts)), f.now, false).unwrap();
    let d2 = first.labels[0].bad_item_id.clone().unwrap();
    let before = load(&f.root).unwrap().items[&d2].clone();
    // One page: D1 bad + conflicting normal D1 row, then a normal D2 row for the existing bad item.
    let later = f.now + Duration::hours(1);
    let mut proof = bt118_proof(vec![bt118_kr_day("20030102", "0"), bt118_kr_day("20030102", "100"), bt118_kr_day("20030103", "100")], later);
    let page = ingestion::classify(&f.root, "bt118-same-page", &BT118_COORDINATE, &mut proof, None, |ts| Ok(Some(ts)), later, false).unwrap();
    let doc = load(&f.root).unwrap();
    // (a) each row sees the revision recorded by the row right before it (None if the snapshot were stale).
    let d1 = page.labels[0].bad_item_id.as_ref().unwrap();
    assert_eq!(page.labels[0].target_revision, Some(1));
    assert_eq!(page.labels[1].target_revision, Some(doc.items[d1].observation_revision));
    assert!(doc.items[d1].observation_revision > 1);
    // (b) the second conflicting row was recorded on top of the first row's state.
    assert_eq!(page.labels[1].bad_item_id.as_ref(), Some(d1));
    assert_eq!(doc.items[d1].conflicting_observations.len(), 1);
    // (c) normal row for the existing bad item gets target_revision and refreshes last_checked_at/revision.
    assert!(page.labels[2].bad_item_id.is_none());
    assert_eq!(page.labels[2].target_revision, Some(before.observation_revision));
    assert_eq!(doc.items[&d2].last_checked_at, Some(time(later)));
    assert!(doc.items[&d2].last_checked_at != before.last_checked_at);
}

#[test]
fn bt118_corrupt_state_between_pages_still_fails_closed() {
    let f = Fixture::new();
    let mut warm = bt118_proof(vec![bt118_kr_day("20030102", "100")], f.now);
    ingestion::classify(&f.root, "bt118-warm", &BT118_COORDINATE, &mut warm, None, |ts| Ok(Some(ts)), f.now, false).unwrap();
    let ids = load(&f.root).unwrap().items.keys().take(1).cloned().collect::<Vec<_>>();
    ingestion::buckets_for_items(&f.root, &ids).unwrap();
    std::fs::write(path(&f.root), b"{not json").unwrap();
    let mut bad = bt118_proof(vec![bt118_kr_day("20030103", "0")], f.now);
    assert!(ingestion::classify(&f.root, "bt118-corrupt", &BT118_COORDINATE, &mut bad, None, |ts| Ok(Some(ts)), f.now, false).is_err());
    assert!(ingestion::gaps(&f.root, "kr", "krx", "005930", "D", None).is_err());
    assert!(ingestion::buckets_for_items(&f.root, &ids).is_err());
}

#[test]
fn bt118_non_conflicting_single_and_duplicate_bad_rows_see_fresh_record() {
    let f = Fixture::new();
    // Single non-conflicting bad row: its own label sees the revision it just recorded.
    let mut single = bt118_proof(vec![bt118_kr_day("20030102", "0")], f.now);
    let page = ingestion::classify(&f.root, "bt118-single", &BT118_COORDINATE, &mut single, None, |ts| Ok(Some(ts)), f.now, false).unwrap();
    let id = page.labels[0].bad_item_id.as_ref().unwrap();
    let doc = load(&f.root).unwrap();
    assert!(doc.items[id].conflicting_observations.is_empty());
    assert_eq!(page.labels[0].target_revision, Some(doc.items[id].observation_revision));
    // Identical bad row twice in one page (same time, same hash, not a conflict):
    // the second row must see the first row's record and be treated as a replay.
    let revision_before = doc.revision;
    let mut twice = bt118_proof(vec![bt118_kr_day("20030103", "0"), bt118_kr_day("20030103", "0")], f.now);
    let page = ingestion::classify(&f.root, "bt118-duplicate", &BT118_COORDINATE, &mut twice, None, |ts| Ok(Some(ts)), f.now, false).unwrap();
    let dup = page.labels[0].bad_item_id.as_ref().unwrap();
    assert_eq!(page.labels[1].bad_item_id.as_ref(), Some(dup));
    let doc = load(&f.root).unwrap();
    assert_eq!(doc.items[dup].seen_count, 1);
    assert!(doc.items[dup].conflicting_observations.is_empty());
    assert_eq!(page.labels[0].target_revision, Some(doc.items[dup].observation_revision));
    assert_eq!(doc.revision, revision_before + 1, "exactly one record for the duplicate pair");
}

// ---- BT #129: incremental summary (summary_for_http only) -----------------
struct Bt129Env {
    _fixture: Box<dyn std::any::Any>,
    owner: std::sync::Arc<crate::series_ledger_store::StoreHandle>,
    root: String,
    now: DateTime<Utc>,
    obs: Vec<Observation>,
    filter: Filter,
}
fn bt129_now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-10-25T00:00:00Z").unwrap().with_timezone(&Utc)
}
fn bt129_commit(env_owner: &std::sync::Arc<crate::series_ledger_store::StoreHandle>, root: &str, obs: &Observation, days: &[(u32, f64)]) {
    let path = canonical_path(root, obs).unwrap();
    let rows: Vec<_> = days
        .iter()
        .map(|(d, price)| {
            let ts = NaiveDate::from_ymd_opt(2026, 9, *d).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
            crate::candle_csv::Row::legacy(crate::candle::Candle::new(ts, *price, price + 1.0, price - 1.0, *price, 10.0))
        })
        .collect();
    let permit = env_owner.try_new_write().unwrap();
    let lock = crate::backfill_util::file_lock(&path);
    let _csv = lock.try_lock().unwrap();
    crate::candle_wal::commit_new(&permit, root, &path, &rows).unwrap();
}
fn bt129_env(n: usize, offset: i64) -> Bt129Env {
    let (fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    TEST_STAMP_NOW_OFFSETS.lock().unwrap().insert(canonical_root_string(&root), offset);
    initialize(&root);
    let now = bt129_now();
    let mut obs = Vec::new();
    for i in 0..n {
        let o = l9_us_bad_observation(&root, &format!("BT{i:03}"), "2026-09-02");
        record(&root, o.clone(), now).unwrap();
        bt129_commit(&owner, &root, &o, &[(1, 100.0)]);
        obs.push(o);
    }
    Bt129Env {
        _fixture: Box::new(fixture),
        owner,
        root,
        now,
        obs,
        filter: Filter { market: Some("us".into()), ..Default::default() },
    }
}
fn bt129_counts(env: &Bt129Env) -> (usize, usize) {
    SUMMARY_COUNTS.lock().unwrap()[&canonical_root_string(&env.root)]
}
fn bt129_key(env: &Bt129Env, i: usize) -> SummaryCoordKey {
    let path = canonical_path(&env.root, &env.obs[i]).unwrap();
    (
        canonical_root_string(&env.root),
        crate::candle_wal::coordinate(&env.root, &path).unwrap(),
        "D".into(),
    )
}
fn bt129_damage_csv(env: &Bt129Env, i: usize) {
    let path = canonical_path(&env.root, &env.obs[i]).unwrap();
    let ts = NaiveDate::from_ymd_opt(2026, 9, 1).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
    let damaged = crate::candle_csv::Row::legacy(crate::candle::Candle::new(ts, 150.0, 151.0, 149.0, 150.0, 10.0)).encode();
    crate::backfill_util::write_atomic(&path, &damaged).unwrap();
}

#[test]
fn bt129_incremental_summary_reuses_unchanged_coords_and_reverifies_only_dirty_coord() {
    const N: usize = 260;
    let env = bt129_env(N, 5);
    let first = summary_for_http(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(first["unhandled_gap_count"], N);
    assert_eq!(bt129_counts(&env), (N, 0));
    assert_eq!(first["full_verify_interval_seconds"], SUMMARY_FULL_VERIFY_INTERVAL_SECS);

    // (a) unchanged: nothing is re-read or re-hashed.
    CANONICAL_HASHES.with(|c| c.set(0));
    let again = summary_for_http(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(bt129_counts(&env), (0, N));
    assert_eq!(CANONICAL_HASHES.with(|c| c.get()), 0);
    assert_eq!(again, first);

    // (b) a real commit fills one gap: only that coordinate is re-verified.
    bt129_commit(&env.owner, &env.root, &env.obs[7], &[(1, 100.0), (2, 101.0)]);
    std::thread::sleep(std::time::Duration::from_millis(20));
    let filled = summary_for_http(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(bt129_counts(&env), (1, N - 1));
    assert_eq!(filled["unhandled_gap_count"], N - 1);

    // (c) an unrelated new coordinate advances the ledger generation: the
    // other coordinates are not re-hashed.
    let extra = l9_us_bad_observation(&env.root, "BTEXTRA", "2026-09-02");
    bt129_commit(&env.owner, &env.root, &extra, &[(1, 100.0)]);
    let after_wf1 = summary_for_http(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(bt129_counts(&env), (0, N));
    assert_eq!(after_wf1["unhandled_gap_count"], N - 1);

    // (d) time alone moves the age counters (and the 300 s full verification).
    assert_eq!(after_wf1["old_unhandled_count"], 0);
    let later = env.now + Duration::days(7);
    let aged = summary_for_http(&env.root, &env.filter, later).unwrap();
    assert_eq!(aged["old_unhandled_count"], N);
    assert_eq!(aged["last_full_verified_at"], time(later));
}

#[test]
fn bt129_incremental_summary_fails_closed_on_tamper_racy_and_aged_and_inactive_pending() {
    #[derive(Clone, Copy, Debug)]
    enum Kind { Csv, Wal, Payload, State, Migration }
    for (offset, settle) in [(0i64, false), (5, true)] {
        for kind in [Kind::Csv, Kind::Wal, Kind::Payload, Kind::State, Kind::Migration] {
            let env = bt129_env(2, offset);
            summary_for_http(&env.root, &env.filter, env.now).unwrap();
            assert_eq!(bt129_counts(&env).0, 2);
            if settle {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let csv = canonical_path(&env.root, &env.obs[1]).unwrap();
            let c = crate::candle_wal::coordinate(&env.root, &csv).unwrap();
            match kind {
                Kind::Csv => bt129_damage_csv(&env, 1),
                Kind::Wal => {
                    let wal = crate::candle_wal::wal_path(&env.root, &c);
                    let mut bytes = std::fs::read(&wal).unwrap();
                    let last = bytes.len() - 1;
                    bytes[last] ^= 0xff;
                    std::fs::write(&wal, bytes).unwrap();
                }
                Kind::Payload => {
                    let key = bt129_key(&env, 1);
                    let rel = VERIFIED_SUMMARY_COORDS.lock().unwrap()[&key].payload_ref.clone().unwrap();
                    let p = payload_path(&env.root, &rel);
                    let mut bytes = std::fs::read(&p).unwrap();
                    let mid = bytes.len() / 2;
                    bytes[mid] = if bytes[mid] == b'x' { b'y' } else { b'x' };
                    std::fs::write(&p, bytes).unwrap();
                }
                Kind::State => std::fs::write(path(&env.root), b"{broken").unwrap(),
                Kind::Migration => std::fs::write(marker(&env.root), br#"{"version":1,"seed_sha256":"x","count":0}"#).unwrap(),
            }
            let error = summary_for_http(&env.root, &env.filter, env.now).unwrap_err();
            let text = format!("{error:#}");
            assert!(
                text.contains("recovery_conflict")
                    || text.contains("badrow_")
                    || text.contains("canonical_integrity_unavailable")
                    || text.contains("InvalidStore")
                    || text.contains("digest"),
                "offset={offset} kind={kind:?}: {text}"
            );
            if matches!(kind, Kind::Csv | Kind::Wal | Kind::Payload) {
                assert!(!VERIFIED_SUMMARY_COORDS.lock().unwrap().contains_key(&bt129_key(&env, 1)), "evicted {kind:?}");
            }
        }
    }
    // (c) an inactive pending coordinate fails closed even when nothing changed.
    let env = bt129_env(2, 5);
    summary_for_http(&env.root, &env.filter, env.now).unwrap();
    let path1 = canonical_path(&env.root, &env.obs[0]).unwrap();
    let c = crate::candle_wal::coordinate(&env.root, &path1).unwrap();
    env.owner.set_projection_pending(&c, Some("projection_incomplete"));
    let error = summary_for_http(&env.root, &env.filter, env.now).unwrap_err();
    assert!(format!("{error:#}").contains("recovery_pending"), "{error:#}");
    env.owner.set_projection_pending(&c, None);
    summary_for_http(&env.root, &env.filter, env.now).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bt129_http_summary_handler_uses_incremental_path_and_returns_200_fast() {
    let env = bt129_env(3, 5);
    let state = std::sync::Arc::new(crate::state::EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: None,
        candle_ingestion: std::sync::Arc::new(crate::candle_ingestion::CandleIngestionService::open(&env.root).unwrap()),
        data_root: env.root.clone(),
        gateway_internal_url: String::new(),
        backtest_jobs: crate::backtester::JobStore::new(),
    });
    let call = |state: std::sync::Arc<crate::state::EngineState>| async move {
        http::summary_handler(
            axum::extract::State(state),
            axum::extract::Query(Filter { market: Some("us".into()), ..Default::default() }),
        )
        .await
    };
    let (status, _) = call(state.clone()).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    let started = std::time::Instant::now();
    // The handler runs on a blocking worker thread, so read the counters there.
    let (status, body) = call(state.clone()).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(body.0["unhandled_gap_count"], 3);
    assert_eq!(bt129_counts(&env), (0, 3), "second HTTP call must reuse every coordinate");
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    let table = VERIFIED_SUMMARY_COORDS.lock().unwrap();
    assert!(env.obs.iter().enumerate().all(|(i, _)| table.contains_key(&bt129_key(&env, i))));
}

#[test]
fn bt129_same_stamp_tamper_fails_closed_immediately_on_real_read_and_on_full_verify_cycle_for_summary() {
    // Honest freshness: unchanged bytes keep the earlier full-verification time
    // and a due cycle renews it.
    let env = bt129_env(2, 5);
    let t0 = env.now;
    let first = summary_for_http(&env.root, &env.filter, t0).unwrap();
    assert_eq!(first["last_full_verified_at"], time(t0));
    let mid = summary_for_http(&env.root, &env.filter, t0 + Duration::seconds(100)).unwrap();
    assert_eq!(bt129_counts(&env), (0, 2));
    assert_eq!(mid["last_full_verified_at"], time(t0));
    let due = t0 + Duration::seconds(SUMMARY_FULL_VERIFY_INTERVAL_SECS);
    let renewed = summary_for_http(&env.root, &env.filter, due).unwrap();
    assert_eq!(bt129_counts(&env), (2, 0));
    assert_eq!(renewed["last_full_verified_at"], time(due));

    for payload_variant in [false, true] {
        let env = bt129_env(2, 5);
        summary_for_http(&env.root, &env.filter, env.now).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let key = bt129_key(&env, 0);
        let csv = canonical_path(&env.root, &env.obs[0]).unwrap();
        if payload_variant {
            let rel = VERIFIED_SUMMARY_COORDS.lock().unwrap()[&key].payload_ref.clone().unwrap();
            let p = payload_path(&env.root, &rel);
            let mut bytes = std::fs::read(&p).unwrap();
            let at = bytes.len() / 2;
            bytes[at] = if bytes[at] == b'x' { b'y' } else { b'x' };
            std::fs::write(&p, bytes).unwrap();
            // Same stamp, different bytes: make the recorded witness match.
            VERIFIED_SUMMARY_COORDS.lock().unwrap().get_mut(&key).unwrap().payload_stamp = FileStamp::read(&p).unwrap();
        } else {
            bt129_damage_csv(&env, 0);
            VERIFIED_SUMMARY_COORDS.lock().unwrap().get_mut(&key).unwrap().csv_stamp = FileStamp::read(&csv).unwrap();
        }
        // (a) real data reads never trust a stamp.
        let read = crate::candle_csv::read(&csv);
        let checked = crate::candle_wal::check_readable(&csv);
        if !payload_variant {
            assert!(format!("{:#}", read.unwrap_err()).contains("recovery_conflict"));
            assert!(format!("{:#}", checked.unwrap_err()).contains("recovery_conflict"));
            let hkey = crate::historical_reader::HistoricalKey {
                asset: crate::historical_reader::AssetClass::EquityUs,
                market: "us".into(),
                symbol: env.obs[0].symbol.clone(),
                timeframe: "D".into(),
                physical_id: None,
                identity_map_revision: None,
            };
            struct Quiet;
            impl crate::historical_reader::BackfillSink for Quiet {
                fn submit(&self, _: crate::historical_reader::BackfillRequest) -> std::result::Result<(), String> { Ok(()) }
            }
            assert!(crate::historical_reader::read_required(&env.root, hkey, None, None, &Quiet).is_err());
        } else {
            assert!(read.is_err() || checked.is_err());
        }
        // (b) summary: stamp-equal tamper is bounded by the 300 s full verification.
        let stale = summary_for_http(&env.root, &env.filter, env.now + Duration::seconds(SUMMARY_FULL_VERIFY_INTERVAL_SECS - 1));
        assert!(stale.is_ok(), "within the cycle the unchanged witness is reused");
        let error = summary_for_http(&env.root, &env.filter, env.now + Duration::seconds(SUMMARY_FULL_VERIFY_INTERVAL_SECS + 1)).unwrap_err();
        assert!(!format!("{error:#}").is_empty());
        assert!(!VERIFIED_SUMMARY_COORDS.lock().unwrap().contains_key(&key));
    }

    // Racy-clean window: a rewrite inside the first second is caught at once.
    let env = bt129_env(2, 0);
    summary_for_http(&env.root, &env.filter, env.now).unwrap();
    bt129_damage_csv(&env, 0);
    // Model a same-tick rewrite: the recorded stamp equals the damaged file's.
    let key = bt129_key(&env, 0);
    let csv = canonical_path(&env.root, &env.obs[0]).unwrap();
    VERIFIED_SUMMARY_COORDS.lock().unwrap().get_mut(&key).unwrap().csv_stamp = FileStamp::read(&csv).unwrap();
    let error = summary_for_http(&env.root, &env.filter, env.now).unwrap_err();
    assert!(format!("{error:#}").contains("recovery_conflict"), "{error:#}");
}

#[test]
fn bt129_warmup_populates_incremental_cache_for_first_http_request() {
    let env = bt129_env(3, 5);
    assert_eq!(warmup_summaries(&env.root, env.now), 3);
    CANONICAL_HASHES.with(|c| c.set(0));
    let first = summary_for_http(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(bt129_counts(&env), (0, 3));
    assert_eq!(CANONICAL_HASHES.with(|c| c.get()), 0);
    assert_eq!(first["unhandled_gap_count"], 3);
}

#[test]
fn bt129_last_full_verified_at_includes_snapshot_time() {
    let env = bt129_env(1, 5);
    let t0 = env.now;
    let first = summary_for_http(&env.root, &env.filter, t0).unwrap();
    assert_eq!(first["last_full_verified_at"], time(t0));
    // The only coordinate is re-verified at t0+200 (a real commit); state.json is not.
    bt129_commit(&env.owner, &env.root, &env.obs[0], &[(1, 100.0), (2, 101.0)]);
    std::thread::sleep(std::time::Duration::from_millis(20));
    let t1 = t0 + Duration::seconds(200);
    let mid = summary_for_http(&env.root, &env.filter, t1).unwrap();
    assert_eq!(bt129_counts(&env), (1, 0));
    assert_eq!(mid["last_full_verified_at"], time(t0), "snapshot was last fully verified at t0");
    let t2 = t0 + Duration::seconds(SUMMARY_FULL_VERIFY_INTERVAL_SECS);
    // Snapshot renewed at t0+300, but the coordinate is still from t1.
    let snapshot_renewed = summary_for_http(&env.root, &env.filter, t2).unwrap();
    assert_eq!(snapshot_renewed["last_full_verified_at"], time(t1));
    let t3 = t1 + Duration::seconds(SUMMARY_FULL_VERIFY_INTERVAL_SECS);
    // The coordinate is renewed at t3; the oldest is now the snapshot's t2.
    let renewed = summary_for_http(&env.root, &env.filter, t3).unwrap();
    assert_eq!(renewed["last_full_verified_at"], time(t2));
}

// ---- BT #142: transient GenerationBusy retry and fail-closed on HTTP/state reads ----

struct Bt142Env {
    _fixture: Box<dyn std::any::Any>,
    owner: std::sync::Arc<crate::series_ledger_store::StoreHandle>,
    root: String,
    now: DateTime<Utc>,
    item_id: String,
}

fn bt142_env() -> Bt142Env {
    let (fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    initialize(&root);
    let now = bt129_now();
    let obs = l9_us_bad_observation(&root, "AAPL", "2026-09-02");
    let item = record(&root, obs.clone(), now).unwrap();
    let csv_path = canonical_path(&root, &obs).unwrap();
    let day = NaiveDate::from_ymd_opt(2026, 9, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp();
    let rows = vec![crate::candle_csv::Row::legacy(crate::candle::Candle::new(
        day, 100.0, 101.0, 99.0, 100.0, 10.0,
    ))];
    {
        let permit = owner.try_new_write().unwrap();
        let lock = crate::backfill_util::file_lock(&csv_path);
        let _csv = lock.try_lock().unwrap();
        crate::candle_wal::commit_new(&permit, &root, &csv_path, &rows).unwrap();
    }
    Bt142Env {
        _fixture: Box::new(fixture),
        owner,
        root,
        now,
        item_id: item.id,
    }
}

type Bt142Release = std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>;

fn bt142_hold_parser(
    owner: &std::sync::Arc<crate::series_ledger_store::StoreHandle>,
    timeout_ms: u64,
) -> (Bt142Release, std::thread::JoinHandle<()>) {
    let owner = owner.clone();
    let release: Bt142Release = Default::default();
    let held = std::sync::Arc::new(std::sync::Barrier::new(2));
    let thread = std::thread::spawn({
        let (release, held) = (release.clone(), held.clone());
        move || {
            let _parse = owner.parse.lock().unwrap();
            held.wait();
            let (flag, cvar) = &*release;
            let _ = cvar
                .wait_timeout_while(
                    flag.lock().unwrap(),
                    std::time::Duration::from_millis(timeout_ms),
                    |released| !*released,
                )
                .unwrap();
        }
    });
    held.wait();
    (release, thread)
}

fn bt142_state(root: &str) -> std::sync::Arc<crate::state::EngineState> {
    std::sync::Arc::new(crate::state::EngineState {
        candles: crate::candle::CandleStore::new(),
        historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
        http: reqwest::Client::new(),
        ls_auth: None,
        candle_ingestion: std::sync::Arc::new(
            crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
        ),
        data_root: root.to_string(),
        gateway_internal_url: String::new(),
        backtest_jobs: crate::backtester::JobStore::new(),
    })
}

fn bt142_clear_read_caches(owner: &std::sync::Arc<crate::series_ledger_store::StoreHandle>) {
    *owner.root_cache.lock().unwrap() = None;
    *owner.page_cache.lock().unwrap() = crate::series_ledger_store::reader::DecodeCache::new();
}

fn bt142_warm_root_clear_pages(owner: &std::sync::Arc<crate::series_ledger_store::StoreHandle>) {
    drop(owner.try_read_view().unwrap());
    *owner.page_cache.lock().unwrap() = crate::series_ledger_store::reader::DecodeCache::new();
}

fn bt142_app(root: &str) -> axum::Router {
    routes::<()>(bt142_state(root))
}

async fn bt142_serve(
    app: axum::Router,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{address}"), server)
}

async fn bt142_request(
    client: &reqwest::Client,
    base: &str,
    uri: &str,
) -> (axum::http::StatusCode, Value) {
    let response = client
        .get(format!("{base}{uri}"))
        .send()
        .await
        .unwrap();
    let status = axum::http::StatusCode::from_u16(response.status().as_u16()).unwrap();
    let body = response.json::<Value>().await.unwrap_or(Value::Null);
    (status, body)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bt142_summary_http_absorbs_transient_entry_witness_busy_and_fails_closed_when_held() {
    use axum::http::StatusCode;
    let uri = "/internal/candles/provider-bad-rows/summary?market=us";

    // (a) root cache warm + page cache cold, transient parser hold < backoff:
    // open_read_view_with_retry passes through and entry_witness retries to 200.
    let env = bt142_env();
    load_cached_incremental(
        &env.root,
        stamp_now_unix_secs(&env.root),
        env.now,
        true,
    )
    .unwrap();
    bt142_warm_root_clear_pages(&env.owner);
    let (base, server) = bt142_serve(bt142_app(&env.root)).await;
    let client = reqwest::Client::new();
    let (_release, thread) = bt142_hold_parser(&env.owner, 15);
    let (status, body) = bt142_request(&client, &base, uri).await;
    thread.join().unwrap();
    server.abort();
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["unhandled_count"], 1, "{body}");

    // (b) cold request with parser held beyond the backoff: fail closed 503
    // (never 500), with a retryable badrow_state_unavailable error.
    let env = bt142_env();
    bt142_warm_root_clear_pages(&env.owner);
    let (base, server) = bt142_serve(bt142_app(&env.root)).await;
    let client = reqwest::Client::new();
    let (release, thread) = bt142_hold_parser(&env.owner, 10_000);
    let (status, body) = bt142_request(&client, &base, uri).await;
    *release.0.lock().unwrap() = true;
    release.1.notify_all();
    thread.join().unwrap();
    server.abort();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "badrow_state_unavailable", "{body}");
    assert_eq!(body["error"]["resumable"], true, "{body}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bt142_list_detail_neighbors_http_absorb_transient_busy_and_fail_closed_when_held() {
    use axum::http::StatusCode;

    for route in ["list", "detail", "neighbors"] {
        // (a) transient parser occupancy is absorbed into 200.
        let env = bt142_env();
        let uri = match route {
            "list" => "/internal/candles/provider-bad-rows?market=us".to_string(),
            "detail" => format!("/internal/candles/provider-bad-rows/{}", env.item_id),
            _ => format!(
                "/internal/candles/provider-bad-rows/{}/neighbors",
                env.item_id
            ),
        };
        load_cached(&env.root).unwrap();
        bt142_clear_read_caches(&env.owner);
        let (base, server) = bt142_serve(bt142_app(&env.root)).await;
        let client = reqwest::Client::new();
        let (_release, thread) = bt142_hold_parser(&env.owner, 15);
        let (status, body) = bt142_request(&client, &base, &uri).await;
        thread.join().unwrap();
        server.abort();
        assert_eq!(status, StatusCode::OK, "{route}: {body}");

        // (b) persistent parser occupancy fails closed into 503.
        let env = bt142_env();
        let uri = match route {
            "list" => "/internal/candles/provider-bad-rows?market=us".to_string(),
            "detail" => format!("/internal/candles/provider-bad-rows/{}", env.item_id),
            _ => format!(
                "/internal/candles/provider-bad-rows/{}/neighbors",
                env.item_id
            ),
        };
        load_cached(&env.root).unwrap();
        bt142_clear_read_caches(&env.owner);
        let (base, server) = bt142_serve(bt142_app(&env.root)).await;
        let client = reqwest::Client::new();
        let (release, thread) = bt142_hold_parser(&env.owner, 10_000);
        let (status, body) = bt142_request(&client, &base, &uri).await;
        *release.0.lock().unwrap() = true;
        release.1.notify_all();
        thread.join().unwrap();
        server.abort();
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{route}: {body}");
        assert_eq!(
            body["error"]["code"], "badrow_state_unavailable",
            "{route}: {body}"
        );
        assert_eq!(body["error"]["resumable"], true, "{route}: {body}");
    }
}

// ---- BT #162 stage3: HTTP summary short TTL cache + outer singleflight ----

fn bt162_incremental_load_calls(root: &str) -> usize {
    let key = std::fs::canonicalize(root)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    INCREMENTAL_LOAD_CALLS
        .lock()
        .unwrap()
        .get(&key)
        .copied()
        .unwrap_or(0)
}

struct Bt162HttpHold(String);
impl Bt162HttpHold {
    fn new(root: &str, waiters: usize) -> Self {
        let key = canonical_root_string(root);
        HTTP_SUMMARY_LEADER_HOLD
            .lock()
            .unwrap()
            .insert(key.clone(), waiters);
        Self(key)
    }
}
impl Drop for Bt162HttpHold {
    fn drop(&mut self) {
        HTTP_SUMMARY_LEADER_HOLD
            .lock()
            .unwrap()
            .remove(&self.0);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bt162_http_summary_warm_ttl_hit_is_fast_and_skips_scan() {
    let env = bt129_env(3, 5);
    let state = bt142_state(&env.root);
    let call = |state: std::sync::Arc<crate::state::EngineState>| async move {
        http::summary_handler(
            axum::extract::State(state),
            axum::extract::Query(Filter {
                market: Some("us".into()),
                ..Default::default()
            }),
        )
        .await
    };
    let (status, first) = call(state.clone()).await;
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(bt129_counts(&env), (3, 0));
    let before_compute = l9_compute_calls(&env.root);
    let before_load = bt162_incremental_load_calls(&env.root);
    let started = std::time::Instant::now();
    let (status, second) = call(state.clone()).await;
    let elapsed = started.elapsed();
    assert_eq!(status, axum::http::StatusCode::OK);
    assert_eq!(second.0["unhandled_gap_count"], 3);
    assert_eq!(second.0, first.0);
    assert!(
        elapsed < std::time::Duration::from_millis(50),
        "warm TTL hit took {elapsed:?}"
    );
    assert_eq!(l9_compute_calls(&env.root), before_compute);
    assert_eq!(bt162_incremental_load_calls(&env.root), before_load);
    assert_eq!(bt129_counts(&env), (0, 3));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bt162_http_summary_concurrent_burst_singleflight_scans_once() {
    let env = bt129_env(2, 5);
    let state = bt142_state(&env.root);
    let _hold = Bt162HttpHold::new(&env.root, 3);
    let before_compute = l9_compute_calls(&env.root);
    let before_load = bt162_incremental_load_calls(&env.root);
    let tasks: Vec<_> = (0..4)
        .map(|_| {
            let state = state.clone();
            tokio::spawn(async move {
                http::summary_handler(
                    axum::extract::State(state),
                    axum::extract::Query(Filter {
                        market: Some("us".into()),
                        ..Default::default()
                    }),
                )
                .await
            })
        })
        .collect();
    let mut results = Vec::new();
    for task in tasks {
        let (status, body) = task.await.unwrap();
        results.push((status, body.0));
    }
    assert_eq!(l9_compute_calls(&env.root) - before_compute, 1);
    assert_eq!(
        bt162_incremental_load_calls(&env.root) - before_load,
        1,
        "concurrent cold HTTP burst must run load_cached_incremental exactly once"
    );
    for (status, body) in &results {
        assert_eq!(*status, axum::http::StatusCode::OK, "{body}");
        assert_eq!(body["unhandled_gap_count"], 2);
        assert_eq!(body, &results[0].1);
    }
}

#[test]
fn bt162_http_summary_cache_invalidates_on_mutation_record_and_state_stamp() {
    let env = bt129_env(1, 5);
    let first = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(first["unhandled_count"], 1);
    assert_eq!(first["unhandled_gap_count"], 1);
    assert_eq!(bt129_counts(&env), (1, 0));
    let warm = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(warm, first);
    assert_eq!(bt129_counts(&env), (0, 1));

    // Explicit invalidation (no disk change) forces the next request to rescan.
    let before_compute = l9_compute_calls(&env.root);
    let before_load = bt162_incremental_load_calls(&env.root);
    invalidate_http_summary_cache(&env.root);
    let invalidated = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(invalidated, first);
    assert_eq!(l9_compute_calls(&env.root) - before_compute, 1);
    assert_eq!(bt162_incremental_load_calls(&env.root) - before_load, 1);

    // Explicit invalidation through mutate().
    let doc = load(&env.root).unwrap();
    let item = doc
        .items
        .values()
        .find(|item| item.observation.symbol == env.obs[0].symbol)
        .unwrap()
        .clone();
    let mutation = Mutation {
        items: vec![Selection {
            id: item.id.clone(),
            revision: item.revision,
            raw_row_sha256: item.observation.raw_row_sha256.clone(),
        }],
        reason: "bt162 cache invalidation".into(),
        ledger_request_id: "op-bt162-cache".into(),
    };
    let approved_at = env.now + Duration::seconds(1);
    mutate(&env.root, "approve", &mutation, approved_at).unwrap();
    let after_mutate = summary_for_http_cached(&env.root, &env.filter, approved_at).unwrap();
    assert_eq!(after_mutate["approved_excluded_count"], 1);
    assert_eq!(after_mutate["unhandled_count"], 0);
    assert_ne!(after_mutate["revision"], first["revision"]);

    // Explicit invalidation through record().
    let new_obs = l9_us_bad_observation(&env.root, "BTNEW", "2026-09-02");
    let recorded_at = env.now + Duration::seconds(2);
    record(&env.root, new_obs.clone(), recorded_at).unwrap();
    bt129_commit(&env.owner, &env.root, &new_obs, &[(1, 100.0)]);
    let after_record = summary_for_http_cached(&env.root, &env.filter, recorded_at).unwrap();
    assert_eq!(after_record["approved_excluded_count"], 1);
    assert_eq!(after_record["unhandled_count"], 1);
    assert_eq!(after_record["unhandled_gap_count"], 1);
    assert_ne!(after_record["revision"], after_mutate["revision"]);

    // Direct on-disk state.json change (bypassing save/epoch): stamp mismatch reloads.
    let mut disk = load(&env.root).unwrap();
    disk.revision += 1;
    let bumped_revision = disk.revision;
    crate::backfill_util::write_atomic(
        &path(&env.root),
        &serde_json::to_string(&disk).unwrap(),
    )
    .unwrap();
    let after_disk =
        summary_for_http_cached(&env.root, &env.filter, env.now + Duration::seconds(3)).unwrap();
    assert_eq!(after_disk["revision"], bumped_revision);
}

#[test]
fn bt162_http_summary_fail_closed_errors_and_transient_fallback_never_cached() {
    // (a) Persistent GenerationBusy (held parser) on a cold root: fail closed, no error cache.
    let env = bt129_env(1, 5);
    let key = SummaryCacheKey::new(&env.root, &env.filter);
    {
        let _parse = env.owner.parse.lock().unwrap();
        assert!(summary_for_http_cached(&env.root, &env.filter, env.now).is_err());
        assert!(!HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&key));
        assert!(summary_for_http_cached(&env.root, &env.filter, env.now).is_err());
        assert!(!HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&key));
    }
    let warm_value = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
    assert!(HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&key));

    // (b) Warm TTL hit must not touch owner.parse: a brief parser occupancy
    // still returns 200 fast without rescanning.
    let before_compute = l9_compute_calls(&env.root);
    let before_load = bt162_incremental_load_calls(&env.root);
    {
        let _parse = env.owner.parse.lock().unwrap();
        let started = std::time::Instant::now();
        let warm = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(50),
            "warm TTL hit under parser occupancy took {elapsed:?}"
        );
        assert_eq!(warm, warm_value);
        assert_eq!(l9_compute_calls(&env.root), before_compute);
        assert_eq!(bt162_incremental_load_calls(&env.root), before_load);
        assert_eq!(bt129_counts(&env), (0, 1));
    }

    // (c) Corrupt state.json invalidates by stamp and fails closed without caching the error.
    let original_state = std::fs::read(path(&env.root)).unwrap();
    std::fs::write(path(&env.root), b"{broken").unwrap();
    assert!(summary_for_http_cached(&env.root, &env.filter, env.now).is_err());
    assert!(!HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&key));
    assert!(summary_for_http_cached(&env.root, &env.filter, env.now).is_err());
    assert!(!HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&key));
    std::fs::write(path(&env.root), &original_state).unwrap();
    assert!(summary_for_http_cached(&env.root, &env.filter, env.now).is_ok());

    // (d) Startup/foreign parser write defect fails closed both cold and warm.
    let blocked = bt129_env(1, 5);
    blocked
        .owner
        .block_startup_writes("foreign_parser: synthetic startup defect".into());
    let error = summary_for_http_cached(&blocked.root, &blocked.filter, blocked.now).unwrap_err();
    assert!(
        format!("{error:#}").contains("foreign_parser"),
        "{error:#}"
    );
    assert!(!HTTP_SUMMARY_CACHE
        .lock()
        .unwrap()
        .contains_key(&SummaryCacheKey::new(&blocked.root, &blocked.filter)));

    let warm_blocked = bt129_env(1, 5);
    summary_for_http_cached(&warm_blocked.root, &warm_blocked.filter, warm_blocked.now).unwrap();
    warm_blocked
        .owner
        .block_startup_writes("foreign_parser: synthetic startup defect".into());
    let error =
        summary_for_http_cached(&warm_blocked.root, &warm_blocked.filter, warm_blocked.now)
            .unwrap_err();
    assert!(
        format!("{error:#}").contains("foreign_parser"),
        "{error:#}"
    );

    // (e) LAST_CONFIRMED_SUMMARY transient fallback must not populate the 20s TTL cache.
    let fallback_env = bt129_env(2, 5);
    let confirmed =
        summary(&fallback_env.root, &fallback_env.filter, fallback_env.now).unwrap();
    let fallback_key = SummaryCacheKey::new(&fallback_env.root, &fallback_env.filter);
    assert!(!HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&fallback_key));
    let csv = canonical_path(&fallback_env.root, &fallback_env.obs[0]).unwrap();
    let coord = crate::candle_wal::coordinate(&fallback_env.root, &csv).unwrap();
    let active = fallback_env.owner.begin_active_commit(&coord);
    fallback_env
        .owner
        .set_projection_pending(&coord, Some("projection_incomplete"));
    let fallback =
        summary_for_http_cached(&fallback_env.root, &fallback_env.filter, fallback_env.now)
            .unwrap();
    assert_eq!(fallback, confirmed);
    assert!(
        !HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&fallback_key),
        "transient fallback must not fill the HTTP TTL cache"
    );
    drop(active);
    fallback_env.owner.set_projection_pending(&coord, None);
    let before = l9_compute_calls(&fallback_env.root);
    let fresh =
        summary_for_http_cached(&fallback_env.root, &fallback_env.filter, fallback_env.now)
            .unwrap();
    assert_eq!(fresh["unhandled_gap_count"], 2);
    assert_eq!(
        l9_compute_calls(&fallback_env.root) - before,
        1,
        "request after transient fallback must rescan, not reuse a cached fallback"
    );
    assert!(HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&fallback_key));
}

#[test]
fn bt162_http_summary_ttl_expiry_rescans_without_sleep() {
    let env = bt129_env(2, 5);
    let first = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(first["unhandled_gap_count"], 2);
    assert_eq!(bt129_counts(&env), (2, 0));
    let hit = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(hit, first);
    assert_eq!(bt129_counts(&env), (0, 2));
    let before_compute = l9_compute_calls(&env.root);
    let before_load = bt162_incremental_load_calls(&env.root);
    expire_http_summary_cache_for_test(&env.root);
    let rescanned = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(rescanned, first);
    assert_eq!(
        l9_compute_calls(&env.root) - before_compute,
        1,
        "expired TTL entry must recompute"
    );
    assert_eq!(
        bt162_incremental_load_calls(&env.root) - before_load,
        1,
        "expired TTL entry must reload incremental summary"
    );
    assert_eq!(bt129_counts(&env), (0, 2));
    let fresh_hit = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(fresh_hit, first);
    assert_eq!(l9_compute_calls(&env.root) - before_compute, 1);
    assert_eq!(bt129_counts(&env), (0, 2));
}

// ---- BT #168 stage3: witnessed snapshot load, write-through, decode singleflight ----

fn bt168_snapshot_key(root: &str) -> (String, Option<String>) {
    let body = std::fs::read(path(root)).unwrap();
    let migration = std::fs::read(marker(root)).ok();
    (
        crate::candle_csv::sha(&body),
        migration.as_deref().map(crate::candle_csv::sha),
    )
}

fn bt168_decode_calls(key: &(String, Option<String>)) -> usize {
    DECODE_SNAPSHOT_CALLS
        .lock()
        .unwrap()
        .get(key)
        .copied()
        .unwrap_or(0)
}

#[test]
fn bt168_stage3_witnessed_load_detects_one_byte_tamper_including_racy_window() {
    let f = Fixture::new();
    let canonical = canonical_root_string(&f.root);
    TEST_STAMP_NOW_OFFSETS
        .lock()
        .unwrap()
        .insert(canonical.clone(), -100);

    // (1) Racy window: the freshly saved stamp is not trusted, so an external
    // one-byte same-length rewrite must fail closed immediately.
    load_cached_witnessed(&f.root).unwrap();
    assert!(
        !SNAPSHOT_WITNESS.lock().unwrap()[&canonical].trusted,
        "verified_at behind the file must not be trusted"
    );
    let original = std::fs::read(path(&f.root)).unwrap();
    let needle = b"\"schema_version\":2";
    let pos = original
        .windows(needle.len())
        .position(|window| window == needle)
        .unwrap()
        + needle.len()
        - 1;
    let mut tampered = original.clone();
    tampered[pos] = b'3';
    assert_eq!(tampered.len(), original.len());
    std::fs::write(path(&f.root), &tampered).unwrap();
    let error = load_cached_witnessed(&f.root).unwrap_err();
    assert!(
        error.to_string().contains("badrow_state_version"),
        "{error:#}"
    );
    assert!(!SNAPSHOT_WITNESS.lock().unwrap().contains_key(&canonical));

    // (2)+(3) After the one-second racy window passes, the witness is trusted:
    // unchanged loads do zero full reads/decodes, while an external one-byte
    // rewrite still fails closed via the changed stamp.
    std::fs::write(path(&f.root), &original).unwrap();
    TEST_STAMP_NOW_OFFSETS
        .lock()
        .unwrap()
        .insert(canonical.clone(), 100);
    let revision = load_cached_witnessed(&f.root).unwrap().revision;
    assert!(SNAPSHOT_WITNESS.lock().unwrap()[&canonical].trusted);
    SNAPSHOT_LOAD_CACHED_CALLS.with(|count| count.set(0));
    for _ in 0..3 {
        let doc = load_cached_witnessed(&f.root).unwrap();
        assert_eq!(doc.revision, revision);
    }
    assert_eq!(
        SNAPSHOT_LOAD_CACHED_CALLS.with(|count| count.get()),
        0,
        "trusted unchanged witness must not call load_cached"
    );

    let before = FileStamp::read(&path(&f.root)).unwrap();
    std::fs::write(path(&f.root), &tampered).unwrap();
    let mut after = FileStamp::read(&path(&f.root)).unwrap();
    if after == before {
        std::thread::sleep(std::time::Duration::from_millis(1100));
        std::fs::write(path(&f.root), &tampered).unwrap();
        after = FileStamp::read(&path(&f.root)).unwrap();
    }
    assert!(after != before);
    let error = load_cached_witnessed(&f.root).unwrap_err();
    assert!(
        error.to_string().contains("badrow_state_version"),
        "{error:#}"
    );
    assert!(!SNAPSHOT_WITNESS.lock().unwrap().contains_key(&canonical));
}

#[test]
fn bt168_stage3_save_write_through_skips_decode_on_immediate_load() {
    let f = Fixture::new();
    let canonical = canonical_root_string(&f.root);
    TEST_STAMP_NOW_OFFSETS
        .lock()
        .unwrap()
        .insert(canonical, -100);
    let mut doc = load(&f.root).unwrap();
    doc.revision += 1;
    let expected = doc.revision;
    save(&f.root, &doc).unwrap();
    let key = bt168_snapshot_key(&f.root);
    assert!(
        SNAPSHOT_CACHE.lock().unwrap().contains_key(&key),
        "save must write through the exact encoded body/migration key"
    );
    let before_calls = bt168_decode_calls(&key);
    SNAPSHOT_LOAD_CACHED_CALLS.with(|count| count.set(0));
    let loaded = load_cached_witnessed(&f.root).unwrap();
    assert_eq!(loaded.revision, expected);
    assert_eq!(
        SNAPSHOT_LOAD_CACHED_CALLS.with(|count| count.get()),
        1,
        "racy witness must still re-read and hash the body"
    );
    assert_eq!(
        bt168_decode_calls(&key),
        before_calls,
        "write-through hit must not decode the snapshot again"
    );
}

#[test]
fn bt168_stage3_load_cached_decode_singleflight_and_error_wakeup() {
    let f = Fixture::new();
    let root = f.root.clone();
    let key = bt168_snapshot_key(&root);
    let cold = |key: &(String, Option<String>)| {
        SNAPSHOT_CACHE.lock().unwrap().remove(key);
        DECODE_SNAPSHOT_CALLS.lock().unwrap().remove(key);
    };

    // (1) Four concurrent cold misses run decode_snapshot exactly once.
    cold(&key);
    DECODE_LEADER_HOLD.lock().unwrap().insert(key.clone(), 3);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let root = root.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                load_cached(&root).map(|doc| doc.revision)
            })
        })
        .collect();
    let mut revisions = Vec::new();
    for handle in handles {
        revisions.push(handle.join().unwrap().unwrap());
    }
    DECODE_LEADER_HOLD.lock().unwrap().remove(&key);
    assert_eq!(bt168_decode_calls(&key), 1);
    assert!(revisions.windows(2).all(|pair| pair[0] == pair[1]));

    // (2a) Leader decode error wakes every waiter without deadlock, and a
    // later call can retry.
    let original = std::fs::read(path(&root)).unwrap();
    std::fs::write(path(&root), b"{not json").unwrap();
    let broken_key = bt168_snapshot_key(&root);
    cold(&broken_key);
    DECODE_LEADER_HOLD
        .lock()
        .unwrap()
        .insert(broken_key.clone(), 3);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let root = root.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                load_cached(&root).is_err()
            })
        })
        .collect();
    for handle in handles {
        assert!(handle.join().unwrap());
    }
    DECODE_LEADER_HOLD.lock().unwrap().remove(&broken_key);
    assert_eq!(bt168_decode_calls(&broken_key), 1);
    std::fs::write(path(&root), &original).unwrap();
    cold(&key);
    assert!(load_cached(&root).is_ok());
    assert_eq!(bt168_decode_calls(&key), 1);

    // (2b) Leader panic is converted into a waiter error by the RAII guard;
    // retry succeeds once the flight is removed.
    cold(&key);
    DECODE_PANIC_ONCE.lock().unwrap().insert(key.clone(), true);
    DECODE_LEADER_HOLD.lock().unwrap().insert(key.clone(), 3);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let root = root.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    load_cached(&root).map(|doc| doc.revision)
                }))
            })
        })
        .collect();
    let mut panicked = 0;
    let mut errors = 0;
    for handle in handles {
        match handle.join().unwrap() {
            Err(_) => panicked += 1,
            Ok(Err(_)) => errors += 1,
            Ok(Ok(_)) => panic!("panicking leader must not return success"),
        }
    }
    DECODE_LEADER_HOLD.lock().unwrap().remove(&key);
    DECODE_PANIC_ONCE.lock().unwrap().remove(&key);
    assert_eq!((panicked, errors), (1, 3));
    assert!(!INFLIGHT_DECODE.lock().unwrap().contains_key(&key));
    let retried = load_cached(&root).unwrap();
    assert_eq!(retried.revision, load(&root).unwrap().revision);
}

#[test]
fn bt_ui_r2_3a_full_verify_intervals_are_bounded_and_staggered() {
    let root = canonical_root_string("/tmp/bt-ui-r2-3a");
    let verified = 1_700_000_000_i64;
    let at = |age: i64| DateTime::from_timestamp(verified + age, 0).unwrap();
    let mut intervals = Vec::new();
    for i in 0..300 {
        let key: SummaryCoordKey = (
            root.clone(),
            format!("candle-store/us/D/SYM{i:04}.csv"),
            "D".to_string(),
        );
        let interval = summary_coord_verify_interval_secs(&key);
        assert_eq!(interval, summary_coord_verify_interval_secs(&key));
        assert!((180..=300).contains(&interval), "{interval}");
        assert!(!summary_coord_full_verify_expired(&key, verified, at(0)));
        assert!(!summary_coord_full_verify_expired(&key, verified, at(179)));
        assert!(!summary_coord_full_verify_expired(&key, verified, at(interval - 1)));
        assert!(summary_coord_full_verify_expired(&key, verified, at(interval)));
        assert!(summary_coord_full_verify_expired(&key, verified, at(300)));
        intervals.push(interval);
    }
    let min = *intervals.iter().min().unwrap();
    let max = *intervals.iter().max().unwrap();
    let unique: std::collections::BTreeSet<_> = intervals.iter().copied().collect();
    assert!(min <= 200, "staggered intervals min={min}");
    assert!(max >= 290, "staggered intervals max={max}");
    assert!(unique.len() >= 80, "expected spread, got {} values", unique.len());
}

struct BtR2HttpHooks {
    roots: Vec<String>,
}
impl BtR2HttpHooks {
    fn new() -> Self {
        Self { roots: Vec::new() }
    }
    fn stale_wait(&mut self, root: &str, ms: u64) {
        set_http_summary_stale_wait_for_test(root, ms);
        self.roots.push(canonical_root_string(root));
    }
    fn worker_delay(&mut self, root: &str, ms: u64) {
        set_http_summary_worker_delay_for_test(root, ms);
        if !self.roots.contains(&canonical_root_string(root)) {
            self.roots.push(canonical_root_string(root));
        }
    }
}
impl Drop for BtR2HttpHooks {
    fn drop(&mut self) {
        for root in self.roots.drain(..) {
            if let Ok(mut map) = HTTP_SUMMARY_STALE_WAIT_MS.lock() {
                map.remove(&root);
            }
            if let Ok(mut map) = HTTP_SUMMARY_WORKER_DELAY_MS.lock() {
                map.remove(&root);
            }
        }
    }
}

#[test]
fn bt_ui_r2_3b_http_summary_stale_wait_returns_confirmed_and_cold_start_waits() {
    let mut hooks = BtR2HttpHooks::new();
    let env = bt129_env(2, 5);
    let confirmed = summary(&env.root, &env.filter, env.now).unwrap();
    let key = SummaryCacheKey::new(&env.root, &env.filter);
    assert!(LAST_CONFIRMED_SUMMARY.lock().unwrap().contains_key(&key));
    assert!(!HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&key));
    hooks.stale_wait(&env.root, 30);
    hooks.worker_delay(&env.root, 300);
    let started = std::time::Instant::now();
    let stale = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
    let elapsed = started.elapsed();
    assert!(elapsed < std::time::Duration::from_millis(250), "{elapsed:?}");
    assert_eq!(stale, confirmed);
    assert_eq!(stale["checked_at"], confirmed["checked_at"]);
    assert_eq!(stale["last_full_verified_at"], confirmed["last_full_verified_at"]);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&key)
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&key),
        "background worker must finish and populate the HTTP cache"
    );

    // Cold start has no confirmed fallback: it must wait for completion even
    // when the stale-wait window is much shorter than the worker delay.
    let cold_env = bt129_env(1, 5);
    let cold_key = SummaryCacheKey::new(&cold_env.root, &cold_env.filter);
    assert!(!LAST_CONFIRMED_SUMMARY.lock().unwrap().contains_key(&cold_key));
    hooks.stale_wait(&cold_env.root, 10);
    hooks.worker_delay(&cold_env.root, 150);
    let started = std::time::Instant::now();
    let cold = summary_for_http_cached(&cold_env.root, &cold_env.filter, cold_env.now).unwrap();
    assert!(started.elapsed() >= std::time::Duration::from_millis(100));
    assert_eq!(cold["unhandled_gap_count"], 1);
    assert!(HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&cold_key));
}

#[test]
fn bt_ui_r2_3b_non_transient_background_failure_evicts_root_caches() {
    let mut hooks = BtR2HttpHooks::new();
    let env = bt129_env(2, 5);
    let confirmed = summary(&env.root, &env.filter, env.now).unwrap();
    let key = SummaryCacheKey::new(&env.root, &env.filter);
    let canonical = canonical_root_string(&env.root);
    let warm = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
    assert_eq!(warm, confirmed);
    assert!(LAST_CONFIRMED_SUMMARY.lock().unwrap().contains_key(&key));
    assert!(HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&key));
    assert!(SNAPSHOT_WITNESS.lock().unwrap().contains_key(&canonical));
    assert!(VERIFIED_SUMMARY_COORDS
        .lock()
        .unwrap()
        .keys()
        .any(|entry| entry.0 == canonical));

    hooks.stale_wait(&env.root, 20);
    hooks.worker_delay(&env.root, 1000);
    std::fs::write(path(&env.root), b"{broken").unwrap();
    let started = std::time::Instant::now();
    let stale = summary_for_http_cached(&env.root, &env.filter, env.now).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_millis(130));
    assert_eq!(stale, confirmed);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let cleared = !LAST_CONFIRMED_SUMMARY.lock().unwrap().contains_key(&key)
            && !HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&key)
            && !SNAPSHOT_WITNESS.lock().unwrap().contains_key(&canonical)
            && !VERIFIED_SUMMARY_COORDS
                .lock()
                .unwrap()
                .keys()
                .any(|entry| entry.0 == canonical);
        if cleared || std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!LAST_CONFIRMED_SUMMARY.lock().unwrap().contains_key(&key));
    assert!(!HTTP_SUMMARY_CACHE.lock().unwrap().contains_key(&key));
    assert!(!SNAPSHOT_WITNESS.lock().unwrap().contains_key(&canonical));
    assert!(!VERIFIED_SUMMARY_COORDS
        .lock()
        .unwrap()
        .keys()
        .any(|entry| entry.0 == canonical));
    hooks.worker_delay(&env.root, 0);
    hooks.stale_wait(&env.root, 2000);
    let started = std::time::Instant::now();
    assert!(summary_for_http_cached(&env.root, &env.filter, env.now).is_err());
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn bt147_mem_async_snapshot_cache_keeps_one_entry_per_root_across_repeated_saves() {
    let f = Fixture::new();
    let canonical = canonical_root_string(&f.root);
    let mut generated = Vec::new();
    let mut current = None;
    for index in 0..10 {
        let mut doc = load(&f.root).unwrap();
        doc.revision += 1;
        if index % 2 == 0 {
            save(&f.root, &doc).unwrap();
        } else {
            save_owned(&f.root, doc).unwrap();
        }
        let key = bt168_snapshot_key(&f.root);
        assert!(
            current.as_ref().is_none_or(|previous| previous != &key),
            "save must change the body_sha each iteration: {key:?}"
        );
        if let Some(previous) = current.replace(key.clone()) {
            generated.push(previous);
        }
    }
    let current = current.unwrap();
    let cache = SNAPSHOT_CACHE.lock().unwrap();
    assert_eq!(
        cache.by_root.get(&canonical),
        Some(&current),
        "the root must point at its latest snapshot key"
    );
    assert!(
        cache.entries.contains_key(&current),
        "the latest snapshot must remain cached"
    );
    let remaining: Vec<_> = generated
        .iter()
        .filter(|key| cache.entries.contains_key(*key))
        .collect();
    assert!(
        remaining.is_empty(),
        "previous 9 saves must be evicted immediately: {remaining:?}"
    );
    let tracked = cache
        .entries
        .keys()
        .filter(|key| *key == &current || generated.contains(key))
        .count();
    assert_eq!(tracked, 1, "exactly one cache entry for this root's saves");
}

// ---- BT D571 ING-P1-4 ③: HTTP list / status fast path ----

struct BtD571ListHooks {
    roots: Vec<String>,
}
impl BtD571ListHooks {
    fn new() -> Self {
        Self { roots: Vec::new() }
    }
    fn stale_wait(&mut self, root: &str, ms: u64) {
        set_http_list_stale_wait_for_test(root, ms);
        let key = canonical_root_string(root);
        if !self.roots.contains(&key) {
            self.roots.push(key);
        }
    }
    fn worker_delay(&mut self, root: &str, ms: u64) {
        set_http_list_worker_delay_for_test(root, ms);
        let key = canonical_root_string(root);
        if !self.roots.contains(&key) {
            self.roots.push(key);
        }
    }
}
impl Drop for BtD571ListHooks {
    fn drop(&mut self) {
        for root in self.roots.drain(..) {
            if let Ok(mut map) = HTTP_LIST_STALE_WAIT_MS.lock() {
                map.remove(&root);
            }
            if let Ok(mut map) = HTTP_LIST_WORKER_DELAY_MS.lock() {
                map.remove(&root);
            }
        }
    }
}

#[test]
fn d571_http_list_cache_hits_and_paginates_without_snapshot_revalidation() {
    let f = Fixture::new();
    let filter = Filter {
        page_size: Some(5),
        page: Some(2),
        ..Default::default()
    };
    let first = list_for_http_cached(&f.root, &filter, f.now).unwrap();
    assert_eq!(first["total"], json!(18));
    assert_eq!(first["page"], json!(2));
    assert_eq!(first["page_size"], json!(5));
    assert_eq!(first["items"].as_array().unwrap().len(), 5);
    let expected = list(&f.root, &filter).unwrap();
    assert_eq!(first, expected);

    SNAPSHOT_VALIDATIONS.with(|count| count.set(0));
    SNAPSHOT_LOAD_CACHED_CALLS.with(|count| count.set(0));
    CANONICAL_HASHES.with(|count| count.set(0));
    let second = list_for_http_cached(&f.root, &filter, f.now).unwrap();
    assert_eq!(second, first);
    assert_eq!(SNAPSHOT_VALIDATIONS.with(|count| count.get()), 0);
    assert_eq!(SNAPSHOT_LOAD_CACHED_CALLS.with(|count| count.get()), 0);
    assert_eq!(CANONICAL_HASHES.with(|count| count.get()), 0);
}

#[test]
fn d571_http_list_stale_returns_confirmed_and_corruption_evicts_and_fails_closed() {
    let mut hooks = BtD571ListHooks::new();
    let env = bt129_env(2, 5);
    let filter = env.filter.clone();
    let confirmed = list_for_http_cached(&env.root, &filter, env.now).unwrap();
    assert_eq!(confirmed["total"], json!(2));
    let key = (SummaryCacheKey::new(&env.root, &filter), 1usize, 50usize);
    assert!(LAST_CONFIRMED_SNAPSHOT
        .lock()
        .unwrap()
        .contains_key(&canonical_root_string(&env.root)));
    assert!(LAST_CONFIRMED_LIST.lock().unwrap().contains_key(&key));
    hooks.stale_wait(&env.root, 20);
    hooks.worker_delay(&env.root, 1000);
    // Change the state stamp with still-valid JSON so a refresh must run.
    let mut original = std::fs::read(path(&env.root)).unwrap();
    original.push(b'\n');
    std::fs::write(path(&env.root), &original).unwrap();
    let started = Instant::now();
    let stale = list_for_http_cached(&env.root, &filter, env.now).unwrap();
    let elapsed = started.elapsed();
    assert!(elapsed < std::time::Duration::from_millis(130), "{elapsed:?}");
    assert_eq!(stale, confirmed);

    let corrupted = bt129_env(2, 5);
    let canonical = canonical_root_string(&corrupted.root);
    let warm = list_for_http_cached(&corrupted.root, &filter, corrupted.now).unwrap();
    assert!(LAST_CONFIRMED_SNAPSHOT.lock().unwrap().contains_key(&canonical));
    hooks.stale_wait(&corrupted.root, 10);
    hooks.worker_delay(&corrupted.root, 1000);
    std::fs::write(path(&corrupted.root), b"{broken").unwrap();
    let started = Instant::now();
    let stale = list_for_http_cached(&corrupted.root, &filter, corrupted.now).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_millis(130));
    assert_eq!(stale, warm);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let cleared = !LAST_CONFIRMED_SNAPSHOT.lock().unwrap().contains_key(&canonical)
            && !LAST_CONFIRMED_LIST
                .lock()
                .unwrap()
                .keys()
                .any(|entry| entry.0.canonical_root == canonical)
            && !HTTP_LIST_CACHE
                .lock()
                .unwrap()
                .keys()
                .any(|entry| entry.0.canonical_root == canonical)
            && !SNAPSHOT_WITNESS.lock().unwrap().contains_key(&canonical);
        if cleared || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!LAST_CONFIRMED_SNAPSHOT.lock().unwrap().contains_key(&canonical));
    assert!(!SNAPSHOT_WITNESS.lock().unwrap().contains_key(&canonical));
    hooks.worker_delay(&corrupted.root, 0);
    hooks.stale_wait(&corrupted.root, 1500);
    let started = Instant::now();
    let error = list_for_http_cached(&corrupted.root, &filter, corrupted.now).unwrap_err();
    assert!(format!("{error:#}").contains("badrow_state_malformed"), "{error:#}");
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
}

#[test]
fn d571_policy_current_reuses_cached_snapshot_without_repeated_decode() {
    let f = Fixture::new();
    let canonical = canonical_root_string(&f.root);
    TEST_STAMP_NOW_OFFSETS
        .lock()
        .unwrap()
        .insert(canonical.clone(), 100);
    let before = policy::current_for_status(&f.root).unwrap();
    assert!(before.count().unwrap() > 0);
    let key = bt168_snapshot_key(&f.root);
    let calls_before = bt168_decode_calls(&key);
    for _ in 0..3 {
        let again = policy::current_for_status(&f.root).unwrap();
        assert_eq!(again, before);
    }
    let via_current = policy::current(&f.root).unwrap();
    assert_eq!(
        via_current.approval_snapshot_sha256,
        before.approval_snapshot_sha256
    );
    assert_eq!(
        bt168_decode_calls(&key),
        calls_before,
        "warm witness/policy paths must not re-decode the snapshot"
    );
}

#[test]
fn d579_segment_filter_pagination_validation_and_cache_key_isolation() {
    let (fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
    let _keep = fixture;
    TEST_STAMP_NOW_OFFSETS
        .lock()
        .unwrap()
        .insert(canonical_root_string(&root), 10);
    initialize(&root);
    let now = bt129_now();
    let old_detected = now - chrono::Duration::days(7);
    let recent_detected = now - chrono::Duration::days(6);

    // 2 "needs" items (DetectedUnhandled, age >= 7d)
    let mut needs_ids = Vec::new();
    for (idx, sym) in ["SEG01", "SEG02"].iter().enumerate() {
        let obs = l9_us_bad_observation(&root, sym, &format!("2026-09-0{}", idx + 1));
        record(&root, obs.clone(), old_detected).unwrap();
        bt129_commit(&owner, &root, &obs, &[(1, 100.0)]);
        needs_ids.push(sym.to_string());
    }
    // 2 "auto" items (DetectedUnhandled, age < 7d)
    for (idx, sym) in ["SEG03", "SEG04"].iter().enumerate() {
        let obs = l9_us_bad_observation(&root, sym, &format!("2026-09-0{}", idx + 3));
        record(&root, obs.clone(), recent_detected).unwrap();
        bt129_commit(&owner, &root, &obs, &[(1, 100.0)]);
    }
    // 2 "done" items: approve SEG05 and SEG06 through the real mutation path.
    let obs_approved1 = l9_us_bad_observation(&root, "SEG05", "2026-09-05");
    let item5 = record(&root, obs_approved1.clone(), old_detected).unwrap();
    bt129_commit(&owner, &root, &obs_approved1, &[(1, 100.0)]);
    let obs_approved2 = l9_us_bad_observation(&root, "SEG06", "2026-09-06");
    let item6 = record(&root, obs_approved2.clone(), recent_detected).unwrap();
    bt129_commit(&owner, &root, &obs_approved2, &[(1, 100.0)]);

    for (idx, item) in [&item5, &item6].iter().enumerate() {
        mutate(
            &root,
            "approve",
            &Mutation {
                items: vec![Selection {
                    id: item.id.clone(),
                    revision: item.revision,
                    raw_row_sha256: item.observation.raw_row_sha256.clone(),
                }],
                reason: "d579 segment test".into(),
                ledger_request_id: format!("op-d579-approve-{idx}"),
            },
            now,
        )
        .unwrap();
    }
    evict_root_summary_caches(&canonical_root_string(&root));

    // Invalid segment rejected with "invalid_filter".
    for bad in ["", "unknown", "NEEDS", "auto ", "done/1"] {
        let f = Filter {
            segment: Some(bad.into()),
            ..Default::default()
        };
        let err = validate_filter(&f).unwrap_err();
        assert!(
            format!("{err:#}").contains("invalid_filter"),
            "segment={bad:?} must fail with invalid_filter, got {err:#}"
        );
    }

    // Valid segments pass validation and produce distinct SummaryCacheKey / ListCacheKey entries.
    let f_all = Filter {
        market: Some("us".into()),
        page: Some(1),
        page_size: Some(10),
        ..Default::default()
    };
    let f_needs = Filter {
        segment: Some("needs".into()),
        ..f_all.clone()
    };
    let f_auto = Filter {
        segment: Some("auto".into()),
        ..f_all.clone()
    };
    let f_done = Filter {
        segment: Some("done".into()),
        ..f_all.clone()
    };
    assert_ne!(SummaryCacheKey::new(&root, &f_all), SummaryCacheKey::new(&root, &f_needs));
    assert_ne!(SummaryCacheKey::new(&root, &f_needs), SummaryCacheKey::new(&root, &f_auto));
    assert_ne!(SummaryCacheKey::new(&root, &f_auto), SummaryCacheKey::new(&root, &f_done));

    // Call list_for_http_cached back-to-back on the same state stamp to verify cache key isolation + segment accuracy.
    let all_res = list_for_http_cached(&root, &f_all, now).unwrap();
    assert_eq!(all_res["total"].as_u64(), Some(6));

    let needs_res = list_for_http_cached(&root, &f_needs, now).unwrap();
    assert_eq!(needs_res["total"].as_u64(), Some(2));
    let mut needs_syms: Vec<String> = needs_res["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["symbol"].as_str().unwrap().to_string())
        .collect();
    needs_syms.sort();
    assert_eq!(needs_syms, needs_ids);

    let auto_res = list_for_http_cached(&root, &f_auto, now).unwrap();
    assert_eq!(auto_res["total"].as_u64(), Some(2));
    let mut auto_syms: Vec<String> = auto_res["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["symbol"].as_str().unwrap().to_string())
        .collect();
    auto_syms.sort();
    assert_eq!(auto_syms, vec!["SEG03", "SEG04"]);

    let done_res = list_for_http_cached(&root, &f_done, now).unwrap();
    assert_eq!(done_res["total"].as_u64(), Some(2));
    let mut done_syms: Vec<String> = done_res["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["symbol"].as_str().unwrap().to_string())
        .collect();
    done_syms.sort();
    assert_eq!(done_syms, vec!["SEG05", "SEG06"]);

    // Segment + explicit status AND combination.
    let f_done_approved = Filter {
        status: Some(Status::ApprovedExcluded),
        ..f_done.clone()
    };
    let done_approved_res = list_for_http_cached(&root, &f_done_approved, now).unwrap();
    assert_eq!(done_approved_res["total"].as_u64(), Some(2));
    let f_done_resolved = Filter {
        status: Some(Status::ResolvedByProvider),
        ..f_done.clone()
    };
    let done_resolved_res = list_for_http_cached(&root, &f_done_resolved, now).unwrap();
    assert_eq!(done_resolved_res["total"].as_u64(), Some(0));

    // ResolvedByProvider also matches "done" (and respects explicit status AND).
    let mut resolved_item = item6.clone();
    resolved_item.status = Status::ResolvedByProvider;
    assert!(matches_at(&resolved_item, &f_done, now));
    assert!(matches_at(&resolved_item, &f_done_resolved, now));
    assert!(!matches_at(&resolved_item, &f_done_approved, now));
    assert!(!matches_at(&resolved_item, &f_needs, now));
    assert!(!matches_at(&resolved_item, &f_auto, now));

    // Per-segment pagination: total stays 2, page 1 and page 2 slice 1 item each without overlap.
    let p1 = list_for_http_cached(
        &root,
        &Filter {
            page: Some(1),
            page_size: Some(1),
            ..f_needs.clone()
        },
        now,
    )
    .unwrap();
    let p2 = list_for_http_cached(
        &root,
        &Filter {
            page: Some(2),
            page_size: Some(1),
            ..f_needs.clone()
        },
        now,
    )
    .unwrap();
    assert_eq!(p1["total"].as_u64(), Some(2));
    assert_eq!(p2["total"].as_u64(), Some(2));
    assert_eq!(p1["items"].as_array().unwrap().len(), 1);
    assert_eq!(p2["items"].as_array().unwrap().len(), 1);
    assert_ne!(p1["items"][0]["symbol"], p2["items"][0]["symbol"]);

    // Malformed first_detected_at on DetectedUnhandled maps to "needs" (not "auto").
    let snap = load_cached_witnessed(&root).unwrap();
    let mut broken_item = snap
        .items
        .values()
        .find(|i| i.observation.symbol == "SEG03")
        .unwrap()
        .clone();
    broken_item.first_detected_at = "not-a-timestamp".into();
    assert!(matches_at(&broken_item, &f_needs, now));
    assert!(!matches_at(&broken_item, &f_auto, now));
}

