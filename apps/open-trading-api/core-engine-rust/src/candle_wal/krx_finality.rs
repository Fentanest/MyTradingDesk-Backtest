//! BT-KR-CLOSE-F1, 2026-10-27: KRX equity observations close at the NEXT
//! official trading day's 20:10 KST refresh. Persist the observation verdict;
//! elapsed wall time cannot promote a stale or contradicted response.
use super::*;
use crate::candle_expectations::{DateRange, ExpectationEngine, LedgerCalendar, PeriodOutcome, PeriodState};
use crate::candle_ingestion::ProviderProof;
use chrono::{DateTime, NaiveDate, Utc};
use std::sync::Arc;

fn extra_engine_input_signature(root: &Path) -> Result<String> {
    use std::os::unix::fs::MetadataExt;
    let paths = [
        root.join("shared/market-calendar/nxt-cutover.json"),
        crate::calendar_contract::contract_dir().join("official-calendar-v1.schema.json"),
    ];
    let mut parts = Vec::with_capacity(paths.len());
    for path in &paths {
        match std::fs::metadata(path) {
            Ok(m) => parts.push(format!(
                "{}:{}:{}:{}:{}:{}:{}:{}",
                path.display(),
                m.dev(),
                m.ino(),
                m.len(),
                m.mtime(),
                m.mtime_nsec(),
                m.ctime(),
                m.ctime_nsec()
            )),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                parts.push(format!("{}:missing", path.display()));
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(parts.join("\n"))
}

struct CachedExpectationEngine {
    root_key: String,
    input_key: String,
    engine: Arc<ExpectationEngine<LedgerCalendar>>,
}

const EXPECTATION_ENGINE_CACHE_ROOTS: usize = 8;
static EXPECTATION_ENGINE_CACHE: LazyLock<Mutex<Vec<CachedExpectationEngine>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

#[cfg(test)]
thread_local! {
    static ENGINE_CACHE_HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static ENGINE_CACHE_MISSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reset_expectation_engine_cache_stats() {
    ENGINE_CACHE_HITS.with(|cell| cell.set(0));
    ENGINE_CACHE_MISSES.with(|cell| cell.set(0));
}

#[cfg(test)]
pub(crate) fn expectation_engine_cache_stats() -> (usize, usize) {
    (
        ENGINE_CACHE_HITS.with(std::cell::Cell::get),
        ENGINE_CACHE_MISSES.with(std::cell::Cell::get),
    )
}

/// Reuse the validated N1 live snapshot generation plus the two extra files
/// `LedgerCalendar::from_ledger` reads. Any changed or unreadable input makes
/// the key differ before and after load, so a stale engine is never served or
/// cached. Bounded to a small number of canonical roots.
pub(crate) fn cached_expectation_engine(
    root: &str,
) -> Result<Arc<ExpectationEngine<LedgerCalendar>>> {
    let root_path = Path::new(root);
    let root_key = std::fs::canonicalize(root_path)
        .unwrap_or_else(|_| PathBuf::from(root))
        .to_string_lossy()
        .into_owned();
    let snapshot = match crate::data_integrity_ledger::live_snapshot::load(root) {
        Ok(snapshot) => snapshot,
        Err(_) => {
            // Minimal fixtures without a full live snapshot keep the direct
            // fail-closed ExpectationEngine load, uncached.
            #[cfg(test)]
            ENGINE_CACHE_MISSES.with(|cell| cell.set(cell.get() + 1));
            return Ok(Arc::new(ExpectationEngine::load(root_path, 0)?));
        }
    };
    let generation = snapshot.generation();
    drop(snapshot);
    let extra = match extra_engine_input_signature(root_path) {
        Ok(extra) => extra,
        Err(_) => {
            #[cfg(test)]
            ENGINE_CACHE_MISSES.with(|cell| cell.set(cell.get() + 1));
            return Ok(Arc::new(ExpectationEngine::load(root_path, 0)?));
        }
    };
    let input_key = format!("{generation}\n{extra}");
    {
        let cache = EXPECTATION_ENGINE_CACHE.lock().unwrap();
        if let Some(entry) = cache
            .iter()
            .find(|entry| entry.root_key == root_key && entry.input_key == input_key)
        {
            let engine = Arc::clone(&entry.engine);
            drop(cache);
            #[cfg(test)]
            ENGINE_CACHE_HITS.with(|cell| cell.set(cell.get() + 1));
            return Ok(engine);
        }
    }
    #[cfg(test)]
    ENGINE_CACHE_MISSES.with(|cell| cell.set(cell.get() + 1));
    let engine = Arc::new(ExpectationEngine::load(root_path, 0)?);
    let still_current = (|| -> Result<bool> {
        let after = crate::data_integrity_ledger::live_snapshot::load(root)?;
        let after_generation = after.generation();
        drop(after);
        let extra_after = extra_engine_input_signature(root_path)?;
        Ok(format!("{after_generation}\n{extra_after}") == input_key)
    })()
    .unwrap_or(false);
    if still_current {
        let mut cache = EXPECTATION_ENGINE_CACHE.lock().unwrap();
        if let Some(existing) = cache.iter_mut().find(|entry| entry.root_key == root_key) {
            existing.input_key = input_key;
            existing.engine = Arc::clone(&engine);
        } else {
            if cache.len() >= EXPECTATION_ENGINE_CACHE_ROOTS {
                cache.remove(0);
            }
            cache.push(CachedExpectationEngine {
                root_key,
                input_key,
                engine: Arc::clone(&engine),
            });
        }
    }
    Ok(engine)
}

pub(crate) fn applies(coordinate: &str, period: &str) -> bool {
    coordinate.starts_with("candle-store/krx/") && matches!(period, "D" | "W" | "M" | "Y")
}

/// F2: only buckets reaching the 2026-09-14 aftermarket need new evidence.
/// Calendar coverage is deliberately irrelevant to the archived-history rule.
pub(crate) fn archived(period: &str, ts: i64) -> Result<bool> {
    let date = DateTime::from_timestamp(crate::candle_store::normalize_daily_ts(ts), 0).context("KRX date")?.date_naive();
    let (_, end) = crate::candle_expectations::Timeframe::parse(period)?.bounds(date)?;
    Ok(end < NaiveDate::from_ymd_opt(2026, 9, 14).unwrap())
}

#[derive(Debug, PartialEq)]
pub(crate) struct BacktestFinalityError {
    code: &'static str,
    symbol: String,
    day: String,
}

impl BacktestFinalityError {
    pub(crate) fn new(code: &'static str, symbol: &str, ts: i64) -> Self {
        let day = DateTime::from_timestamp(crate::candle_store::normalize_daily_ts(ts), 0)
            .map(|d| d.date_naive().to_string()).unwrap_or_default();
        Self { code, symbol: symbol.into(), day }
    }
}
impl std::fmt::Display for BacktestFinalityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}: {}", self.code, self.symbol, self.day)
    }
}
impl std::error::Error for BacktestFinalityError {}

