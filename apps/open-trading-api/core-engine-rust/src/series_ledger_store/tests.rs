//! M2 physical-store contracts and fixed reader-first cases. Expected logical
//! bytes/listing hashes come from the frozen old executable, not from this
//! decoder. The ignored gate driver is restricted to caller-supplied temporary
//! roots and constructs synthetic provider evidence without any broker client.

#[path = "inc_wal_tests.rs"]
mod inc_wal;

use super::{format::*, owner::IdentityResolver, reader::validate_wal_projection, *};
use crate::data_integrity_ledger::SeriesDateLedger;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{atomic::Ordering, Arc},
};

const MANIFEST: &str =
    include_str!("../../../contracts/fixtures/series-ledger-v2/reader-first-manifest.json");
fn fixture(name: &str) -> &'static str {
    match name {
        "logical-full-canonical.json" => {
            include_str!("../../../contracts/fixtures/series-ledger-v2/logical-full-canonical.json")
        }
        "logical-empty-eligibility.json" => include_str!(
            "../../../contracts/fixtures/series-ledger-v2/logical-empty-eligibility.json"
        ),
        "logical-empty-dates.json" => {
            include_str!("../../../contracts/fixtures/series-ledger-v2/logical-empty-dates.json")
        }
        "legacy-eligibility-only.json" => include_str!(
            "../../../contracts/fixtures/series-ledger-v2/legacy-eligibility-only.json"
        ),
        "case-06-pinned-pages.json" => {
            include_str!("../../../contracts/fixtures/series-ledger-v2/case-06-pinned-pages.json")
        }
        "case-08-bootstrap-recheck.json" => include_str!(
            "../../../contracts/fixtures/series-ledger-v2/case-08-bootstrap-recheck.json"
        ),
        "case-09-owner-admission.json" => include_str!(
            "../../../contracts/fixtures/series-ledger-v2/case-09-owner-admission.json"
        ),
        "case-11-storage-unavailable.json" => include_str!(
            "../../../contracts/fixtures/series-ledger-v2/case-11-storage-unavailable.json"
        ),
        "case-12-evidence-conflict.json" => include_str!(
            "../../../contracts/fixtures/series-ledger-v2/case-12-evidence-conflict.json"
        ),
        "case-16-receipt-binding.json" => include_str!(
            "../../../contracts/fixtures/series-ledger-v2/case-16-receipt-binding.json"
        ),
        "case-17-strict-lossless.json" => include_str!(
            "../../../contracts/fixtures/series-ledger-v2/case-17-strict-lossless.json"
        ),
        "case-23-namespace-readiness.json" => include_str!(
            "../../../contracts/fixtures/series-ledger-v2/case-23-namespace-readiness.json"
        ),
        "case-24-listing-compatibility.json" => include_str!(
            "../../../contracts/fixtures/series-ledger-v2/case-24-listing-compatibility.json"
        ),
        _ => panic!("unregistered fixture"),
    }
}
fn verify_fixtures() {
    let m: Value = serde_json::from_str(MANIFEST).unwrap();
    for (name, hash) in m["files"].as_object().unwrap() {
        assert_eq!(
            sha(fixture(name).as_bytes()),
            hash.as_str().unwrap(),
            "fixture {name}"
        );
    }
}
fn case(id: &str) {
    verify_fixtures();
    let m: Value = serde_json::from_str(MANIFEST).unwrap();
    assert!(m["reader_ids"].as_array().unwrap().iter().any(|x| x == id));
    println!("reader_id={id}; stage=foundation; full_id_complete=false");
}
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let temp = Self::without_calendar();
        write_test_market_calendar(temp.path());
        temp
    }
    fn without_calendar() -> Self {
        let p = crate::test_temp::unique_path("m2-foundation");
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        // Same sibling rule as period_reset::bundle_root and
        // kis_reimport::operator::parent: retirement bundles live next to the
        // data root. The fixture name carries its PID and atomic sequence and
        // only exists after a successful create_dir, so this sibling is
        // exclusive to this root. A test that already removed the root falls
        // back to the recorded path; the sibling name is unchanged.
        let root = fs::canonicalize(&self.0).unwrap_or_else(|_| self.0.clone());
        if let Some(name) = root.file_name().and_then(|name| name.to_str()) {
            let sibling = root.with_file_name(format!("{name}-kis-reimport"));
            if let Err(error) = fs::remove_dir_all(&sibling) {
                if error.kind() != std::io::ErrorKind::NotFound {
                    eprintln!("cannot remove test sibling {}: {error}", sibling.display());
                }
            }
        }
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn resolver() -> IdentityResolver {
    Arc::new(crate::data_integrity_ledger::series_identity_for_store_ref)
}
fn owner(t: &Temp) -> Arc<StoreHandle> {
    StoreHandle::open_owner(t.path(), &Caps::default(), resolver())
        .unwrap_or_else(|error| panic!("open_owner root={}: {error:?}", t.path().display()))
}
fn write(path: impl AsRef<Path>, bytes: &[u8]) {
    let p = path.as_ref();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, bytes).unwrap();
}
fn write_test_market_calendar(root: &Path) {
    use crate::data_integrity_ledger::{
        CalendarProof, CalendarState, MarketCalendarEntry, MarketCalendarLedger,
    };
    let dates =
        std::iter::once("20260828".to_owned()).chain((1..=30).map(|day| format!("202609{day:02}")));
    let entries = dates
        .flat_map(|date| {
            [("kr", "krx"), ("us", "regular")]
                .into_iter()
                .map(move |(market, venue)| MarketCalendarEntry {
                    basis: String::new(),
                    market: market.into(),
                    venue: venue.into(),
                    date: date.clone(),
                    state: CalendarState::ConfirmedOpen,
                    source: "test-fixture".into(),
                    proof: CalendarProof {
                        import: None,
                        official: None,
                        proof_id: format!("test-calendar:{market}:{venue}:{date}"),
                        kind: "test-fixture".into(),
                        provider_record_refs: vec![],
                        raw_response_refs: vec![],
                        request_hashes: vec![],
                        response_hashes: vec![],
                        end_proofs: vec![],
                        source_refs: vec![],
                        source_row_hashes: vec![],
                    },
                    boundary_overrides: None,
                    holiday_observation: None,
                })
        })
        .collect();
    let ledger = MarketCalendarLedger {
        schema_version: 2,
        writer_revision: String::new(),
        generated_at: String::new(),
        entries,
    };
    write(
        root.join("shared/market-calendar/market-ledger.json"),
        &serde_json::to_vec(&ledger).unwrap(),
    );
}
fn omit_test_calendar_proof(root: &Path, date: &str, mode: &str) {
    let path = root.join("shared/market-calendar/market-ledger.json");
    let mut ledger: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let entries = ledger["entries"].as_array_mut().unwrap();
    match mode {
        "empty-calendar" => entries.clear(),
        "missing-date" => entries.retain(|entry| entry["date"] != date),
        "empty-id" => {
            for entry in entries.iter_mut().filter(|entry| entry["date"] == date) {
                entry["proof"]["proof_id"] = Value::String(String::new());
            }
        }
        _ => panic!("unknown calendar test mode"),
    }
    write(path, &serde_json::to_vec(&ledger).unwrap());
}
fn migration_tool_args(
    command: &str,
    data: &Temp,
    work: &Temp,
    source: &Path,
    source_sha: &str,
    migration_id: &str,
) -> Vec<String> {
    let caps = Caps::default();
    vec![
        command.into(),
        "--data-root".into(),
        data.path().to_string_lossy().into_owned(),
        "--work-dir".into(),
        work.path().to_string_lossy().into_owned(),
        "--expected-head".into(),
        "d".repeat(40),
        "--max-input-bytes".into(),
        caps.max_input_bytes.to_string(),
        "--max-series".into(),
        caps.max_series.to_string(),
        "--max-date-entries".into(),
        caps.max_date_entries.to_string(),
        "--max-coordinate-bytes".into(),
        caps.max_coordinate_bytes.to_string(),
        "--deadline-seconds".into(),
        "30".into(),
        "--source".into(),
        source.to_string_lossy().into_owned(),
        "--source-sha256".into(),
        source_sha.into(),
        "--migration-id".into(),
        migration_id.into(),
    ]
}
fn logical() -> SeriesDateLedger {
    decode_legacy_full(
        fixture("logical-full-canonical.json").as_bytes(),
        &Caps::default(),
    )
    .unwrap()
}
pub(crate) fn test_empty_physical_store() -> (impl Drop, Arc<StoreHandle>, String) {
    let data = Temp::new();
    let handle = owner(&data);
    let mut ledger = logical();
    ledger.series.clear();
    materialize(&data, 1, &ledger);
    let root = data.path().to_str().unwrap().to_owned();
    (data, handle, root)
}

// F2 uses the existing physical fixture encoder with caller-owned synthetic
// bytes. ManuallyDrop leaves that caller responsible for fixture cleanup.
pub(crate) fn test_materialize_physical(root: &Path, ledger: &SeriesDateLedger) {
    assert!(root.starts_with(std::env::temp_dir()));
    let temp = std::mem::ManuallyDrop::new(Temp(root.to_path_buf()));
    materialize(&temp, 1, ledger);
}

pub(crate) fn test_recover_physical_store(root: &str) -> Arc<StoreHandle> {
    let handle = open_owner(Path::new(root)).unwrap();
    crate::candle_wal::recover_all(root).unwrap();
    handle
}

fn epoch() -> String {
    "a".repeat(64)
}
fn materialize(t: &Temp, generation: u64, logical: &SeriesDateLedger) -> ActiveV2 {
    let ns = t.path().join(paths::NAMESPACE);
    let epoch = epoch();
    let mut buckets: BTreeMap<String, Vec<MetadataEntryV2>> = BTreeMap::new();
    for s in &logical.series {
        let path = paths::payload_ref(&epoch, &s.store_ref);
        let digest = projection_digest(s).unwrap();
        let env = CoordinateEnvelopeV2 {
            physical_format_version: 2,
            ledger_epoch: epoch.clone(),
            logical: s.clone(),
            projection_receipt: Some(ProjectionReceiptV2 {
                tx_id: format!("synthetic:{}", s.store_ref),
                // Metadata-only format fixtures have no canonical image.
                // Real CSV fixtures must bind their actual bytes, never a
                // placeholder checksum that masks a contradictory receipt.
                new_sha: match fs::read(t.path().join(&s.store_ref)) {
                    Ok(bytes) => crate::candle_csv::sha(&bytes),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => "b".repeat(64),
                    Err(e) => panic!("fixture canonical read: {e}"),
                },
                projection_digest: digest,
                ledger_epoch: epoch.clone(),
            }),
        };
        write(ns.join(&path), &encode(&env).unwrap());
        buckets
            .entry(sha(s.store_ref.as_bytes())[..2].to_owned())
            .or_default()
            .push(MetadataEntryV2::from_logical(s, path));
    }
    let mut pages = Vec::new();
    for i in 0..256 {
        let bucket = format!("{i:02x}");
        let mut entries = buckets.remove(&bucket).unwrap_or_default();
        entries.sort_by(|a, b| a.store_ref.cmp(&b.store_ref));
        let p = MetadataPageV2 {
            physical_format_version: 2,
            ledger_epoch: epoch.clone(),
            bucket: bucket.clone(),
            entries,
        };
        let bytes = encode(&p).unwrap();
        let hash = sha(&bytes);
        let path = paths::page_ref(&epoch, &bucket, &hash);
        write(ns.join(&path), &bytes);
        pages.push(PageRefV2 {
            bucket,
            path,
            sha256: hash,
        });
    }
    let root = MetadataRootV2 {
        physical_format_version: 2,
        ledger_epoch: epoch.clone(),
        metadata_generation: generation,
        logical_schema_version: logical.schema_version,
        reconciled_at: logical.reconciled_at.clone(),
        window_start: logical.window_start.clone(),
        window_end: logical.window_end.clone(),
        scan_complete: logical.scan_complete,
        stats: logical.stats.clone(),
        pages,
    };
    let bytes = encode(&root).unwrap();
    let path = paths::root_ref(&epoch, generation);
    write(ns.join(&path), &bytes);
    let active = ActiveV2 {
        physical_format_version: 2,
        ledger_epoch: epoch,
        metadata_generation: generation,
        metadata_root_ref: path,
        metadata_root_sha256: sha(&bytes),
        migration_id: "synthetic-m2-reader".into(),
    };
    write(ns.join("ACTIVE.json"), &encode(&active).unwrap());
    if let Ok(capture) = std::env::var("M2_FOUNDATION_CAPTURE") {
        // Preserve exact generated physical bytes outside the repo. OWNER's
        // random installation metadata is not part of a logical snapshot.
        let id = format!("{}-{generation}", sha(&encode(logical).unwrap()));
        let target = Path::new(&capture).join(id);
        let mut refs = vec!["ACTIVE.json".to_string(), active.metadata_root_ref.clone()];
        refs.extend(root.pages.iter().map(|page| page.path.clone()));
        refs.extend(
            logical
                .series
                .iter()
                .map(|s| paths::payload_ref(&active.ledger_epoch, &s.store_ref)),
        );
        let mut captured = BTreeMap::new();
        for reference in refs {
            let raw = fs::read(ns.join(&reference)).unwrap();
            write(target.join(&reference), &raw);
            captured.insert(
                reference,
                serde_json::json!({"bytes":raw.len(),"sha256":sha(&raw)}),
            );
        }
        write(target.join("capture.json"), &encode(&captured).unwrap());
    }
    active
}
fn expected(name: &str, market: &str) -> String {
    let m: Value = serde_json::from_str(MANIFEST).unwrap();
    m["expected_old_reader"][name]["listing_sha256_by_market"][market]
        .as_str()
        .unwrap()
        .into()
}

fn contract(id: &str) {
    assert!(
        (1..=24).any(|value| id == format!("{value:02}")),
        "canonical M2 contract id"
    );
    println!("m2_contract_id={id}; implementation=physical-v2");
}

fn row(ts: i64) -> crate::candle_csv::Row {
    crate::candle_csv::Row::legacy(crate::candle::Candle::new(
        ts, 100.0, 101.0, 99.0, 100.5, 10.0,
    ))
}

fn attributed_gate_rows(
    root: &str,
    coordinate: &str,
    timestamp: i64,
    tag: &str,
) -> Vec<crate::candle_csv::Row> {
    crate::candle_provenance::attribute_with(
        root,
        coordinate,
        &[crate::candle::Candle::new(
            timestamp, 100.0, 101.0, 99.0, 100.5, 10.0,
        )],
        "D",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "t8451".into(),
            raw_response: format!("{{\"fixture\":\"{tag}\"}}"),
            response_hash: sha(format!("{{\"fixture\":\"{tag}\"}}").as_bytes()),
            request_hash: sha(format!("m2-gate:{tag}").as_bytes()),
            end_proof: Some(crate::candle_ingestion::EndProof::TrContN),
            ..Default::default()
        }],
    )
    .unwrap()
}

fn new_sha(byte: char) -> String {
    std::iter::repeat_n(byte, 64).collect()
}

fn setup_migration(data: &Temp, work: &Temp, migration_id: &str) -> (PathBuf, String, Caps) {
    drop(owner(data));
    let source = data.path().join(paths::LEGACY);
    write(&source, fixture("logical-full-canonical.json").as_bytes());
    let source_sha = sha(&fs::read(&source).unwrap());
    let caps = Caps::default();
    migration::import_or_resume(&migration::ImportRequest {
        data_root: data.path(),
        work_dir: work.path(),
        source: &source,
        source_sha256: &source_sha,
        migration_id,
        expected_head: &"d".repeat(40),
        caps: &caps,
        deadline: std::time::Duration::from_secs(30),
        resume: false,
    })
    .unwrap();
    migration::verify(migration::VerifyRequest {
        data_root: data.path(),
        work_dir: work.path(),
        source: &source,
        source_sha256: &source_sha,
        migration_id,
        expected_head: &"d".repeat(40),
        caps: &caps,
        deadline: std::time::Duration::from_secs(30),
    })
    .unwrap();
    (source, source_sha, caps)
}

fn activate_migration(
    data: &Temp,
    work: &Temp,
    source: &Path,
    source_sha: &str,
    migration_id: &str,
    caps: &Caps,
) -> migration::ActivationSummary {
    migration::activate(
        data.path(),
        work.path(),
        source,
        source_sha,
        migration_id,
        &"d".repeat(40),
        None,
        caps,
        resolver(),
    )
    .unwrap()
}

#[test]
fn m2_contract_06_reader_pins_metadata_pages() {
    case("06");
    let t = Temp::new();
    let h = owner(&t);
    let original = logical();
    materialize(&t, 1, &original);
    let a = h.try_read_view().unwrap();
    let before = h.memory_usage().0;
    let mut changed = original.clone();
    changed.series[0].eligibility.eligibility_start_proof = "changed-metadata".into();
    materialize(&t, 2, &changed);
    let b = h.try_read_view().unwrap();
    assert_ne!(
        a.root().unwrap().metadata_generation,
        b.root().unwrap().metadata_generation
    );
    assert_eq!(
        a.listing("kr").unwrap().hash().unwrap(),
        expected("logical-full-canonical.json", "kr")
    );
    assert_ne!(
        b.listing("kr").unwrap().hash().unwrap(),
        expected("logical-full-canonical.json", "kr")
    );
    let reference = a.root().unwrap().pages[0].path.clone();
    assert!(a.page_is_pinned(&reference));
    assert!(t.path().join(paths::NAMESPACE).join(&reference).is_file());
    assert!(h.try_exclusive(ExclusivePurpose::ReconcileLegacy).is_err());
    drop(a);
    drop(b);
    assert!(h.memory_usage().0 < before);
    let c = h.try_read_view().unwrap();
    let missing = c.root().unwrap().pages[1].path.clone();
    fs::remove_file(t.path().join(paths::NAMESPACE).join(missing)).unwrap();
    assert!(c.listing("kr").is_err());
}

#[test]
fn m2_contract_08_reader_first_rechecks_no_store() {
    case("08");
    let t = Temp::new();
    let h = owner(&t);
    assert_eq!(
        h.try_read_view().unwrap().selection(),
        StoreSelection::NoStore
    );
    write(
        t.path().join(paths::LEGACY),
        fixture("logical-full-canonical.json").as_bytes(),
    );
    let before = fs::read(t.path().join(paths::LEGACY)).unwrap();
    let lease = h.try_exclusive(ExclusivePurpose::BootstrapLegacy).unwrap();
    assert_eq!(lease.recheck().unwrap(), StoreSelection::Legacy);
    assert_eq!(before, fs::read(t.path().join(paths::LEGACY)).unwrap());
    drop(lease);
    fs::remove_file(t.path().join(paths::LEGACY)).unwrap();
    write(
        t.path()
            .join(paths::NAMESPACE)
            .join("candidate/manifest.json"),
        b"protected candidate",
    );
    assert_eq!(
        h.try_read_view().err().unwrap().kind,
        ErrorKind::NoStoreWithCandidate
    );
}

