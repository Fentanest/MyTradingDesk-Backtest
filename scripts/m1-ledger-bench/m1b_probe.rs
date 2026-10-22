//! Archive-only M1-B experiment: actual proof and WAL projection code; no server.
//! Workers remain alive at idle samples so pthread arena retention is visible.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc;

struct CountedSystem;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
fn added(n: usize) {
    let live = LIVE.fetch_add(n, Relaxed) + n;
    PEAK.fetch_max(live, Relaxed);
}
unsafe impl GlobalAlloc for CountedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc(layout);
        if !p.is_null() {
            added(layout.size());
        }
        p
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = System.alloc_zeroed(layout);
        if !p.is_null() {
            added(layout.size());
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        System.dealloc(p, layout);
        LIVE.fetch_sub(layout.size(), Relaxed);
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let new = System.realloc(p, layout, size);
        if !new.is_null() {
            LIVE.fetch_sub(layout.size(), Relaxed);
            added(size);
        }
        new
    }
}
#[global_allocator]
static ALLOCATOR: CountedSystem = CountedSystem;

#[repr(C)]
#[derive(Default)]
struct MallInfo {
    arena: usize,
    ordblks: usize,
    smblks: usize,
    hblks: usize,
    hblkhd: usize,
    usmblks: usize,
    fsmblks: usize,
    uordblks: usize,
    fordblks: usize,
    keepcost: usize,
}
extern "C" {
    fn malloc_trim(pad: usize) -> i32;
    fn mallinfo2() -> MallInfo;
}
fn sample(label: &str) {
    let live = LIVE.load(Relaxed);
    let peak = PEAK.load(Relaxed);
    let info = unsafe { mallinfo2() };
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let fields: Vec<_> = status
        .lines()
        .filter(|l| l.starts_with("VmRSS:") || l.starts_with("VmHWM:") || l.starts_with("Threads:"))
        .collect();
    println!(
        "M1B {label} live={live} peak={peak} arena={} malloc_used={} malloc_free={} mmap={} {}",
        info.arena,
        info.uordblks,
        info.fordblks,
        info.hblkhd,
        fields.join(" ")
    );
}

async fn proof_cycle(root: &str, worker: usize, round: usize) {
    use crate::candle_ingestion::{persist_provider_proof, ProviderProof};
    crate::candle_provenance::scope(async {
        let mut pages = Vec::new();
        for page in 0..3 {
            let raw = format!(
                "{{\"synthetic\":\"{worker}-{round}-{page}-{}\"}}",
                "x".repeat(65536)
            );
            let mut proof = ProviderProof {
                provider: "ls".into(),
                endpoint_tr: "g3204".into(),
                response_hash: crate::candle_csv::sha(raw.as_bytes()),
                raw_response: raw,
                ..Default::default()
            };
            persist_provider_proof(root, "m1b", &mut proof).unwrap();
            crate::candle_provenance::capture(proof.clone());
            pages.push(proof);
        }
        let coordinate = "candle-store/us/D/M1S00000000.csv";
        let rows = crate::candle_provenance::attribute(
            root,
            coordinate,
            &[crate::candle::Candle::new(
                1788220800, 100.0, 101.0, 99.0, 100.0, 1.0,
            )],
            "D",
        )
        .unwrap();
        crate::candle_provenance::verify(root, coordinate, &rows).unwrap();
        for proof in &mut pages {
            proof.rows_written = 1;
            persist_provider_proof(root, "m1b", proof).unwrap();
        }
    })
    .await;
}

#[test]
fn retained_memory() {
    let fixture = std::env::var("M1B_FIXTURE").unwrap();
    let root = std::env::var("M1B_ROOT").unwrap();
    assert!(root.starts_with("/tmp/m1b-"));
    assert!(!std::path::Path::new(&root).exists());
    let mode = std::env::var("M1B_MODE").unwrap();
    assert!(matches!(mode.as_str(), "proof" | "projection"));
    let workers: usize = std::env::var("M1B_WORKERS").unwrap().parse().unwrap();
    assert!((1..=16).contains(&workers));
    std::fs::create_dir_all(format!("{root}/candle-ingestion")).unwrap();
    std::fs::copy(
        fixture,
        format!("{root}/candle-ingestion/series-date-ledger.json"),
    )
    .unwrap();
    let _owner = crate::series_ledger_store::test_owner(&root);
    sample("start");
    let mut senders = Vec::new();
    let mut joins = Vec::new();
    let (finished, results) = mpsc::channel();
    for worker in 0..workers {
        let (tx, rx) = mpsc::channel();
        senders.push(tx);
        let root = root.clone();
        let mode = mode.clone();
        let finished = finished.clone();
        joins.push(std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            while let Ok(round) = rx.recv() {
                let start = std::time::Instant::now();
                if mode == "proof" {
                    runtime.block_on(proof_cycle(&root, worker, round));
                } else {
                    crate::data_integrity_ledger::apply_wal_rows(
                        &root,
                        "candle-store/krx/D/M1S00000000.csv",
                        &[],
                        None,
                        &crate::series_ledger_store::legacy_write(&root).unwrap(),
                    )
                    .unwrap();
                }
                finished.send(start.elapsed().as_millis()).unwrap();
            }
        }));
    }
    let mut millis = Vec::new();
    for round in 0..2 {
        for (worker, sender) in senders.iter().enumerate() {
            sender.send(round).unwrap();
            millis.push(results.recv().unwrap());
            sample(&format!("idle-round-{round}-worker-{worker}"));
        }
    }
    sample("workers_alive_before_trim");
    let start = std::time::Instant::now();
    let trimmed = unsafe { malloc_trim(0) };
    println!(
        "M1B trim returned={trimmed} us={}",
        start.elapsed().as_micros()
    );
    sample("workers_alive_after_trim");
    drop(senders);
    for join in joins {
        join.join().unwrap();
    }
    sample("workers_dropped");
    millis.sort();
    println!(
        "M1B case={mode} operations={} p50_ms={} p95_ms={}",
        millis.len(),
        millis[millis.len() / 2],
        millis[(millis.len() * 95).div_ceil(100) - 1]
    );
    std::fs::remove_dir_all(root).unwrap();
}
