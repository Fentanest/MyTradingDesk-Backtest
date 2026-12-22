//! N1 boundary evidence and N2-owned candle window declarations.
//! Validate emissions at load time; expected_slots/period derivation belongs to
//! N2. Execution-window unions and normal-hours fallback on a hash mismatch
//! were rejected: both can manufacture market activity without evidence.
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    ctime: i64,
    #[cfg(unix)]
    ctime_nsec: i64,
    #[cfg(unix)]
    mtime: i64,
    #[cfg(unix)]
    mtime_nsec: i64,
    #[cfg(unix)]
    mode: u32,
}

impl FileStamp {
    fn read(path: &Path) -> Result<Self> {
        let metadata = fs::metadata(path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Ok(Self {
                len: metadata.len(),
                modified: metadata.modified()?,
                dev: metadata.dev(),
                ino: metadata.ino(),
                ctime: metadata.ctime(),
                ctime_nsec: metadata.ctime_nsec(),
                mtime: metadata.mtime(),
                mtime_nsec: metadata.mtime_nsec(),
                mode: metadata.mode(),
            })
        }
        #[cfg(not(unix))]
        {
            Ok(Self {
                len: metadata.len(),
                modified: metadata.modified()?,
            })
        }
    }
}

struct CachedContract {
    stamps: Vec<(PathBuf, FileStamp)>,
    contract: Arc<Contract>,
}

static CONTRACT_CACHE: LazyLock<Mutex<HashMap<PathBuf, CachedContract>>> =
    LazyLock::new(Default::default);

