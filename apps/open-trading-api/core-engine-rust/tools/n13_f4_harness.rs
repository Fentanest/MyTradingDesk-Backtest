//! N13-F4 fixed-fixture memory harness.
//!
//! Build once in release mode, then run each `--case SYMBOLS JOBS` in a fresh
//! process. The checked fixture bytes are hashed into every result. No network,
//! broker, Redis, container, or production data path is reachable from this bin.

#[path = "../src/candle.rs"]
mod candle;
#[path = "../src/candle_time.rs"]
#[allow(dead_code)]
mod candle_time;
mod backfill_util {
    pub fn parse_hhmm_or(s: &str, default: (u32, u32)) -> (u32, u32) {
        crate::util::parse_hhmm_tuple(s).unwrap_or(default)
    }
}
#[path = "../src/candle_csv.rs"]
#[allow(dead_code)]
mod candle_csv;
#[path = "../src/candle_cache_budget.rs"]
mod candle_cache_budget;
// The harness compiles the production historical reader directly. These two
// adapters preserve its read-only proof dependencies without pulling the full
// engine binary (and its unrelated writers) into the measurement process.
mod calendar_contract {
    pub(crate) fn contract_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../contracts")
    }
}
// Reuse the production shared helpers instead of keeping a drifting local copy.
#[path = "../src/util.rs"]
#[allow(dead_code)]
mod util;
mod candle_wal {
    #[allow(dead_code)]
    pub fn tx_id() -> String {
        format!(
            "{}-{}",
            std::process::id(),
            std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos())
        )
    }

    pub(crate) fn commit_generation(_directory: &std::path::Path) -> u64 {
        0
    }

    pub(crate) fn coordinate(root: &str, path: &std::path::Path) -> anyhow::Result<String> {
        let relative = path.strip_prefix(root)?;
        anyhow::ensure!(relative.starts_with("candle-store") && relative.components()
            .all(|p| matches!(p, std::path::Component::Normal(_))), "invalid fixture coordinate");
        Ok(relative.to_string_lossy().into_owned())
    }

    pub(crate) fn check_recovery_state(root: &str, _coordinate: &str) -> anyhow::Result<()> {
        // Only generated, nontransactional six-column fixtures belong here.
        // Refuse a real transaction namespace rather than emulate WAL success.
        anyhow::ensure!(!std::path::Path::new(root).join("candle-ingestion").try_exists()?,
            "N13 fixed-fixture harness cannot validate transactional storage");
        Ok(())
    }

    pub(crate) fn is_transient_read_contention(_error: &anyhow::Error) -> bool {
        false
    }

    pub(crate) fn check_readable(path: &std::path::Path) -> anyhow::Result<()> {
        let store = path.ancestors().find(|p| p.file_name().is_some_and(|n| n == "candle-store"))
            .ok_or_else(|| anyhow::anyhow!("fixture candle-store path missing"))?;
        let root = store.parent().and_then(std::path::Path::to_str)
            .ok_or_else(|| anyhow::anyhow!("fixture root missing"))?;
        check_recovery_state(root, &coordinate(root, path)?)
    }

    pub(crate) fn check_readable_quick(path: &std::path::Path) -> anyhow::Result<()> {
        check_readable(path)
    }

    #[allow(dead_code)]
    pub(crate) fn readable(path: &std::path::Path) -> bool {
        check_readable(path).is_ok()
    }
}
// The fixed-fixture harness runs no collection shutdown controller; reads never
// observe a shutdown state here.
mod candle_store {
    pub(crate) mod collection_gate {
        pub(crate) fn is_shutting_down(_root: &str) -> bool {
            false
        }
    }
}
// The fixed-fixture harness registers no write owner. Any lookup therefore
// fails closed, so the reader falls back to its bounded backoff wait.
#[cfg(not(test))]
#[allow(dead_code)]
mod series_ledger_store {
    use anyhow::Result;
    use std::path::Path;
    use std::sync::Arc;
    use std::time::Duration;

    pub(crate) struct StoreHandle;

    impl StoreHandle {
        pub(crate) fn for_registered_root(_root: &Path) -> Result<Arc<Self>> {
            anyhow::bail!("write owners are unavailable in the N13 fixture harness")
        }