#[test]
fn owner_process_child() {
    let Ok(root) = std::env::var("M2_FOUNDATION_OWNER_CHILD") else {
        return;
    };
    let expected = std::env::var("M2_FOUNDATION_OWNER_EXPECT").unwrap();
    let result = StoreHandle::open_owner(Path::new(&root), &Caps::default(), resolver());
    match expected.as_str() {
        "busy" => assert_eq!(result.err().unwrap().kind, ErrorKind::OwnerBusy),
        "acquired" => assert!(result.is_ok()),
        _ => panic!("unexpected child expectation"),
    }
}
fn child(root: &Path, expect: &str) {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "series_ledger_store::tests::owner_process_child",
            "--nocapture",
        ])
        .env("M2_FOUNDATION_OWNER_CHILD", root)
        .env("M2_FOUNDATION_OWNER_EXPECT", expect)
        .output()
        .unwrap();
    println!(
        "child {expect}: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
}
fn inventory(root: &Path) -> BTreeMap<String, String> {
    fn walk(base: &Path, p: &Path, out: &mut BTreeMap<String, String>) {
        for e in fs::read_dir(p).unwrap() {
            let e = e.unwrap();
            if e.file_type().unwrap().is_dir() {
                walk(base, &e.path(), out)
            } else if e.file_type().unwrap().is_file() {
                out.insert(
                    e.path()
                        .strip_prefix(base)
                        .unwrap()
                        .to_str()
                        .unwrap()
                        .into(),
                    sha(&fs::read(e.path()).unwrap()),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}
#[test]
fn m2_contract_09_reader_first_owner_admission() {
    case("09");
    let t = Temp::new();
    let h = owner(&t);
    let before = inventory(t.path());
    child(t.path(), "busy");
    assert_eq!(before, inventory(t.path()));
    let p = h.try_legacy_write().unwrap();
    let s = &logical().series[0].store_ref;
    assert!(p.check_coordinate(t.path(), s).is_ok());
    let other = Temp::new();
    assert_eq!(
        p.check_coordinate(other.path(), s).err().unwrap().kind,
        ErrorKind::IdentityMismatch
    );
    materialize(&t, 1, &logical());
    assert_eq!(
        p.check_coordinate(t.path(), s).err().unwrap().kind,
        ErrorKind::NewActiveReadOnly
    );
    drop(p);
    assert_eq!(
        h.try_legacy_write().err().unwrap().kind,
        ErrorKind::NewActiveReadOnly
    );
    drop(h);
    child(t.path(), "acquired");
}

#[test]
fn m2_contract_11_reader_storage_errors_preserve_evidence() {
    case("11");
    let t = Temp::new();
    let h = owner(&t);
    let a = materialize(&t, 1, &logical());
    write(
        t.path().join("synthetic-canonical.csv"),
        b"canonical fixture",
    );
    write(t.path().join("synthetic-proof.json"), b"proof fixture");
    let before = inventory(t.path());
    for errno in [libc::EIO, libc::ENOSPC, libc::EACCES, libc::ETIMEDOUT] {
        paths::READ_FAULT.with(|f| *f.borrow_mut() = Some((a.metadata_root_ref.clone(), errno)));
        let e = h.try_read_view().err().unwrap();
        assert_eq!(e.kind, ErrorKind::StorageUnavailable);
        assert_eq!(e.io.unwrap().raw_os_error(), Some(errno));
        paths::READ_FAULT.with(|f| *f.borrow_mut() = None);
        assert_eq!(before, inventory(t.path()));
    }
    let cap = Caps {
        max_metadata_lock_pin_cache_bytes: 1,
        ..Caps::default()
    };
    let t2 = Temp::new();
    assert_eq!(
        StoreHandle::open_owner(t2.path(), &cap, resolver())
            .err()
            .unwrap()
            .kind,
        ErrorKind::CapacityExceeded
    );
    for cap in [
        Caps {
            max_series: 1,
            ..Caps::default()
        },
        Caps {
            max_hot_transient_bytes: 64,
            ..Caps::default()
        },
    ] {
        let t3 = Temp::new();
        write(
            t3.path().join(paths::LEGACY),
            fixture("logical-full-canonical.json").as_bytes(),
        );
        let bounded = StoreHandle::open_owner(t3.path(), &cap, resolver()).unwrap();
        let view = bounded.try_read_view().unwrap();
        let before_memory = bounded.memory_usage();
        let before_files = inventory(t3.path());
        assert_eq!(
            view.listing("kr").err().unwrap().kind,
            ErrorKind::CapacityExceeded
        );
        assert_eq!(
            bounded.memory_usage(),
            before_memory,
            "failed streaming read releases reservations"
        );
        assert_eq!(inventory(t3.path()), before_files);
    }
    let old_root = Temp::new();
    write(
        old_root.path().join(paths::LEGACY),
        fixture("logical-full-canonical.json").as_bytes(),
    );
    let old_owner = owner(&old_root);
    let old_view = old_owner.try_read_view().unwrap();
    let old_inventory = inventory(old_root.path());
    for errno in [libc::EIO, libc::ENOSPC, libc::EACCES, libc::ETIMEDOUT] {
        paths::READ_FAULT.with(|f| *f.borrow_mut() = Some((paths::LEGACY.into(), errno)));
        let error = old_view.listing("kr").err().unwrap();
        assert_eq!(error.kind, ErrorKind::StorageUnavailable);
        assert_eq!(error.io.unwrap().raw_os_error(), Some(errno));
        paths::READ_FAULT.with(|f| *f.borrow_mut() = None);
        assert_eq!(inventory(old_root.path()), old_inventory);
    }
}

#[test]
fn m2_contract_12_reader_distinguishes_evidence_conflict() {
    case("12");
    let t = Temp::new();
    let h = owner(&t);
    let l = logical();
    materialize(&t, 1, &l);
    let v = h.try_read_view().unwrap();
    let c = v.coordinate(&l.series[0].store_ref).unwrap();
    let r = c.envelope.projection_receipt.as_ref().unwrap();
    for label in ["canonical_sha", "proof", "framing"] {
        let evidence = WalProjection {
            tx_id: &r.tx_id,
            new_sha: &r.new_sha,
            canonical_and_evidence_valid: false,
            storage_available: true,
        };
        assert_eq!(
            validate_wal_projection(&c.envelope, &epoch(), &evidence).unwrap(),
            ProjectionCheck::EvidenceConflict,
            "{label}"
        );
    }
    let evidence = WalProjection {
        tx_id: &r.tx_id,
        new_sha: &r.new_sha,
        canonical_and_evidence_valid: false,
        storage_available: false,
    };
    assert_eq!(
        validate_wal_projection(&c.envelope, &epoch(), &evidence).unwrap(),
        ProjectionCheck::StorageUnavailable
    );
    let other = v.coordinate(&l.series[1].store_ref).unwrap();
    assert_eq!(other.receipt_binding, ReceiptBinding::Bound);
    println!("ID12 foundation validates supplied authority result only; actual WAL fail-isolate caller deferred");
}

#[test]
fn m2_contract_16_reader_checks_active_receipt() {
    case("16");
    let t = Temp::new();
    let h = owner(&t);
    let l = logical();
    materialize(&t, 1, &l);
    let v = h.try_read_view().unwrap();
    let c = v.coordinate(&l.series[0].store_ref).unwrap();
    let r = c.envelope.projection_receipt.as_ref().unwrap().clone();
    let w = WalProjection {
        tx_id: &r.tx_id,
        new_sha: &r.new_sha,
        canonical_and_evidence_valid: true,
        storage_available: true,
    };
    assert_eq!(
        validate_wal_projection(&c.envelope, &epoch(), &w).unwrap(),
        ProjectionCheck::Satisfied
    );
    let mut changed = c.envelope.clone();
    changed.projection_receipt = None;
    assert_eq!(
        validate_wal_projection(&changed, &epoch(), &w).unwrap(),
        ProjectionCheck::MissingOrStaleReceipt
    );
    for axis in ["epoch", "tx", "new_sha", "digest"] {
        let mut changed = c.envelope.clone();
        let rr = changed.projection_receipt.as_mut().unwrap();
        match axis {
            "epoch" => rr.ledger_epoch = "c".repeat(64),
            "tx" => rr.tx_id = "other".into(),
            "new_sha" => rr.new_sha = "d".repeat(64),
            _ => rr.projection_digest = "e".repeat(64),
        }
        assert_eq!(
            validate_wal_projection(&changed, &epoch(), &w).unwrap(),
            ProjectionCheck::MissingOrStaleReceipt
        );
    }
    materialize(&t, 2, &l);
    let latest = h.try_read_view().unwrap();
    assert_eq!(
        validate_wal_projection(
            &latest.coordinate(&l.series[0].store_ref).unwrap().envelope,
            &epoch(),
            &w
        )
        .unwrap(),
        ProjectionCheck::Satisfied
    );
    assert_eq!(
        h.try_legacy_write().err().unwrap().kind,
        ErrorKind::NewActiveReadOnly
    );
    println!("ID16 detection only; no actual new redo or ACK writes in foundation");
}

#[test]
fn m2_contract_17_reader_preserves_logical_fields() {
    case("17");
    let m: Value = serde_json::from_str(MANIFEST).unwrap();
    for name in [
        "logical-full-canonical.json",
        "logical-empty-eligibility.json",
        "logical-empty-dates.json",
    ] {
        let l = decode_legacy_full(fixture(name).as_bytes(), &Caps::default()).unwrap();
        assert_eq!(
            sha(&encode(&l).unwrap()),
            m["expected_old_reader"][name]["old_serialized_sha256"]
                .as_str()
                .unwrap()
        );
    }
    let good: Value = serde_json::from_str(fixture("logical-full-canonical.json")).unwrap();
    let mut bad = good.clone();
    bad["extra"] = true.into();
    assert!(decode_legacy_full(&serde_json::to_vec(&bad).unwrap(), &Caps::default()).is_err());
    let mut bad = good.clone();
    let duplicate = bad["series"][0].clone();
    bad["series"].as_array_mut().unwrap().push(duplicate);
    assert!(decode_legacy_full(&serde_json::to_vec(&bad).unwrap(), &Caps::default()).is_err());
    for key in ["next_retry_at", "last_error_class"] {
        let mut bad = good.clone();
        bad["series"][0]["dates"][0]
            .as_object_mut()
            .unwrap()
            .remove(key);
        assert!(decode_legacy_full(&serde_json::to_vec(&bad).unwrap(), &Caps::default()).is_err());
    }
    let raw = fixture("logical-full-canonical.json").replacen(
        "\"schema_version\": 1",
        "\"schema_version\": 1, \"schema_version\": 1",
        1,
    );
    assert_ne!(raw, fixture("logical-full-canonical.json"));
    assert!(decode_legacy_full(raw.as_bytes(), &Caps::default()).is_err());
    let mut bad = good.clone();
    bad["series"][0]["dates"][0]["expected"] = 0.into();
    assert!(decode_legacy_full(&serde_json::to_vec(&bad).unwrap(), &Caps::default()).is_err());
    let mut bad = good;
    let d = bad["series"][0]["dates"][0].clone();
    bad["series"][0]["dates"].as_array_mut().unwrap().push(d);
    assert!(decode_legacy_full(&serde_json::to_vec(&bad).unwrap(), &Caps::default()).is_err());
    let envelope = CoordinateEnvelopeV2 {
        physical_format_version: 2,
        ledger_epoch: epoch(),
        logical: logical().series[0].clone(),
        projection_receipt: None,
    };
    let raw = encode(&envelope).unwrap();
    assert!(decode_coordinate(&raw, &Caps::default()).is_ok());
    let mut missing: Value = serde_json::from_slice(&raw).unwrap();
    missing
        .as_object_mut()
        .unwrap()
        .remove("projection_receipt");
    assert!(decode_coordinate(&serde_json::to_vec(&missing).unwrap(), &Caps::default()).is_err());
    let text = String::from_utf8(raw).unwrap();
    let number = &envelope.logical.dates[0].attempt_count;
    let needle = format!("\"attempt_count\":{number}");
    for value in ["1.0", "1.00000000000000000001", "1e400", "true", "null"] {
        let changed = text.replacen(&needle, &format!("\"attempt_count\":{value}"), 1);
        assert_ne!(changed, text);
        assert!(
            decode_coordinate(changed.as_bytes(), &Caps::default()).is_err(),
            "strict numeric {value}"
        );
    }
}

#[test]
fn m2_contract_23_reader_namespace_readiness() {
    case("23");
    use std::os::unix::fs::symlink;
    let t = Temp::new();
    let h = owner(&t);
    write(
        t.path()
            .join(paths::NAMESPACE)
            .join("candidate/manifest.json"),
        b"protected",
    );
    assert_eq!(
        h.try_read_view().err().unwrap().kind,
        ErrorKind::NoStoreWithCandidate
    );
    let a = materialize(&t, 1, &logical());
    write(
        t.path().join(".series-date-ledger.json.historical.tmp"),
        b"protected old tmp",
    );
    write(
        t.path().join(paths::NAMESPACE).join("transient/unknown"),
        b"unknown keep",
    );
    let before = inventory(t.path());
    assert_eq!(h.try_read_view().unwrap().selection(), StoreSelection::New);
    assert_eq!(before, inventory(t.path()));
    let rp = t.path().join(paths::NAMESPACE).join(&a.metadata_root_ref);
    let original = fs::read(&rp).unwrap();
    fs::remove_file(&rp).unwrap();
    symlink(
        t.path().join(".series-date-ledger.json.historical.tmp"),
        &rp,
    )
    .unwrap();
    assert_eq!(
        h.try_read_view().err().unwrap().kind,
        ErrorKind::InvalidPath
    );
    fs::remove_file(&rp).unwrap();
    let outside = t.path().join("linked-root.json");
    write(&outside, &original);
    fs::hard_link(&outside, &rp).unwrap();
    assert_eq!(
        h.try_read_view().err().unwrap().kind,
        ErrorKind::OwnerMismatch
    );
    fs::remove_file(&rp).unwrap();
    assert!(h.try_read_view().is_err());
    write(&rp, &original);
    let mut wrong = a;
    wrong.physical_format_version = 9;
    write(
        t.path().join(paths::NAMESPACE).join("ACTIVE.json"),
        &encode(&wrong).unwrap(),
    );
    assert!(h.try_read_view().is_err());
    for path in [
        "../outside",
        "/absolute",
        "candle-store//krx/D/X.csv",
        "candle-store/krx/../X.csv",
        "candle-store\\krx\\D\\X.csv",
    ] {
        assert!(paths::components(path).is_err());
    }
    let root = paths::Dir::open_root(t.path()).unwrap();
    assert_eq!(
        root.read(
            "linked-root.json",
            unsafe { libc::geteuid() }.wrapping_add(1),
            100_000
        )
        .err()
        .unwrap()
        .kind,
        ErrorKind::OwnerMismatch
    );
}

#[test]
fn m2_contract_24_reader_listing_hash_compatibility() {
    case("24");
    let t = Temp::new();
    let h = owner(&t);
    write(
        t.path().join(paths::LEGACY),
        fixture("legacy-eligibility-only.json").as_bytes(),
    );
    let old = h.try_read_view().unwrap();
    for market in ["kr", "us", "KR", "absent"] {
        assert_eq!(
            old.listing(market).unwrap().hash().unwrap(),
            expected("legacy-eligibility-only.json", market)
        );
        assert_eq!(
            crate::candle_due::listing_validity_hash(t.path().to_str().unwrap(), market).unwrap(),
            expected("legacy-eligibility-only.json", market)
        );
    }
    drop(old);
    let l = logical();
    write(
        t.path().join(paths::LEGACY),
        fixture("logical-full-canonical.json").as_bytes(),
    );
    let full_old = h.try_read_view().unwrap();
    for market in ["kr", "us", "KR", "absent"] {
        assert_eq!(
            full_old.listing(market).unwrap().hash().unwrap(),
            expected("logical-full-canonical.json", market)
        );
    }
    drop(full_old);
    write(
        t.path().join(paths::LEGACY),
        br#"{"series":[],"series":[]}"#,
    );
    assert!(h.try_read_view().unwrap().listing("kr").is_err());
    write(
        t.path().join(paths::LEGACY),
        br#"{"unknown":{"dates":[{"a":"quoted\" and \\ bytes"}]},"series":[]}"#,
    );
    assert!(h
        .try_read_view()
        .unwrap()
        .listing("kr")
        .unwrap()
        .entries()
        .is_empty());
    write(
        t.path().join(paths::LEGACY),
        fixture("logical-full-canonical.json").as_bytes(),
    );
    for generation in [1, 42] {
        materialize(&t, generation, &l);
        for s in &l.series {
            fs::remove_file(
                t.path()
                    .join(paths::NAMESPACE)
                    .join(paths::payload_ref(&epoch(), &s.store_ref)),
            )
            .unwrap();
        }
        let v = h.try_read_view().unwrap();
        for market in ["kr", "us", "KR", "absent"] {
            assert_eq!(
                v.listing(market).unwrap().hash().unwrap(),
                expected("logical-full-canonical.json", market)
            );
            assert_eq!(
                crate::candle_due::listing_validity_hash(t.path().to_str().unwrap(), market)
                    .unwrap(),
                expected("logical-full-canonical.json", market)
            );
        }
        assert!(v.coordinate(&l.series[0].store_ref).is_err());
    }
    let mut a = materialize(&t, 43, &l);
    let rp = t.path().join(paths::NAMESPACE).join(&a.metadata_root_ref);
    let bytes = fs::read(&rp).unwrap();
    let changed = [b" \n".as_slice(), &bytes].concat();
    write(&rp, &changed);
    assert!(
        h.try_read_view().is_err(),
        "raw bytes changed without reference digest"
    );
    a.metadata_root_sha256 = sha(&changed);
    write(
        t.path().join(paths::NAMESPACE).join("ACTIVE.json"),
        &encode(&a).unwrap(),
    );
    assert_eq!(
        h.try_read_view()
            .unwrap()
            .listing("kr")
            .unwrap()
            .hash()
            .unwrap(),
        expected("logical-full-canonical.json", "kr")
    );
}

// Caller regressions use actual WAL/proof/CSV production functions on tmp data.
// Synthetic provider bytes carry no claim about a live provider response.
fn tree_bytes(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(root: &Path, p: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in fs::read_dir(p).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                out.insert(
                    p.strip_prefix(root).unwrap().to_owned(),
                    fs::read(p).unwrap(),
                );
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}
fn actual_old_commit(t: &Temp) -> (SeriesDateLedger, String, String) {
    let root = t.path().to_str().unwrap();
    let c = "candle-store/krx/D/005930.csv";
    let permit = legacy_write(root).unwrap();
    let rows = crate::candle_provenance::attribute_with(
        root,
        c,
        &[crate::candle::Candle::new(
            1788220800, 100.0, 101.0, 99.0, 100.0, 1.0,
        )],
        "D",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "t8451".into(),
            raw_response: "{}".into(),
            response_hash: sha(b"{}"),
            request_hash: sha(b"M2 synthetic exact caller"),
            end_proof: Some(crate::candle_ingestion::EndProof::TrContN),
            ..Default::default()
        }],
    )
    .unwrap();
    crate::candle_wal::merge(
        &permit,
        root,
        &t.path().join(c),
        rows,
        "D",
        crate::candle_wal::MergeMode::Upsert,
    )
    .unwrap();
    let logical = serde_json::from_slice(
        &fs::read(t.path().join("candle-ingestion/series-date-ledger.json")).unwrap(),
    )
    .unwrap();
    let (tx, new_sha) = crate::candle_wal::test_committed_receipt(root, c);
    (logical, tx, new_sha)
}

#[tokio::test]
async fn m2_caller_actual_writers_block_on_storage_admission_before_hidden_mutations() {
    let t = Temp::new();
    let h = owner(&t);
    materialize(&t, 1, &logical());
    h.block_startup_writes("synthetic startup storage block".into());
    let before = tree_bytes(t.path());
    let root = t.path().to_str().unwrap();
    // Invalid price would otherwise write quarantine before the CSV lock.
    let bad = [crate::candle::Candle::new(
        1788220800, -1.0, 2.0, 1.0, 1.0, 1.0,
    )];
    let kr = crate::candle_store::merge_write(root, "krx", "D", "005930", &bad)
        .await
        .unwrap_err();
    let us = crate::us_candle_store::merge_write(root, "D", "AAPL", &bad)
        .await
        .unwrap_err();
    let key = crate::candle_ingestion::IngestionKey {
        asset: "index_kr".into(),
        market: "krx".into(),
        symbol: "001".into(),
        timeframe: "D".into(),

        physical_id: None,
        identity_map_revision: None,};
    let staging = crate::candle_ingestion::stage_page_and_commit(
        root, "m2", &key, "001", "fixture", &bad, false,
    )
    .await
    .unwrap_err();
    let other = crate::candle_ingestion::merge_write(root, &key, "001", "fixture", &bad)
        .await
        .unwrap_err();
    for e in [kr, us, staging, other] {
        assert_eq!(
            e.downcast_ref::<StoreError>().unwrap().kind,
            ErrorKind::StorageUnavailable
        );
    }
    crate::candle_store::migrate_legacy_layout(root);
    assert_eq!(before, tree_bytes(t.path()));
    drop(h);
    assert!(matches!(
        legacy_write(root),
        Err(StoreError {
            kind: ErrorKind::OwnerMismatch,
            ..
        })
    ));
    assert_eq!(before, tree_bytes(t.path()));
}

#[test]
fn m2_caller_actual_wal_receipt_and_torn_tail_are_read_only() {
    let t = Temp::new();
    let h = owner(&t);
    let root = t.path().to_str().unwrap();
    let (logical, tx, new_sha) = actual_old_commit(&t);
    let c = &logical.series[0].store_ref;
    assert!(crate::candle_wal::is_committed(root, c).unwrap());
    materialize(&t, 1, &logical);
    let payload = t
        .path()
        .join(paths::NAMESPACE)
        .join(paths::payload_ref(&epoch(), c));
    let mut env = decode_coordinate(&fs::read(&payload).unwrap(), &Caps::default())
        .unwrap()
        .0;
    env.projection_receipt = Some(ProjectionReceiptV2 {
        tx_id: tx,
        new_sha,
        projection_digest: projection_digest(&env.logical).unwrap(),
        ledger_epoch: epoch(),
    });
    write(&payload, &encode(&env).unwrap());
    assert!(crate::candle_wal::is_committed(root, c).unwrap());
    let before = tree_bytes(t.path());
    crate::candle_wal::recover_all(root).unwrap();
    assert_eq!(before, tree_bytes(t.path()));
    // Actual startup and coverage consume typed metadata faults without a
    // writable recovery fallback. Preserve errno through anyhow context.
    for errno in [
        libc::EIO,
        libc::ENOENT,
        libc::ENOSPC,
        libc::EACCES,
        libc::ETIMEDOUT,
    ] {
        paths::READ_FAULT
            .with(|f| *f.borrow_mut() = Some((paths::payload_ref(&epoch(), c), errno)));
        crate::candle_wal::recover_all(root).unwrap();
        assert!(!crate::candle_wal::is_committed(root, c).unwrap());
        assert_eq!(h.recovery_status()["pending_count"], 1);
        paths::READ_FAULT.with(|f| *f.borrow_mut() = None);
        crate::candle_wal::recover_all(root).unwrap();
        assert_eq!(h.recovery_status()["pending_count"], 0);
        assert_eq!(before, tree_bytes(t.path()));
    }
    let valid = env.clone();
    for mode in ["null", "epoch", "tx", "sha", "digest"] {
        env = valid.clone();
        match mode {
            "null" => env.projection_receipt = None,
            "epoch" => env.projection_receipt.as_mut().unwrap().ledger_epoch = "c".repeat(64),
            "tx" => env.projection_receipt.as_mut().unwrap().tx_id = "foreign".into(),
            "sha" => env.projection_receipt.as_mut().unwrap().new_sha = "c".repeat(64),
            "digest" => env.projection_receipt.as_mut().unwrap().projection_digest = "c".repeat(64),
            _ => unreachable!(),
        }
        write(&payload, &encode(&env).unwrap());
        let before = tree_bytes(t.path());
        assert!(!crate::candle_wal::is_committed(root, c).unwrap(), "{mode}");
        crate::candle_wal::recover_all(root).unwrap();
        assert_eq!(h.recovery_status()["pending_count"], 1, "{mode}");
        assert_eq!(before, tree_bytes(t.path()), "{mode}");
    }
    write(&payload, &encode(&valid).unwrap());
    let wal = t
        .path()
        .join("candle-ingestion/wal")
        .join(format!("{}.wal", sha(c.as_bytes())));
    let mut raw = fs::read(&wal).unwrap();
    raw.extend_from_slice(b"NCW");
    write(&wal, &raw);
    let before = tree_bytes(t.path());
    assert!(!crate::candle_wal::is_committed(root, c).unwrap());
    crate::candle_wal::recover_all(root).unwrap();
    assert_eq!(h.recovery_status()["pending_count"], 1);
    assert_eq!(before, tree_bytes(t.path()));
    // A hostile long descriptor must not escape the read budget through a
    // retained error String. The exact descriptor remains on disk; diagnostics
    // identify its WAL file, rather than copying its untrusted contents.
    write(wal.with_extension("coordinate"), &vec![b'x'; 10_000]);
    let before = tree_bytes(t.path());
    let error = crate::candle_wal::recover_all(root).unwrap_err();
    assert!(format!("{error:#}").len() < 1024);
    assert_eq!(before, tree_bytes(t.path()));
    // Shared lease remains live until this reader is gone; no hidden exclusive.
    let view = h.try_read_view().unwrap();
    assert!(h.try_exclusive(ExclusivePurpose::ReconcileLegacy).is_err());
    drop(view);
}

#[test]
fn m2_caller_listing_preserves_actual_hash_and_borrowed_exclusive() {
    let t = Temp::new();
    let h = owner(&t);
    let root = t.path().to_str().unwrap();
    write(
        t.path().join("candle-ingestion/series-date-ledger.json"),
        fixture("legacy-eligibility-only.json").as_bytes(),
    );
    assert_eq!(
        crate::candle_due::listing_validity_hash(root, "kr").unwrap(),
        expected("legacy-eligibility-only.json", "kr")
    );
    let before = tree_bytes(t.path());
    let lease = h.try_exclusive(ExclusivePurpose::ReconcileLegacy).unwrap();
    assert!(!crate::candle_wal::is_committed_under_exclusive(
        root,
        "candle-store/krx/D/005930.csv",
        &lease
    ).unwrap());
    assert_eq!(before, tree_bytes(t.path()));
    drop(lease);
    materialize(&t, 1, &logical());
    for market in ["kr", "us", "KR", "absent"] {
        assert_eq!(
            crate::candle_due::listing_validity_hash(root, market).unwrap(),
            expected("logical-full-canonical.json", market)
        );
    }
}

#[test]
fn m2_caller_startup_fixture_child() {
    let Ok(destination) = std::env::var("M2_CALLER_STARTUP_FIXTURE") else {
        return;
    };
    let destination = Path::new(&destination);
    assert!(destination.starts_with(std::env::temp_dir()));
    assert!(!destination.exists());
    let t = Temp::new();
    let _owner = owner(&t);
    materialize(&t, 1, &logical());
    for (relative, bytes) in tree_bytes(t.path()) {
        write(destination.join(relative), &bytes);
    }
    println!("synthetic new namespace only; no importer/exporter executed");
}

#[test]
fn restart_proof_verification_releases_completed_proofs() {
    let t = Temp::new();
    // IMPL1-F1 B2: preserve the original 256KiB headroom above the now-fixed
    // verifier workspace; the proof-release and row_hash assertions stay intact.
    let caps = Caps { max_hot_transient_bytes: crate::candle_authority::WORKSPACE + 256 * 1024, ..Caps::default() };
    let h = StoreHandle::open_owner(t.path(), &caps, resolver()).unwrap();
    let root = t.path().to_str().unwrap();
    let coordinate = "candle-store/us/1m/AAPL.csv";
    let mut rows = Vec::new();
    for batch in 0..8 {
        let candles: Vec<_> = (0..128).map(|i| crate::candle::Candle::new(
            1788271200 + (batch * 128 + i) * 60, 100.0, 101.0, 99.0, 100.0, 1.0,
        )).collect();
        rows.extend(crate::candle_provenance::attribute_with(root, coordinate, &candles, "1m", vec![
            crate::candle_ingestion::ProviderProof {
                provider: "ls".into(), endpoint_tr: "g3203".into(),
                raw_response: "{}".into(), response_hash: sha(b"{}"),
                request_hash: sha(format!("synthetic-{batch}").as_bytes()),
                ..Default::default()
            }
        ]).unwrap());
    }
    // Interleaved proof references must not force all decoded proofs to coexist.
    rows.sort_by_key(|row| row.candle.ts % 128);
    let view = h.try_read_view().unwrap();
    let occupied = h.transient.reserve(256 * 1024 + 1).unwrap();
    let error = crate::candle_provenance::verify_with_view(root, coordinate, &rows, &view).unwrap_err();
    assert_eq!(error.downcast_ref::<StoreError>().unwrap().kind, ErrorKind::CapacityExceeded);
    drop(occupied);
    crate::candle_provenance::verify_with_view(root, coordinate, &rows, &view).unwrap();
    assert_eq!(h.memory_usage().1, 0);
    rows.last_mut().unwrap().row_hash = "corrupt".into();
    assert!(crate::candle_provenance::verify_with_view(root, coordinate, &rows, &view)
        .unwrap_err().to_string().contains("row_hash mismatch"));
    assert_eq!(h.memory_usage().1, 0);
}

#[test]
fn m2_caller_authority_memory_is_bounded_before_allocation() {
    let t = Temp::new();
    let caps = Caps {
        max_hot_transient_bytes: 4096,
        ..Caps::default()
    };
    let h = StoreHandle::open_owner(t.path(), &caps, resolver()).unwrap();
    let view = h.try_read_view().unwrap();
    let dense_empty_strings =
        br#"["","","","","","","","","","","","","","","","","","","","","","",""]"#;
    assert!(matches!(
        view.reserve_json_authority(dense_empty_strings, 64),
        Err(StoreError {
            kind: ErrorKind::CapacityExceeded,
            ..
        })
    ));
    assert_eq!(h.memory_usage().1, 0);
    let path = t.path().join("synthetic-authority");
    write(&path, &vec![0; 4096]);
    let before = tree_bytes(t.path());
    assert!(matches!(
        view.read_authority(&path, 1),
        Err(StoreError {
            kind: ErrorKind::CapacityExceeded,
            ..
        })
    ));
    assert_eq!(h.memory_usage().1, 0);
    assert_eq!(before, tree_bytes(t.path()));
    write(&path, b"bounded");
    let (bytes, ticket) = view.read_authority(&path, 8).unwrap();
    assert_eq!(bytes, b"bounded");
    assert_eq!(h.memory_usage().1, 64);
    drop(ticket);
    assert_eq!(h.memory_usage().1, 0);
}

#[test]
fn m2_caller_three_coverage_consumers_use_current_admission() {
    let t = Temp::new();
    let _h = owner(&t);
    let root = t.path().to_str().unwrap();
    let c = "candle-store/us/D/AAPL.csv";
    let permit = legacy_write(root).unwrap();
    let rows = crate::candle_provenance::attribute_with(
        root,
        c,
        &[crate::candle::Candle::new(
            1788220800, 100.0, 101.0, 99.0, 100.0, 1.0,
        )],
        "D",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: "g3204".into(),
            raw_response: "{}".into(),
            response_hash: sha(b"{}"),
            request_hash: sha(b"M2 synthetic US consumer"),
            ..Default::default()
        }],
    )
    .unwrap();
    crate::candle_wal::merge(
        &permit,
        root,
        &t.path().join(c),
        rows,
        "D",
        crate::candle_wal::MergeMode::Upsert,
    )
    .unwrap();
    drop(permit);
    crate::collection_targets::test_admit(root, &[], &["AAPL"]);
    let service = crate::candle_ingestion::CandleIngestionService::open(root).unwrap();
    service
        .register_required(
            crate::candle_ingestion::IngestionKey {
                asset: "equity_us".into(),
                market: "us".into(),
                symbol: "AAPL".into(),
                timeframe: "D".into(),

                physical_id: None,
                identity_map_revision: None,},
            "consumer_store_miss",
            Some(1788220800),
            Some(1788220800),
        )
        .unwrap();
    let request = service.snapshot().into_iter().next().unwrap();
    assert!(crate::candle_ingestion::test_target_satisfied(
        root, &request
    ));
    let old =
        crate::us_candle_store::committed_target_proofs(root, "D", "AAPL", "2026-09-01").unwrap();
    let logical: SeriesDateLedger = serde_json::from_slice(
        &fs::read(t.path().join("candle-ingestion/series-date-ledger.json")).unwrap(),
    )
    .unwrap();
    let (tx, new_sha) = crate::candle_wal::test_committed_receipt(root, c);
    materialize(&t, 1, &logical);
    let payload = t
        .path()
        .join(paths::NAMESPACE)
        .join(paths::payload_ref(&epoch(), c));
    let mut env = decode_coordinate(&fs::read(&payload).unwrap(), &Caps::default())
        .unwrap()
        .0;
    for satisfied in [false, true, false] {
        env.projection_receipt = satisfied.then(|| ProjectionReceiptV2 {
            tx_id: tx.clone(),
            new_sha: new_sha.clone(),
            projection_digest: projection_digest(&env.logical).unwrap(),
            ledger_epoch: epoch(),
        });
        write(&payload, &encode(&env).unwrap());
        assert_eq!(
            crate::candle_ingestion::test_target_satisfied(root, &request),
            satisfied
        );
        let got = crate::us_candle_store::committed_target_proofs(root, "D", "AAPL", "2026-09-01");
        if satisfied {
            assert_eq!(got.unwrap(), old);
        } else {
            assert!(got.is_err());
        }
        let before = tree_bytes(t.path());
        let calendar = crate::data_integrity_ledger::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: String::new(),
            generated_at: String::new(),
            entries: vec![],
        };
        let err = crate::data_integrity_ledger::reconcile_recent_series(
            root,
            &calendar,
            &[],
            chrono::DateTime::from_timestamp(1788220800, 0).unwrap(),
            logical.stats.limits.clone(),
        )
        .unwrap_err();
        assert_eq!(
            err.downcast_ref::<StoreError>().unwrap().kind,
            ErrorKind::NewActiveReadOnly
        );
        assert_eq!(before, tree_bytes(t.path()));
    }
}