/// Same immutable row/proof binding as LEAN; no wall-clock promotion and no
/// acceptance of old KIS/LS proofs after the cutoff. Cache only within this read.
pub(crate) fn require_backtest_final(
    root: &str, coordinate: &str, period: &str, rows: &[Row],
) -> std::result::Result<(), BacktestFinalityError> {
    let symbol = coordinate.rsplit('/').next().unwrap_or("").trim_end_matches(".csv");
    let mut proofs = BTreeMap::<String, crate::candle_provenance::Proof>::new();
    for row in rows {
        if archived(period, row.candle.ts).unwrap_or(false) { continue; }
        let refusal = |code| BacktestFinalityError::new(code, symbol, row.candle.ts);
        let proof_error = |cause: &str| {
            tracing::warn!(coordinate, ts = row.candle.ts, proof_id = %row.proof_id, cause,
                "KRX proof unavailable");
            refusal("KRX_PROOF_UNAVAILABLE")
        };
        if row.source != "kis" || !crate::candle_csv::is_hash(&row.proof_id) {
            return Err(refusal("KRX_REIMPORT_REQUIRED"));
        }
        if !proofs.contains_key(&row.proof_id) {
            let bytes = fs::read(crate::candle_provenance::path(root, &row.proof_id))
                .map_err(|e| proof_error(&format!("proof_read_failed: {e}")))?;
            if crate::candle_csv::sha(&bytes) != row.proof_id { return Err(proof_error("proof_hash_mismatch")); }
            proofs.insert(row.proof_id.clone(), serde_json::from_slice(&bytes)
                .map_err(|e| proof_error(&format!("proof_decode_failed: {e}")))?);
        }
        let proof = &proofs[&row.proof_id];
        let content = row.content_hash();
        if proof.coordinate != coordinate || proof.source != "kis" || proof.price_basis != row.price_basis
            || !proof.row_content_hashes.contains(&content)
            || row.row_hash != crate::candle_csv::sha(format!("{content}{}", row.proof_id).as_bytes())
        { return Err(proof_error("proof_row_binding_mismatch")); }
        match proof.krx_finality.as_ref().and_then(|v| v.get(&content)) {
            Some(true) => {},
            Some(false) => return Err(refusal("KRX_FINALITY_PENDING")),
            None => return Err(refusal("KRX_REIMPORT_REQUIRED")),
        }
    }
    Ok(())
}