#[cfg(test)]
std::thread_local! {
    static CONTRACT_PARSE_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
pub(crate) fn reset_contract_parse_count() {
    CONTRACT_PARSE_COUNT.with(|count| count.set(0));
}
#[cfg(test)]
pub(crate) fn contract_parse_count() -> usize {
    CONTRACT_PARSE_COUNT.with(std::cell::Cell::get)
}

pub const MARKET_LEDGER_READ_VERSIONS: &[u32] = &[1, 2, 3];
pub const MARKET_LEDGER_WRITE_VERSION: u32 = 3;
pub const PROVIDER_CACHE_READ_VERSIONS: &[u32] = &[1, 2];
// Gateway owns this artifact's writer; kept explicit for readiness parity.
pub const PROVIDER_CACHE_WRITE_VERSION: u32 = 2;
pub const MAX_MARKET_BYTES: u64 = 53_149_560;
pub const MAX_MARKET_ENTRIES: usize = 61_660;

pub fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct BoundaryWindow {
    pub window_code: String,
    pub start: String,
    pub end: String,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct BoundaryOverrides {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suppressed_windows: Vec<String>,
    pub timezone: String,
    // Complete replacement of this date's active windows. Omitted codes are
    // disabled (e.g. NXT premarket on opening day), never normal-window fallback.
    pub windows: Vec<BoundaryWindow>,
    pub candle_slot_contract_sha256: String,
    pub boundary_proof_id: String,
}
#[derive(Clone, Debug)]
pub struct Window {
    pub code: String,
    pub start: i64,
    pub end: i64,
    pub emission: String,
}
#[derive(Clone, Debug)]
pub struct Contract {
    pub sha256: String,
    /// Boundary proofs keep their prior semantic revision while N2 adds
    /// projection-only metadata to the source contracts. Writers stay on this
    /// value so the previous reader remains a valid rollback target.
    pub boundary_proof_write_sha256: String,
    pub boundary_proof_read_sha256: BTreeSet<String>,
    pub axes: BTreeMap<String, Vec<Window>>,
    domestic_effective_from: String,
    legacy_krx_windows: Vec<Window>,
}

pub fn contract_dir() -> PathBuf {
    std::env::var_os("CANDLE_SLOT_CONTRACT_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if Path::new("/app/contracts").exists() {
                PathBuf::from("/app/contracts")
            } else {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../contracts")
            }
        })
}
impl Contract {
    pub fn load() -> Result<Self> {
        Self::from_dir(&contract_dir())
    }
    pub fn load_shared() -> Result<Arc<Self>> {
        Self::from_dir_shared(&contract_dir())
    }
    pub fn from_dir(dir: &Path) -> Result<Self> {
        Ok((*Self::from_dir_shared(dir)?).clone())
    }
    pub fn from_dir_shared(dir: &Path) -> Result<Arc<Self>> {
        let canonical_dir = fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        {
            let mut cache = CONTRACT_CACHE.lock().unwrap();
            if let Some(entry) = cache.get(&canonical_dir) {
                let unchanged = entry.stamps.iter().all(|(path, previous)| {
                    FileStamp::read(path).is_ok_and(|current| current == *previous)
                });
                if unchanged {
                    return Ok(entry.contract.clone());
                }
                cache.remove(&canonical_dir);
            }
        }
        let (contract, pre_stamps) = match Self::load_from_disk(dir) {
            Ok(loaded) => loaded,
            Err(error) => {
                CONTRACT_CACHE.lock().unwrap().remove(&canonical_dir);
                return Err(error);
            }
        };
        let contract = Arc::new(contract);
        if let Some(pre_stamps) = pre_stamps {
            let post_stamps = pre_stamps
                .iter()
                .map(|(path, _)| {
                    FileStamp::read(path)
                        .ok()
                        .map(|stamp| (path.clone(), stamp))
                })
                .collect::<Option<Vec<_>>>();
            if post_stamps.as_ref() == Some(&pre_stamps) {
                CONTRACT_CACHE.lock().unwrap().insert(
                    canonical_dir,
                    CachedContract {
                        stamps: post_stamps.unwrap_or_default(),
                        contract: contract.clone(),
                    },
                );
            }
        }
        Ok(contract)
    }
    fn load_from_disk(dir: &Path) -> Result<(Self, Option<Vec<(PathBuf, FileStamp)>>)> {
        fn record_pre(stamps: &mut Option<Vec<(PathBuf, FileStamp)>>, path: &Path) {
            if let Some(list) = stamps.as_mut() {
                match FileStamp::read(path) {
                    Ok(stamp) => list.push((path.to_path_buf(), stamp)),
                    Err(_) => *stamps = None,
                }
            }
        }
        let contract_path = dir.join("candle-slot-contract.json");
        let mut pre_stamps = Some(Vec::new());
        record_pre(&mut pre_stamps, &contract_path);
        let raw = crate::data_integrity_ledger::replay_cache::read(&contract_path)?;
        #[cfg(test)]
        CONTRACT_PARSE_COUNT.with(|count| count.set(count.get() + 1));
        let value: Value = serde_json::from_slice(&raw)?;
        if value["version"] != 1 {
            bail!("unsupported candle slot contract");
        }
        let mut sources = BTreeMap::new();
        for (key, source) in value["sources"].as_object().context("missing sources")? {
            let name = source["file"].as_str().context("source file")?;
            if Path::new(name).components().count() != 1 {
                bail!("invalid source path");
            }
            let source_path = dir.join(name);
            record_pre(&mut pre_stamps, &source_path);
            let bytes = crate::data_integrity_ledger::replay_cache::read(&source_path)?;
            if hash(&bytes) != source["sha256"].as_str().unwrap_or("") {
                bail!("contract_mismatch");
            }
            sources.insert(key.clone(), serde_json::from_slice::<Value>(&bytes)?);
        }
        let mut axes = BTreeMap::new();
        for (axis, declarations) in value["candle_slot_windows"]
            .as_object()
            .context("missing windows")?
        {
            let source = sources
                .get(if axis == "us" { "us" } else { "kr" })
                .context("source")?;
            let declarations = declarations.as_array().context("window array")?;
            let mut windows = Vec::new();
            let mut codes = BTreeSet::new();
            let mut merges = BTreeSet::new();
            for d in declarations {
                let code = d["code"].as_str().context("window code")?.to_owned();
                if !codes.insert(code.clone()) {
                    bail!("duplicate window code");
                }
                let boundary = |key: &str| -> Result<i64> {
                    let name = d[key].as_str().context("boundary ref")?;
                    if axis == "us" {
                        let parts: Vec<_> = name.split(':').collect();
                        if parts.len() != 3
                            || parts[0] != "window"
                            || !matches!(parts[2], "start" | "end")
                        {
                            bail!("US boundary ref");
                        }
                        let i: usize = parts[1].parse()?;
                        let n = source["windows"][i][format!("{}_min", parts[2])]
                            .as_i64()
                            .context("US boundary")?;
                        Ok(n * 60 + d["day_offset"].as_i64().unwrap_or(0) * 86400)
                    } else {
                        source["boundaries"][name].as_i64().context("KR boundary")
                    }
                };
                let start = boundary("start_boundary")?;
                let end = boundary("end_boundary")?;
                if start >= end {
                    bail!("invalid declaration interval");
                }
                let emission = d["emission"].as_str().context("emission")?.to_owned();
                if !matches!(
                    emission.as_str(),
                    "Continuous" | "SinglePrintAtBoundary" | "None"
                ) {
                    bail!("unknown emission");
                }
                let mut slot_start = start;
                let mut slot_end = end;
                if emission == "SinglePrintAtBoundary" {
                    let point = boundary("boundary")?;
                    let source_ref = d["source_window_ref"].as_str().context("auction source")?;
                    let official = source["official_windows"][axis]
                        .as_array()
                        .context("no auctions for axis")?
                        .iter()
                        .find(|w| w["code"] == source_ref)
                        .context("unknown auction source")?;
                    if official["activity"] != "order_entry_and_single_price_auction"
                        || official["end_boundary"] != d["boundary"]
                    {
                        bail!("invalid auction source");
                    }
                    if let Some(target) = d["merge_target"].as_str() {
                        let target = declarations
                            .iter()
                            .find(|w| w["code"] == target)
                            .context("unknown merge target")?;
                        if target["emission"] != "Continuous"
                            || target["start_boundary"] != d["boundary"]
                        {
                            bail!("invalid merge target");
                        }
                        merges.insert(code.clone());
                    } else if d["auction_print_bucket"]
                        .as_str()
                        .map(clock_seconds)
                        .transpose()?
                        != Some(point)
                    {
                        bail!("auction bucket does not bind boundary");
                    }
                    slot_start = point;
                    slot_end = point + 1;
                }
                windows.push(Window {
                    code,
                    start: slot_start,
                    end: slot_end,
                    emission,
                });
            }
            // Only collision validation, not an expected-slot API. All supported
            // N2 minute intervals must load without duplicate generated labels.
            for step in [60, 180, 300, 900, 1800] {
                let mut labels = BTreeSet::new();
                for w in &windows {
                    if w.emission == "None" || merges.contains(&w.code) {
                        continue;
                    }
                    for label in w.start.div_euclid(step)..=(w.end - 1).div_euclid(step) {
                        if !labels.insert(label) {
                            bail!("duplicate generated slot: {axis}/{step}/{label}");
                        }
                    }
                }
            }
            axes.insert(axis.clone(), windows);
        }
        if axes.keys().map(String::as_str).collect::<BTreeSet<_>>()
            != BTreeSet::from(["krx", "nxt", "us"])
        {
            bail!("missing contract axis");
        }
        let domestic = sources.get("kr").context("missing domestic source")?;
        let selector = domestic["effective_selector"]
            .as_object()
            .context("missing domestic effective selector")?;
        let rules = selector["rules"]
            .as_array()
            .context("missing domestic effective rules")?;
        if rules.len() != 1 {
            bail!("unsupported domestic effective rules");
        }
        let domestic_effective_from = rules[0]["effective_from"]
            .as_str()
            .context("missing domestic effective date")?
            .replace('-', "");
        if domestic_effective_from.len() != 8
            || !domestic_effective_from
                .bytes()
                .all(|byte| byte.is_ascii_digit())
        {
            bail!("invalid domestic effective date");
        }
        let legacy_code = selector["legacy_overrides"]["krx_window"]["code"]
            .as_str()
            .context("missing legacy KRX window code")?;
        let mut legacy_krx_windows = axes["krx"].clone();
        let Some(current_aftermarket) = legacy_krx_windows
            .iter_mut()
            .find(|window| window.code == "krx_aftermarket")
        else {
            bail!("missing current KRX aftermarket window");
        };
        current_aftermarket.code = legacy_code.to_string();
        let sha256 = hash(&raw);
        let compatibility = value["boundary_proof_compatibility"]
            .as_object()
            .context("missing boundary proof compatibility")?;
        let boundary_proof_write_sha256 = compatibility["write_sha256"]
            .as_str()
            .context("boundary proof write hash")?
            .to_string();
        let mut boundary_proof_read_sha256 = compatibility["read_sha256"]
            .as_array()
            .context("boundary proof read hashes")?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_string)
                    .context("boundary proof read hash")
            })
            .collect::<Result<BTreeSet<_>>>()?;
        boundary_proof_read_sha256.insert(sha256.clone());
        if !boundary_proof_read_sha256.contains(&boundary_proof_write_sha256)
            || boundary_proof_read_sha256
                .iter()
                .any(|hash| hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
        {
            bail!("invalid boundary proof compatibility");
        }
        Ok((
            Self {
                sha256,
                boundary_proof_write_sha256,
                boundary_proof_read_sha256,
                axes,
                domestic_effective_from,
                legacy_krx_windows,
            },
            pre_stamps,
        ))
    }
    /// CALIMP's optional windows use the date's effective domestic schedule.
    pub fn date_windows(&self, axis: &str, date: &str) -> Result<Vec<Window>> {
        if axis != "krx" || date >= self.domestic_effective_from.as_str() {
            return Ok(self.axes[axis].clone());
        }
        let raw = crate::data_integrity_ledger::replay_cache::read(contract_dir().join("domestic-session-contract.json"))?;
        let doc: serde_json::Value = serde_json::from_slice(&raw)?;
        let legacy = &doc["effective_selector"]["legacy_overrides"];
        let end = legacy["boundaries"][legacy["krx_window"]["end_boundary"].as_str().context("legacy end")?].as_i64().context("legacy clock")?;
        let mut windows = self.legacy_krx_windows.clone();
        for w in &mut windows { if w.code == "post_offhours_single" { w.end = end; } }
        Ok(windows)
    }

    pub fn validate(
        &self,
        market: &str,
        venue: &str,
        date: &str,
        b: &BoundaryOverrides,
        sources: &[(String, String)],
    ) -> Result<()> {
        if !self
            .boundary_proof_read_sha256
            .contains(&b.candle_slot_contract_sha256)
        {
            bail!("contract_mismatch");
        }
        let axis = match (market, venue) {
            ("kr", "krx") => "krx",
            ("kr", "nxt") => "nxt",
            ("us", "regular") => "us",
            _ => bail!("unsupported boundary axis"),
        };
        let zone = if market == "kr" {
            "Asia/Seoul"
        } else {
            "America/New_York"
        };
        if b.timezone != zone || b.windows.is_empty() {
            bail!("invalid boundary timezone/windows");
        }
        let compact_date = date.replace('-', "");
        let allowed =
            if axis == "krx" && compact_date.as_str() < self.domestic_effective_from.as_str() {
                &self.legacy_krx_windows
            } else {
                &self.axes[axis]
            };
        if b.windows.len() > allowed.len() {
            bail!("too many boundary windows");
        }
        let mut suppressed = BTreeSet::new();
        for code in &b.suppressed_windows {
            if !suppressed.insert(code)
                || !allowed
                    .iter()
                    .any(|w| w.code == *code && w.emission == "None")
                || b.windows.iter().any(|w| w.window_code == *code)
            {
                bail!("invalid suppressed order window");
            }
        }
        let mut codes = BTreeSet::new();
        let mut previous = None;
        for w in &b.windows {
            if !allowed
                .iter()
                .any(|a| a.code == w.window_code && a.emission != "None")
                || !codes.insert(&w.window_code)
            {
                bail!("invalid boundary window code");
            }
            let start = clock_seconds(&w.start)?;
            let end = clock_seconds(&w.end)?;
            if start >= end || previous.is_some_and(|p| start < p) {
                bail!("overlapping or unsorted boundary windows");
            }
            previous = Some(end);
        }
        if sources.is_empty() || sources.iter().any(|(r, h)| r.is_empty() || h.len() != 64) {
            bail!("missing boundary sources");
        }
        if boundary_proof_id(market, venue, date, b, sources) != b.boundary_proof_id {
            bail!("boundary_proof_mismatch");
        }
        Ok(())
    }
}