#[test]
fn m2_caller_bootstrap_rechecks_actual_old_checkpoint_without_overwrite() {
    let t = Temp::new();
    let h = owner(&t);
    let root = t.path().to_str().unwrap();
    assert_eq!(
        h.try_read_view().unwrap().selection(),
        StoreSelection::NoStore
    );
    let (logical, _, _) = actual_old_commit(&t);
    let calendar = crate::data_integrity_ledger::MarketCalendarLedger {
        schema_version: 2,
        writer_revision: String::new(),
        generated_at: String::new(),
        entries: vec![],
    };
    let before = tree_bytes(t.path());
    crate::data_integrity_ledger::bootstrap_recent_series(
        root,
        &calendar,
        &[],
        chrono::DateTime::from_timestamp(1788220800, 0).unwrap(),
        logical.stats.limits.clone(),
    )
    .unwrap();
    assert_eq!(before, tree_bytes(t.path()));
}

#[test]
fn m2_caller_configured_parent_path_preserves_actual_fd_and_no_follow() {
    let t = Temp::new();
    fs::create_dir(t.path().join("child")).unwrap();
    let expected = paths::Dir::open_root(t.path()).unwrap().identity().unwrap();
    let with_parent = std::path::absolute(t.path().join("child/..")).unwrap();
    assert!(with_parent
        .components()
        .any(|c| c == std::path::Component::ParentDir));
    assert_eq!(
        paths::Dir::open_root(&with_parent)
            .unwrap()
            .identity()
            .unwrap(),
        expected
    );
    std::os::unix::fs::symlink(t.path().join("child"), t.path().join("link")).unwrap();
    assert_eq!(
        paths::Dir::open_root(&t.path().join("link/.."))
            .unwrap_err()
            .kind,
        ErrorKind::InvalidPath
    );
    assert!(paths::components("child/../metadata.json").is_err());
}

// Independent M2 caller review: exact frozen source plus synthetic boundary cases.
// No production route, environment credentials or broker client is invoked.
fn review_m2_bound_fixture(t: &Temp) -> (Arc<StoreHandle>, SeriesDateLedger, ProjectionReceiptV2) {
    let h = owner(t);
    let (logical, tx, new_sha) = actual_old_commit(t);
    let c = &logical.series[0].store_ref;
    materialize(t, 1, &logical);
    let payload = t
        .path()
        .join(paths::NAMESPACE)
        .join(paths::payload_ref(&epoch(), c));
    let mut env = decode_coordinate(&fs::read(&payload).unwrap(), &Caps::default())
        .unwrap()
        .0;
    let receipt = ProjectionReceiptV2 {
        tx_id: tx,
        new_sha,
        projection_digest: projection_digest(&env.logical).unwrap(),
        ledger_epoch: epoch(),
    };
    env.projection_receipt = Some(receipt.clone());
    write(&payload, &encode(&env).unwrap());
    assert!(crate::candle_wal::is_committed(
        t.path().to_str().unwrap(),
        c
    ).unwrap());
    crate::candle_wal::recover_all(t.path().to_str().unwrap()).unwrap();
    (h, logical, receipt)
}

#[test]
fn review_m2_descriptor_must_bind_observed_wal() {
    let t = Temp::new();
    let (_h, logical, _receipt) = review_m2_bound_fixture(&t);
    let c = &logical.series[0].store_ref;
    let rogue = t
        .path()
        .join("candle-ingestion/wal")
        .join(format!("{}.wal", "f".repeat(64)));
    assert_ne!(sha(c.as_bytes()), "f".repeat(64));
    write(&rogue, b"NCW-corrupt-unrelated-journal");
    write(rogue.with_extension("coordinate"), c.as_bytes());
    let before = tree_bytes(t.path());
    let result = crate::candle_wal::recover_all(t.path().to_str().unwrap());
    assert_eq!(
        before,
        tree_bytes(t.path()),
        "new observer must remain read-only"
    );
    println!("control valid committed=true; extra corrupt WAL descriptor aliases valid coordinate; result={result:?}");
    assert!(
        result.is_err(),
        "each enumerated WAL must bind its descriptor, not silently read another WAL"
    );
}

#[test]
fn review_m2_actual_receipt_survives_metadata_generation_only() {
    let t = Temp::new();
    let (h, logical, receipt) = review_m2_bound_fixture(&t);
    let c = &logical.series[0].store_ref;
    materialize(&t, 2, &logical);
    let payload = t
        .path()
        .join(paths::NAMESPACE)
        .join(paths::payload_ref(&epoch(), c));
    let mut env = decode_coordinate(&fs::read(&payload).unwrap(), &Caps::default())
        .unwrap()
        .0;
    env.projection_receipt = Some(receipt);
    write(&payload, &encode(&env).unwrap());
    let before = tree_bytes(t.path());
    let view = h.try_read_view().unwrap();
    assert_eq!(
        crate::candle_wal::new_projection(t.path().to_str().unwrap(), c, &view).unwrap(),
        ProjectionCheck::Satisfied
    );
    crate::candle_wal::recover_all(t.path().to_str().unwrap()).unwrap();
    assert_eq!(before, tree_bytes(t.path()));
}