        pub(crate) fn is_commit_active(&self, _coordinate: &str) -> bool {
            false
        }

        pub(crate) fn wait_active_commit_clear(
            &self,
            _coordinate: &str,
            _timeout: Duration,
        ) -> bool {
            true
        }
    }
}
// Test-profile compilation of the shared sources references the physical-store
// fixture; it stays an in-memory owner that is never registered for reads.
#[cfg(test)]
#[allow(dead_code)]
mod series_ledger_store {
    use anyhow::Result;
    use std::collections::{BTreeMap, HashMap};
    use std::path::Path;
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    pub(crate) struct StoreHandle {
        recovery_pending: Mutex<BTreeMap<String, String>>,
        active_commits: Mutex<HashMap<String, (usize, u64)>>,
        active_commits_changed: Condvar,
        pub(crate) parse: Mutex<()>,
    }

    pub(crate) struct ActiveCommitGuard {
        handle: Arc<StoreHandle>,
        coordinate: String,
    }

    impl Drop for ActiveCommitGuard {
        fn drop(&mut self) {
            if let Ok(mut active) = self.handle.active_commits.lock() {
                if let Some(slot) = active.get_mut(&self.coordinate) {
                    slot.0 = slot.0.saturating_sub(1);
                    slot.1 = slot.1.wrapping_add(1);
                    if slot.0 == 0 {
                        self.handle.active_commits_changed.notify_all();
                    }
                }
            }
        }
    }

    struct FixtureRoot(std::path::PathBuf);

    impl Drop for FixtureRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn test_empty_physical_store() -> (impl Drop, Arc<StoreHandle>, String) {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let root = std::env::temp_dir().join(format!(
            "n13-f4-owner-fixture-{}-{suffix}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let handle = Arc::new(StoreHandle {
            recovery_pending: Mutex::new(BTreeMap::new()),
            active_commits: Mutex::new(HashMap::new()),
            active_commits_changed: Condvar::new(),
            parse: Mutex::new(()),
        });
        let root = root.to_str().unwrap().to_owned();
        (FixtureRoot(root.clone().into()), handle, root)
    }

    impl StoreHandle {
        pub(crate) fn for_registered_root(_root: &Path) -> Result<Arc<Self>> {
            anyhow::bail!("write owners are unavailable in the N13 fixture harness")
        }

        pub(crate) fn is_commit_active(&self, coordinate: &str) -> bool {
            self.active_commits
                .lock()
                .ok()
                .is_some_and(|active| active.get(coordinate).map_or(0, |slot| slot.0) > 0)
        }

        pub(crate) fn wait_active_commit_clear(
            &self,
            coordinate: &str,
            timeout: Duration,
        ) -> bool {
            let deadline = Instant::now() + timeout;
            let Ok(mut active) = self.active_commits.lock() else {
                return false;
            };
            while active.get(coordinate).map_or(0, |slot| slot.0) > 0 {
                let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                    return false;
                };
                match self.active_commits_changed.wait_timeout(active, left) {
                    Ok((guard, _)) => active = guard,
                    Err(_) => return false,
                }
            }
            true
        }

        pub(crate) fn set_projection_pending(&self, coordinate: &str, reason: Option<&str>) {
            let mut pending = self.recovery_pending.lock().expect("projection status");
            if let Some(reason) = reason {
                pending.insert(coordinate.to_owned(), reason.to_owned());
            } else {
                pending.remove(coordinate);
            }
        }

        pub(crate) fn begin_active_commit(self: &Arc<Self>, coordinate: &str) -> ActiveCommitGuard {
            let mut active = self.active_commits.lock().expect("active commits");
            let slot = active.entry(coordinate.to_owned()).or_insert((0, 0));
            slot.0 += 1;
            slot.1 = slot.1.wrapping_add(1);
            ActiveCommitGuard {
                handle: Arc::clone(self),
                coordinate: coordinate.to_owned(),
            }
        }
    }
}
#[cfg(test)]
mod collection_targets {
    use std::path::Path;