pub(super) fn response_at(root: &str, row: &Row) -> Result<Option<DateTime<Utc>>> {
    let proof: crate::candle_provenance::Proof = serde_json::from_slice(&fs::read(
        crate::candle_provenance::path(root, &row.proof_id))?)?;
    Ok(proof.provider_proofs.iter().filter_map(|p|
        DateTime::parse_from_rfc3339(&p.response_at).ok().map(|d| d.with_timezone(&Utc))).min())
}

/// Reuse the same admitted calendar snapshot for bucket end and next open date.
/// Weekdays, weekends and calendar holes are never guessed here.
fn confirmation<C: crate::candle_expectations::Calendar>(
    engine: &ExpectationEngine<C>, period: &str, date: NaiveDate, at: DateTime<Utc>,
) -> Result<Option<(NaiveDate, NaiveDate)>> {
    let range = |d| DateRange { start: d, end: d, as_of: at };
    let PeriodOutcome::Available { periods, .. } = engine.expected_periods("J", "krx", period, range(date))?
    else { return Ok(None) };
    let Some(key) = periods.first().filter(|p| p.state == PeriodState::Closed) else { return Ok(None) };
    let mut next = key.last_trading_date.succ_opt().context("next date overflow")?;
    let today = at.with_timezone(&crate::util::kst_offset()).date_naive();
    while next <= today {
        match engine.expected_periods("J", "krx", "D", range(next))? {
            PeriodOutcome::KnownClosed { .. } => next = next.succ_opt().context("next date overflow")?,
            PeriodOutcome::Available { .. } => {
                let deadline = next.and_hms_opt(20, 10, 0).unwrap().and_utc().timestamp() - crate::util::KST_OFFSET_SECS;
                return Ok((at.timestamp() >= deadline).then_some((key.first_trading_date, key.last_trading_date)));
            }
            PeriodOutcome::Unavailable { .. } => return Ok(None),
        }
    }
    Ok(None)
}