pub fn clock_seconds(s: &str) -> Result<i64> {
    let p: Vec<_> = s.split(':').collect();
    if p.len() != 3
        || p.iter()
            .any(|p| p.len() != 2 || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        bail!("HH:MM:SS required");
    }
    let h: i64 = p[0].parse()?;
    let m: i64 = p[1].parse()?;
    let sec: i64 = p[2].parse()?;
    if h > 24 || m > 59 || sec > 59 || (h == 24 && (m != 0 || sec != 0)) {
        bail!("invalid clock");
    }
    Ok(h * 3600 + m * 60 + sec)
}

pub fn boundary_proof_id(
    market: &str,
    venue: &str,
    date: &str,
    b: &BoundaryOverrides,
    sources: &[(String, String)],
) -> String {
    let mut windows = b.windows.clone();
    windows.sort_by(|a, b| {
        (&a.window_code, &a.start, &a.end).cmp(&(&b.window_code, &b.start, &b.end))
    });
    let mut pairs = sources.to_vec();
    pairs.sort();
    let windows = windows
        .iter()
        .map(|w| format!("{}:{}-{};", w.window_code, w.start, w.end))
        .collect::<String>();
    let pairs = pairs
        .iter()
        .map(|(r, h)| format!("{r}={h};"))
        .collect::<String>();
    let mut suppressed = b.suppressed_windows.clone();
    suppressed.sort();
    let windows = if suppressed.is_empty() {
        windows
    } else {
        format!("{windows}|suppressed:{}", suppressed.join(","))
    };
    hash(
        [
            "boundary-proof",
            if suppressed.is_empty() { "1" } else { "2" },
            market,
            venue,
            date,
            &b.timezone,
            &b.candle_slot_contract_sha256,
            &windows,
            &pairs,
        ]
        .join("\0")
        .as_bytes(),
    )
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ReaderRevisions {
    pub rust: String,
    pub go: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct NxtCutover {
    pub watermark: String,
    pub verified_at: String,
    pub walk_ids: Vec<String>,
    pub schema_version: u32,
    pub candle_slot_contract_sha256: String,
    pub reader_revisions: ReaderRevisions,
}
pub fn revision() -> String {
    std::env::var("IMAGE_REVISION").unwrap_or_default()
}
pub fn load_cutover(root: &Path) -> Result<NxtCutover> {
    let raw = fs::read(root.join("shared/market-calendar/nxt-cutover.json"))?;
    let c: NxtCutover = serde_json::from_slice(&raw)?;
    let rev = revision();
    if rev.is_empty()
        || rev == "unversioned"
        || c.schema_version != 3
        || c.candle_slot_contract_sha256.len() != 64
        || Contract::load()
            .map(|contract| contract.sha256 != c.candle_slot_contract_sha256)
            .unwrap_or(true)
        || c.reader_revisions.rust != rev
        || c.reader_revisions.go != rev
        || c.walk_ids.is_empty()
        || c.verified_at.is_empty()
        || c.watermark.as_str() < "20250304"
        || chrono::NaiveDate::parse_from_str(&c.watermark, "%Y%m%d").is_err()
    {
        bail!("nxt_calendar_unready");
    }
    Ok(c)
}
pub fn readiness() -> Value {
    let root = std::env::var("DATA_ROOT").unwrap_or_else(|_| "/app/data".into());
    readiness_for(&root)
}

pub(crate) fn readiness_for(root: &str) -> Value {
    match Contract::load() {
        Ok(c) => {
            let nxt = match load_cutover(Path::new(root)) {
                Ok(cutover) => serde_json::json!({"status":"ready","watermark":cutover.watermark}),
                Err(_) => {
                    serde_json::json!({"status":"unavailable","reason":"nxt_calendar_unready"})
                }
            };
            let mut out = serde_json::json!({"status":"healthy","reader_revision":revision(),"market_ledger_read_versions":MARKET_LEDGER_READ_VERSIONS,"market_ledger_write_version":MARKET_LEDGER_WRITE_VERSION,"provider_cache_read_versions":PROVIDER_CACHE_READ_VERSIONS,"provider_cache_write_version":PROVIDER_CACHE_WRITE_VERSION,"candle_slot_contract_sha256":c.sha256,"boundary_proof_write_sha256":c.boundary_proof_write_sha256,"boundary_proof_read_sha256":c.boundary_proof_read_sha256,"nxt_calendar":nxt,"official_schema_sha256":fs::read(contract_dir().join("official-calendar-v1.schema.json")).map(|b|hash(&b)).unwrap_or_default(),"schedule_contract_sha256":fs::read(contract_dir().join("domestic-session-contract.json")).map(|b|hash(&b)).unwrap_or_default()});
            match crate::data_integrity_ledger::replay_cache::readiness_cached(root) {
                crate::data_integrity_ledger::replay_cache::ReadinessCache::Ready(official) => {
                    out["calendar_generation"] = serde_json::json!("ready");
                    out["official_calendar"] = official;
                }
                crate::data_integrity_ledger::replay_cache::ReadinessCache::Building => {
                    out["calendar_generation"] = serde_json::json!("building");
                    out["official_calendar"] = serde_json::json!({"status":"not_ready","reason":"calendar_generation_building"});
                }
                crate::data_integrity_ledger::replay_cache::ReadinessCache::Failed(reason) => {
                    out["calendar_generation"] = serde_json::json!("failed");
                    out["generation_error"] = serde_json::json!(reason);
                    out["official_calendar"] = serde_json::json!({"status":"input_unavailable","reason":reason});
                }
            }
            out

        }
        Err(e) => serde_json::json!({"status":"unavailable","reason":e.to_string()}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data_integrity_ledger::MarketCalendarEntry;
    fn fixtures() -> Vec<MarketCalendarEntry> {
        serde_json::from_str(include_str!(
            "../../contracts/fixtures/nxt-calendar/boundary-fixtures.json"
        ))
        .unwrap()
    }
    #[test]
    fn real_boundaries_and_canonical_pair_order() {
        let c = Contract::load().unwrap();
        for e in fixtures() {
            let b = e.boundary_overrides.as_ref().unwrap();
            let mut pairs = e
                .proof
                .source_refs
                .iter()
                .cloned()
                .zip(e.proof.source_row_hashes.iter().cloned())
                .collect::<Vec<_>>();
            c.validate(&e.market, &e.venue, &e.date, b, &pairs).unwrap();
            pairs.reverse();
            assert_eq!(
                boundary_proof_id(&e.market, &e.venue, &e.date, b, &pairs),
                b.boundary_proof_id
            );
            let mut changed = b.clone();
            changed.windows[0].start = "10:01:00".into();
            assert_ne!(
                boundary_proof_id(&e.market, &e.venue, &e.date, &changed, &pairs),
                b.boundary_proof_id
            );
        }
    }
    #[test]
    fn rejects_overlaps_mismatched_contract_and_unallowed_codes() {
        let c = Contract::load().unwrap();
        let e = fixtures().remove(0);
        let b = e.boundary_overrides.unwrap();
        let pairs = e
            .proof
            .source_refs
            .into_iter()
            .zip(e.proof.source_row_hashes)
            .collect::<Vec<_>>();
        let mut changed = b.clone();
        changed.candle_slot_contract_sha256 = "wrong".into();
        assert_eq!(
            c.validate("kr", "nxt", &e.date, &changed, &pairs)
                .unwrap_err()
                .to_string(),
            "contract_mismatch"
        );
        for index in 0..3 {
            let mut changed = b.clone();
            match index {
                0 => changed.windows[1].start = "14:00:00".into(),
                1 => changed.windows.reverse(),
                _ => changed.windows[0].window_code = "invented".into(),
            }
            changed.boundary_proof_id = boundary_proof_id("kr", "nxt", &e.date, &changed, &pairs);
            assert!(c.validate("kr", "nxt", &e.date, &changed, &pairs).is_err());
        }
    }
    #[test]
    fn legacy_krx_suppression_vocabulary_switches_at_effective_date() {
        let c = Contract::load().unwrap();
        let sources = vec![("fixture".to_string(), "0".repeat(64))];
        let validate = |date: &str, suppressed: &str| {
            let mut b = BoundaryOverrides {
                suppressed_windows: vec![suppressed.to_string()],
                timezone: "Asia/Seoul".to_string(),
                windows: vec![BoundaryWindow {
                    window_code: "regular".to_string(),
                    start: "09:00:00".to_string(),
                    end: "15:20:00".to_string(),
                }],
                candle_slot_contract_sha256: c.boundary_proof_write_sha256.clone(),
                boundary_proof_id: String::new(),
            };
            b.boundary_proof_id = boundary_proof_id("kr", "krx", date, &b, &sources);
            c.validate("kr", "krx", date, &b, &sources)
        };
        assert!(validate("20260911", "post_offhours_single").is_ok());
        assert!(validate("20260911", "krx_aftermarket").is_err());
        assert!(validate("20260914", "post_offhours_single").is_err());
        assert!(validate("20260914", "krx_aftermarket").is_ok());
    }
    #[test]
    fn contract_rejects_slot_duplicates_and_three_bad_merges() {
        let temp_dir = crate::test_temp::TestTempDir::new("n1-slot-contract");
        let temp = temp_dir.to_path_buf();
        fs::create_dir_all(&temp).unwrap();
        for file in ["domestic-session-contract.json", "us-session-contract.json"] {
            fs::copy(contract_dir().join(file), temp.join(file)).unwrap();
        }
        let original: Value = serde_json::from_slice(
            &fs::read(contract_dir().join("candle-slot-contract.json")).unwrap(),
        )
        .unwrap();
        for case in 0..4 {
            let mut v = original.clone();
            match case {
                0 => {
                    let mut w = v["candle_slot_windows"]["krx"][2].clone();
                    w["code"] = Value::from("duplicate");
                    v["candle_slot_windows"]["krx"]
                        .as_array_mut()
                        .unwrap()
                        .push(w);
                }
                1 => {
                    v["candle_slot_windows"]["krx"][0]["source_window_ref"] = Value::from("missing")
                }
                2 => {
                    v["candle_slot_windows"]["krx"][0]["source_window_ref"] = Value::from("regular")
                }
                _ => {
                    v["candle_slot_windows"]["krx"][0]["merge_target"] =
                        Value::from("closing_auction")
                }
            }
            fs::write(
                temp.join("candle-slot-contract.json"),
                serde_json::to_vec(&v).unwrap(),
            )
            .unwrap();
            assert!(Contract::from_dir(&temp).is_err(), "case {case}");
        }
        fs::remove_dir_all(temp).unwrap();
    }
    #[test]
    fn absent_cutover_is_unavailable() {
        assert!(load_cutover(Path::new("/tmp/n1-no-such-root")).is_err());
    }
    #[test]
    fn readiness_uses_the_cached_generation_instead_of_replaying_each_probe() {
        let temp = crate::test_temp::TestTempDir::new("b52-readiness");
        let root = temp.to_path_buf();
        fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        let mut entries = Vec::new();
        let start = chrono::NaiveDate::from_ymd_opt(1985, 1, 1).unwrap();
        for offset in 0..40000 {
            let day = (start + chrono::Duration::days(offset))
                .format("%Y%m%d")
                .to_string();
            entries.push(serde_json::from_value(serde_json::json!({
                "market":"us","venue":"regular","date":day,"state":"confirmed_open",
                "source":"b52","proof":{"proof_id":format!("legacy-{day}"),"kind":"legacy",
                    "provider_record_refs":[],"raw_response_refs":[],"request_hashes":[],
                    "response_hashes":[],"end_proofs":[],"source_refs":[],"source_row_hashes":[]}}))
                .unwrap());
        }
        let ledger = crate::data_integrity_ledger::MarketCalendarLedger {
            schema_version: 3,
            writer_revision: "b52".into(),
            generated_at: "b52".into(),
            entries,
        };
        fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&ledger).unwrap(),
        )
        .unwrap();
        let root = temp.as_str();
        // Build the validated generation once, as startup does, then assert
        // probes only read it back.
        crate::data_integrity_ledger::replay_cache::readiness(root).unwrap();
        let before = crate::official_calendar::readiness_computations(Path::new(root));
        let first = serde_json::to_vec(&readiness_for(root)).unwrap();
        let second = serde_json::to_vec(&readiness_for(root)).unwrap();
        assert_eq!(
            before,
            crate::official_calendar::readiness_computations(Path::new(root)),
            "readiness recomputed the calendar on every probe"
        );
        assert_eq!(first, second);
        assert!(first.len() < 32 * 1024, "readiness body {} bytes", first.len());
    }
    #[test]
    fn readiness_reports_building_without_waiting_for_the_generation() {
        let temp = crate::test_temp::TestTempDir::new("b52-building");
        let root = temp.to_path_buf();
        fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        let ledger = serde_json::json!({"schema_version": 3, "writer_revision": "b52",
            "generated_at": "b52", "entries": [{
                "market":"us","venue":"regular","date":"20260102","state":"confirmed_open",
                "source":"b52","proof":{"proof_id":"legacy","kind":"legacy",
                    "provider_record_refs":[],"raw_response_refs":[],"request_hashes":[],
                    "response_hashes":[],"end_proofs":[],"source_refs":[],"source_row_hashes":[]}}]});
        fs::write(
            root.join("shared/market-calendar/market-ledger.json"),
            serde_json::to_vec(&ledger).unwrap(),
        )
        .unwrap();
        let root = temp.as_str();
        let (started_rx, held) = crate::data_integrity_ledger::replay_cache::hold_next_replay(root);
        let worker_root = root.to_owned();
        let worker = std::thread::spawn(move || {
            let _ = crate::data_integrity_ledger::replay_cache::readiness(&worker_root);
        });
        started_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("cold replay started");
        let start = std::time::Instant::now();
        let out = readiness_for(root);
        assert!(
            start.elapsed() < std::time::Duration::from_secs(1),
            "readiness waited for the replay"
        );
        assert_eq!(out["status"], "healthy");
        assert_eq!(out["calendar_generation"], "building");
        assert_eq!(out["official_calendar"]["status"], "not_ready");
        held.release();
        worker.join().unwrap();
    }

    #[test]
    fn readiness_reports_corrupt_ledger_failure_and_recovers() {
        let temp = crate::test_temp::TestTempDir::new("b52-corrupt");
        let root = temp.to_path_buf();
        fs::create_dir_all(root.join("shared/market-calendar")).unwrap();
        let ledger_path = root.join("shared/market-calendar/market-ledger.json");
        fs::write(&ledger_path, b"{").unwrap();
        let root_str = temp.as_str();
        let first = readiness_for(root_str);
        assert_eq!(first["status"], "healthy");
        // The corrupt ledger is replayed by the background rebuild. Wait for that
        // rebuild to finish instead of polling readiness with fixed sleeps.
        assert!(
            crate::data_integrity_ledger::replay_cache::wait_for_rebuild_idle(
                root_str,
                std::time::Duration::from_secs(30),
            ),
            "corrupt ledger rebuild did not finish"
        );
        let failed = readiness_for(root_str);
        assert_eq!(failed["calendar_generation"], "failed");
        assert_eq!(failed["official_calendar"]["status"], "input_unavailable");
        let reason = failed["official_calendar"]["reason"].as_str().unwrap_or("");
        assert!(!reason.is_empty(), "failure reason missing");
        let attempts = crate::data_integrity_ledger::replay_cache::replay_attempts(root_str);
        assert!(attempts > 0, "corrupt ledger was not replayed");
        for _ in 0..3 {
            let again = readiness_for(root_str);
            assert_eq!(again["calendar_generation"], "failed");
        }
        assert_eq!(
            attempts,
            crate::data_integrity_ledger::replay_cache::replay_attempts(root_str),
            "failed readiness retried replay"
        );
        let valid = serde_json::json!({"schema_version": 3, "writer_revision": "r3",
            "generated_at": "r3", "entries": [{
                "market":"us","venue":"regular","date":"20250103","state":"confirmed_open",
                "source":"legacy","proof":{"proof_id":"legacy","kind":"legacy",
                    "provider_record_refs":[],"raw_response_refs":[],"request_hashes":[],
                    "response_hashes":[],"end_proofs":[],"source_refs":[],"source_row_hashes":[]}}]});
        fs::write(&ledger_path, serde_json::to_vec(&valid).unwrap()).unwrap();
        let building = readiness_for(root_str);
        assert_eq!(building["calendar_generation"], "building");
        assert!(
            crate::data_integrity_ledger::replay_cache::wait_for_rebuild_idle(
                root_str,
                std::time::Duration::from_secs(30),
            ),
            "fixed ledger rebuild did not finish"
        );
        let ready = readiness_for(root_str);
        assert_eq!(ready["calendar_generation"], "ready");
    }

    #[test]
    fn readiness_keeps_pre_fix_http_status_shape_for_missing_ledger() {
        let temp = crate::test_temp::TestTempDir::new("b52-missing");
        let out = readiness_for(temp.as_str());
        assert_eq!(out["status"], "healthy");
        assert_eq!(out["official_calendar"]["status"], "input_unavailable");
        assert!(out["official_calendar"]["reason"].as_str().is_some_and(|r| !r.is_empty()));
    }

    fn contract_cache_fixture(label: &str) -> (crate::test_temp::TestTempDir, PathBuf) {
        let temp_dir = crate::test_temp::TestTempDir::new(label);
        let temp = temp_dir.to_path_buf();
        fs::create_dir_all(&temp).unwrap();
        for file in [
            "candle-slot-contract.json",
            "domestic-session-contract.json",
            "us-session-contract.json",
        ] {
            fs::copy(contract_dir().join(file), temp.join(file)).unwrap();
        }
        (temp_dir, temp)
    }

    #[test]
    fn shared_contract_cache_hits_across_repeated_loads() {
        let (_dir, temp) = contract_cache_fixture("n1-contract-cache-hit");
        reset_contract_parse_count();
        let first = Contract::from_dir_shared(&temp).unwrap();
        assert_eq!(contract_parse_count(), 1);
        let second = Contract::from_dir_shared(&temp).unwrap();
        let cloned = Contract::from_dir(&temp).unwrap();
        assert_eq!(
            contract_parse_count(),
            1,
            "repeated shared/dir loads must not reparse the cached contract"
        );
        assert_eq!(first.sha256, second.sha256);
        assert_eq!(first.sha256, cloned.sha256);
    }

    #[test]
    fn shared_contract_cache_invalidates_on_source_tamper_and_delete() {
        let (_dir, temp) = contract_cache_fixture("n1-contract-cache-source");
        reset_contract_parse_count();
        assert!(Contract::from_dir_shared(&temp).is_ok());
        assert_eq!(contract_parse_count(), 1);
        let kr = temp.join("domestic-session-contract.json");
        let mut bytes = fs::read(&kr).unwrap();
        bytes.push(b' ');
        fs::write(&kr, bytes).unwrap();
        assert_eq!(
            Contract::from_dir_shared(&temp).unwrap_err().to_string(),
            "contract_mismatch"
        );
        assert_eq!(contract_parse_count(), 2, "tampered source must bypass the cache");
        fs::copy(contract_dir().join("domestic-session-contract.json"), &kr).unwrap();
        assert!(Contract::from_dir_shared(&temp).is_ok());
        assert_eq!(contract_parse_count(), 3);
        assert!(Contract::from_dir_shared(&temp).is_ok());
        assert_eq!(contract_parse_count(), 3, "restored contract is cached again");
        let us = temp.join("us-session-contract.json");
        let mut bytes = fs::read(&us).unwrap();
        bytes.push(b' ');
        fs::write(&us, bytes).unwrap();
        assert_eq!(
            Contract::from_dir_shared(&temp).unwrap_err().to_string(),
            "contract_mismatch"
        );
        assert_eq!(contract_parse_count(), 4);
        fs::copy(contract_dir().join("us-session-contract.json"), &us).unwrap();
        assert!(Contract::from_dir_shared(&temp).is_ok());
        assert_eq!(contract_parse_count(), 5);
        fs::remove_file(&us).unwrap();
        assert!(Contract::from_dir_shared(&temp).is_err());
        assert_eq!(contract_parse_count(), 6);
        assert!(
            Contract::from_dir_shared(&temp).is_err(),
            "a failed reload must not leave a stale cache entry"
        );
        assert_eq!(contract_parse_count(), 7);
    }

    #[test]
    fn shared_contract_cache_invalidates_on_contract_tamper() {
        let (_dir, temp) = contract_cache_fixture("n1-contract-cache-contract");
        reset_contract_parse_count();
        assert!(Contract::from_dir_shared(&temp).is_ok());
        assert_eq!(contract_parse_count(), 1);
        let contract_path = temp.join("candle-slot-contract.json");
        let original = fs::read(&contract_path).unwrap();
        fs::write(&contract_path, b"{").unwrap();
        assert!(Contract::from_dir_shared(&temp).is_err());
        assert_eq!(contract_parse_count(), 2);
        assert!(Contract::from_dir_shared(&temp).is_err());
        assert_eq!(contract_parse_count(), 3);
        fs::write(&contract_path, original).unwrap();
        assert!(Contract::from_dir_shared(&temp).is_ok());
        assert_eq!(contract_parse_count(), 4);
        assert!(Contract::from_dir_shared(&temp).is_ok());
        assert_eq!(contract_parse_count(), 4);
    }
}