    pub(crate) fn test_admit(root: impl AsRef<Path>, kr: &[&str], _us: &[&str]) {
        let root = root.as_ref();
        std::fs::create_dir_all(root).unwrap();
        if kr.is_empty() {
            return;
        }
        let path = root.join("shared/catalog/kr/symbols.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let rows = kr
            .iter()
            .map(|code| serde_json::json!({"code": code, "name": code, "market": "KOSPI"}))
            .collect::<Vec<_>>();
        std::fs::write(path, serde_json::to_vec(&rows).unwrap()).unwrap();
    }
}
#[path = "../src/historical_reader.rs"]
#[allow(dead_code)]
mod historical_reader;
// Compile-time adapter for the `us_by_id_v1` branches the fixed KR fixture never
// reaches. The harness has no identity map and always reports the legacy layout.
#[allow(dead_code)]
mod us_ticker_identity {
    use anyhow::Result;
    use std::path::Path;

    pub(crate) struct UsSecurityKey;

    impl std::str::FromStr for UsSecurityKey {
        type Err = anyhow::Error;

        fn from_str(_raw: &str) -> Result<Self> {
            anyhow::bail!("by-id security keys are unavailable in the N13 fixture harness")
        }
    }

    pub(crate) struct IdentityMap;

    impl IdentityMap {
        pub(crate) fn revision(&self) -> u64 {
            0
        }
    }

    pub(crate) struct IdentityMapStore;

    impl IdentityMapStore {
        pub(crate) fn new(_directory: &Path) -> Self {
            Self
        }

        pub(crate) fn load(&self) -> Result<IdentityMap> {
            anyhow::bail!("identity maps are unavailable in the N13 fixture harness")
        }
    }

    pub(crate) mod coords {
        use anyhow::Result;
        use std::path::{Path, PathBuf};

        pub(crate) const LAYOUT_CORRUPT: &str = "us_identity_layout_corrupt";
        pub(crate) const MAP_UNAVAILABLE: &str = "us_identity_map_unavailable";

        pub(crate) enum UsStoreLayout {
            Empty,
            #[allow(dead_code)]
            LegacyV0,
            #[allow(dead_code)]
            ByIdV1 { active_generation: String },
        }

        pub(crate) fn layout_marker_path(root: &str) -> PathBuf {
            Path::new(root)
                .join("candle-store/us")
                .join(".layout-marker.json")
        }

        pub(crate) fn identity_dir(root: &str) -> PathBuf {
            Path::new(root).join("shared/us-identity")
        }

        pub(crate) fn detect_layout(_root: &str) -> Result<UsStoreLayout> {
            Ok(UsStoreLayout::Empty)
        }

        pub(crate) fn by_id_csv_path(
            _root: &str,
            _period: &str,
            _key: &super::UsSecurityKey,
        ) -> Result<PathBuf> {
            anyhow::bail!("by-id coordinates are unavailable in the N13 fixture harness")
        }
    }
}
// Test-profile compilation of the shared sources also needs the temp-dir fixture.
#[cfg(test)]
#[path = "../src/test_temp.rs"]
mod test_temp;
#[path = "../src/candle_trash/predicate.rs"]
mod candle_trash;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use candle::Candle;
use candle_cache_budget::{SharedCandleBudget, WeakCandles};
use historical_reader::{
    read_required, AssetClass, BackfillRequest, BackfillSink, HistoricalAuthorityProof,
    HistoricalCandleCache, HistoricalKey, HistoricalReadSnapshot,
};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

const FIXTURE_BYTES: &[u8] = include_bytes!("fixtures/n13_f4_fixture.json");
const BUILD_REVISION: &str = match option_env!("MTD_BUILD_REVISION") {
    Some(revision) => revision,
    None => "unknown",
};

#[derive(Deserialize)]
struct Fixture {
    schema_version: u32,
    bars_per_symbol: usize,
    base_timestamp: i64,
    timestamp_step_seconds: i64,
    base_price: f64,
    symbol_price_step: f64,
    bar_price_step: f64,
    volume: f64,
    warm_iterations: usize,
    allocation_split: String,
}

#[derive(Default)]
struct ProcStatus {
    vm_rss_bytes: u64,
    vm_hwm_bytes: u64,
    rss_anon_bytes: u64,
    rss_file_bytes: u64,
    rss_shmem_bytes: u64,
}

enum FixtureKey {
    Legacy(String),
    Historical(WeakCandles),
}

struct NoopSink;

impl BackfillSink for NoopSink {
    fn submit(&self, _request: BackfillRequest) -> Result<(), String> {
        Ok(())
    }
}

struct FixtureRoot(PathBuf);

impl FixtureRoot {
    fn create(label: &str) -> Result<Self, String> {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("w-f4-{label}-{}-{suffix}", std::process::id()));
        fs::create_dir_all(root.join("shared/market-calendar"))
            .map_err(|error| error.to_string())?;
        fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            "n13-f4-harness-authority",
        )
        .map_err(|error| error.to_string())?;
        Ok(Self(root))
    }

    fn data_root(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for FixtureRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn parse_status() -> Result<ProcStatus, String> {
    let text = fs::read_to_string("/proc/self/status").map_err(|error| error.to_string())?;
    let mut values = BTreeMap::new();
    for line in text.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(raw) = rest.split_whitespace().next() else {
            continue;
        };
        if let Ok(kib) = raw.parse::<u64>() {
            values.insert(key, kib.saturating_mul(1024));
        }
    }
    Ok(ProcStatus {
        vm_rss_bytes: values.get("VmRSS").copied().unwrap_or_default(),
        vm_hwm_bytes: values.get("VmHWM").copied().unwrap_or_default(),
        rss_anon_bytes: values.get("RssAnon").copied().unwrap_or_default(),
        rss_file_bytes: values.get("RssFile").copied().unwrap_or_default(),
        rss_shmem_bytes: values.get("RssShmem").copied().unwrap_or_default(),
    })
}