pub(crate) fn classify(
    root: &str, coordinate: &str, period: &str, rows: &[Row], pages: &[ProviderProof],
) -> Result<Option<BTreeMap<String, bool>>> {
    if !applies(coordinate, period) || rows.first().is_none_or(|r| r.source != "kis") {
        return Ok(None);
    }
    let all_archived = rows
        .iter()
        .map(|row| archived(period, row.candle.ts))
        .collect::<Result<Vec<_>>>()?
        .into_iter()
        .all(|value| value);
    if all_archived {
        let mut verdicts = BTreeMap::new();
        for row in rows {
            verdicts.insert(row.content_hash(), true);
        }
        return Ok(Some(verdicts));
    }
    let engine = cached_expectation_engine(root).ok();
    let at = pages.iter().map(|p| DateTime::parse_from_rfc3339(&p.response_at)
        .ok().map(|t| t.with_timezone(&Utc))).collect::<Option<Vec<_>>>()
        .and_then(|times| times.into_iter().min());
    // Multiple pages/retries may contain a changing value for the same label.
    // Those values must agree before any one of them becomes protected.
    let mut observations: BTreeMap<NaiveDate, Vec<Vec<String>>> = BTreeMap::new();
    for page in pages {
        if let Ok(raw) = serde_json::from_str::<serde_json::Value>(&page.raw_response) {
            if let Some(items) = raw.get("output2").and_then(|v| v.as_array()) {
                for item in items {
                    if let Some(date) = item.get("stck_bsop_date").and_then(|v| v.as_str()) {
                        let values = ["stck_oprc", "stck_hgpr", "stck_lwpr", "stck_clpr", "acml_vol"]
                            .map(|k| item.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string()).to_vec();
                        if let Ok(date) = NaiveDate::parse_from_str(date, "%Y%m%d") {
                            let key = crate::candle_ingestion_fetch::index_bucket_start(period, date);
                            observations.entry(key).or_default().push(values);
                        }
                    }
                }
            }
        }
    }
    // Optional contradiction witnesses, not a required minute history and never
    // replacement OHLCV. No-trade / absent minute data do not veto the new clock.
    let minute_coordinate = format!("candle-store/krx/1m/{}", coordinate.rsplit('/').next().unwrap_or(""));
    let minute_path = Path::new(root).join(&minute_coordinate);
    let bounds: Vec<_> = rows.iter().map(|row| {
        let date = DateTime::from_timestamp(row.candle.ts, 0)?.date_naive();
        match (&engine, at) {
            (Some(engine), Some(at)) if !archived(period, row.candle.ts).unwrap_or(false) =>
                confirmation(engine, period, date, at).ok().flatten(),
            _ => None,
        }
    }).collect();
    let span = bounds.iter().flatten().fold(None, |span, &(first, last)| {
        Some(span.map_or((first, last), |(start, end): (NaiveDate, NaiveDate)| (start.min(first), end.max(last))))
    });
    let minutes = match span {
        Some((first, last)) => read_witness_range(&minute_path,
            first.and_hms_opt(9, 0, 0).unwrap().and_utc().timestamp() - crate::util::KST_OFFSET_SECS,
            last.and_hms_opt(15, 30, 0).unwrap().and_utc().timestamp() - crate::util::KST_OFFSET_SECS),
        None => Ok(Vec::new()),
    };
    if let Err(error) = &minutes {
        tracing::warn!(%coordinate, %error, "KRX minute witness unavailable; confirmation held");
    }
    let mut verdicts = BTreeMap::new();
    // One classify() call spans many daily rows that share the same minute
    // witnesses. Verify each unique proof_id once for this call only; every
    // row still keeps its own binding checks and per-day fail-closed verdict.
    let mut verified_minute_proofs: HashMap<
        String,
        std::result::Result<crate::candle_provenance::stream::ProofMeta, String>,
    > = HashMap::new();
    for (row, bounds) in rows.iter().zip(bounds) {
        if archived(period, row.candle.ts)? {
            verdicts.insert(row.content_hash(), true);
            continue;
        }
        let date = DateTime::from_timestamp(row.candle.ts, 0).context("KRX date")?.date_naive();
        let stable = observations.get(&crate::candle_ingestion_fetch::index_bucket_start(period, date))
            .is_none_or(|values| values.windows(2).all(|w| w[0] == w[1]));
        let mut confirmed = bounds.is_some() && stable && minutes.is_ok();
        if let (Some((first, last)), Ok(minutes)) = (bounds, &minutes) {
            let start = first.and_hms_opt(9, 0, 0).unwrap().and_utc().timestamp() - crate::util::KST_OFFSET_SECS;
            let end = last.and_hms_opt(15, 30, 0).unwrap().and_utc().timestamp() - crate::util::KST_OFFSET_SECS;
            // Observed regular-session prices are contradiction evidence only.
            // No values from these witnesses are ever written into the daily row.
            let left = minutes.partition_point(|m| m.candle.ts < start);
            let right = minutes.partition_point(|m| m.candle.ts <= end);
            let witnesses: Vec<_> = minutes[left..right].iter().filter(|m| {
                let local = DateTime::from_timestamp(m.candle.ts, 0).unwrap().with_timezone(&crate::util::kst_offset());
                use chrono::Timelike;
                let clock = local.hour() * 60 + local.minute();
                m.candle.ts >= start && m.candle.ts <= end && (9*60..=15*60+30).contains(&clock)
                    && !m.proof_id.is_empty() && m.price_basis == "provider_intraday"
            }).collect();
            let opening = witnesses.first().filter(|m| m.candle.ts == start && m.source == "ls"
                || m.candle.ts == start + 60 && m.source == "kis");
            let closing = witnesses.last().filter(|m| m.candle.ts == end);
            if opening.is_some() || closing.is_some() {
                let mut proof_error = None;
                for witness in &witnesses {
                    let proof_id = witness.proof_id.as_str();
                    if !verified_minute_proofs.contains_key(proof_id) {
                        let verified = crate::candle_provenance::stream::verify_proof_meta(
                            root,
                            &minute_coordinate,
                            proof_id,
                        )
                        .map_err(|error| format!("{error:#}"));
                        verified_minute_proofs.insert(proof_id.to_owned(), verified);
                    }
                    let meta = match verified_minute_proofs.get(proof_id) {
                        Some(Ok(meta)) => meta,
                        Some(Err(error)) => {
                            proof_error = Some(error.clone());
                            break;
                        }
                        None => unreachable!("minute proof verification was just cached"),
                    };
                    let content = witness.content_hash();
                    let mut hash = [0u8; 32];
                    let hash_ok = hex::decode_to_slice(&content, &mut hash).is_ok();
                    let binding_ok = witness.source != "legacy_unattributed"
                        && meta.coordinate == minute_coordinate
                        && meta.source == witness.source
                        && meta.price_basis == witness.price_basis
                        && witness.row_hash
                            == crate::candle_csv::sha(
                                format!("{content}{proof_id}").as_bytes(),
                            )
                        && hash_ok
                        && meta.row_content_hashes.contains(&hash);
                    if !binding_ok {
                        proof_error =
                            Some(format!("minute proof row binding mismatch for {proof_id}"));
                        break;
                    }
                }
                if let Some(error) = proof_error {
                    tracing::warn!(%coordinate, %error, "KRX minute proof unavailable; confirmation held");
                    verdicts.insert(row.content_hash(), false);
                    continue;
                }
            }
            if opening.is_some_and(|m| crate::candle_wal::krx_price_differs(row.candle.open, m.candle.open))
                || closing.is_some_and(|m| crate::candle_wal::krx_price_differs(row.candle.close, m.candle.close))
            { confirmed = false; }
            if opening.is_some() && closing.is_some() {
                let high = witnesses.iter().map(|m| m.candle.high).fold(f64::NEG_INFINITY, f64::max);
                let low = witnesses.iter().map(|m| m.candle.low).fold(f64::INFINITY, f64::min);
                // Partial observations cannot certify extrema; disagreement is
                // held conservatively for review, never used as replacement OHLC.
                if crate::candle_wal::krx_price_differs(row.candle.high, high)
                    || crate::candle_wal::krx_price_differs(row.candle.low, low)
                {
                    confirmed = false;
                }
            }
        }
        verdicts.insert(row.content_hash(), confirmed);
    }
    Ok(Some(verdicts))
}

