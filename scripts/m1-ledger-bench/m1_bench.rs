//! M1-A archive-only measurement child. This file is copied into a verified
//! git archive; it is never compiled into or written under the worktree crate.
//! Synthetic legacy rows are schema load, not provider coverage evidence.
//! No injectable transport boundary exists in these archive-only filesystem
//! cases.  Transport therefore remains explicitly unmeasured; a literal zero
//! or a self-test-only counter was rejected as evidence.

use super::*;
use serde::Deserialize;
use std::io::Write as _;
use std::sync::{Barrier, Mutex, OnceLock};

#[derive(Clone, Debug, serde::Serialize)]
struct PhaseEvent {
    phase: String,
    start_ns: u128,
    end_ns: u128,
    logical_read_bytes: u64,
    logical_write_bytes: u64,
    calls: u64,
    tid: String,
}

static ORIGIN: OnceLock<Instant> = OnceLock::new();
static EVENTS: OnceLock<Mutex<Vec<PhaseEvent>>> = OnceLock::new();
static ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn record_phase(name: &str, started: Instant, read: u64, write: u64, calls: u64) {
    if !ACTIVE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let origin = ORIGIN.get_or_init(Instant::now);
    let end = Instant::now();
    EVENTS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap()
        .push(PhaseEvent {
            phase: name.into(),
            start_ns: started.saturating_duration_since(*origin).as_nanos(),
            end_ns: end.saturating_duration_since(*origin).as_nanos(),
            logical_read_bytes: read,
            logical_write_bytes: write,
            calls,
            tid: format!("{:?}", std::thread::current().id()),
        });
}

pub(super) struct CountingWriter<'a> {
    inner: &'a mut File,
    bytes: u64,
    calls: u64,
}
impl<'a> CountingWriter<'a> {
    pub(super) fn new(inner: &'a mut File) -> Self {
        Self {
            inner,
            bytes: 0,
            calls: 0,
        }
    }
    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }
    pub(super) fn calls(&self) -> u64 {
        self.calls
    }
}
impl Write for CountingWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let written = self.inner.write(bytes)?;
        self.bytes += written as u64;
        self.calls += 1;
        Ok(written)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[derive(Debug, Deserialize)]
struct Config {
    root: String,
    fixture: String,
    output: String,
    case: String,
    warm_cycles: usize,
    revision: String,
    fixture_sha: String,
}

fn candles(price: f64) -> Vec<crate::candle::Candle> {
    (0..31)
        .map(|day| {
            crate::candle::Candle::new(
                1_785_628_800 + day * 86_400,
                price,
                price + 1.0,
                price - 1.0,
                price,
                100.0,
            )
        })
        .collect()
}