fn load_average_1m() -> Result<f64, String> {
    fs::read_to_string("/proc/loadavg")
        .map_err(|error| error.to_string())?
        .split_whitespace()
        .next()
        .ok_or_else(|| "missing /proc/loadavg field".to_string())?
        .parse::<f64>()
        .map_err(|error| error.to_string())
}

fn validate_all_running() -> bool {
    let Ok(entries) = fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().parse::<u32>().is_err() {
            continue;
        }
        let Ok(cmdline) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        if String::from_utf8_lossy(&cmdline).contains("validate-all.sh") {
            return true;
        }
    }
    false
}

fn allocation_margin_bytes() -> u64 {
    #[cfg(target_env = "gnu")]
    unsafe {
        return libc::mallinfo2().fordblks as u64;
    }
    #[allow(unreachable_code)]
    0
}

fn fixed_candles(fixture: &Fixture, symbol_index: usize) -> Vec<Candle> {
    let mut candles = Vec::with_capacity(fixture.bars_per_symbol);
    let symbol_price = fixture.base_price + symbol_index as f64 * fixture.symbol_price_step;
    for bar in 0..fixture.bars_per_symbol {
        let close = symbol_price + bar as f64 * fixture.bar_price_step;
        candles.push(Candle::new(
            fixture.base_timestamp + bar as i64 * fixture.timestamp_step_seconds,
            close,
            close + 0.01,
            close - 0.01,
            close,
            fixture.volume,
        ));
    }
    candles
}

fn historical_key(symbol: &str) -> HistoricalKey {
    HistoricalKey {
        asset: AssetClass::EquityKr,
        market: "krx".to_string(),
        symbol: symbol.to_string(),
        timeframe: "1m".to_string(),
        physical_id: None,
        identity_map_revision: None,
    }
}

fn write_csv(path: &Path, candles: &[Candle]) -> Result<(), String> {
    let mut body = String::with_capacity(candles.len().saturating_mul(64));
    for candle in candles {
        use std::fmt::Write;
        writeln!(
            body,
            "{},{},{},{},{},{}",
            candle.ts, candle.open, candle.high, candle.low, candle.close, candle.volume
        )
        .map_err(|error| error.to_string())?;
    }
    fs::create_dir_all(
        path.parent()
            .ok_or_else(|| "historical fixture path has no parent".to_string())?,
    )
    .map_err(|error| error.to_string())?;
    fs::write(path, body).map_err(|error| error.to_string())
}