#[test]
fn review_m2_held_permit_rejects_replaced_owner_before_wal_write() {
    let t = Temp::new();
    let _h = owner(&t);
    let root = t.path().to_str().unwrap();
    let permit = legacy_write(root).unwrap();
    let owner_file = t.path().join(paths::NAMESPACE).join("OWNER.json");
    let bytes = fs::read(&owner_file).unwrap();
    let mut value: Value = serde_json::from_slice(&bytes).unwrap();
    value["installation_id"] = serde_json::json!("b".repeat(64));
    write(&owner_file, &serde_json::to_vec(&value).unwrap());
    let before = tree_bytes(t.path());
    let error = crate::candle_wal::merge(
        &permit,
        root,
        &t.path().join("candle-store/krx/D/005930.csv"),
        vec![],
        "D",
        crate::candle_wal::MergeMode::Upsert,
    )
    .unwrap_err();
    assert_eq!(
        error.downcast_ref::<StoreError>().unwrap().kind,
        ErrorKind::OwnerMismatch
    );
    assert_eq!(before, tree_bytes(t.path()));
}

#[test]
fn review_m2_actual_startup_rejects_symlink_before_creation() {
    let t = Temp::new();
    let outside = Temp::new();
    std::os::unix::fs::symlink(outside.path(), t.path().join("link")).unwrap();
    let attempted = t.path().join("link/new-root");
    let before = tree_bytes(outside.path());
    let startup = Startup::acquire(attempted.to_str().unwrap());
    assert!(startup.owner.is_none());
    println!(
        "actual Startup failure={:?}; outside_new_root={}",
        startup.error,
        outside.path().join("new-root").exists()
    );
    assert_eq!(
        before,
        tree_bytes(outside.path()),
        "no-follow startup must not create through rejected symlink"
    );
    assert!(
        !outside.path().join("new-root").exists(),
        "no-follow failure must preserve directory namespace as well as file bytes"
    );
}

#[test]
fn m2_contract_01_incremental_hot_update_and_performance_budget() {
    contract("01");
    let t = Temp::new();
    let h = owner(&t);
    let original = logical();
    materialize(&t, 1, &original);
    let coordinate = original.series[0].store_ref.clone();
    let before_root = fs::read(t.path().join(paths::NAMESPACE).join("ACTIVE.json")).unwrap();
    let other_path = paths::payload_ref(&epoch(), &original.series[1].store_ref);
    let other_before = fs::read(t.path().join(paths::NAMESPACE).join(&other_path)).unwrap();
    let mut samples = Vec::new();
    for index in 0..Caps::default().warm_samples {
        let permit = h.try_new_write().unwrap();
        let commit = writer::apply_wal_rows(
            t.path().to_str().unwrap(),
            &coordinate,
            &[row(1_788_220_800 + index as i64)],
            None,
            &format!("hot-{index}"),
            &new_sha('a'),
            &permit,
        )
        .unwrap();
        assert_eq!(commit.metrics.coordinate_payload_reads, 1);
        assert_eq!(commit.metrics.coordinate_payload_writes, 1);
        assert_eq!(commit.metrics.unrelated_coordinate_payload_reads, 0);
        assert_eq!(commit.metrics.unrelated_coordinate_payload_writes, 0);
        assert_eq!(commit.metrics.full_index_rewrites, 0);
        assert_eq!(commit.metrics.whole_ledger_parse_sorts, 0);
        samples.push(commit.metrics.elapsed_micros as u64 / 1_000);
    }
    samples.sort_unstable();
    let p95 = samples[(samples.len() * 95).div_ceil(100) - 1];
    println!("M2 hot warm_samples={} p95_ms={p95}", samples.len());
    crate::test_latency::record_latency_budget(
        "m2_contract_01_incremental_hot_update_and_performance_budget",
        "hot_update_p95_ms",
        p95 as u128,
        Caps::default().normal_hot_p95_ms as u128,
    );
    assert_eq!(
        before_root,
        fs::read(t.path().join(paths::NAMESPACE).join("ACTIVE.json")).unwrap()
    );
    assert_eq!(
        other_before,
        fs::read(t.path().join(paths::NAMESPACE).join(other_path)).unwrap()
    );
    let current = h.try_read_view().unwrap().coordinate(&coordinate).unwrap();
    assert_eq!(
        current.envelope.logical.eligibility,
        original.series[0].eligibility
    );
    let states = current
        .envelope
        .logical
        .dates
        .iter()
        .map(|date| date.state)
        .collect::<Vec<_>>();
    assert!(states.contains(&crate::data_integrity_ledger::SeriesDateState::Partial));
}

#[test]
fn m2_contract_02_same_coordinate_writers_preserve_both_dates() {
    contract("02");
    let t = Temp::new();
    let h = owner(&t);
    let original = logical();
    materialize(&t, 1, &original);
    let coordinate = &original.series[1].store_ref;
    let first = h.try_new_write().unwrap();
    let second = h.try_new_write().unwrap();
    writer::apply_wal_rows(
        t.path().to_str().unwrap(),
        coordinate,
        &[row(1_788_307_200)],
        None,
        "same-coordinate-a",
        &new_sha('b'),
        &first,
    )
    .unwrap();
    writer::apply_wal_rows(
        t.path().to_str().unwrap(),
        coordinate,
        &[row(1_788_393_600)],
        None,
        "same-coordinate-b",
        &new_sha('c'),
        &second,
    )
    .unwrap();
    drop((first, second));
    let coordinate = h.try_read_view().unwrap().coordinate(coordinate).unwrap();
    assert!(coordinate
        .envelope
        .logical
        .dates
        .iter()
        .any(|date| date.trading_date == "20260902"));
    assert!(coordinate
        .envelope
        .logical
        .dates
        .iter()
        .any(|date| date.trading_date == "20260903"));
}

fn distinct_coordinates(same_bucket: bool) -> (String, String) {
    let mut first: Option<(String, String)> = None;
    for value in 0..100_000u32 {
        let coordinate = format!("candle-store/krx/D/{value:06}.csv");
        let bucket = sha(coordinate.as_bytes())[..2].to_owned();
        if let Some((first_bucket, first_coordinate)) = &first {
            if (same_bucket && first_bucket == &bucket) || (!same_bucket && first_bucket != &bucket)
            {
                return (first_coordinate.clone(), coordinate);
            }
        } else {
            first = Some((bucket, coordinate));
        }
    }
    panic!("coordinate pair")
}

fn publish_pair(same_bucket: bool) {
    let t = Temp::new();
    let h = owner(&t);
    materialize(&t, 1, &logical());
    let (a, b) = distinct_coordinates(same_bucket);
    for (index, coordinate) in [a.clone(), b.clone()].into_iter().enumerate() {
        let permit = h.try_new_write().unwrap();
        let commit = writer::apply_wal_rows(
            t.path().to_str().unwrap(),
            &coordinate,
            &[row(1_788_220_800)],
            None,
            &format!("new-pair-{index}"),
            &new_sha(if index == 0 { 'd' } else { 'e' }),
            &permit,
        )
        .unwrap();
        assert!(commit.metrics.new_coordinate);
        assert_eq!(commit.metrics.active_writes, 1);
    }
    let view = h.try_read_view().unwrap();
    assert!(view.coordinate(&a).is_ok());
    assert!(view.coordinate(&b).is_ok());
    assert_eq!(view.root().unwrap().metadata_generation, 3);
}

#[test]
fn m2_contract_03_same_bucket_new_coordinates_keep_both_entries() {
    contract("03");
    publish_pair(true);
}

#[test]
fn m2_contract_04_different_bucket_new_coordinates_keep_both_pages() {
    contract("04");
    publish_pair(false);
}

#[test]
fn m2_contract_05_payload_before_metadata_failure_is_resumable() {
    contract("05");
    let t = Temp::new();
    let h = owner(&t);
    materialize(&t, 1, &logical());
    let coordinate = "candle-store/krx/D/888888.csv";
    let permit = h.try_new_write().unwrap();
    paths::WRITE_FAULT
        .with(|fault| *fault.borrow_mut() = Some(("rename".into(), "metadata/pages".into())));
    let failed = writer::apply_wal_rows(
        t.path().to_str().unwrap(),
        coordinate,
        &[row(1_788_220_800)],
        None,
        "metadata-retry",
        &new_sha('f'),
        &permit,
    )
    .unwrap_err();
    assert_eq!(failed.kind, ErrorKind::StorageUnavailable);
    assert!(h.try_read_view().unwrap().coordinate(coordinate).is_err());
    assert!(t
        .path()
        .join(paths::NAMESPACE)
        .join(paths::payload_ref(&epoch(), coordinate))
        .is_file());
    paths::WRITE_FAULT.with(|fault| *fault.borrow_mut() = None);
    writer::apply_wal_rows(
        t.path().to_str().unwrap(),
        coordinate,
        &[row(1_788_220_800)],
        None,
        "metadata-retry",
        &new_sha('f'),
        &permit,
    )
    .unwrap();
    drop(permit);
    assert!(h.try_read_view().unwrap().coordinate(coordinate).is_ok());
}

#[test]
fn m2_contract_07_exclusive_drain_prevents_reconcile_crossing_commit() {
    contract("07");
    let t = Temp::new();
    let h = owner(&t);
    materialize(&t, 1, &logical());
    let shared = h.try_new_write().unwrap();
    let started = std::time::Instant::now();
    let error = h
        .try_tool_exclusive(ToolExclusivePurpose::ReconcilePhysical, None)
        .err()
        .unwrap();
    assert_eq!(error.kind, ErrorKind::GenerationBusy);
    crate::test_latency::record_latency_budget(
        "m2_contract_07_exclusive_drain_prevents_reconcile_crossing_commit",
        "exclusive_busy_reject_ms",
        started.elapsed().as_millis(),
        Caps::default().lease_wait_p95_ms as u128,
    );
    drop(shared);
    let active_sha = sha(&fs::read(t.path().join(paths::NAMESPACE).join("ACTIVE.json")).unwrap());
    assert!(h
        .try_tool_exclusive(ToolExclusivePurpose::ReconcilePhysical, Some(&active_sha))
        .is_ok());
}

#[test]
fn m2_contract_10_error_projection_preserves_retry_fields_and_empty_identity() {
    contract("10");
    let t = Temp::new();
    let original = logical().series[0].clone();
    let before = original.dates.clone();
    let coordinate = original.store_ref.clone();
    let projected = crate::data_integrity_ledger::project_wal_coordinate(
        t.path().to_str().unwrap(),
        &coordinate,
        Some(original),
        &[],
        Some("synthetic_storage"),
    )
    .unwrap();
    for (old, new) in before.iter().zip(&projected.dates) {
        assert_eq!(
            new.state,
            crate::data_integrity_ledger::SeriesDateState::Retry
        );
        assert_eq!(new.expected, old.expected);
        assert_eq!(new.attempt_count, old.attempt_count);
        assert_eq!(new.next_retry_at, old.next_retry_at);
        assert_eq!(new.request_hash, old.request_hash);
    }
    let coordinate = "candle-store/krx/D/777777.csv";
    let empty = crate::data_integrity_ledger::project_wal_coordinate(
        t.path().to_str().unwrap(),
        coordinate,
        None,
        &[],
        Some("synthetic_storage"),
    )
    .unwrap();
    assert_eq!(empty.store_ref, coordinate);
    assert!(empty.dates.is_empty());
    assert_eq!(empty.eligibility.eligibility_start_date, "");
}

#[test]
fn m2_wal_projection_publishes_without_a_calendar() {
    let t = Temp::without_calendar();
    let coordinate = "candle-store/krx/D/777777.csv";
    let rows = vec![row(1_788_307_200)];
    let handle = owner(&t);
    let permit = handle.try_legacy_write().unwrap();
    crate::data_integrity_ledger::apply_wal_rows(
        t.path().to_str().unwrap(), coordinate, &rows, None, &permit,
    ).unwrap();
    let bytes = fs::read(t.path().join("candle-ingestion/series-date-ledger.json")).unwrap();
    let ledger: crate::data_integrity_ledger::SeriesDateLedger = serde_json::from_slice(&bytes).unwrap();
    let day = &ledger.series[0].dates[0];
    assert_eq!(day.trading_date, "20260902");
    assert_eq!(day.calendar_proof_id, "");
    assert_eq!(day.state, crate::data_integrity_ledger::SeriesDateState::Complete);
    assert_eq!(day.observed_rows_hash, sha(rows[0].row_hash.as_bytes()));
}

#[test]
fn degate_physical_reader_preserves_old_proof_and_two_new_rows() {
    let data = Temp::without_calendar();
    let handle = owner(&data);
    let root = data.path().to_str().unwrap();
    let coordinate = "candle-store/krx/D/005930.csv";
    let old = row(1_736_035_200); // 2025-01-05, outside the old calendar fixture.
    let rows = [old.clone(), row(old.candle.ts + 86400), row(old.candle.ts + 172800)];
    let mut series = crate::data_integrity_ledger::project_wal_coordinate(
        root, coordinate, None, std::slice::from_ref(&old), None,
    ).unwrap();
    series.dates[0].calendar_proof_id = "retained-old-proof".into();
    let mut ledger = logical();
    ledger.series = vec![series];
    materialize(&data, 1, &ledger);
    // Real physical writer/codec extends the old nonempty proof with two empty ones.
    let permit = handle.try_new_write().unwrap();
    writer::apply_wal_rows(root, coordinate, &rows, None, "degate-mixed", &new_sha('e'), &permit).unwrap();
    drop(permit);
    let view = handle.try_read_view().unwrap();
    let read = view.coordinate(coordinate).unwrap();
    assert_eq!(read.envelope.logical.dates.iter().map(|d| (d.calendar_proof_id.as_str(), d.observed_rows, d.state)).collect::<Vec<_>>(), vec![
        ("retained-old-proof", 1, crate::data_integrity_ledger::SeriesDateState::Complete),
        ("", 1, crate::data_integrity_ledger::SeriesDateState::Complete),
        ("", 1, crate::data_integrity_ledger::SeriesDateState::Complete),
    ]);
    // Existing six-column history and new ten-column rows share the same CSV.
    let c = old.candle;
    write(data.path().join(coordinate), format!("{},{},{},{},{},{}\n{}{}", c.ts, c.open, c.high, c.low, c.close, c.volume, rows[1].encode(), rows[2].encode()).as_bytes());
    let (bytes, _ticket) = view.read_authority(&data.path().join(coordinate), 1).unwrap();
    let parsed = std::str::from_utf8(&bytes).unwrap().lines().map(crate::candle_csv::Row::parse).collect::<anyhow::Result<Vec<_>>>().unwrap();
    assert_eq!(parsed, rows);
    assert_eq!(read.envelope.logical.dates[2].observed_rows_hash, sha(rows[2].row_hash.as_bytes()));
}

#[test]
fn m2_wal_projection_preserves_preexisting_empty_proof_without_new_rows() {
    let t = Temp::new();
    let mut previous = logical().series[1].clone();
    previous.dates[0].calendar_proof_id.clear();
    let coordinate = previous.store_ref.clone();
    let projected = crate::data_integrity_ledger::project_wal_coordinate(
        t.path().to_str().unwrap(),
        &coordinate,
        Some(previous),
        &[],
        None,
    )
    .unwrap();
    assert_eq!(projected.dates[0].calendar_proof_id, "");
}

#[test]
fn m2_overseas_derivative_projection_needs_no_calendar_axis() {
    let t = Temp::new();
    let projected = crate::data_integrity_ledger::project_wal_coordinate(
        t.path().to_str().unwrap(),
        "candle-store/derivatives/cme/1m/NQU26.csv",
        None,
        &[row(1_788_220_800)],
        None,
    )
    .unwrap();
    assert_eq!(projected.dates.len(), 1);
    assert_eq!(
        projected.dates[0].calendar_proof_id,
        ""
    );
}

#[test]
fn m2_contract_13_private_import_interruption_resumes_without_publication() {
    contract("13");
    let data = Temp::new();
    let work = Temp::new();
    drop(owner(&data));
    let source = data.path().join(paths::LEGACY);
    write(&source, fixture("logical-full-canonical.json").as_bytes());
    let source_sha = sha(&fs::read(&source).unwrap());
    let old = fs::read(&source).unwrap();
    let fault = migration::test_fault(migration::TestFault::ImportAfter(2));
    let failed = migration::import_or_resume(&migration::ImportRequest {
        data_root: data.path(),
        work_dir: work.path(),
        source: &source,
        source_sha256: &source_sha,
        migration_id: "resume-case",
        expected_head: &"d".repeat(40),
        caps: &Caps::default(),
        deadline: std::time::Duration::from_secs(30),
        resume: false,
    })
    .unwrap_err();
    drop(fault);
    assert_eq!(failed.kind, ErrorKind::StorageUnavailable);
    assert!(!data
        .path()
        .join(paths::NAMESPACE)
        .join("ACTIVE.json")
        .exists());
    assert_eq!(old, fs::read(&source).unwrap());
    let result = migration::import_or_resume(&migration::ImportRequest {
        data_root: data.path(),
        work_dir: work.path(),
        source: &source,
        source_sha256: &source_sha,
        migration_id: "resume-case",
        expected_head: &"d".repeat(40),
        caps: &Caps::default(),
        deadline: std::time::Duration::from_secs(30),
        resume: true,
    })
    .unwrap();
    assert_eq!(result.resumed_from, 2);
    assert_eq!(result.series, logical().series.len());
    assert!(!data
        .path()
        .join(paths::NAMESPACE)
        .join("ACTIVE.json")
        .exists());
}