/// Seek into sorted canonical CSV, then decode only the requested witness span.
/// Missing history is optional; unreadable/corrupt available evidence holds finality.
fn read_witness_range(path: &Path, start: i64, end: i64) -> Result<Vec<Row>> {
    use std::io::{BufRead, BufReader, Seek, SeekFrom};
    anyhow::ensure!(crate::candle_wal::readable(path), "recovery_conflict: minute witnesses");
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut hi = file.metadata()?.len();
    let mut lo = 0;
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    // At each probe discard the partial line; lo remains a known line boundary.
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        reader.seek(SeekFrom::Start(mid))?;
        line.clear();
        if mid > lo { reader.read_line(&mut line)?; line.clear(); }
        if reader.read_line(&mut line)? == 0 { hi = mid; continue; }
        let ts: i64 = line.split(',').next().context("minute timestamp")?.parse()?;
        if ts < start { lo = reader.stream_position()?; } else { hi = mid; }
    }
    reader.seek(SeekFrom::Start(lo))?;
    let mut rows: Vec<Row> = Vec::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 { break; }
        let ts: i64 = line.split(',').next().context("minute timestamp")?.parse()?;
        if ts > end { break; }
        if ts < start { continue; }
        let row = Row::parse(line.trim_end())?;
        anyhow::ensure!(rows.last().is_none_or(|prev| prev.candle.ts < ts), "minute timestamps unordered");
        rows.push(row);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candle_expectations::{tests::{MemoryCalendar, entry, engine}, CalendarState};
    use chrono::Datelike;

    #[test]
    fn f2_archived_buckets_and_bounded_witness_read() {
        let ts = |s| NaiveDate::parse_from_str(s, "%Y%m%d").unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        for (period, old, affected) in [("D", "20150102", "20260914"), ("W", "20260907", "20260914"),
            ("M", "20260801", "20260901"), ("Y", "20150101", "20260101")] {
            assert!(archived(period, ts(old)).unwrap());
            assert!(!archived(period, ts(affected)).unwrap());
        }
        let root_dir = crate::test_temp::TestTempDir::new("f2-witness");
        let root = root_dir.to_path_buf();
        fs::create_dir_all(&root).unwrap();
        let path = root.join("minutes.csv");
        let rows: Vec<_> = (1..=1000).map(|n| Row::legacy(crate::candle::Candle::new(n*60, 100., 101., 99., 100., 1.))).collect();
        fs::write(&path, rows.iter().map(Row::encode).collect::<String>()).unwrap();
        assert_eq!(read_witness_range(&path, 900*60, 902*60).unwrap(), rows[899..902]);
        assert_eq!(read_witness_range(&path, 60, 60).unwrap(), rows[..1]);
        assert!(read_witness_range(&path, 1001*60, 1002*60).unwrap().is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    fn write_calendar_fixture(root: &str) {
        use chrono::Datelike;
        let mut entries = Vec::new();
        let mut date = NaiveDate::parse_from_str("20260910", "%Y%m%d").unwrap();
        let end = NaiveDate::parse_from_str("20260918", "%Y%m%d").unwrap();
        while date <= end {
            if date.weekday().number_from_monday() >= 6 {
                entries.push(
                    crate::data_integrity_ledger::weekend_rules::make(
                        "kr",
                        "krx",
                        &date.format("%Y%m%d").to_string(),
                        "20260901",
                        "20261231",
                    )
                    .unwrap(),
                );
            } else {
                entries.push(crate::candle_expectations::tests::ordinary(
                    "kr", "krx", date,
                ));
            }
            date = date.succ_opt().unwrap();
        }
        let ledger = crate::data_integrity_ledger::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: crate::data_integrity_ledger::HOLIDAY_WRITER_REVISION.into(),
            generated_at: "2026-09-18T00:00:00Z".into(),
            entries,
        };
        crate::data_integrity_ledger::write_market_ledger(
            Path::new(root),
            &ledger,
            crate::calendar_contract::MAX_MARKET_BYTES,
            crate::calendar_contract::MAX_MARKET_ENTRIES,
        )
        .unwrap();
    }

    #[test]
    fn d571_ing_p1_1_krx_finality_reuses_cached_engine_and_invalidates_on_calendar_change() {
        let root_dir = crate::test_temp::TestTempDir::new("d571-p1-1-cache");
        let root_path = root_dir.to_path_buf();
        let root = root_path.to_str().unwrap();
        write_calendar_fixture(root);
        let cutover = root_path.join("shared/market-calendar/nxt-cutover.json");
        fs::create_dir_all(cutover.parent().unwrap()).unwrap();
        fs::write(&cutover, r#"{"schema_version":3,"watermark":"20250304"}"#).unwrap();
        let timestamp = NaiveDate::parse_from_str("20260915", "%Y%m%d")
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp();
        let mut row = Row::legacy(crate::candle::Candle::new(
            timestamp, 100.0, 101.0, 99.0, 100.0, 10.0,
        ));
        row.source = "kis".into();
        row.price_basis = "provider_official".into();
        row.seal();
        let rows = vec![row];
        let pages = vec![ProviderProof {
            provider: "kis".into(),
            response_at: "2026-09-16T12:00:00Z".into(),
            ..Default::default()
        }];
        let coordinate = "candle-store/krx/D/005930.csv";
        reset_expectation_engine_cache_stats();
        let first = classify(root, coordinate, "D", &rows, &pages)
            .unwrap()
            .unwrap();
        assert_eq!(first.len(), 1);
        assert!(first.values().all(|verdict| *verdict));
        assert_eq!(expectation_engine_cache_stats(), (0, 1));
        let second = classify(root, coordinate, "D", &rows, &pages)
            .unwrap()
            .unwrap();
        assert_eq!(second, first);
        assert_eq!(expectation_engine_cache_stats(), (1, 1));
        // Any change to a calendar input must invalidate the cached engine
        // immediately instead of serving the previous generation.
        fs::write(
            &cutover,
            r#"{"schema_version":3,"watermark":"20250305","changed":"fixture"}"#,
        )
        .unwrap();
        let third = classify(root, coordinate, "D", &rows, &pages)
            .unwrap()
            .unwrap();
        assert_eq!(third, first);
        assert_eq!(expectation_engine_cache_stats(), (1, 2));
    }

    #[test]
    fn d571_ing_p1_1_archived_only_batch_skips_engine_load() {
        let root_dir = crate::test_temp::TestTempDir::new("d571-p1-1-archived");
        let root_path = root_dir.to_path_buf();
        fs::create_dir_all(&root_path).unwrap();
        let root = root_path.to_str().unwrap();
        reset_expectation_engine_cache_stats();
        let old_ts = |text: &str| {
            NaiveDate::parse_from_str(text, "%Y%m%d")
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp()
        };
        for (period, coordinate, old) in [
            ("W", "candle-store/krx/W/005930.csv", "20260907"),
            ("M", "candle-store/krx/M/005930.csv", "20260801"),
            ("Y", "candle-store/krx/Y/005930.csv", "20150101"),
        ] {
            let mut row = Row::legacy(crate::candle::Candle::new(
                old_ts(old),
                100.0,
                101.0,
                99.0,
                100.0,
                1.0,
            ));
            row.source = "kis".into();
            row.seal();
            let verdicts = classify(root, coordinate, period, &[row], &[])
                .unwrap()
                .unwrap();
            assert_eq!(verdicts.len(), 1);
            assert!(verdicts.values().all(|verdict| *verdict));
        }
        assert_eq!(expectation_engine_cache_stats(), (0, 0));
    }

    #[test]
    fn next_official_trading_day_handles_weekend_holiday_period_end_and_holes() {
        let day = |s| NaiveDate::parse_from_str(s, "%Y%m%d").unwrap();
        let at = |s| DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc);
        let mut calendar = MemoryCalendar::default();
        let mut d = day("20260101");
        while d <= day("20270105") {
            let closed = d.weekday().num_days_from_monday() >= 5
                || (day("20260924")..=day("20260928")).contains(&d)
                || d == day("20270101");
            calendar.0.insert(("kr".into(), "krx".into(), d),
                entry("kr", "krx", d, if closed { CalendarState::ConfirmedClosed } else { CalendarState::ConfirmedOpen }));
            d = d.succ_opt().unwrap();
        }
        let e = engine(calendar.clone());
        for (period, date, early, ready) in [
            ("D", "20261023", "2026-10-25T20:10:00+09:00", "2026-10-26T20:10:00+09:00"),
            ("W", "20260921", "2026-09-28T20:10:00+09:00", "2026-09-29T20:10:00+09:00"),
            ("M", "20261001", "2026-11-02T20:09:59+09:00", "2026-11-02T20:10:00+09:00"),
            ("Y", "20260101", "2027-01-03T20:10:00+09:00", "2027-01-04T20:10:00+09:00"),
        ] {
            assert!(confirmation(&e, period, day(date), at(early)).unwrap().is_none(), "{period}");
            assert!(confirmation(&e, period, day(date), at(ready)).unwrap().is_some(), "{period}");
        }
        calendar.0.remove(&("kr".into(), "krx".into(), day("20261024")));
        assert!(confirmation(&engine(calendar), "D", day("20261023"), at("2026-10-26T20:10:00+09:00")).unwrap().is_none());
    }
}