fn prepare_historical_files(
    root: &str,
    fixture: &Fixture,
    keys: &[(usize, HistoricalKey)],
) -> Result<(), String> {
    for (symbol_index, key) in keys {
        let path = key.store_path(root).map_err(|error| error.to_string())?;
        write_csv(&path, &fixed_candles(fixture, *symbol_index))?;
    }
    Ok(())
}

fn percentile(samples: &[u64], numerator: usize, denominator: usize) -> u64 {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let rank = sorted.len().saturating_mul(numerator).div_ceil(denominator);
    sorted[rank.saturating_sub(1)]
}

fn run_case(symbols: usize, jobs: usize) -> Result<serde_json::Value, String> {
    if !matches!(symbols, 50 | 100 | 200) || !matches!(jobs, 1 | 2) {
        return Err("case must be symbols=50|100|200 and jobs=1|2".into());
    }
    let fixture: Fixture = serde_json::from_slice(FIXTURE_BYTES).map_err(|e| e.to_string())?;
    if fixture.schema_version != 1 || fixture.warm_iterations != 20 {
        return Err("fixture schema/warm iteration contract mismatch".into());
    }
    let fixture_sha256 = format!("{:x}", Sha256::digest(FIXTURE_BYTES));
    let measured_at_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_millis();
    let load_average = load_average_1m()?;
    let concurrent_validate_all = validate_all_running();
    let idle = parse_status()?;

    let budget = SharedCandleBudget::new();
    let legacy = Arc::new(candle::CandleStore::with_budget(budget.clone()));
    let historical = HistoricalCandleCache::with_budget(budget.clone());
    let fixture_root = FixtureRoot::create("measure")?;
    let data_root = fixture_root.data_root();
    let historical_keys = (0..symbols)
        .filter(|symbol| symbol % 2 == 1)
        .map(|symbol| (symbol, historical_key(&format!("H{symbol:05}"))))
        .collect::<Vec<_>>();
    prepare_historical_files(&data_root, &fixture, &historical_keys)?;
    let snapshot = HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&data_root)?);
    let sink = NoopSink;
    let mut keys = Vec::with_capacity(symbols);
    let cold_started = Instant::now();
    for symbol in 0..symbols {
        if symbol % 2 == 0 {
            let key = format!("fixture::{symbol:06}");
            legacy
                .put(&key, fixed_candles(&fixture, symbol))
                .map_err(|error| error.to_string())?;
            keys.push(FixtureKey::Legacy(key));
        } else {
            let key = historical_key(&format!("H{symbol:05}"));
            let loader_key = key.clone();
            let pin = historical
                .load_required(&data_root, key, "J:1m", None, None, &snapshot, || {
                    read_required(&data_root, loader_key, None, None, &sink)
                        .map_err(|error| error.to_string())
                })
                .map_err(|error| error.to_string())?;
            keys.push(FixtureKey::Historical(pin.downgrade()));
        }
    }
    let cold_elapsed_ns = cold_started.elapsed().as_nanos() as u64;
    let after_cold = parse_status()?;
    let keys = Arc::new(keys);
    let mut warm_elapsed_ns = Vec::with_capacity(fixture.warm_iterations);
    let transient_current = Arc::new(AtomicUsize::new(0));
    let transient_peak = Arc::new(AtomicUsize::new(0));
    let hits = Arc::new(AtomicU64::new(0));
    let checksum = Arc::new(AtomicU64::new(0));

    for _ in 0..fixture.warm_iterations {
        let started = Instant::now();
        let ready = Arc::new(Barrier::new(jobs));
        let release = Arc::new(Barrier::new(jobs));
        std::thread::scope(|scope| {
            for job in 0..jobs {
                let keys = keys.clone();
                let legacy = legacy.clone();
                let budget = budget.clone();
                let ready = ready.clone();
                let release = release.clone();
                let transient_current = transient_current.clone();
                let transient_peak = transient_peak.clone();
                let hits = hits.clone();
                let checksum = checksum.clone();
                scope.spawn(move || {
                    let pins = keys
                        .iter()
                        .map(|key| match key {
                            FixtureKey::Legacy(key) => legacy.get(key),
                            FixtureKey::Historical(weak) => budget.pin(weak),
                        })
                        .collect::<Option<Vec<_>>>()
                        .expect("warm resident fixture must remain admitted");
                    hits.fetch_add(pins.len() as u64, Ordering::Relaxed);
                    ready.wait();
                    let transient = pins[job % pins.len()].to_vec();
                    let transient_bytes = transient
                        .capacity()
                        .saturating_mul(std::mem::size_of::<Candle>());
                    let current = transient_current
                        .fetch_add(transient_bytes, Ordering::SeqCst)
                        .saturating_add(transient_bytes);
                    transient_peak.fetch_max(current, Ordering::SeqCst);
                    release.wait();
                    checksum.fetch_add(
                        pins.iter()
                            .filter_map(|pin| pin.last())
                            .map(|candle| candle.close.to_bits())
                            .fold(0_u64, u64::wrapping_add),
                        Ordering::Relaxed,
                    );
                    drop(transient);
                    transient_current.fetch_sub(transient_bytes, Ordering::SeqCst);
                });
            }
        });
        warm_elapsed_ns.push(started.elapsed().as_nanos() as u64);
    }

    let after_warm = parse_status()?;
    let metrics = budget.metrics();
    let expected_hits = symbols
        .saturating_mul(jobs)
        .saturating_mul(fixture.warm_iterations) as u64;
    if hits.load(Ordering::Relaxed) != expected_hits {
        return Err(format!(
            "warm hit mismatch: actual={} expected={expected_hits}",
            hits.load(Ordering::Relaxed)
        ));
    }
    let t_peak_total = transient_peak.load(Ordering::SeqCst) as u64;
    let t_peak_per_job = t_peak_total.div_ceil(jobs as u64);
    let r_other = after_warm
        .rss_file_bytes
        .saturating_add(after_warm.rss_shmem_bytes);

    Ok(json!({
        "schema_version": 1,
        "build_revision": BUILD_REVISION,
        "fixture_sha256": fixture_sha256,
        "fixture": {
            "bars_per_symbol": fixture.bars_per_symbol,
            "allocation_split": fixture.allocation_split,
            "cold_iterations": 1,
            "warm_iterations": fixture.warm_iterations
        },
        "case": {"symbols": symbols, "jobs": jobs},
        "environment": {
            "measured_at_unix_ms": measured_at_unix_ms,
            "load_average_1m": load_average,
            "validate_all_running": concurrent_validate_all
        },
        "components_bytes": {
            "r_idle": idle.vm_rss_bytes,
            "t_peak_per_job": t_peak_per_job,
            "j": jobs,
            "a_margin": allocation_margin_bytes(),
            "r_other": r_other
        },
        "observed_bytes": {
            "rss_after_cold": after_cold.vm_rss_bytes,
            "rss_after_warm": after_warm.vm_rss_bytes,
            "vm_hwm_after_warm": after_warm.vm_hwm_bytes,
            "rss_anon_after_warm": after_warm.rss_anon_bytes,
            "transient_peak_total": t_peak_total,
            "cache_charged": metrics.charged_bytes,
            "cache_resident": metrics.resident_bytes,
            "cache_pinned_evicted": metrics.pinned_evicted_bytes
        },
        "timing_ns": {
            "cold": cold_elapsed_ns,
            "warm_p50": percentile(&warm_elapsed_ns, 50, 100),
            "warm_p95": percentile(&warm_elapsed_ns, 95, 100)
        },
        "cache": {
            "resident_entries": metrics.resident_entries,
            "legacy_index_entries": legacy.index_entries(),
            "historical_index_entries": historical.index_entries(),
            "evictions": metrics.evictions,
            "rejections": metrics.rejections,
            "warm_hits": hits.load(Ordering::Relaxed)
        },
        "checksum": checksum.load(Ordering::Relaxed),
        "r_limit": null
    }))
}