#[test]
fn m2_contract_13_private_redo_deadline_checkpoint_resumes() {
    contract("13");
    let data = Temp::new();
    let work = Temp::new();
    let source = data.path().join(paths::LEGACY);
    write(&source, fixture("logical-full-canonical.json").as_bytes());
    // Temp::new supplies the required synthetic market calendar.
    let source_sha = sha(&fs::read(&source).unwrap());
    let handle = owner(&data);
    for (coordinate, timestamp) in [
        ("candle-store/krx/D/005930.csv", 1_788_307_200),
        ("candle-store/index/krx/D/001.csv", 1_788_393_600),
    ] {
        let rows = attributed_gate_rows(
            data.path().to_str().unwrap(),
            coordinate,
            timestamp,
            "redo-deadline",
        );
        let permit = handle.try_legacy_write().unwrap();
        crate::candle_wal::test_committed_unapplied(
            &permit,
            data.path().to_str().unwrap(),
            &data.path().join(coordinate),
            &rows,
        )
        .unwrap();
    }
    drop(handle);
    let old = fs::read(&source).unwrap();
    let fault = migration::test_fault(migration::TestFault::RedoDeadlineAfter(1));
    let failed = migration::import_or_resume(&migration::ImportRequest {
        data_root: data.path(),
        work_dir: work.path(),
        source: &source,
        source_sha256: &source_sha,
        migration_id: "redo-resume-case",
        expected_head: &"d".repeat(40),
        caps: &Caps::default(),
        deadline: std::time::Duration::from_secs(30),
        resume: false,
    })
    .unwrap_err();
    drop(fault);
    assert_eq!(failed.kind, ErrorKind::StorageUnavailable);
    assert!(failed
        .to_string()
        .contains("private redo deadline exceeded"));
    assert!(!data
        .path()
        .join(paths::NAMESPACE)
        .join("ACTIVE.json")
        .exists());
    assert_eq!(old, fs::read(&source).unwrap());
    let checkpoint: Value = serde_json::from_slice(
        &fs::read(
            work.path()
                .join("candidates/redo-resume-case/checkpoint.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let redo_progress = checkpoint["redo_next_recovery"].as_u64().unwrap_or(0);
    let boundary: Value = serde_json::from_slice(
        &fs::read(
            work.path()
                .join("candidates/redo-resume-case/boundary.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let candidate = work.path().join("candidates/redo-resume-case/store");
    let redone_path = [
        "candle-store/krx/D/005930.csv",
        "candle-store/index/krx/D/001.csv",
    ]
    .into_iter()
    .map(|coordinate| {
        candidate.join(paths::payload_ref(
            boundary["epoch"].as_str().unwrap(),
            coordinate,
        ))
    })
    .find(|path| {
        serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap()["projection_receipt"]
            .is_object()
    })
    .unwrap();
    let valid_redo = fs::read(&redone_path).unwrap();
    let mut corrupted: Value = serde_json::from_slice(&valid_redo).unwrap();
    corrupted["projection_receipt"]["projection_digest"] = Value::String("0".repeat(64));
    write(&redone_path, &encode(&corrupted).unwrap());
    let rejected = migration::import_or_resume(&migration::ImportRequest {
        data_root: data.path(),
        work_dir: work.path(),
        source: &source,
        source_sha256: &source_sha,
        migration_id: "redo-resume-case",
        expected_head: &"d".repeat(40),
        caps: &Caps::default(),
        deadline: std::time::Duration::from_secs(30),
        resume: true,
    })
    .unwrap_err();
    assert!(rejected
        .to_string()
        .contains("resumed private redo result mismatch"));
    write(&redone_path, &valid_redo);
    let resumed = migration::import_or_resume(&migration::ImportRequest {
        data_root: data.path(),
        work_dir: work.path(),
        source: &source,
        source_sha256: &source_sha,
        migration_id: "redo-resume-case",
        expected_head: &"d".repeat(40),
        caps: &Caps::default(),
        deadline: std::time::Duration::from_secs(30),
        resume: true,
    })
    .unwrap();
    assert_eq!(redo_progress, 1);
    assert_eq!(resumed.series, logical().series.len());
    assert!(!data
        .path()
        .join(paths::NAMESPACE)
        .join("ACTIVE.json")
        .exists());
    fs::remove_file(
        data.path()
            .join("shared/market-calendar/market-ledger.json"),
    )
    .unwrap();
    let verify_exit = tool::run(migration_tool_args(
        "verify",
        &data,
        &work,
        &source,
        &source_sha,
        "redo-resume-case",
    ));
    assert_eq!(verify_exit, 3, "verify must surface missing calendar");
}

#[test]
fn m2_contract_14_active_parent_fsync_unknown_recovers_before_terminalize() {
    contract("14");
    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "active-fsync");
    let old = fs::read(&source).unwrap();
    paths::WRITE_FAULT
        .with(|fault| *fault.borrow_mut() = Some(("parent_fsync".into(), "ACTIVE.json".into())));
    let error = migration::activate(
        data.path(),
        work.path(),
        &source,
        &source_sha,
        "active-fsync",
        &"d".repeat(40),
        None,
        &caps,
        resolver(),
    )
    .unwrap_err();
    paths::WRITE_FAULT.with(|fault| *fault.borrow_mut() = None);
    assert_eq!(error.kind, ErrorKind::UnknownActivation);
    let recovered = activate_migration(&data, &work, &source, &source_sha, "active-fsync", &caps);
    assert!(recovered.recovered_publication);
    assert_eq!(old, fs::read(&source).unwrap());
}

#[test]
fn m2_contract_15_terminalize_failure_two_restarts_are_idempotent() {
    contract("15");
    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "terminal-restart");
    let fault = migration::test_fault(migration::TestFault::Terminalize);
    let error = migration::activate(
        data.path(),
        work.path(),
        &source,
        &source_sha,
        "terminal-restart",
        &"d".repeat(40),
        None,
        &caps,
        resolver(),
    )
    .unwrap_err();
    drop(fault);
    assert_eq!(error.kind, ErrorKind::UnknownActivation);
    let first = activate_migration(
        &data,
        &work,
        &source,
        &source_sha,
        "terminal-restart",
        &caps,
    );
    let second = activate_migration(
        &data,
        &work,
        &source,
        &source_sha,
        "terminal-restart",
        &caps,
    );
    assert!(first.recovered_publication && second.recovered_publication);
    assert_eq!(first.active_sha256, second.active_sha256);
}

#[test]
fn m2_contract_18_coordinate_date_cap_keeps_last_good() {
    contract("18");
    let mut series = logical().series[0].clone();
    let template = series.dates[0].clone();
    series.dates = (0..16_384)
        .map(|index| {
            let mut date = template.clone();
            date.trading_date = format!("x{index:05}");
            date
        })
        .collect();
    let envelope = CoordinateEnvelopeV2 {
        physical_format_version: 2,
        ledger_epoch: epoch(),
        logical: series.clone(),
        projection_receipt: None,
    };
    let bytes = encode(&envelope).unwrap();
    assert!(bytes.len() <= Caps::default().max_coordinate_bytes);
    assert!(decode_coordinate(&bytes, &Caps::default()).is_ok());
    series.dates.push({
        let mut date = template;
        date.trading_date = "overflow".into();
        date
    });
    let over = encode(&CoordinateEnvelopeV2 {
        physical_format_version: 2,
        ledger_epoch: epoch(),
        logical: series,
        projection_receipt: None,
    })
    .unwrap();
    assert_eq!(
        decode_coordinate(&over, &Caps::default()).unwrap_err().kind,
        ErrorKind::CapacityExceeded
    );
}

#[test]
fn m2_contract_19_resume_identity_mismatch_preserves_candidate() {
    contract("19");
    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "identity-case");
    let before = inventory(work.path());
    let error = migration::import_or_resume(&migration::ImportRequest {
        data_root: data.path(),
        work_dir: work.path(),
        source: &source,
        source_sha256: &new_sha('0'),
        migration_id: "identity-case",
        expected_head: &"d".repeat(40),
        caps: &caps,
        deadline: std::time::Duration::from_secs(30),
        resume: true,
    })
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::IdentityMismatch);
    assert_eq!(before, inventory(work.path()));
    assert_eq!(source_sha, sha(&fs::read(source).unwrap()));
}

#[test]
fn m2_contract_19_source_bound_cap_rejects_larger_value() {
    contract("19");
    let mut caps = Caps::default();
    caps.max_input_bytes += 100;
    let expected_sha = new_sha('a');
    let error = migration::validate_source_bound_identity(
        &caps,
        caps.max_input_bytes as u64 - 1,
        &expected_sha,
        &expected_sha,
    )
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::IdentityMismatch);
    assert!(error.detail.contains("must equal source byte length"));
}

#[test]
fn m2_contract_19_source_bound_cap_rejects_smaller_value() {
    contract("19");
    let mut caps = Caps::default();
    caps.max_input_bytes += 100;
    let expected_sha = new_sha('a');
    let error = migration::validate_source_bound_identity(
        &caps,
        caps.max_input_bytes as u64 + 1,
        &expected_sha,
        &expected_sha,
    )
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::IdentityMismatch);
    assert!(error.detail.contains("must equal source byte length"));
    migration::validate_source_bound_identity(
        &caps,
        caps.max_input_bytes as u64,
        &expected_sha,
        &expected_sha,
    )
    .unwrap();
}

#[test]
fn m2_contract_19_source_bound_cap_rejects_equal_size_wrong_sha() {
    contract("19");
    let mut caps = Caps::default();
    caps.max_input_bytes += 100;
    let error = migration::validate_source_bound_identity(
        &caps,
        caps.max_input_bytes as u64,
        &new_sha('a'),
        &new_sha('b'),
    )
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::IdentityMismatch);
    assert!(error.detail.contains("sha256 mismatch"));
}

#[test]
fn m2_contract_19_verify_rejects_source_path_retargeted_before_parse() {
    contract("19");
    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "retarget-before-parse");
    let mut replacement = fs::read(&source).unwrap();
    replacement.push(b'\n');
    write(migration::test_source_replacement(&source), &replacement);
    let fault = migration::test_fault(migration::TestFault::SourcePathRetargetBeforeParse);
    let error = migration::verify(migration::VerifyRequest {
        data_root: data.path(),
        work_dir: work.path(),
        source: &source,
        source_sha256: &source_sha,
        migration_id: "retarget-before-parse",
        expected_head: &"d".repeat(40),
        caps: &caps,
        deadline: std::time::Duration::from_secs(30),
    })
    .unwrap_err();
    drop(fault);
    assert_eq!(error.kind, ErrorKind::IdentityMismatch);
}

#[test]
fn m2_contract_19_verify_rejects_same_size_source_change_before_parse() {
    contract("19");
    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "same-size-before-parse");
    let original = fs::read(&source).unwrap();
    let original_text = std::str::from_utf8(&original).unwrap();
    let replacement = original_text.replacen("\"schema_version\": 1", "\"schema_version\":1 ", 1);
    assert_ne!(replacement.as_bytes(), original);
    assert_eq!(replacement.len(), original.len());
    write(
        migration::test_source_replacement(&source),
        replacement.as_bytes(),
    );
    let fault = migration::test_fault(migration::TestFault::SourceBytesRewriteBeforeParse);
    let error = migration::verify(migration::VerifyRequest {
        data_root: data.path(),
        work_dir: work.path(),
        source: &source,
        source_sha256: &source_sha,
        migration_id: "same-size-before-parse",
        expected_head: &"d".repeat(40),
        caps: &caps,
        deadline: std::time::Duration::from_secs(30),
    })
    .unwrap_err();
    drop(fault);
    assert_eq!(error.kind, ErrorKind::IdentityMismatch);
}

#[test]
fn m2_contract_19_verify_accepts_source_bound_parse() {
    contract("19");
    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "bound-source-parse");
    let verified = migration::verify(migration::VerifyRequest {
        data_root: data.path(),
        work_dir: work.path(),
        source: &source,
        source_sha256: &source_sha,
        migration_id: "bound-source-parse",
        expected_head: &"d".repeat(40),
        caps: &caps,
        deadline: std::time::Duration::from_secs(30),
    })
    .unwrap();
    assert_eq!(verified.status, "verified");
    assert_eq!(verified.source_sha256, source_sha);
}

#[test]
fn m2_contract_21_atomic_temp_guard_cleans_prepublication_failures() {
    contract("21");
    let t = Temp::new();
    let dir = paths::Dir::open_root(t.path()).unwrap();
    for stage in ["create", "write", "file_fsync", "rename"] {
        paths::WRITE_FAULT
            .with(|fault| *fault.borrow_mut() = Some((stage.into(), "ledger.json".into())));
        assert!(dir
            .atomic_write(
                "owned/ledger.json",
                b"bytes",
                unsafe { libc::geteuid() },
                paths::AtomicMode::Replace,
                true,
            )
            .is_err());
        paths::WRITE_FAULT.with(|fault| *fault.borrow_mut() = None);
        let files = inventory(t.path());
        assert!(files.keys().all(|path| !path.contains(".tmp")));
    }
}

#[test]
fn m2_contract_22_cleanup_intent_is_inode_bound_and_idempotent() {
    contract("22");
    let t = Temp::new();
    let h = owner(&t);
    write(
        t.path()
            .join(paths::NAMESPACE)
            .join("transient/owned/tool-output.tmp"),
        b"owned transient",
    );
    assert!(cleanup::prepare_and_unlink(
        &h.namespace,
        "transient/owned/tool-output.tmp",
        h.uid,
        &h.caps,
    )
    .unwrap());
    assert!(!t
        .path()
        .join(paths::NAMESPACE)
        .join("transient/owned/tool-output.tmp")
        .exists());
    let intents = h
        .namespace
        .descend("transient/cleanup-intents", false)
        .unwrap()
        .names(10)
        .unwrap();
    assert_eq!(intents.len(), 1);
    assert!(!cleanup::resume(
        &h.namespace,
        &format!("transient/cleanup-intents/{}", intents[0]),
        h.uid,
        &h.caps,
    )
    .unwrap());
    for protected in ["ACTIVE.json", "candidate/x", "epochs/x", "../legacy.tmp"] {
        assert!(cleanup::prepare_and_unlink(&h.namespace, protected, h.uid, &h.caps).is_err());
    }
}

#[test]
fn m2_contract_17_full_import_and_old_listing_hashes() {
    contract("17");
    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "round-trip");
    activate_migration(&data, &work, &source, &source_sha, "round-trip", &caps);
    let view = owner(&data).try_read_view().unwrap();
    for market in ["kr", "us", "KR", "absent"] {
        assert_eq!(
            view.listing(market).unwrap().hash().unwrap(),
            expected("logical-full-canonical.json", market)
        );
    }
}

#[test]
fn m2_new_wal_commit_publishes_bound_receipt_and_applied_terminal() {
    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "new-wal-commit");
    activate_migration(&data, &work, &source, &source_sha, "new-wal-commit", &caps);
    let handle = owner(&data);
    let coordinate = "candle-store/krx/D/005930.csv";
    let rows = attributed_gate_rows(
        data.path().to_str().unwrap(),
        coordinate,
        1_788_307_200,
        "new-wal-commit",
    );
    let permit = handle.try_new_write().unwrap();
    assert_eq!(
        crate::candle_wal::commit_new(
            &permit,
            data.path().to_str().unwrap(),
            &data.path().join(coordinate),
            &rows,
        )
        .unwrap(),
        1
    );
    let (tx_id, new_sha) =
        crate::candle_wal::test_committed_receipt(data.path().to_str().unwrap(), coordinate);
    let view = handle.try_read_view().unwrap();
    assert_eq!(
        crate::candle_wal::new_projection(data.path().to_str().unwrap(), coordinate, &view,)
            .unwrap(),
        ProjectionCheck::Satisfied
    );
    let current = view.coordinate(coordinate).unwrap();
    let receipt = current.envelope.projection_receipt.unwrap();
    assert_eq!(receipt.tx_id, tx_id);
    assert_eq!(receipt.new_sha, new_sha);
}

#[test]
fn m2_new_wal_startup_releases_pages_between_coordinates() {
    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "wal-page-budget");
    activate_migration(&data, &work, &source, &source_sha, "wal-page-budget", &caps);
    let handle = owner(&data);
    let root = data.path().to_str().unwrap();
    let mut buckets = BTreeSet::new();
    let mut coordinates = Vec::new();
    for value in 0..10_000 {
        let coordinate = format!("candle-store/krx/D/M2F{value:05}.csv");
        if buckets.insert(sha(coordinate.as_bytes())[..2].to_owned()) {
            coordinates.push(coordinate);
        }
        if coordinates.len() == 12 {
            break;
        }
    }
    assert_eq!(coordinates.len(), 12);
    for (index, coordinate) in coordinates.iter().enumerate() {
        let rows = attributed_gate_rows(
            root,
            coordinate,
            1_788_307_200 + index as i64 * 86_400,
            &format!("wal-page-budget-{index}"),
        );
        let permit = handle.try_new_write().unwrap();
        crate::candle_wal::commit_new(&permit, root, &data.path().join(coordinate), &rows).unwrap();
    }

    // Measure the exact owner + root + largest single-page footprint, then
    // reopen with that cap. Accumulating distinct pages must exhaust it, while
    // production startup remains within it by releasing each completed page.
    let mut one_page_cap = 0;
    for coordinate in &coordinates {
        let view = handle.try_read_view().unwrap();
        view.coordinate(coordinate).unwrap();
        one_page_cap = one_page_cap.max(handle.memory_usage().0);
    }
    drop(handle);
    let bounded_caps = Caps {
        max_metadata_lock_pin_cache_bytes: one_page_cap,
        ..Caps::default()
    };
    let bounded = StoreHandle::open_owner(data.path(), &bounded_caps, resolver()).unwrap();
    let cumulative = bounded.try_read_view().unwrap();
    assert!(coordinates.iter().any(|coordinate| {
        cumulative
            .coordinate(coordinate)
            .is_err_and(|error| error.kind == ErrorKind::CapacityExceeded)
    }));
    drop(cumulative);
    crate::candle_wal::recover_all(root).unwrap();
}

#[test]
fn m2_snapshot_cache_release_keeps_generation_and_rejects_page_attacks() {
    let data = Temp::new();
    let handle = owner(&data);
    materialize(&data, 1, &logical());
    let (first, second) = distinct_coordinates(true);
    let publish = |coordinate: &str, tx_id: &str| {
        let permit = handle.try_new_write().unwrap();
        writer::apply_wal_rows(
            data.path().to_str().unwrap(),
            coordinate,
            &[row(1_788_220_800)],
            None,
            tx_id,
            &new_sha('b'),
            &permit,
        )
        .unwrap();
    };
    publish(&first, "snapshot-first");

    let view = handle.try_read_view().unwrap();
    let baseline = handle.memory_usage().0;
    let active = encode(view.active().unwrap()).unwrap();
    let root = encode(view.root().unwrap()).unwrap();
    let entry = encode(&view.metadata_entry(&first).unwrap().unwrap()).unwrap();
    assert!(view.metadata_entry(&second).unwrap().is_none());
    view.release_cached_metadata_pages().unwrap();
    assert_eq!(handle.memory_usage().0, baseline);

    // Exercise the cache-miss window while the old view retains its pinned
    // ACTIVE/root generation and another writer publishes the same bucket.
    std::thread::scope(|scope| {
        scope
            .spawn(|| publish(&second, "snapshot-second"))
            .join()
            .unwrap();
    });
    assert_eq!(encode(view.active().unwrap()).unwrap(), active);
    assert_eq!(encode(view.root().unwrap()).unwrap(), root);
    assert_eq!(
        encode(&view.metadata_entry(&first).unwrap().unwrap()).unwrap(),
        entry
    );
    assert!(view.metadata_entry(&second).unwrap().is_none());
    assert!(handle
        .try_read_view()
        .unwrap()
        .metadata_entry(&second)
        .unwrap()
        .is_some());

    let bucket = usize::from_str_radix(&sha(first.as_bytes())[..2], 16).unwrap();
    let reference = view.root().unwrap().pages[bucket].clone();
    let page_path = data.path().join(paths::NAMESPACE).join(&reference.path);
    assert!(view.page_is_pinned(&reference.path));
    assert!(cleanup::prepare_and_unlink(
        &handle.namespace,
        &reference.path,
        handle.uid,
        &handle.caps,
    )
    .is_err());

    let original = fs::read(&page_path).unwrap();
    let mut tampered = original.clone();
    tampered.push(b' ');
    fs::write(&page_path, tampered).unwrap();
    view.release_cached_metadata_pages().unwrap();
    let error = view.metadata_entry(&first).unwrap_err();
    assert!(error.detail.contains("metadata page digest"), "{error:?}");

    fs::write(&page_path, &original).unwrap();
    assert_eq!(
        encode(&view.metadata_entry(&first).unwrap().unwrap()).unwrap(),
        entry
    );
    view.release_cached_metadata_pages().unwrap();
    fs::remove_file(&page_path).unwrap();
    assert!(view.metadata_entry(&first).unwrap_err().is_not_found());
}

