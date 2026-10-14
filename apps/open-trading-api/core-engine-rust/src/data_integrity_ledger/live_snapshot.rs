//! U11 read-only N1 live snapshot. A changed or failed generation is never
//! relabelled current. One current and one borrowed replacement generation are
//! admitted; another refresh waits for readers rather than retaining a history.
//! Existing load_market_calendar remains the schema/holiday replay authority.
use super::*;
use std::sync::{LazyLock, Mutex, Weak};

pub struct LiveSnapshot {
    root: String,
    pub contract: Contract,
    ledger_generation: Arc<MarketCalendarLedger>,
    entries: BTreeMap<(String, String, String), MarketCalendarEntry>,
    rule_error: Option<String>,
    files: Vec<PathBuf>,
    signature: Vec<String>,
}
impl LiveSnapshot {
    pub fn generation(&self) -> String {
        crate::calendar_contract::hash(self.signature.join("\n").as_bytes())
    }
    pub fn entry(&self, market: &str, venue: &str, date: &str) -> Result<MarketCalendarEntry> {
        let entry = self
            .entries
            .get(&(market.into(), venue.into(), date.into()))
            .context("calendar_unverified")?;
        if crate::calendar_rules::needs_rule_schedule(entry) {
            if let Some(error) = &self.rule_error {
                return Err(anyhow!("{error}"));
            }
        }
        Ok(entry.clone())
    }
    pub fn is_current(&self) -> Result<bool> {
        Ok(signatures(&self.files)? == self.signature
            && Arc::ptr_eq(&self.ledger_generation, &replay_cache::load(&self.root)?))
    }
}
struct Cached {
    root: String,
    current: Arc<LiveSnapshot>,
    previous: Weak<LiveSnapshot>,
}
#[cfg(not(test))]
static CACHE: LazyLock<Mutex<Option<Cached>>> = LazyLock::new(|| Mutex::new(None));

fn signatures(paths: &[PathBuf]) -> Result<Vec<String>> {
    use std::os::unix::fs::MetadataExt;
    paths
        .iter()
        .map(|path| {
            let m = match fs::metadata(path) {
                Ok(m) => m,
                // Track the optional projection's creation/removal too. Required
                // ledger/contract/raw files are validated by their own readers.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(format!("{}:missing", path.display()));
                }
                Err(e) => return Err(e.into()),
            };
            Ok(format!(
                "{}:{}:{}:{}:{}:{}:{}:{}",
                path.display(),
                m.dev(),
                m.ino(),
                m.len(),
                m.mtime(),
                m.mtime_nsec(),
                m.ctime(),
                m.ctime_nsec()
            ))
        })
        .collect()
}

// A production process owns one data root. Parallel tests represent independent
// processes with separate temporary roots, while same-root threads still share
// the real singleflight/retention implementation below.
#[cfg(test)]
static TEST_CACHES: LazyLock<Mutex<HashMap<String, Arc<Mutex<Option<Cached>>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn load(data_root: &str) -> Result<Arc<LiveSnapshot>> {
    load_with_hook(data_root, || {})
}