fn run_churn() -> Result<serde_json::Value, String> {
    let fixture: Fixture = serde_json::from_slice(FIXTURE_BYTES).map_err(|e| e.to_string())?;
    let load_average = load_average_1m()?;
    let concurrent_validate_all = validate_all_running();
    let fixture_root = FixtureRoot::create("churn")?;
    let data_root = fixture_root.data_root();
    let rounds = 3;
    let keys_per_cache_per_round = 8;
    let historical_keys = (0..rounds)
        .flat_map(|round| {
            (0..keys_per_cache_per_round).map(move |index| {
                let ordinal = round * keys_per_cache_per_round + index;
                (ordinal, historical_key(&format!("H{round:02}{index:03}")))
            })
        })
        .collect::<Vec<_>>();
    prepare_historical_files(&data_root, &fixture, &historical_keys)?;

    let high_bytes = 4 * 1024 * 1024;
    let low_bytes = 2 * 1024 * 1024;
    let budget = SharedCandleBudget::with_limits(high_bytes, low_bytes, 2 * 1024 * 1024);
    let legacy = candle::CandleStore::with_budget(budget.clone());
    let historical = HistoricalCandleCache::with_budget(budget.clone());
    let snapshot = HistoricalReadSnapshot::new(HistoricalAuthorityProof::capture(&data_root)?);
    let sink = NoopSink;

    for round in 0..rounds {
        for index in 0..keys_per_cache_per_round {
            let ordinal = round * keys_per_cache_per_round + index;
            legacy
                .put(
                    &format!("legacy::{round:02}::{index:03}"),
                    fixed_candles(&fixture, ordinal),
                )
                .map_err(|error| error.to_string())?;
            let key = historical_key(&format!("H{round:02}{index:03}"));
            let loader_key = key.clone();
            historical
                .load_required(&data_root, key, "J:1m", None, None, &snapshot, || {
                    read_required(&data_root, loader_key, None, None, &sink)
                        .map_err(|error| error.to_string())
                })
                .map_err(|error| error.to_string())?;
        }
    }

    let metrics = budget.metrics();
    let legacy_indexes = legacy.index_entries();
    let historical_indexes = historical.index_entries();
    let total_loaded = rounds * keys_per_cache_per_round * 2;
    if metrics.evictions == 0 {
        return Err("churn working set did not force eviction".into());
    }
    if metrics.charged_bytes > high_bytes {
        return Err(format!(
            "churn charge exceeded budget: charged={} high={high_bytes}",
            metrics.charged_bytes
        ));
    }
    if legacy_indexes + historical_indexes != metrics.resident_entries {
        return Err(format!(
            "stale indexes remain: legacy={legacy_indexes} historical={historical_indexes} resident={}",
            metrics.resident_entries
        ));
    }
    if legacy_indexes >= rounds * keys_per_cache_per_round
        || historical_indexes >= rounds * keys_per_cache_per_round
    {
        return Err("one cache retained every churned index".into());
    }

    Ok(json!({
        "schema_version": 1,
        "build_revision": BUILD_REVISION,
        "fixture_sha256": format!("{:x}", Sha256::digest(FIXTURE_BYTES)),
        "selected": 1,
        "environment": {
            "load_average_1m": load_average,
            "validate_all_running": concurrent_validate_all
        },
        "working_set": {
            "rounds": rounds,
            "keys_per_cache_per_round": keys_per_cache_per_round,
            "total_loaded": total_loaded,
            "high_bytes": high_bytes,
            "low_bytes": low_bytes,
            "historical_path": "HistoricalCandleCache::load_required -> read_required CSV/proof"
        },
        "result": {
            "charged_bytes": metrics.charged_bytes,
            "resident_bytes": metrics.resident_bytes,
            "resident_entries": metrics.resident_entries,
            "legacy_index_entries": legacy_indexes,
            "historical_index_entries": historical_indexes,
            "evictions": metrics.evictions,
            "rejections": metrics.rejections
        }
    }))
}

fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let result = match args.as_slice() {
        [_, mode] if mode == "--churn" => run_churn(),
        [_, mode, symbols, jobs] if mode == "--case" => symbols
            .parse::<usize>()
            .map_err(|error| error.to_string())
            .and_then(|symbols| {
                jobs.parse::<usize>()
                    .map_err(|error| error.to_string())
                    .and_then(|jobs| run_case(symbols, jobs))
            }),
        _ => {
            eprintln!("usage: n13-f4-harness --case <50|100|200> <1|2> | --churn");
            std::process::exit(2);
        }
    };
    match result {
        Ok(result) => println!("{}", serde_json::to_string_pretty(&result).unwrap()),
        Err(error) => {
            eprintln!("n13-f4-harness: {error}");
            std::process::exit(1);
        }
    }
}