#[test]
fn m2_snapshot_cache_release_rejects_digest_consistent_wrong_epoch() {
    let data = Temp::new();
    let handle = owner(&data);
    let active = materialize(&data, 1, &logical());
    let namespace = data.path().join(paths::NAMESPACE);
    let mut root = decode_root(
        &fs::read(namespace.join(&active.metadata_root_ref)).unwrap(),
        &Caps::default(),
    )
    .unwrap()
    .0;
    let reference = &mut root.pages[0];
    let mut page = decode_page(
        &fs::read(namespace.join(&reference.path)).unwrap(),
        &Caps::default(),
    )
    .unwrap()
    .0;
    page.ledger_epoch = "c".repeat(64);
    let page_bytes = encode(&page).unwrap();
    reference.sha256 = sha(&page_bytes);
    reference.path = paths::page_ref(&root.ledger_epoch, &reference.bucket, &reference.sha256);
    write(namespace.join(&reference.path), &page_bytes);

    let root_bytes = encode(&root).unwrap();
    write(namespace.join(&active.metadata_root_ref), &root_bytes);
    let mut active = active;
    active.metadata_root_sha256 = sha(&root_bytes);
    write(namespace.join("ACTIVE.json"), &encode(&active).unwrap());

    let view = handle.try_read_view().unwrap();
    for _ in 0..2 {
        view.release_cached_metadata_pages().unwrap();
        let error = view.with_page(0, |_| Ok(())).unwrap_err();
        assert!(error.detail.contains("root/page binding"), "{error:?}");
    }
}

#[test]
fn m2_runtime_write_admission_switches_only_after_active_publication() {
    let legacy = Temp::new();
    let legacy_owner = owner(&legacy);
    assert!(matches!(
        runtime_write(legacy.path().to_str().unwrap()).unwrap(),
        RuntimeWritePermit::Legacy(_)
    ));
    assert_eq!(
        Startup {
            owner: Some(legacy_owner),
            error: None,
        }
        .readiness()["write"],
        "old"
    );

    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "runtime-switch");
    activate_migration(&data, &work, &source, &source_sha, "runtime-switch", &caps);
    let new_owner = owner(&data);
    assert!(matches!(
        runtime_write(data.path().to_str().unwrap()).unwrap(),
        RuntimeWritePermit::New(_)
    ));
    assert_eq!(
        Startup {
            owner: Some(new_owner.clone()),
            error: None,
        }
        .readiness()["write"],
        "new"
    );
    let legacy_csv = data.path().join("candle-store/D/005930.csv");
    write(&legacy_csv, b"legacy layout must remain untouched\n");
    let before = tree_bytes(data.path());
    crate::candle_store::migrate_legacy_layout(data.path().to_str().unwrap());
    assert_eq!(before, tree_bytes(data.path()));
    assert!(legacy_csv.exists());
}

#[test]
fn m2_runtime_new_writer_preserves_legacy_and_publishes_receipt() {
    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "runtime-new-writer");
    activate_migration(
        &data,
        &work,
        &source,
        &source_sha,
        "runtime-new-writer",
        &caps,
    );
    let handle = owner(&data);
    let root = data.path().to_str().unwrap();
    let coordinate = "candle-store/krx/D/005930.csv";
    let path = data.path().join(coordinate);
    let initial = attributed_gate_rows(root, coordinate, 1_788_220_800, "runtime-initial");
    write(
        &path,
        initial
            .iter()
            .map(crate::candle_csv::Row::encode)
            .collect::<String>()
            .as_bytes(),
    );
    let legacy_before = fs::read(&source).unwrap();
    let permit = runtime_write(root).unwrap();
    let added = attributed_gate_rows(root, coordinate, 1_788_307_200, "runtime-added");
    assert_eq!(
        crate::candle_wal::merge_runtime(
            &permit,
            root,
            &path,
            added,
            "D",
            crate::candle_wal::MergeMode::Upsert,
        )
        .unwrap(),
        2
    );
    assert_eq!(fs::read(&source).unwrap(), legacy_before);
    let view = handle.try_read_view().unwrap();
    assert_eq!(
        crate::candle_wal::new_projection(root, coordinate, &view).unwrap(),
        ProjectionCheck::Satisfied
    );
    let current = view.coordinate(coordinate).unwrap();
    assert!(current.envelope.projection_receipt.is_some());
    assert!(current
        .envelope
        .logical
        .dates
        .iter()
        .any(|entry| entry.trading_date == "20260902"));
    assert_eq!(crate::candle_csv::read(&path).unwrap().len(), 2);
}

#[test]
fn m2_logical_reader_selects_only_requested_payloads_in_legacy_and_v2() {
    let selected = [
        "candle-store/krx/D/005930.csv".to_string(),
        "candle-store/us/W/AAPL.csv".to_string(),
    ]
    .into_iter()
    .collect::<BTreeSet<_>>();
    let legacy = Temp::new();
    write(
        legacy.path().join(paths::LEGACY),
        fixture("logical-full-canonical.json").as_bytes(),
    );
    let mut legacy_seen = Vec::new();
    let legacy_summary = migration::read_selected_logical_coordinates(
        legacy.path(),
        &selected,
        &Caps::default(),
        resolver(),
        |series| {
            legacy_seen.push(series.store_ref.clone());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(legacy_summary.storage, "legacy-v1");
    assert_eq!(legacy_summary.selected_series, 2);
    assert!(legacy_summary.missing_store_refs.is_empty());
    assert_eq!(legacy_seen, selected.iter().cloned().collect::<Vec<_>>());

    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "logical-selected");
    activate_migration(
        &data,
        &work,
        &source,
        &source_sha,
        "logical-selected",
        &caps,
    );
    let mut v2_seen = Vec::new();
    let v2_summary = migration::read_selected_logical_coordinates(
        data.path(),
        &selected,
        &caps,
        resolver(),
        |series| {
            v2_seen.push(series.store_ref.clone());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(v2_summary.storage, "physical-v2");
    assert!(v2_summary.active_sha256.is_some());
    assert!(v2_summary.epoch.is_some());
    assert_eq!(v2_summary.selected_series, 2);
    assert!(v2_summary.missing_store_refs.is_empty());
    assert_eq!(v2_seen, legacy_seen);
}

/// `scripts/test-m2-ledger-gates.py` invokes this exact ignored test from a
/// manifest-pinned test executable. It exists only to drive real legacy/new WAL
/// commit APIs in isolated temporary roots; all orchestration stays in argv and
/// recorded environment rather than becoming a seventh product subcommand.
#[test]
#[ignore = "invoked only by the fixed M2 isolated gate manifest"]
fn m2_gate_wal_driver() {
    let action = std::env::var("M2_GATE_ACTION").expect("M2_GATE_ACTION");
    let root = PathBuf::from(std::env::var("M2_GATE_DATA_ROOT").expect("M2_GATE_DATA_ROOT"));
    assert!(
        root.starts_with(std::env::temp_dir()),
        "isolated temporary root only"
    );
    fs::create_dir_all(&root).unwrap();
    let coordinate = std::env::var("M2_GATE_COORDINATE")
        .unwrap_or_else(|_| "candle-store/krx/D/005930.csv".into());
    let root_text = root.to_str().unwrap();
    let timestamp = std::env::var("M2_GATE_TIMESTAMP")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1_788_307_200);
    let handle = open_owner(&root).unwrap();
    let result = match action.as_str() {
        "init-owner" => serde_json::json!({
            "action": action,
            "owner_initialized": true,
        }),
        "prepare-committed" => {
            let rows = attributed_gate_rows(root_text, &coordinate, timestamp, &action);
            let permit = handle.try_legacy_write().unwrap();
            let (tx_id, new_sha) = crate::candle_wal::test_committed_unapplied(
                &permit,
                root_text,
                &root.join(&coordinate),
                &rows,
            )
            .unwrap();
            serde_json::json!({
                "action": action,
                "coordinate": coordinate,
                "tx_id": tx_id,
                "new_sha": new_sha,
                "committed": true,
                "projection": "pending_private_redo",
            })
        }
        "new-commit" => {
            let rows = attributed_gate_rows(root_text, &coordinate, timestamp, &action);
            let permit = handle.try_new_write().unwrap();
            crate::candle_wal::commit_new(&permit, root_text, &root.join(&coordinate), &rows)
                .unwrap();
            let (tx_id, new_sha) =
                crate::candle_wal::test_committed_receipt(root_text, &coordinate);
            serde_json::json!({
                "action": action,
                "coordinate": coordinate,
                "tx_id": tx_id,
                "new_sha": new_sha,
                "committed": true,
                "projection": "satisfied",
            })
        }
        _ => panic!("unknown M2_GATE_ACTION"),
    };
    println!("M2_GATE_WAL={result}");
}

/// CAL-0c 수리 6 (production 2026-09-27 16:39 KST): `listing()` used to pin
/// every metadata page into the 64 MiB lock/pin budget before charging the
/// listing itself. With 56,792 production series that exceeded the budget
/// ("CapacityExceeded: retained memory budget") and every KR/US updater
/// campaign froze zero tasks behind `universe:listing_validity`. A full scan
/// now charges an unpinned page only while it is visited; the listing hash is
/// unchanged. The budget here sits between the scan peak and the old pinned
/// peak of this synthetic store, so it separates the two behaviours.
#[test]
fn cal0c_listing_scan_does_not_pin_every_page_into_the_metadata_budget() {
    let mut l = logical();
    let template = l.series.iter().find(|s| s.market == "kr").cloned().unwrap();
    for n in 0..3000 {
        let code = format!("{:06}", 100_000 + n);
        let mut s = template.clone();
        s.venue = "krx".into();
        s.timeframe = "D".into();
        s.symbol = code.clone();
        s.store_ref = format!("candle-store/krx/D/{code}.csv");
        s.dates.truncate(1);
        l.series.push(s);
    }
    l.series.sort_by(|a, b| a.store_ref.cmp(&b.store_ref));
    let (wide, narrow) = (Temp::new(), Temp::new());
    let h = owner(&wide);
    materialize(&wide, 1, &l);
    // Install the narrow root's OWNER, then reopen it later with small caps.
    drop(owner(&narrow));
    materialize(&narrow, 1, &l);
    let baseline = h
        .try_read_view()
        .unwrap()
        .listing("kr")
        .unwrap()
        .hash()
        .unwrap();
    // Measure this store's scan peak and its all-pages-pinned footprint.
    let view = h.try_read_view().unwrap();
    let before = h.metadata.remaining();
    let listing = view.listing("kr").unwrap();
    let scan_peak = before - h.metadata.remaining();
    drop(listing);
    for i in 0..256 {
        view.with_page(i, |_| Ok(())).unwrap();
    }
    let pinned = before - h.metadata.remaining();
    drop(view);
    assert!(
        pinned > 64 * 1024,
        "synthetic pages must be material: {pinned}"
    );
    let caps = Caps {
        max_metadata_lock_pin_cache_bytes: std::mem::size_of::<StoreHandle>()
            + 4096
            + scan_peak
            + pinned / 2
            + 4096,
        ..Caps::default()
    };
    let n = StoreHandle::open_owner(narrow.path(), &caps, resolver()).unwrap();
    // New behaviour: the scan fits and preserves the listing hash.
    let view = n.try_read_view().unwrap();
    assert_eq!(view.listing("kr").unwrap().hash().unwrap(), baseline);
    assert_eq!(
        crate::candle_due::listing_validity_hash(narrow.path().to_str().unwrap(), "kr").unwrap(),
        baseline
    );
    drop(view);
    // Old behaviour (every page pinned first) cannot fit the same budget.
    let view = n.try_read_view().unwrap();
    let pinned_all = (0..256).try_for_each(|i| view.with_page(i, |_| Ok(())));
    let old = pinned_all.and_then(|()| view.listing("kr").map(|_| ()));
    assert_eq!(old.err().unwrap().kind, ErrorKind::CapacityExceeded);
    println!(
        "CAL-0c listing budget: scan_peak={scan_peak} pinned_all={pinned} budget={}",
        caps.max_metadata_lock_pin_cache_bytes
    );
}

#[test]
fn mk2_new_coordinates_metadata_contention_leaves_no_duplicate_commit() {
    let data = Temp::new();
    let work = Temp::new();
    let (source, source_sha, caps) = setup_migration(&data, &work, "mk2-metadata");
    activate_migration(&data, &work, &source, &source_sha, "mk2-metadata", &caps);
    let handle = owner(&data);
    let root = data.path().to_str().unwrap();
    let coords = [
        "candle-store/krx/D/000777.csv",
        "candle-store/krx/D/000778.csv",
    ];
    let permit = handle.try_new_write().unwrap();
    let rows = coords.map(|c| attributed_gate_rows(root, c, 1_788_307_200, c));
    // This is the actual shared metadata publication mutex used by new series.
    let held = handle.metadata_publication.lock().unwrap();
    for (c, r) in coords.iter().zip(&rows) {
        let error =
            crate::candle_wal::commit_new(&permit, root, &data.path().join(c), r).unwrap_err();
        assert_eq!(
            error.downcast_ref::<StoreError>().unwrap().kind,
            ErrorKind::GenerationBusy
        );
        assert!(!data.path().join(c).exists());
    }
    drop(held);
    for (c, r) in coords.iter().zip(&rows) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let count = runtime.block_on(crate::candle_wal::collection_scope(
            "mk2-v2-intent".into(),
            async {
                crate::candle_wal::commit_new(&permit, root, &data.path().join(c), r).unwrap()
            },
        ));
        assert_eq!(count, 1);
        assert!(crate::candle_wal::collection_committed(
            root,
            &data.path().join(c),
            "mk2-v2-intent"
        )
        .unwrap());
        assert!(crate::candle_wal::is_committed(root, c).unwrap());
        assert_eq!(
            crate::candle_csv::read(&data.path().join(c)).unwrap().len(),
            1
        );
        assert_eq!(
            crate::candle_wal::file_commit_generation(&data.path().join(c)),
            1
        );
    }
}

#[test]
fn u28d_active_v2_reset_retires_receipt_and_keeps_later_kis_rows() {
    let data = Temp::new();
    let root = data.path().to_str().unwrap();
    let mut logical = logical();
    let mut weekly = logical.series.iter().find(|s| s.store_ref == "candle-store/krx/D/005930.csv").unwrap().clone();
    weekly.timeframe = "W".into();
    weekly.store_ref = "candle-store/krx/W/005930.csv".into();
    let coordinate = weekly.store_ref.clone();
    logical.series.push(weekly);
    let handle = owner(&data);
    materialize(&data, 1, &logical);
    // No image has been committed for this coordinate yet. A synthetic
    // metadata template must not claim an existing canonical receipt.
    let payload = data.path().join(paths::NAMESPACE).join(paths::payload_ref(&epoch(), &coordinate));
    let mut initial: CoordinateEnvelopeV2 = serde_json::from_slice(&fs::read(&payload).unwrap()).unwrap();
    initial.projection_receipt = None;
    write(payload, &encode(&initial).unwrap());
    let rows = crate::candle_provenance::attribute_with(root, &coordinate,
        &[crate::candle::Candle::new(1788739200, 100., 101., 99., 100., 10.)], "W",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "kis".into(), endpoint_tr: "FHKST03010100".into(),
            request_hash: sha(b"u28d"), raw_response: "{}".into(), response_hash: sha(b"{}"),
            response_at: "2026-09-14T00:00:00Z".into(), ..Default::default()
        }]).unwrap();
    let path = data.path().join(&coordinate);
    crate::candle_wal::commit_new(&handle.try_new_write().unwrap(), root, &path, &rows).unwrap();
    let daily = handle.try_read_view().unwrap().coordinate("candle-store/krx/D/005930.csv").unwrap().envelope;
    crate::candle_store::period_reset::reset(root, "v2", std::slice::from_ref(&coordinate)).unwrap();
    crate::candle_wal::recover_all(root).unwrap();
    let reset = handle.try_read_view().unwrap().coordinate(&coordinate).unwrap().envelope;
    assert!(reset.logical.dates.is_empty());
    assert!(reset.projection_receipt.is_none());
    assert!(!path.exists());
    assert_eq!(handle.try_read_view().unwrap().coordinate("candle-store/krx/D/005930.csv").unwrap().envelope, daily);
    crate::candle_wal::commit_new(&handle.try_new_write().unwrap(), root, &path, &rows).unwrap();
    let before = fs::read(&path).unwrap();
    crate::candle_store::period_reset::reset(root, "v2", &[coordinate]).unwrap();
    crate::candle_wal::recover_all(root).unwrap();
    assert_eq!(fs::read(path).unwrap(), before);
    // U28-E: reset backup is a sibling, outside Temp's automatic cleanup.
    let sibling = data.path().with_file_name(format!("{}-kis-reimport", data.path().file_name().unwrap().to_str().unwrap()));
    fs::remove_dir_all(sibling).unwrap();
}

#[test]
fn u28d_f1_active_v2_restart_after_delete_settles_and_keeps_later_kis_rows() {
    let data = Temp::new();
    let root = data.path().to_str().unwrap();
    let mut logical = logical();
    let mut weekly = logical.series.iter().find(|s| s.store_ref == "candle-store/krx/D/005930.csv").unwrap().clone();
    weekly.timeframe = "W".into();
    weekly.store_ref = "candle-store/krx/W/005930.csv".into();
    let coordinate = weekly.store_ref.clone();
    logical.series.push(weekly);
    let handle = owner(&data);
    materialize(&data, 1, &logical);
    // No image has been committed for this coordinate yet. A synthetic
    // metadata template must not claim an existing canonical receipt.
    let payload = data.path().join(paths::NAMESPACE).join(paths::payload_ref(&epoch(), &coordinate));
    let mut initial: CoordinateEnvelopeV2 = serde_json::from_slice(&fs::read(&payload).unwrap()).unwrap();
    initial.projection_receipt = None;
    write(payload, &encode(&initial).unwrap());
    let rows = crate::candle_provenance::attribute_with(root, &coordinate,
        &[crate::candle::Candle::new(1788739200, 100., 101., 99., 100., 10.)], "W",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "kis".into(), endpoint_tr: "FHKST03010100".into(),
            request_hash: sha(b"u28d"), raw_response: "{}".into(), response_hash: sha(b"{}"),
            response_at: "2026-09-14T00:00:00Z".into(), ..Default::default()
        }]).unwrap();
    let path = data.path().join(&coordinate);
    crate::candle_wal::commit_new(&handle.try_new_write().unwrap(), root, &path, &rows).unwrap();
    let daily = handle.try_read_view().unwrap().coordinate("candle-store/krx/D/005930.csv").unwrap().envelope;
    let original = fs::read(&path).unwrap();
    assert!(crate::candle_store::period_reset::reset_interrupted(root, "v2", &coordinate).is_err());
    assert!(!path.exists());
    assert!(crate::candle_store::period_reset::check_ready(root, &coordinate).is_err());
    drop(handle);
    let handle = owner(&data);
    crate::candle_wal::recover_all(root).unwrap();
    crate::candle_store::period_reset::check_ready(root, &coordinate).unwrap();
    assert!(!crate::candle_wal::wal_path(root, &coordinate).exists());
    let bundle = data.path().with_file_name(format!("{}-kis-reimport", data.path().file_name().unwrap().to_str().unwrap()))
        .join("period-reset/v2");
    assert_eq!(fs::read(bundle.join(sha(coordinate.as_bytes())).join("canonical.csv")).unwrap(), original);
    let reset = handle.try_read_view().unwrap().coordinate(&coordinate).unwrap().envelope;
    assert!(reset.logical.dates.is_empty());
    assert!(reset.projection_receipt.is_none());
    assert!(!path.exists());
    assert_eq!(handle.try_read_view().unwrap().coordinate("candle-store/krx/D/005930.csv").unwrap().envelope, daily);
    crate::candle_wal::commit_new(&handle.try_new_write().unwrap(), root, &path, &rows).unwrap();
    let before = fs::read(&path).unwrap();
    crate::candle_store::period_reset::reset(root, "v2", &[coordinate]).unwrap();
    crate::candle_wal::recover_all(root).unwrap();
    assert_eq!(fs::read(path).unwrap(), before);
    fs::remove_dir_all(bundle.parent().unwrap().parent().unwrap()).unwrap();
}