fn attributed_rows(config: &Config, coordinate: &str, price: f64) -> Vec<crate::candle_csv::Row> {
    let raw = format!(r#"{{"rsp_cd":"00000","fixture":"m1-a","price":{price}}}"#);
    crate::candle_provenance::attribute_with(
        &config.root,
        coordinate,
        &candles(price),
        "D",
        vec![crate::candle_ingestion::ProviderProof {
            provider: "ls".into(),
            endpoint_tr: ["t84", "51"].concat(),
            request_date_start: "20260802".into(),
            request_date_end: "20260901".into(),
            request_hash: crate::candle_csv::sha(format!("m1-request:{price}").as_bytes()),
            raw_response: raw.clone(),
            response_hash: crate::candle_csv::sha(raw.as_bytes()),
            end_proof: Some(crate::candle_ingestion::EndProof::TrContN),
            ..Default::default()
        }],
    )
    .unwrap()
}

fn setup(config: &Config) {
    let root = Path::new(&config.root);
    assert!(!root.exists());
    fs::create_dir_all(root.join("candle-ingestion")).unwrap();
    fs::copy(
        &config.fixture,
        root.join("candle-ingestion/series-date-ledger.json"),
    )
    .unwrap();
}

fn project(
    config: &Config,
    coordinate: &str,
    count: usize,
    row_sets: &[Vec<crate::candle_csv::Row>; 2],
) {
    for iteration in 0..count {
        apply_wal_rows(&config.root, coordinate, &row_sets[iteration % 2], None).unwrap();
    }
}

fn two_project(
    config: &Config,
    same: bool,
    first_rows: &[Vec<crate::candle_csv::Row>; 2],
    second_rows: &[Vec<crate::candle_csv::Row>; 2],
) {
    let barrier = std::sync::Arc::new(Barrier::new(3));
    let mut joins = Vec::new();
    for writer in 0..2 {
        let cfg_root = config.root.clone();
        let gate = barrier.clone();
        let coordinate = if same || writer == 0 {
            "candle-store/krx/D/M1S00000000.csv"
        } else {
            "candle-store/krx/D/M1S00000001.csv"
        }
        .to_string();
        let cycles = config.warm_cycles + 1;
        let thread_rows = if same || writer == 0 {
            first_rows.clone()
        } else {
            second_rows.clone()
        };
        joins.push(std::thread::spawn(move || {
            gate.wait();
            for iteration in 0..cycles {
                apply_wal_rows(
                    &cfg_root,
                    &coordinate,
                    &thread_rows[(writer + iteration) % 2],
                    None,
                )
                .unwrap();
            }
        }));
    }
    barrier.wait();
    for join in joins {
        join.join().unwrap();
    }
}

fn wal_commit(
    config: &Config,
    coordinate: &str,
    count: usize,
    row_sets: &[Vec<crate::candle_csv::Row>; 2],
) {
    let path = Path::new(&config.root).join(coordinate);
    for iteration in 0..count {
        crate::candle_wal::commit(&config.root, &path, &row_sets[iteration % 2]).unwrap();
    }
}

fn two_wal(
    config: &Config,
    same: bool,
    first_rows: &[Vec<crate::candle_csv::Row>; 2],
    second_rows: &[Vec<crate::candle_csv::Row>; 2],
) {
    let barrier = std::sync::Arc::new(Barrier::new(3));
    let mut joins = Vec::new();
    for writer in 0..2 {
        let root = config.root.clone();
        let gate = barrier.clone();
        let coordinate = if same || writer == 0 {
            "candle-store/krx/D/M1S00000000.csv"
        } else {
            "candle-store/krx/D/M1S00000001.csv"
        }
        .to_string();
        let thread_rows = if same || writer == 0 {
            first_rows.clone()
        } else {
            second_rows.clone()
        };
        let cycles = config.warm_cycles + 1;
        joins.push(std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            gate.wait();
            runtime.block_on(async move {
                for iteration in 0..cycles {
                    let path = Path::new(&root).join(&coordinate);
                    let lock = crate::backfill_util::file_lock(&path);
                    let _guard = lock.lock().await;
                    crate::candle_wal::commit(&root, &path, &thread_rows[(writer + iteration) % 2])
                        .unwrap();
                }
            });
        }));
    }
    barrier.wait();
    for join in joins {
        join.join().unwrap();
    }
}

fn truncate_last_wal_frame(config: &Config, coordinate: &str) {
    let name = crate::candle_csv::sha(coordinate.as_bytes());
    let path = Path::new(&config.root)
        .join("candle-ingestion/wal")
        .join(format!("{name}.wal"));
    let bytes = fs::read(&path).unwrap();
    let mut cursor = 0usize;
    let mut last = 0usize;
    while cursor + 40 <= bytes.len() {
        last = cursor;
        let length = u32::from_be_bytes(bytes[cursor + 4..cursor + 8].try_into().unwrap()) as usize;
        cursor += 40 + length;
    }
    assert_eq!(cursor, bytes.len());
    OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(last as u64)
        .unwrap();
}

fn ensure_recovery_descriptor(config: &Config, coordinate: &str) {
    let wal_name = crate::candle_csv::sha(coordinate.as_bytes());
    let descriptor = Path::new(&config.root)
        .join("candle-ingestion/wal")
        .join(format!("{wal_name}.coordinate"));
    crate::candle_provenance::immutable(&descriptor, coordinate).unwrap();
}

fn prepare_recovery(config: &Config, row_sets: &[Vec<crate::candle_csv::Row>; 2]) {
    let coordinate = "candle-store/krx/D/M1S00000000.csv";
    ensure_recovery_descriptor(config, coordinate);
    wal_commit(config, coordinate, 1, row_sets);
    if config.case == "recovery-pending" {
        truncate_last_wal_frame(config, coordinate);
    }
}

fn run_case(
    config: &Config,
    row_sets: &[Vec<crate::candle_csv::Row>; 2],
    second_rows: &[Vec<crate::candle_csv::Row>; 2],
) {
    let first = "candle-store/krx/D/M1S00000000.csv";
    match config.case.as_str() {
        "projection-single" => project(config, first, 1, row_sets),
        "projection-seq" => project(config, first, config.warm_cycles + 1, row_sets),
        "projection-two-same" => two_project(config, true, row_sets, second_rows),
        "projection-two-different" => two_project(config, false, row_sets, second_rows),
        "wal-single" => wal_commit(config, first, 1, row_sets),
        "wal-seq" => wal_commit(config, first, config.warm_cycles + 1, row_sets),
        "wal-two-same" => two_wal(config, true, row_sets, second_rows),
        "wal-two-different" => two_wal(config, false, row_sets, second_rows),
        "eligibility-kr" => {
            for _ in 0..=config.warm_cycles {
                crate::candle_due::listing_validity_hash(&config.root, "kr").unwrap();
            }
        }
        "eligibility-us" => {
            for _ in 0..=config.warm_cycles {
                crate::candle_due::listing_validity_hash(&config.root, "us").unwrap();
            }
        }
        "recovery-applied" => crate::candle_wal::recover_all(&config.root).unwrap(),
        "recovery-pending" => {
            crate::candle_wal::recover_all(&config.root).unwrap();
            crate::candle_wal::recover_all(&config.root).unwrap();
        }
        other => panic!("M1 archive child case not implemented: {other}"),
    }
}