fn load_with_hook(data_root: &str, after_replay: impl FnOnce()) -> Result<Arc<LiveSnapshot>> {
    let ledger_generation = replay_cache::load(data_root)?;
    #[cfg(test)]
    let owned = TEST_CACHES
        .lock()
        .unwrap()
        .entry(data_root.into())
        .or_insert_with(|| Arc::new(Mutex::new(None)))
        .clone();
    #[cfg(test)]
    let cache_lock = owned.as_ref();
    #[cfg(not(test))]
    let cache_lock = &*CACHE;
    let mut cache = cache_lock
        .lock()
        .map_err(|_| anyhow!("calendar_snapshot_lock"))?;
    if let Some(old) = cache.as_ref() {
        if old.root == data_root
            && Arc::ptr_eq(&old.current.ledger_generation, &ledger_generation)
            && old.current.is_current()?
        {
            return Ok(old.current.clone());
        }
        if old.previous.strong_count() > 0 {
            return Err(anyhow!("calendar_snapshot_readers_busy"));
        }
    }
    let dir = calendar_contract::contract_dir();
    let mut files = vec![
        market_ledger_path(Path::new(data_root)),
        dir.join("candle-slot-contract.json"),
        dir.join("domestic-session-contract.json"),
        dir.join("us-equity-session-contract.json"),
        dir.join("candle-slot-fixtures.json"),
    ];
    // Contract source filenames are literal checked declarations, including US;
    // the contract loader validates their hashes as a single generation.
    let declaration: serde_json::Value = serde_json::from_slice(&fs::read(&files[1])?)?;
    files.truncate(2);
    for source in declaration["sources"]
        .as_object()
        .context("contract sources")?
        .values()
    {
        let name = source["file"].as_str().context("contract source")?;
        if Path::new(name).components().count() != 1 {
            return Err(anyhow!("contract source path"));
        }
        files.push(dir.join(name));
    }
    files.push(dir.join("candle-slot-fixtures.json"));
    files.push(Path::new(data_root).join("nxt-archiver/calendar-rule-projection.json"));
    let before = signatures(&files)?;
    if fs::metadata(&files[0])?.len() > calendar_contract::MAX_MARKET_BYTES {
        return Err(anyhow!("market calendar byte cap"));
    }
    let ledger = &ledger_generation;
    let base_count = files.len();
    let mut dependencies = BTreeSet::new();
    // Track references even when validation fails, so repairing a raw input
    // invalidates the failed KR generation without blocking unrelated markets.
    let projection = Path::new(data_root).join("nxt-archiver/calendar-rule-projection.json");
    if let Ok(raw) = fs::read(&projection) {
        if let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&raw) {
            let mut hashes = vec![doc["source_revision"].as_str().unwrap_or("").to_owned()];
            if let Some(rows) = doc["entries"].as_array() {
                for row in rows {
                    if let Some(values) = row["proof"]["source_row_hashes"].as_array() {
                        hashes.extend(values.iter().filter_map(|v| v.as_str().map(str::to_owned)));
                    }
                }
            }
            for hash in hashes {
                if hash.len() == 64
                    && hash
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                {
                    dependencies.insert(
                        Path::new(data_root).join(format!("nxt-archiver/calendar-raw/{hash}.json")),
                    );
                }
            }
        }
    }
    for entry in &ledger.entries {
        if weekend_rules::tagged(entry) {
            // Inline rule material has no file dependency. Bound provider/seed
            // components do: deletion or replacement must invalidate replay.
            for reference in
                entry
                    .proof
                    .provider_record_refs
                    .iter()
                    .chain(&entry.proof.raw_response_refs)
                    .chain(entry.proof.source_refs.iter().filter(|r| {
                        r.starts_with("candle-store/") || r.starts_with("nxt-archiver/")
                    }))
            {
                dependencies.insert(Path::new(data_root).join(reference));
            }
            if entry.venue == "nxt" && entry.proof.kind != weekend_rules::KIND {
                dependencies
                    .insert(Path::new(data_root).join("nxt-archiver/calendar-candidate.json"));
            }
        }
        if let Some(observation) = &entry.holiday_observation {
            let hash = &observation.proof.raw_response_hash;
            let reference = format!("shared/market-calendar/provider-raw/{hash}.json");
            if hash.len() != 64
                || !hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                || observation.proof.raw_response_ref != reference
            {
                return Err(anyhow!(
                    "holiday raw reference mismatch before snapshot stat"
                ));
            }
            dependencies.insert(Path::new(data_root).join(reference));
        }
    }
    files.extend(dependencies);
    let generation_before = signatures(&files)?;
    if generation_before[..base_count] != before {
        return Err(anyhow!("calendar changed during parse"));
    }
    // Revalidate raw inputs inside the captured generation, not only before stat.
    let mut rules = BTreeMap::new();
    let rule_error =
        crate::calendar_rules::collect_rule_projection(Path::new(data_root), &mut rules)
            .err()
            .map(|e| format!("krx_rule_schedule_unverified: {e}"));
    if rule_error.is_some() {
        rules.clear();
    }
    after_replay();
    if ledger.entries.len() > calendar_contract::MAX_MARKET_ENTRIES {
        return Err(anyhow!("market calendar entry cap"));
    }
    let contract = Contract::from_dir(&dir)?;
    if signatures(&files)? != generation_before
        || !Arc::ptr_eq(&ledger_generation, &replay_cache::load(data_root)?)
    {
        return Err(anyhow!("calendar changed during load"));
    }
    let mut entries = BTreeMap::new();
    for entry in &ledger.entries {
        let entry = crate::calendar_rules::schedule_entry(entry, &rules).clone();
        let key = (
            entry.market.clone(),
            entry.venue.clone(),
            entry.date.clone(),
        );
        if entries.insert(key, entry).is_some() {
            return Err(anyhow!("duplicate calendar date"));
        }
    }
    let signature = generation_before;
    let current = Arc::new(LiveSnapshot {
        root: data_root.into(),
        contract,
        ledger_generation,
        entries,
        rule_error,
        files,
        signature,
    });
    let previous = cache
        .as_ref()
        .map_or_else(Weak::new, |c| Arc::downgrade(&c.current));
    *cache = Some(Cached {
        root: data_root.into(),
        current: current.clone(),
        previous,
    });
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn n13_u11_live_snapshot_refresh_failure_and_bounded_retention() {
        let tmp = std::env::temp_dir().join(format!(
            "n13-u11-calendar-{}-{}",
            std::process::id(),
            Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let root = tmp.to_str().unwrap();
        let path = market_ledger_path(&tmp);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
        let mut ledger = MarketCalendarLedger {
            schema_version: 2,
            writer_revision: HOLIDAY_WRITER_REVISION.into(),
            generated_at: "fixture-1".into(),
            entries: ["krx", "nxt"]
                .into_iter()
                .map(|v| crate::candle_expectations::tests::ordinary("kr", v, date))
                .collect(),
        };
        let publish =
            |l: &MarketCalendarLedger| fs::write(&path, serde_json::to_vec(l).unwrap()).unwrap();
        publish(&ledger);
        let first = load(root).unwrap();
        let same = load(root).unwrap();
        assert!(Arc::ptr_eq(&first, &same));
        drop(same);
        ledger.generated_at = "fixture-2".into();
        publish(&ledger);
        let second = load(root).unwrap();
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(
            first.entry("kr", "krx", "20260904").unwrap().proof.proof_id,
            second
                .entry("kr", "krx", "20260904")
                .unwrap()
                .proof
                .proof_id
        );
        ledger.generated_at = "fixture-3".into();
        publish(&ledger);
        assert!(load(root)
            .err()
            .unwrap()
            .to_string()
            .contains("readers_busy"));
        drop(first);
        let third = load(root).unwrap();
        assert!(!Arc::ptr_eq(&second, &third));
        drop(second);
        fs::write(&path, "broken").unwrap();
        assert!(load(root).is_err());
        assert!(!third.is_current().unwrap());
        publish(&ledger);
        assert!(load(root).is_ok());
        fs::remove_dir_all(tmp).unwrap();
    }
}

#[cfg(test)]
mod raw_generation_tests {
    use super::*;
    #[test]
    fn n13_u11_snapshot_raw_replay_race_and_dependency_dedup() {
        let tmp = super::super::tests::temp_root("u11-raw-replay-race");
        let record =
            super::super::tests::n14_install_finnhub(&tmp, "20260907", "2026-09-08T00:00:00Z");
        let mut entries = BTreeMap::new();
        apply_finnhub_holiday_cache(&tmp, &mut entries).unwrap();
        assert!(entries.len() > 1);
        let ledger = MarketCalendarLedger {
            schema_version: 2,
            writer_revision: HOLIDAY_WRITER_REVISION.into(),
            generated_at: "race-fixture".into(),
            entries: entries.into_values().collect(),
        };
        fs::write(
            market_ledger_path(&tmp),
            serde_json::to_vec(&ledger).unwrap(),
        )
        .unwrap();
        let raw = tmp.join(
            &record
                .holiday_observations
                .values()
                .next()
                .unwrap()
                .proof
                .raw_response_ref,
        );
        let saved = fs::read(&raw).unwrap();
        let result = load_with_hook(tmp.to_str().unwrap(), || {
            fs::write(&raw, b"changed-after-authoritative-replay").unwrap();
        });
        assert!(
            result.is_err(),
            "post-replay replacement was admitted as current snapshot"
        );
        fs::write(&raw, saved).unwrap();
        let restored = load(tmp.to_str().unwrap()).unwrap();
        assert_eq!(
            restored.files.iter().filter(|path| **path == raw).count(),
            1,
            "same annual raw must be statted once"
        );
        assert_eq!(
            restored.entry("us", "regular", "20260907").unwrap().state,
            CalendarState::ConfirmedClosed
        );
        fs::remove_dir_all(tmp).unwrap();
    }
}