#[test]
fn readiness_reuses_last_confirmed_selection_while_parser_is_occupied() {
    let (_data, handle, _root) = test_empty_physical_store();
    let startup = Startup {
        owner: Some(handle.clone()),
        error: None,
    };
    assert_eq!(startup.readiness()["ready"], true);
    // BT #122 r2: a warm root-cache hit no longer needs the parser (live
    // readiness); this test guards the cache-MISS fallback to the snapshot.
    *handle.root_cache.lock().unwrap() = None;
    let _parse = handle.parse.lock().unwrap();
    let ready = startup.readiness();
    assert_eq!(ready["ready"], true);
    assert_eq!(ready["readiness_source"], "snapshot");
    let response = crate::health_ready_response(
        serde_json::json!({"status":"ready"}),
        &startup,
    );
    assert_eq!(response.status(), axum::http::StatusCode::OK);
}

#[test]
fn readiness_does_not_promote_before_the_first_confirmation() {
    let (_data, handle, _root) = test_empty_physical_store();
    let startup = Startup {
        owner: Some(handle.clone()),
        error: None,
    };
    let _parse = handle.parse.lock().unwrap();
    let not_ready = startup.readiness();
    assert_eq!(not_ready["ready"], false);
    assert!(not_ready["reason"].as_str().is_some());
}

#[test]
fn readiness_rejects_a_changed_active_while_parser_is_occupied() {
    let (_data, handle, root) = test_empty_physical_store();
    let startup = Startup {
        owner: Some(handle.clone()),
        error: None,
    };
    assert_eq!(startup.readiness()["ready"], true);
    write(Path::new(&root).join(paths::NAMESPACE).join("ACTIVE.json"), b"{");
    let _parse = handle.parse.lock().unwrap();
    let not_ready = startup.readiness();
    assert_eq!(not_ready["ready"], false);
}

#[test]
fn readiness_rejects_blocked_startup_writes_while_parser_is_occupied() {
    let (_data, handle, _root) = test_empty_physical_store();
    let startup = Startup {
        owner: Some(handle.clone()),
        error: None,
    };
    assert_eq!(startup.readiness()["ready"], true);
    handle.block_startup_writes("test startup write block".into());
    let _parse = handle.parse.lock().unwrap();
    let not_ready = startup.readiness();
    assert_eq!(not_ready["ready"], false);
    assert!(not_ready["reason"].as_str().unwrap().contains("test startup write block"));
}

#[test]
fn concurrent_readiness_with_parser_contention_stays_ready() {
    use std::sync::atomic::AtomicBool;
    let (_data, handle, _root) = test_empty_physical_store();
    let startup = Arc::new(Startup {
        owner: Some(handle.clone()),
        error: None,
    });
    assert_eq!(startup.readiness()["ready"], true);
    let stop = Arc::new(AtomicBool::new(false));
    let locker = {
        let handle = handle.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                drop(handle.parse.lock().unwrap());
                std::thread::yield_now();
            }
        })
    };
    let mut workers = Vec::new();
    for _ in 0..8 {
        let startup = startup.clone();
        workers.push(std::thread::spawn(move || {
            let mut not_ready = 0usize;
            for _ in 0..200 {
                let response = crate::health_ready_response(
                    serde_json::json!({"status":"ready"}),
                    &startup,
                );
                if response.status() != axum::http::StatusCode::OK {
                    not_ready += 1;
                }
            }
            not_ready
        }));
    }
    let failures: usize = workers.into_iter().map(|worker| worker.join().unwrap()).sum();
    stop.store(true, Ordering::SeqCst);
    locker.join().unwrap();
    assert_eq!(failures, 0, "readiness returned 503 under parser contention");
}


#[test]
fn readiness_invalidates_nostore_snapshot_on_stray_namespace_entry() {
    let data = Temp::new();
    let handle = owner(&data);
    let startup = Startup {
        owner: Some(handle.clone()),
        error: None,
    };
    assert_eq!(startup.readiness()["ready"], true);
    fs::write(data.path().join(paths::NAMESPACE).join("stray-entry"), b"x").unwrap();
    let _parse = handle.parse.lock().unwrap();
    let not_ready = startup.readiness();
    assert_eq!(not_ready["ready"], false);
}

#[test]
fn readiness_preserves_the_acquire_error_when_owner_is_absent() {
    let startup = Startup {
        owner: None,
        error: Some("InvalidPath: rejected root".into()),
    };
    let status = startup.readiness();
    assert_eq!(status["ready"], false);
    assert_eq!(status["reason"], "InvalidPath: rejected root");
    assert_eq!(status["failure_scope"], "global_trust");
}

struct StopOnDrop<'a>(&'a std::sync::atomic::AtomicBool);
impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

const BT114_MAX_BUSY_RETRIES_PER_OP: usize = 64;
const BT114_MAX_TOTAL_BUSY_RETRIES: usize = 600;

/// Retries only `ErrorKind::GenerationBusy` (documented contract when concurrent
/// atomic replacements collide `READ_REPLACE_RETRIES` times in a row under load)
/// within strict upper bounds, yielding for the first 4 retries and sleeping
/// 100µs thereafter to break CFS livelock. Any other error fails immediately.
fn retry_generation_busy<T>(
    total_busy: &mut usize,
    mut op: impl FnMut() -> Result<T>,
) -> T {
    let mut op_busy = 0usize;
    loop {
        match op() {
            Ok(value) => return value,
            Err(err) if err.kind == ErrorKind::GenerationBusy => {
                op_busy += 1;
                *total_busy += 1;
                assert!(
                    op_busy <= BT114_MAX_BUSY_RETRIES_PER_OP,
                    "exceeded per-op GenerationBusy retry cap ({op_busy}): {err:?}"
                );
                assert!(
                    *total_busy <= BT114_MAX_TOTAL_BUSY_RETRIES,
                    "exceeded total GenerationBusy retry cap ({total_busy}): {err:?}"
                );
                if op_busy <= 4 {
                    std::thread::yield_now();
                } else {
                    std::thread::sleep(std::time::Duration::from_micros(100));
                }
            }
            Err(err) => panic!("unexpected error during concurrent atomic replace: {err:?}"),
        }
    }
}

#[test]
fn dir_read_and_sha256_survive_concurrent_atomic_replace_while_rejecting_hardlinks() {
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    let t = Temp::new();
    let dir = paths::Dir::open_root(t.path()).unwrap();
    let uid = unsafe { libc::geteuid() };
    let gens: Vec<Vec<u8>> = (0..8).map(|i| format!("generation-{i}").into_bytes()).collect();
    dir.atomic_write("ACTIVE.json", &gens[0], uid, paths::AtomicMode::Replace, false)
        .unwrap();
    let stop = AtomicBool::new(false);
    let writes = AtomicUsize::new(0);
    let mut total_busy = 0usize;
    std::thread::scope(|scope| {
        // Declared inside the scope so unwinding on any panic drops `stop_guard`
        // and signals the writer thread BEFORE `thread::scope` joins it.
        let stop_guard = StopOnDrop(&stop);
        let writer = scope.spawn(|| {
            let mut i = 0usize;
            while !stop.load(Ordering::Acquire) {
                i += 1;
                dir.atomic_write(
                    "ACTIVE.json",
                    &gens[i % gens.len()],
                    uid,
                    paths::AtomicMode::Replace,
                    false,
                )
                .unwrap();
                writes.fetch_add(1, Ordering::Release);
                std::thread::yield_now();
            }
        });
        for _ in 0..600 {
            let r = retry_generation_busy(&mut total_busy, || dir.read("ACTIVE.json", uid, 4096));
            assert!(gens.contains(&r.bytes));
            let h = retry_generation_busy(&mut total_busy, || {
                dir.sha256_streaming("ACTIVE.json", uid, 4096)
            });
            assert!(gens.iter().any(|g| format::sha(g) == h));
        }
        drop(stop_guard);
        writer.join().unwrap();
    });
    assert!(writes.load(Ordering::Acquire) > 0, "writer performed zero replacements");
    // fail-closed contracts stay immediate
    fs::hard_link(t.path().join("ACTIVE.json"), t.path().join("linked.json")).unwrap();
    for path in ["ACTIVE.json", "linked.json"] {
        assert_eq!(dir.read(path, uid, 4096).unwrap_err().kind, ErrorKind::OwnerMismatch);
        assert_eq!(
            dir.sha256_streaming(path, uid, 4096).unwrap_err().kind,
            ErrorKind::OwnerMismatch
        );
    }
    std::os::unix::fs::symlink("ACTIVE.json", t.path().join("sym.json")).unwrap();
    assert_eq!(dir.read("sym.json", uid, 4096).unwrap_err().kind, ErrorKind::InvalidPath);
    assert_eq!(
        dir.sha256_streaming("sym.json", uid, 4096).unwrap_err().kind,
        ErrorKind::InvalidPath
    );
    assert_eq!(
        dir.read("missing.json", uid, 4096).unwrap_err().kind,
        ErrorKind::StorageUnavailable
    );
}

#[test]
fn bt114_scoped_replace_reader_panic_stops_writer_without_hanging() {
    use std::sync::atomic::AtomicBool;
    let t = Temp::new();
    let dir = paths::Dir::open_root(t.path()).unwrap();
    let uid = unsafe { libc::geteuid() };
    let payload = b"generation-0";
    dir.atomic_write("ACTIVE.json", payload, uid, paths::AtomicMode::Replace, false)
        .unwrap();
    let stop = AtomicBool::new(false);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        std::thread::scope(|scope| {
            let _stop_guard = StopOnDrop(&stop);
            scope.spawn(|| {
                while !stop.load(Ordering::Acquire) {
                    dir.atomic_write("ACTIVE.json", payload, uid, paths::AtomicMode::Replace, false)
                        .unwrap();
                }
            });
            panic!("simulated reader failure");
        });
    }));
    assert!(outcome.is_err(), "reader panic must propagate");
    assert!(stop.load(Ordering::Acquire), "StopOnDrop must signal writer on panic");

    // retry_generation_busy: retries transient GenerationBusy, never masks non-busy errors,
    // and fails closed once the cap is exceeded.
    let mut total_busy = 0usize;
    let mut attempts = 0usize;
    let ok = retry_generation_busy(&mut total_busy, || {
        attempts += 1;
        if attempts <= 3 {
            Err(StoreError::new(ErrorKind::GenerationBusy, "file replaced during read"))
        } else {
            Ok(42usize)
        }
    });
    assert_eq!(ok, 42);
    assert_eq!(total_busy, 3);

    let non_busy = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut total = 0usize;
        let _ = retry_generation_busy::<()>(&mut total, || {
            Err(StoreError::new(ErrorKind::OwnerMismatch, "hardlink rejected"))
        });
    }));
    assert!(non_busy.is_err(), "non-GenerationBusy error must fail immediately");

    let cap_hit = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut total = 0usize;
        let _ = retry_generation_busy::<()>(&mut total, || {
            Err(StoreError::new(ErrorKind::GenerationBusy, "always busy"))
        });
    }));
    assert!(cap_hit.is_err(), "unbounded GenerationBusy must trip retry cap");
}

#[test]
fn bt69_new_coordinate_commit_fsync_count_cut_by_60_percent() {
    let t = Temp::new();
    let h = owner(&t);
    materialize(&t, 1, &logical());
    let permit = h.try_new_write().unwrap();
    paths::FSYNC_COUNT.with(|c| c.set(0));
    let commit = writer::apply_wal_rows(
        t.path().to_str().unwrap(),
        "candle-store/krx/D/777777.csv",
        &[row(1_788_220_800)],
        None,
        "bt69-fsync",
        &new_sha('f'),
        &permit,
    )
    .unwrap();
    assert!(commit.metrics.new_coordinate);
    let n = paths::FSYNC_COUNT.with(|c| c.get());
    eprintln!("BT69_FSYNC_COUNT={n}");
    // Baseline before BT #69 (sync_file_chain after every immutable write):
    // 79 fsyncs per new-coordinate commit. Require at least a 60% cut.
    const BASELINE: usize = 79;
    assert!(n * 10 <= BASELINE * 4, "fsync count {n} vs baseline {BASELINE}");
    assert!(n > 0);
}

#[test]
fn bt69_single_writer_latency_measurement() {
    let t = Temp::new();
    let h = owner(&t);
    materialize(&t, 1, &logical());
    const N: usize = 8;
    let mut latencies: Vec<std::time::Duration> = Vec::with_capacity(N);
    for i in 0..N {
        let coordinate = format!("candle-store/krx/D/{:06}.csv", 800_000 + i);
        let permit = h.try_new_write().unwrap();
        let started = std::time::Instant::now();
        let commit = writer::apply_wal_rows(
            t.path().to_str().unwrap(),
            &coordinate,
            &[row(1_788_220_800)],
            None,
            &format!("bt69-single-{i}"),
            &new_sha(char::from_digit((i % 16) as u32, 16).unwrap()),
            &permit,
        )
        .unwrap();
        latencies.push(started.elapsed());
        assert!(commit.metrics.new_coordinate);
    }
    latencies.sort();
    let p50 = latencies[latencies.len() / 2];
    let p95 = latencies[(latencies.len() * 95 / 100).min(latencies.len() - 1)];
    const FSYNC_N: usize = 10;
    let mut fsync_latencies: Vec<std::time::Duration> = Vec::with_capacity(FSYNC_N);
    for _ in 0..FSYNC_N {
        let f = std::fs::File::create(t.path().join("bt69-fsync-probe")).unwrap();
        let started = std::time::Instant::now();
        f.sync_all().unwrap();
        fsync_latencies.push(started.elapsed());
    }
    fsync_latencies.sort();
    let fsync_p50 = fsync_latencies[fsync_latencies.len() / 2];
    let fsync_p95 =
        fsync_latencies[(fsync_latencies.len() * 95 / 100).min(fsync_latencies.len() - 1)];
    eprintln!(
        "BT69_SINGLE_WRITER_P50_MS={} P95_MS={} BT69_EMPTY_FSYNC_P50_MS={} P95_MS={}",
        p50.as_millis(),
        p95.as_millis(),
        fsync_p50.as_millis(),
        fsync_p95.as_millis(),
    );
    // Hang guard only
    assert!(p95 < std::time::Duration::from_secs(10), "single writer p95 {p95:?}");
}

#[test]
fn bt69_concurrent_kr_us_new_coordinate_commits_complete_without_races() {
    let t = Temp::new();
    let h = owner(&t);
    materialize(&t, 1, &logical());
    let root = t.path().to_str().unwrap().to_owned();
    const PER_MARKET: usize = 12;
    let mut latencies: Vec<std::time::Duration> = Vec::new();
    let mut coordinates: Vec<String> = Vec::new();
    let mut total_busy_retries: usize = 0;
    std::thread::scope(|scope| {
        let workers: Vec<_> = ["krx", "us"]
            .into_iter()
            .enumerate()
            .map(|(m, market)| {
                let (h, root) = (h.clone(), root.clone());
                scope.spawn(move || {
                    let mut out = Vec::new();
                    let mut busy_retries: usize = 0;
                    for i in 0..PER_MARKET {
                        let coordinate = format!("candle-store/{market}/D/{:06}.csv", 900_000 + i);
                        let started = std::time::Instant::now();
                        let mut retries_for_coord: usize = 0;
                        let commit = 'retry: loop {
                            let permit = loop {
                                match h.try_new_write() {
                                    Ok(p) => break p,
                                    Err(e) if e.kind == ErrorKind::GenerationBusy => {
                                        std::thread::sleep(std::time::Duration::from_millis(1))
                                    }
                                    Err(e) => panic!("{e:?}"),
                                }
                            };
                            match writer::apply_wal_rows(
                                &root,
                                &coordinate,
                                &[row(1_788_220_800)],
                                None,
                                &format!("bt69-conc-{m}-{i}"),
                                &new_sha(
                                    char::from_digit(
                                        ((m * PER_MARKET + i) % 16) as u32,
                                        16,
                                    )
                                    .unwrap(),
                                ),
                                &permit,
                            ) {
                                Ok(c) => break 'retry c,
                                Err(e) if e.kind == ErrorKind::GenerationBusy => {
                                    retries_for_coord += 1;
                                    busy_retries += 1;
                                    assert!(
                                        retries_for_coord <= 30,
                                        "exceeded max GenerationBusy retries ({retries_for_coord}) for {coordinate}"
                                    );
                                    std::thread::sleep(std::time::Duration::from_millis(10));
                                }
                                Err(e) => panic!("{e:?}"),
                            }
                        };
                        assert!(commit.metrics.new_coordinate);
                        out.push((coordinate, started.elapsed()));
                    }
                    (out, busy_retries)
                })
            })
            .collect();
        for worker in workers {
            let (worker_out, worker_retries) = worker.join().unwrap();
            total_busy_retries += worker_retries;
            for (coordinate, elapsed) in worker_out {
                coordinates.push(coordinate);
                latencies.push(elapsed);
            }
        }
    });
    latencies.sort();
    let p95 = latencies[(latencies.len() * 95 / 100).min(latencies.len() - 1)];
    let p50 = latencies[latencies.len() / 2];
    let probe = std::fs::File::create(t.path().join("bt69-probe")).unwrap();
    let probe_started = std::time::Instant::now();
    probe.sync_all().unwrap();
    eprintln!(
        "BT69_CONCURRENT_P50_MS={} P95_MS={} EMPTY_FILE_FSYNC_MS={} BUSY_RETRIES={}",
        p50.as_millis(),
        p95.as_millis(),
        probe_started.elapsed().as_millis(),
        total_busy_retries,
    );
    let view = h.try_read_view().unwrap();
    for coordinate in &coordinates {
        assert!(view.coordinate(coordinate).is_ok(), "{coordinate}");
    }
    assert_eq!(
        view.root().unwrap().metadata_generation,
        1 + (2 * PER_MARKET) as u64
    );
    // Hang guard only: absolute latency depends on host disk load and is
    // reported (not asserted) in the BT #69 report.
    assert!(p95 < std::time::Duration::from_secs(10), "p95 {p95:?}");
}

#[test]
fn bt162_parse_lock_short_wait_absorbs_transient_hold_and_rejects_sustained_hold() {
    let (_fixture, h, _root) = test_empty_physical_store();

    let holder = h.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let _parse = holder.parse.lock().unwrap();
        ready_tx.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
    });
    ready_rx.recv().unwrap();
    let before = h.parse_stats();
    let guard = h
        .acquire_parse()
        .expect("a 20ms transient parser hold must be absorbed");
    std::thread::sleep(std::time::Duration::from_millis(1));
    drop(guard);
    thread.join().unwrap();
    let after = h.parse_stats();
    assert!(after.wait_hits > before.wait_hits, "{after:?}");
    assert_eq!(after.busy_rejects, before.busy_rejects, "{after:?}");
    assert!(after.hold_ns_total > before.hold_ns_total, "{after:?}");
    assert!(after.wait_ns_total > before.wait_ns_total, "{after:?}");

    let holder = h.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
    let thread = std::thread::spawn(move || {
        let _parse = holder.parse.lock().unwrap();
        ready_tx.send(()).unwrap();
        let _ = release_rx.recv();
    });
    ready_rx.recv().unwrap();
    let before_reject = h.parse_stats();
    let started = std::time::Instant::now();
    let error = h
        .acquire_parse()
        .err()
        .expect("a sustained parser hold must fail closed");
    let elapsed = started.elapsed();
    assert_eq!(error.kind, ErrorKind::GenerationBusy);
    assert_eq!(error.detail, "parser occupied");
    assert!(
        elapsed >= std::time::Duration::from_millis(80),
        "short wait returned too early: {elapsed:?}"
    );
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "parser wait was not bounded: {elapsed:?}"
    );
    let rejected = h.parse_stats();
    assert!(rejected.busy_rejects > before_reject.busy_rejects, "{rejected:?}");
    release_tx.send(()).unwrap();
    thread.join().unwrap();
}