#[test]
#[ignore = "M1-A isolated child; requires M1_CHILD_CONFIG"]
fn m1_projection_child() {
    let path = std::env::var("M1_CHILD_CONFIG").expect("M1_CHILD_CONFIG required");
    assert!(Path::new(&path).is_absolute());
    let config: Config = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert!([
        "f2e052f8967adeb0e541414bec1764cb6587b791",
        "7b21102318bf5dc9c9d84a6ef9ccd8dd99b07a2f",
        "2c62fccb503930d9ccddbf12be1a43ca801df7a5"
    ]
    .contains(&config.revision.as_str()));
    let fixture_before = fs::read(&config.fixture).unwrap();
    assert_eq!(sha256_hex(&fixture_before), config.fixture_sha);
    setup(&config);
    let first = "candle-store/krx/D/M1S00000000.csv";
    let row_sets = [
        attributed_rows(&config, first, 100.0),
        attributed_rows(&config, first, 101.0),
    ];
    let second = "candle-store/krx/D/M1S00000001.csv";
    let second_rows = [
        attributed_rows(&config, second, 102.0),
        attributed_rows(&config, second, 103.0),
    ];
    if config.case.starts_with("recovery-") {
        prepare_recovery(&config, &row_sets);
    }
    ORIGIN.get_or_init(Instant::now);
    ACTIVE.store(true, std::sync::atomic::Ordering::SeqCst);
    let started = Instant::now();
    run_case(&config, &row_sets, &second_rows);
    let total_ns = started.elapsed().as_nanos();
    ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    let (live, peak, underflow) = crate::watch_bot::cycle::metrics_fixture::m1_allocator_snapshot();
    assert!(!underflow, "allocator live counter underflow");
    let events = EVENTS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap()
        .clone();
    let result = serde_json::json!({
        "schema_version": 1, "case": config.case, "revision": config.revision,
        "fixture_sha": config.fixture_sha, "pid": std::process::id(),
        "total_ns": total_ns, "allocator_live_bytes": live,
        "allocator_peak_live_bytes": peak,
        "events": events,
    });
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&config.output)
        .unwrap();
    serde_json::to_writer(&mut output, &result).unwrap();
    output.write_all(b"\n").unwrap();
    output.sync_all().unwrap();
}

#[test]
fn m1_bench_writer_counts_without_buffering() {
    let path = std::env::temp_dir().join(format!("m1-writer-{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .unwrap();
    let mut writer = CountingWriter::new(&mut file);
    writer.write_all(b"abc").unwrap();
    writer.write_all(b"de").unwrap();
    assert_eq!((writer.bytes(), writer.calls()), (5, 2));
    drop(writer);
    drop(file);
    fs::remove_file(path).unwrap();
}

#[test]
fn m1_bench_allocator_has_no_underflow() {
    let before = crate::watch_bot::cycle::metrics_fixture::m1_allocator_snapshot();
    let value = vec![7u8; 4096];
    let during = crate::watch_bot::cycle::metrics_fixture::m1_allocator_snapshot();
    drop(value);
    let after = crate::watch_bot::cycle::metrics_fixture::m1_allocator_snapshot();
    assert!(during.0 >= before.0 + 4096);
    assert!(after.0 <= during.0);
    assert!(!after.2);
}

#[test]
fn m1_bench_recovery_fixture_publishes_coordinate_descriptor() {
    let root = std::env::temp_dir().join(format!("m1-recovery-descriptor-{}", std::process::id()));
    if root.exists() {
        fs::remove_dir_all(&root).unwrap();
    }
    let coordinate = "candle-store/krx/D/M1S00000000.csv";
    let config = Config {
        root: root.to_string_lossy().into_owned(),
        fixture: String::new(),
        output: String::new(),
        case: String::new(),
        warm_cycles: 0,
        revision: String::new(),
        fixture_sha: String::new(),
    };
    ensure_recovery_descriptor(&config, coordinate);
    let name = crate::candle_csv::sha(coordinate.as_bytes());
    let descriptor = root
        .join("candle-ingestion/wal")
        .join(format!("{name}.coordinate"));
    assert_eq!(fs::read_to_string(descriptor).unwrap(), coordinate);
    fs::remove_dir_all(root).unwrap();
}