#[test]
fn bt162_open_for_write_warm_root_cache_avoids_parser_contention() {
    let (_fixture, h, _root) = test_empty_physical_store();
    // Warm the content-addressed root cache through a normal admission.
    drop(h.try_new_write().unwrap());
    let parse = h.parse.lock().unwrap();
    // Write admission and select both reuse the verified root decode without
    // taking the parser while it is held.
    drop(h.try_new_write().unwrap());
    assert_eq!(reader::select(&h).unwrap(), StoreSelection::New);
    drop(parse);

    *h.root_cache.lock().unwrap() = None;
    let parse = h.parse.lock().unwrap();
    let started = std::time::Instant::now();
    let error = h
        .try_new_write()
        .err()
        .expect("cold root cache plus held parser must fail closed");
    assert_eq!(error.kind, ErrorKind::GenerationBusy);
    assert_eq!(error.detail, "parser occupied");
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    let error = reader::select(&h).err().expect("cold select must fail closed");
    assert_eq!(error.kind, ErrorKind::GenerationBusy);
    assert_eq!(error.detail, "parser occupied");
    drop(parse);
}

#[test]
fn bt162_full_scan_does_not_evict_hot_page_cache_entries() {
    let data = Temp::new();
    let h = owner(&data);
    let l = logical();
    let series_ref = l
        .series
        .iter()
        .find(|s| s.market == "kr")
        .map(|s| s.store_ref.clone())
        .expect("kr fixture series");
    materialize(&data, 1, &l);
    let bucket = usize::from_str_radix(&sha(series_ref.as_bytes())[..2], 16).unwrap();
    let hot_key = {
        let view = h.try_read_view().unwrap();
        let key = view.root().unwrap().pages[bucket].sha256.clone();
        assert!(view.metadata_entry(&series_ref).unwrap().is_some());
        drop(view);
        assert!(reader::test_page_cache_contains(&h, &key));
        key
    };
    let mut changed = l.clone();
    for series in &mut changed.series {
        if series.store_ref == series_ref {
            series.eligibility.eligibility_start_proof = "bt162-scan-hot-marker".into();
        }
    }
    materialize(&data, 2, &changed);
    let view = h.try_read_view().unwrap();
    assert_eq!(view.root().unwrap().metadata_generation, 2);
    let listing = view.listing("kr").unwrap();
    assert!(!listing.entries().is_empty());
    assert!(
        reader::test_page_cache_contains(&h, &hot_key),
        "full listing scan evicted the hot decoded page from page_cache"
    );
}

#[test]
fn bt162_listing_retries_single_busy_page_without_rescanning_earlier_pages() {
    let (_fixture, h, _root) = test_empty_physical_store();
    let view = h.try_read_view().unwrap();
    let page_paths: Vec<String> = view
        .root()
        .unwrap()
        .pages
        .iter()
        .map(|page| page.path.clone())
        .collect();
    let page_reads = |path: &str| {
        paths::READ_TRACE.with(|reads| {
            reads
                .borrow()
                .iter()
                .filter(|entry| entry.as_str() == path)
                .count()
        })
    };

    let _busy = reader::test_inject_page_busy(123, 2);
    paths::READ_TRACE.with(|reads| reads.borrow_mut().clear());
    let listing = view.listing("kr").unwrap();
    assert!(listing.entries().is_empty());
    assert_eq!(page_reads(&page_paths[0]), 1, "earlier page was rescanned");
    assert_eq!(
        page_reads(&page_paths[123]),
        3,
        "busy page must be read once plus two retries"
    );
    assert_eq!(page_reads(&page_paths[255]), 1);
    drop(_busy);

    let _sustained = reader::test_inject_page_busy(77, 10);
    paths::READ_TRACE.with(|reads| reads.borrow_mut().clear());
    let error = view.listing("kr").err().expect("sustained busy must fail closed");
    assert_eq!(error.kind, ErrorKind::GenerationBusy);
    assert_eq!(
        page_reads(&page_paths[0]),
        1,
        "earlier page was rescanned by per-page retries"
    );
    assert_eq!(
        page_reads(&page_paths[77]),
        1 + reader::LISTING_PAGE_BUSY_BACKOFF_MS.len(),
        "sustained busy page exhausted its finite retry budget"
    );
}

#[test]
fn bt147_latest_reuses_root_page_cache_and_fails_closed_on_tamper() {
    const TEST: &str =
        "series_ledger_store::tests::bt147_latest_reuses_root_page_cache_and_fails_closed_on_tamper";
    if std::env::var("BT147_LATEST_CACHE_ISOLATED").ok().as_deref() != Some(TEST) {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture"])
            .env("BT147_LATEST_CACHE_ISOLATED", TEST)
            .output()
            .unwrap();
        assert!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed;"),
            "isolated latest cache test failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }
    let t = Temp::new();
    let h = owner(&t);
    let original = logical();
    materialize(&t, 1, &original);
    let coordinate = original.series[0].store_ref.clone();
    let root = t.path().to_str().unwrap();
    // Warm the content-addressed root and page caches through a reader.
    let view = h.try_read_view().unwrap();
    assert!(view.metadata_entry(&coordinate).unwrap().is_some());
    drop(view);
    reader::TEST_PAGE_CACHE_DECODES.store(0, Ordering::SeqCst);
    for index in 0..2 {
        let permit = h.try_new_write().unwrap();
        let commit = writer::apply_wal_rows(
            root,
            &coordinate,
            &[row(1_788_220_800 + index as i64)],
            None,
            &format!("bt147-latest-{index}"),
            &new_sha(if index == 0 { 'a' } else { 'b' }),
            &permit,
        )
        .unwrap();
        assert_eq!(commit.metrics.metadata_root_reads, 1);
        assert_eq!(commit.metrics.metadata_page_reads, 1);
        assert_eq!(
            reader::TEST_PAGE_CACHE_DECODES.load(Ordering::SeqCst),
            0,
            "latest must reuse the verified decoded page instead of reparsing"
        );
    }

    let namespace = t.path().join(paths::NAMESPACE);
    let active_raw = fs::read(namespace.join("ACTIVE.json")).unwrap();
    let (active, _) = decode_active(&active_raw, &Caps::default()).unwrap();
    let root_file = namespace.join(&active.metadata_root_ref);
    let original_root = fs::read(&root_file).unwrap();
    let mut tampered_root = original_root.clone();
    tampered_root[0] ^= 0x01;
    write(&root_file, &tampered_root);
    {
        let error = (|| {
            let permit = h.try_new_write()?;
            writer::apply_wal_rows(
                root,
                &coordinate,
                &[row(1_788_307_200)],
                None,
                "bt147-tamper-root",
                &new_sha('c'),
                &permit,
            )
            .map(|_| ())
        })()
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("metadata root digest"),
            "tampered root must fail closed even with a warm cache: {error:#}"
        );
    }
    write(&root_file, &original_root);

    let (decoded_root, _) = decode_root(&original_root, &Caps::default()).unwrap();
    let digest = sha(coordinate.as_bytes());
    let page_index = usize::from_str_radix(&digest[..2], 16).unwrap();
    let page_file = namespace.join(&decoded_root.pages[page_index].path);
    let original_page = fs::read(&page_file).unwrap();
    let mut tampered_page = original_page.clone();
    tampered_page[0] ^= 0x01;
    write(&page_file, &tampered_page);
    {
        let error = (|| {
            let permit = h.try_new_write()?;
            writer::apply_wal_rows(
                root,
                &coordinate,
                &[row(1_788_307_200)],
                None,
                "bt147-tamper-page",
                &new_sha('d'),
                &permit,
            )
            .map(|_| ())
        })()
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("metadata page digest"),
            "tampered page must fail closed even with a warm cache: {error:#}"
        );
    }
    write(&page_file, &original_page);
}

#[test]
fn bt147_decode_caches_double_check_under_parser_contention_and_label_parse_ops() {
    const TEST: &str = "series_ledger_store::tests::bt147_decode_caches_double_check_under_parser_contention_and_label_parse_ops";
    if std::env::var("BT147_DECODE_CACHES_ISOLATED").ok().as_deref() != Some(TEST) {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture"])
            .env("BT147_DECODE_CACHES_ISOLATED", TEST)
            .output()
            .unwrap();
        assert!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed;"),
            "isolated decode-cache test failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }
    let t = Temp::new();
    let h = owner(&t);
    let original = logical();
    materialize(&t, 1, &original);
    let coordinate = original.series[0].store_ref.clone();
    // Warm only the root cache so worker views open without the parser.
    drop(h.try_read_view().unwrap());

    reader::TEST_PAGE_CACHE_DECODES.store(0, Ordering::SeqCst);
    let parser = h.parse.lock().unwrap();
    let barrier = Arc::new(std::sync::Barrier::new(5));
    let mut handles = Vec::new();
    for _ in 0..4 {
        let h = h.clone();
        let coordinate = coordinate.clone();
        let barrier = barrier.clone();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            let view = h.try_read_view().unwrap();
            assert!(view.metadata_entry(&coordinate).unwrap().is_some());
        }));
    }
    barrier.wait();
    std::thread::sleep(std::time::Duration::from_millis(20));
    drop(parser);
    for handle in handles {
        handle.join().unwrap();
    }
    assert_eq!(
        reader::TEST_PAGE_CACHE_DECODES.load(Ordering::SeqCst),
        1,
        "double-checked page cache must decode the same SHA-256 once under contention"
    );

    reader::TEST_COORDINATE_CACHE_DECODES.store(0, Ordering::SeqCst);
    let parser = h.parse.lock().unwrap();
    let barrier = Arc::new(std::sync::Barrier::new(5));
    let mut handles = Vec::new();
    for _ in 0..4 {
        let h = h.clone();
        let coordinate = coordinate.clone();
        let barrier = barrier.clone();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            let view = h.try_read_view().unwrap();
            view.coordinate(&coordinate).unwrap();
        }));
    }
    barrier.wait();
    std::thread::sleep(std::time::Duration::from_millis(20));
    drop(parser);
    for handle in handles {
        handle.join().unwrap();
    }
    assert_eq!(
        reader::TEST_COORDINATE_CACHE_DECODES.load(Ordering::SeqCst),
        1,
        "double-checked coordinate cache must decode the same SHA-256 once under contention"
    );

    {
        let guard = h.acquire_parse_op("bt147_test_op").unwrap();
        drop(guard);
        let guard = h.acquire_parse_with_timeout_op(
            std::time::Duration::from_millis(10),
            "bt147_timeout_op",
        )
        .unwrap();
        drop(guard);
    }
}

#[test]
fn bt147_256_bucket_page_cache_residency_eviction_and_tamper_fail_closed() {
    const TEST: &str =
        "series_ledger_store::tests::bt147_256_bucket_page_cache_residency_eviction_and_tamper_fail_closed";
    if std::env::var("BT147_256_PAGE_CACHE_ISOLATED").ok().as_deref() != Some(TEST) {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture"])
            .env("BT147_256_PAGE_CACHE_ISOLATED", TEST)
            .output()
            .unwrap();
        assert!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed;"),
            "isolated page-cache test failed:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }
    fn write_wide_store(t: &Temp, per_bucket: usize) -> usize {
        let ns = t.path().join(paths::NAMESPACE);
        let epoch = epoch();
        let capacity = per_bucket.next_power_of_two();
        let mut buckets: Vec<Vec<MetadataEntryV2>> = (0..256)
            .map(|_| Vec::with_capacity(capacity))
            .collect();
        let mut filled = vec![0usize; 256];
        let mut remaining = per_bucket * 256;
        let mut candidate = 0u32;
        while remaining > 0 {
            let symbol = format!("{candidate:06}");
            candidate += 1;
            assert!(candidate < 2_000_000, "symbol space exhausted");
            let store_ref = format!("candle-store/krx/D/{symbol}.csv");
            let hash = sha(store_ref.as_bytes());
            let bucket = usize::from_str_radix(&hash[..2], 16).unwrap();
            if filled[bucket] >= per_bucket {
                continue;
            }
            let eligibility = crate::data_integrity_ledger::EligibilityEvidence {
                listing_start_date: Some("20200102".into()),
                listing_start_proof: sha(format!("listing:{symbol}").as_bytes()),
                listing_end_date: None,
                listing_end_proof: String::new(),
                eligibility_start_date: "20200103".into(),
                eligibility_start_proof: format!("eligibility-{}", "e".repeat(48)),
                eligibility_end_date: Some("20261231".into()),
                eligibility_end_proof: sha(format!("end:{symbol}").as_bytes()),
            };
            buckets[bucket].push(MetadataEntryV2 {
                asset: "equity_kr".into(),
                market: "kr".into(),
                venue: "krx".into(),
                symbol,
                timeframe: "D".into(),
                eligibility,
                store_ref,
                payload_ref: paths::payload_ref_from_hash(&epoch, &hash),
            });
            filled[bucket] += 1;
            remaining -= 1;
        }
        let mut pages = Vec::with_capacity(256);
        let mut retained = 0usize;
        for index in 0..256 {
            let bucket = format!("{index:02x}");
            let mut entries = std::mem::take(&mut buckets[index]);
            entries.sort_by(|a, b| a.store_ref.cmp(&b.store_ref));
            let page = MetadataPageV2 {
                physical_format_version: 2,
                ledger_epoch: epoch.clone(),
                bucket: bucket.clone(),
                entries,
            };
            retained += reader::retained_page_bytes(&page);
            let bytes = encode(&page).unwrap();
            assert!(bytes.len() <= Caps::default().max_metadata_page_bytes);
            let hash = sha(&bytes);
            let path = paths::page_ref(&epoch, &bucket, &hash);
            write(ns.join(&path), &bytes);
            pages.push(PageRefV2 {
                bucket,
                path,
                sha256: hash,
            });
        }
        let root = MetadataRootV2 {
            physical_format_version: 2,
            ledger_epoch: epoch.clone(),
            metadata_generation: 1,
            logical_schema_version: 1,
            reconciled_at: "2026-10-25T00:00:00Z".into(),
            window_start: String::new(),
            window_end: String::new(),
            scan_complete: true,
            stats: crate::data_integrity_ledger::SeriesScanStats {
                files_discovered: 0,
                series_scanned: 0,
                bytes_read: 0,
                entries_written: 0,
                limits: crate::data_integrity_ledger::ReconcileLimits {
                    max_series: 100_000,
                    max_bytes: 1 << 30,
                    max_entries: 4_000_000,
                    max_wall_seconds: 600,
                },
            },
            pages,
        };
        let root_bytes = encode(&root).unwrap();
        let root_path = paths::root_ref(&epoch, 1);
        write(ns.join(&root_path), &root_bytes);
        let active = ActiveV2 {
            physical_format_version: 2,
            ledger_epoch: epoch,
            metadata_generation: 1,
            metadata_root_ref: root_path,
            metadata_root_sha256: sha(&root_bytes),
            migration_id: "bt147-wide-page-cache".into(),
        };
        write(ns.join("ACTIVE.json"), &encode(&active).unwrap());
        retained
    }

    let t = Temp::new();
    drop(owner(&t));
    let per_bucket = 180;
    let retained = write_wide_store(&t, per_bucket);
    let caps = Caps::default();
    let old_cap = caps.max_metadata_lock_pin_cache_bytes / 2;
    let new_cap = caps.max_metadata_lock_pin_cache_bytes * 3 / 4;
    assert!(
        retained > old_cap && retained <= new_cap,
        "fixture must separate the old 32 MiB cap and new 48 MiB cap: retained={retained} old={old_cap} new={new_cap}"
    );

    let h = owner(&t);
    reader::TEST_PAGE_CACHE_DECODES.store(0, Ordering::SeqCst);
    for index in 0..256 {
        let view = h.try_read_view().unwrap();
        view.with_page(index, |_| Ok(())).unwrap();
    }
    assert_eq!(
        reader::TEST_PAGE_CACHE_DECODES.load(Ordering::SeqCst),
        256,
        "each of the 256 buckets decodes exactly once"
    );
    reader::TEST_PAGE_CACHE_DECODES.store(0, Ordering::SeqCst);
    for index in 0..256 {
        let view = h.try_read_view().unwrap();
        view.with_page(index, |_| Ok(())).unwrap();
    }
    assert_eq!(
        reader::TEST_PAGE_CACHE_DECODES.load(Ordering::SeqCst),
        0,
        "all 256 warm buckets must hit the page cache without thrashing"
    );
    reader::TEST_PAGE_CACHE_DECODES.store(0, Ordering::SeqCst);
    let view = h.try_read_view().unwrap();
    let listing = view.listing("us").unwrap();
    assert!(listing.entries().is_empty());
    assert_eq!(
        reader::TEST_PAGE_CACHE_DECODES.load(Ordering::SeqCst),
        0,
        "a warm full scan must hit every cached page and evict none"
    );
    drop(view);

    // One-byte on-disk page tamper must still fail closed on SHA-256 even
    // though the decoded page is warm in the cache.
    let root_refs = h.try_read_view().unwrap().root().unwrap().pages.clone();
    let page_path = t.path().join(paths::NAMESPACE).join(&root_refs[123].path);
    let original = fs::read(&page_path).unwrap();
    let mut tampered = original.clone();
    let middle = tampered.len() / 2;
    tampered[middle] ^= 1;
    write(&page_path, &tampered);
    let error = h
        .try_read_view()
        .unwrap()
        .with_page(123, |_| Ok(()))
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::InvalidFormat, "{error:?}");
    assert!(
        error.detail.contains("metadata page digest"),
        "{error:?}"
    );
    write(&page_path, &original);

    // A smaller cap still enforces LRU eviction and re-decodes evicted pages.
    drop(h);
    let bounded_caps = Caps {
        max_metadata_lock_pin_cache_bytes: 4 * 1024 * 1024,
        ..Caps::default()
    };
    let bounded = StoreHandle::open_owner(t.path(), &bounded_caps, resolver()).unwrap();
    reader::TEST_PAGE_CACHE_DECODES.store(0, Ordering::SeqCst);
    for index in 0..40 {
        let view = bounded.try_read_view().unwrap();
        view.with_page(index, |_| Ok(())).unwrap();
    }
    assert_eq!(reader::TEST_PAGE_CACHE_DECODES.load(Ordering::SeqCst), 40);
    assert!(
        !reader::test_page_cache_contains(&bounded, &root_refs[0].sha256),
        "oldest page must be evicted under the small retained-byte cap"
    );
    assert!(
        reader::test_page_cache_contains(&bounded, &root_refs[39].sha256),
        "most recent page must remain cached"
    );
    reader::TEST_PAGE_CACHE_DECODES.store(0, Ordering::SeqCst);
    let view = bounded.try_read_view().unwrap();
    view.with_page(0, |_| Ok(())).unwrap();
    assert_eq!(
        reader::TEST_PAGE_CACHE_DECODES.load(Ordering::SeqCst),
        1,
        "evicted page must be decoded again on access"
    );
}
