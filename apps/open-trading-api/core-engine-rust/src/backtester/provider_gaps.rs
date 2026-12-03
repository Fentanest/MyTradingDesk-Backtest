//! Per-execution, read-only BADROW snapshot. Canonical readers still run first.
use std::{collections::BTreeMap, sync::Mutex};
use anyhow::{ensure, Result};
use chrono::{NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use crate::{candle::Candle, provider_bad_rows as state};
use super::RunRequest;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProviderGaps {
    pub schema_version: u32,
    pub revision: u64,
    pub approval_revision: u64,
    pub checked_at: String,
    pub snapshot_sha256: String,
    pub determinate: bool,
    pub unhandled_count: usize,
    pub approved_excluded_count: usize,
    pub warmup_count: usize,
    pub items: Vec<Gap>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Gap {
    pub market: String, pub venue: String, pub session: String, pub symbol: String,
    pub period: String, pub bucket: String, pub timestamp: i64, pub status: String,
    pub violation_kinds: Vec<String>, pub item_ids: Vec<String>,
    pub raw_row_sha256s: Vec<String>, pub observation_revisions: Vec<u64>,
    pub warmup: bool,
}
#[derive(Debug)]
pub struct GapContext { root: String, snapshot: Option<state::Snapshot>, summary: Mutex<ProviderGaps>, signal_count: Mutex<Option<usize>> }
impl GapContext {
    /// A missing/unreadable/changing gap state never rejects the run: the
    /// summary is then indeterminate ("과거 미측정") and no gap is reported.
    pub fn capture(root: &str) -> Result<Self> {
        let attempt = || -> Result<(state::Snapshot, Vec<u8>)> {
            let before = std::fs::read(state::path(root))?;
            let snapshot = state::load(root).map_err(|e| anyhow::anyhow!("{e}"))?;
            ensure!(before == std::fs::read(state::path(root))?, "state changed during capture");
            Ok((snapshot, before))
        };
        let mut summary = ProviderGaps { schema_version: 1, checked_at: Utc::now().to_rfc3339(), ..Default::default() };
        let snapshot = match attempt() {
            Ok((snapshot, bytes)) => {
                summary.revision = snapshot.revision;
                summary.approval_revision = snapshot.approval_revision;
                summary.snapshot_sha256 = crate::candle_csv::sha(&bytes);
                summary.determinate = true;
                Some(snapshot)
            }
            Err(_) => None,
        };
        Ok(Self { root: root.into(), snapshot, summary: Mutex::new(summary), signal_count: Mutex::new(None) })
    }
    pub fn set_signal_count(&self, count: usize) { *self.signal_count.lock().unwrap() = Some(count); }
    pub fn result(&self) -> ProviderGaps { self.summary.lock().unwrap().clone() }
    /// Match the physical series, never the derived display interval. Presence
    /// comes from physical rows checked against the returned input generation,
    /// never from derived timestamps or workflow/correction/refetch metadata.
    pub fn observe(&self, root: &str, req: &RunRequest, symbol: &str, period: &str,
        generation: &crate::historical_reader::HistoricalGeneration, first_preroll: Option<i64>) -> Result<()> {
        // A proof/hash/generation mismatch is a diagnostic limit, not a run failure.
        if self.observe_inner(root, req, symbol, period, generation, first_preroll).is_err() {
            self.summary.lock().unwrap().determinate = false;
        }
        Ok(())
    }
    fn observe_inner(&self, root: &str, req: &RunRequest, symbol: &str, period: &str,
        generation: &crate::historical_reader::HistoricalGeneration, first_preroll: Option<i64>) -> Result<()> {
        let Some(snapshot) = &self.snapshot else { return Ok(()) };
        let venue = if req.is_us() { "us".into() } else { req.venue_label() };
        let market = if req.is_us() { "us" } else { "kr" };
        let minute = crate::candle_store::minute_ncnt(period).is_some();
        let chronological_us = req.is_us() && minute;
        let session = if req.is_us() { "regular".into() } else if minute { req.session_label() }
            else { match venue.as_str() { "nxt" => "NX", "unified" => "UN", _ => "J" }.into() };
        let start = super::data_loader::request_start_bound_ts(req)?;
        let end = super::data_loader::request_end_bound_ts(req)?;
        let path = std::path::Path::new(root).join(format!("candle-store/{venue}/{period}/{symbol}.csv"));
        ensure!(generation.store_path().as_ref() == Some(&path) && generation.is_current(),
            "provider_gap_state_unavailable: backing generation changed; retry");
        let stored = crate::candle_csv::read(&path)?;
        ensure!(generation.is_current(), "provider_gap_state_unavailable: backing generation changed; retry");
        let key = |ts: i64| -> Result<String> {
            if minute { return Ok(ts.to_string()); }
            let day = chrono::DateTime::from_timestamp(ts, 0).ok_or_else(|| anyhow::anyhow!("invalid label"))?.date_naive();
            Ok(crate::candle_expectations::Timeframe::parse(period)?.label(day))
        };
        let present: std::collections::BTreeSet<_> = stored.iter().map(|r| key(r.candle.ts)).collect::<Result<_>>()?;
        let mut gaps = BTreeMap::<String, Gap>::new();
        for item in snapshot.items.values() {
            let o = &item.observation;
            if o.market != market || o.venue != venue || o.symbol != symbol || o.period != period
                || (!chronological_us && o.session != session) { continue; }
            let ts = o.timestamp.ok_or_else(|| anyhow::anyhow!("provider_gap_state_unavailable: unknown label"))?;
            if chronological_us && !us_minute_in_input(ts) { continue; }
            let available = crate::c1_preparation::preparation::availability(ts, &venue, period, !req.is_us())
                .map_err(anyhow::Error::msg)?;
            if available > end || (available < start && first_preroll.is_none_or(|first| ts < first)) {
                continue;
            }
            let Some(bucket) = state::bucket(o)? else { continue };
            if present.contains(&bucket) { continue; }
            ensure!(item.status != state::Status::ResolvedByProvider, "provider_gap_state_unavailable: resolved row absent");
            for observation in std::iter::once(o).chain(&item.conflicting_observations) {
                let raw = std::fs::read(std::path::Path::new(root).join(&observation.raw_response_ref))?;
                ensure!(crate::candle_csv::sha(&raw) == observation.response_sha256, "provider_gap_state_unavailable: raw proof mismatch");
                ensure!(contains_row(&serde_json::from_slice(&raw)?, &observation.raw_row), "provider_gap_state_unavailable: row not in page");
            }
            let gap = gaps.entry(bucket.clone()).or_insert_with(|| Gap { market: market.into(), venue: venue.clone(),
                session: o.session.clone(), symbol: symbol.into(), period: period.into(), bucket, timestamp: ts,
                status: "approved_excluded".into(), violation_kinds: vec![], item_ids: vec![], raw_row_sha256s: vec![],
                observation_revisions: vec![], warmup: available < start });
            if item.status == state::Status::DetectedUnhandled { gap.status = "detected_unhandled".into(); }
            gap.violation_kinds.extend(o.violation_kinds.clone()); gap.item_ids.push(item.id.clone());
            gap.observation_revisions.push(item.observation_revision);
            gap.raw_row_sha256s.extend(std::iter::once(o).chain(&item.conflicting_observations).map(|v| v.raw_row_sha256.clone()));
        }
        let mut summary = self.summary.lock().unwrap();
        for mut gap in gaps.into_values() {
            gap.violation_kinds.sort(); gap.violation_kinds.dedup();
            gap.raw_row_sha256s.sort(); gap.raw_row_sha256s.dedup();
            if !summary.items.iter().any(|g| (&g.market,&g.venue,&g.session,&g.symbol,&g.period,&g.bucket) ==
                (&gap.market,&gap.venue,&gap.session,&gap.symbol,&gap.period,&gap.bucket)) { summary.items.push(gap); }
        }
        summary.unhandled_count = summary.items.iter().filter(|g| !g.warmup && g.status == "detected_unhandled").count();
        summary.approved_excluded_count = summary.items.iter().filter(|g| !g.warmup && g.status == "approved_excluded").count();
        summary.warmup_count = summary.items.iter().filter(|g| g.warmup).count();
        // Request eligibility is evaluated on the final, session/visibility-filtered
        // base bars by the caller. Auxiliary observations only add warnings.
        Ok(())
    }
}

fn contains_row(page: &serde_json::Value, row: &serde_json::Value) -> bool {
    page == row || match page { serde_json::Value::Object(m) => m.values().any(|v| contains_row(v, row)),
        serde_json::Value::Array(a) => a.iter().any(|v| contains_row(v, row)), _ => false }
}

fn us_minute_in_input(ts: i64) -> bool {
    use crate::us_session::{local_naive_from_epoch, DAYTIME, WINDOWS};
    use chrono::Timelike;
    let start = local_naive_from_epoch(ts);
    let minute = (start.hour() * 60 + start.minute()) as i32;
    !WINDOWS.iter().any(|window| {
        window.code == DAYTIME && (window.start_min..window.end_min).contains(&minute)
    })
}

pub fn require_signal(req: &RunRequest, candles: &std::collections::HashMap<String, Vec<Candle>>) -> Result<()> {
    let start = super::data_loader::request_start_bound_ts(req)?;
    let end = super::data_loader::request_end_bound_ts(req)?;
    let count = req.symbols.iter().filter_map(|s| candles.get(s)).flatten().filter(|c| c.ts >= start && c.ts <= end).count();
    if count > 0 { return Ok(()); }
    let gaps = req.provider_gap_context.as_ref().map(|c| c.result());
    if let Some(gaps) = gaps {
        // A complete explanation requires the existing calendar's entire expected
        // request set, not just a nonempty list of known bad rows.
        if all_expected_are_gaps(req, &gaps).unwrap_or(false) {
            anyhow::bail!("요청 구간 전체가 공급자 오류 빈칸: {}개 /backtest/provider-bad-rows", gaps.unhandled_count + gaps.approved_excluded_count);
        }
    }
    anyhow::bail!("historical_data_unavailable: no eligible signal bars in requested window")
}
fn all_expected_are_gaps(req: &RunRequest, gaps: &ProviderGaps) -> Result<bool> {
    use crate::candle_expectations::{DateRange, PeriodOutcome, PeriodState, SlotOutcome, Timeframe};
    let Some(context) = &req.provider_gap_context else { return Ok(false) };
    let engine = crate::series_fetch::freshness::load(&context.root).map_err(anyhow::Error::msg)?;
    let start = NaiveDate::parse_from_str(&req.start_date, "%Y-%m-%d")?;
    let end = NaiveDate::parse_from_str(&req.end_date, "%Y-%m-%d")?;
    let interval = req.candle_interval()?;
    let period = match interval {
        super::CandleInterval::Minute(minutes) => crate::minute_backing::backtest_minute_backing(minutes, !req.is_us()),
        _ => crate::historical_reader::normalize_timeframe(&req.interval),
    };
    let mut expected = Vec::new();
    if interval.is_intraday() {
        // The calendar slot engine certifies these grids. For other direct
        // periods we can report observed gaps, but cannot prove full coverage.
        if !matches!(period.as_str(), "1m" | "3m" | "5m" | "15m" | "30m") {
            return Ok(false);
        }
        let sessions = if req.is_us() {
            vec!["premarket".into(), "regular".into(), "after".into()]
        } else {
            vec![req.session_label()]
        };
        let width = i64::from(crate::candle_store::minute_ncnt(&period).unwrap()) * 60;
        let end_bound = super::data_loader::request_end_bound_ts(req)?;
        let mut day = start;
        while day <= end {
            for session in &sessions {
                match engine.expected_slots(session, day, &period)? {
                    SlotOutcome::Available { slots, .. } => {
                        expected.extend(slots.iter().filter(|slot| {
                            !req.is_us() || (us_minute_in_input(slot.ts) && slot.ts + width <= end_bound)
                        }).map(|slot| slot.ts.to_string()));
                    }
                    SlotOutcome::KnownClosed { .. } => (), _ => return Ok(false),
                }
            }
            day = day.succ_opt().unwrap();
        }
    } else {
        let venue = if req.is_us() { "regular".into() } else { req.venue_label() };
        match engine.expected_periods(&req.session_label(), &venue, &period, DateRange { start, end, as_of: Utc::now() })? {
            PeriodOutcome::Available { periods, .. } => {
                if periods.iter().any(|p| p.state != PeriodState::Closed) { return Ok(false); }
                expected.extend(periods.iter().map(|p| p.label.clone()));
            }, _ => return Ok(false),
        }
        let _ = Timeframe::parse(&period)?;
    }
    Ok(!expected.is_empty() && req.symbols.iter().all(|symbol| expected.iter().all(|bucket|
        gaps.items.iter().any(|g| &g.symbol == symbol && &g.bucket == bucket
            && (!interval.is_intraday() || g.period == period) && !g.warmup))))
}

pub fn lines(summary: Option<&ProviderGaps>) -> Vec<String> {
    match summary {
        Some(g) if g.determinate => vec![format!("공급자 오류 미처리 빈칸 {}개", g.unhandled_count),
            format!("제외 확정 빈칸 {}개", g.approved_excluded_count), format!("워밍업 공급자 오류 빈칸 {}개", g.warmup_count)],
        _ => vec!["공급자 오류 빈칸: 과거 미측정".into()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn b26_us_direct_minute_gap_uses_store_timestamp_and_input_window() {
        use crate::{candle_ingestion::ProviderProof, historical_reader::{AssetClass, HistoricalCandleCache, HistoricalKey}};
        let root = std::env::temp_dir().join(format!("b26-provider-gaps-{}", crate::candle_wal::tx_id()));
        let root_str = root.to_str().unwrap();
        let _owner = crate::series_ledger_store::test_owner(&root);
        state::tests::initialize(root_str);
        let ts = |time| crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260909", time);
        let mut values = Vec::new();
        for end in ["040500", "200000", "200500"] {
            values.push(serde_json::json!({"date":"20260909","loctime":end,"open":100,"high":1,"low":90,"close":105,"exevol":10}));
        }
        let raw = serde_json::json!({"rsp_cd":"00000","g3203OutBlock1":values}).to_string();
        let mut proof = ProviderProof { provider:"ls".into(), endpoint_tr:"g3203".into(),
            response_hash:crate::candle_csv::sha(raw.as_bytes()),raw_response:raw,
            response_at:"2026-09-10T00:00:00Z".into(),http_status:200,..Default::default() };
        state::ingestion::classify(root_str, "b26-native-gaps", &state::ingestion::Coordinate {
            market:"us", venue:"us", session:"regular", symbol:"AAPL", period:"5m",
        }, &mut proof, None, |end| Ok(Some(end - 300)), Utc::now(), false).unwrap();

        let key = HistoricalKey { asset:AssetClass::EquityUs, market:"us".into(), symbol:"AAPL".into(), timeframe:"5m".into() };
        let present = Candle::new(ts("040000"),100.,110.,90.,105.,10.);
        let path = key.store_path(root_str).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, crate::candle_csv::Row::legacy(present).encode()).unwrap();
        let (_, snapshot) = crate::series_fetch::freshness::load_proven(root_str).unwrap();
        let cache = HistoricalCandleCache::new();
        let (_, generation) = cache.load_required_with_generation(root_str, key, "b26-native-gaps", None, None,
            &snapshot, || Ok(vec![present])).unwrap();
        let req = RunRequest { market:"us".into(), symbols:vec!["AAPL".into()], interval:"5m".into(),
            session:Some("regular".into()), start_date:"2026-09-09".into(), end_date:"2026-09-09".into(), ..Default::default() };
        let context = GapContext::capture(root_str).unwrap();
        context.observe(root_str, &req, "AAPL", "5m", &generation, None).unwrap();
        let summary = context.result();
        assert!(summary.determinate);
        assert_eq!(summary.unhandled_count, 1);
        assert_eq!(summary.items[0].bucket, ts("195500").to_string());
        assert_eq!(summary.items[0].session, "after");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[tokio::test]
    async fn b26_measures_encoder_bytes_with_daytime_rows() {
        use crate::candle_ingestion::{persist_provider_proof, ProviderProof};
        use serde_json::json;
        let root = std::env::temp_dir().join(format!("b26-encoder-bytes-{}", crate::candle_wal::tx_id()));
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root_str = root.to_str().unwrap();
        let start = crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260908", "200000");
        // One synthetic trading day, with two low-liquidity daytime hours omitted.
        let starts: Vec<_> = (0..1440).filter(|m| !(240..360).contains(m)).map(|m| start + m * 60).collect();
        let raw_rows: Vec<_> = starts.iter().enumerate().map(|(i, start)| {
            let (date, time) = crate::us_session::local_yyyymmdd_hhmmss_from_epoch(start + 60);
            let close = ["107", "107.25", "107.28125"][i % 3];
            let volume = [9, 12500, 1820521][i % 3];
            json!({"date":date,"loctime":time,"open":"100.1250","high":"120.3750","low":"90.0625",
                "close":close,"exevol":volume,"amount":volume * 107})
        }).collect();
        let mut candles = Vec::new();
        let mut pages = Vec::new();
        let mut raw_bytes = 0;
        for (index, page) in raw_rows.chunks(500).enumerate() {
            let first = &page[0];
            let payload = json!({
                "rsp_cd":"00000","rsp_msg":"조회완료",
                "g3203OutBlock":{"delaygb":"R","keysymbol":"82AAPL","exchcd":"82","symbol":"AAPL",
                    "cts_date":first["date"],"cts_time":first["loctime"],"rec_count":page.len(),
                    "preopen":"100.0000","prehigh":"120.3750","prelow":"90.0625","preclose":"107.0000",
                    "prevolume":167560688,"open":"100.1250","high":"120.3750","low":"90.0625","close":"107.0000",
                    "s_time":"200000","e_time":"180000","timediff":"-13"},
                "g3203OutBlock1":page
            });
            let raw = payload.to_string();
            let mut proof = ProviderProof {
                provider: "ls".into(), endpoint_tr: "g3203".into(), http_status: 200,
                response_hash: crate::candle_csv::sha(raw.as_bytes()), raw_response: raw,
                request_hash: crate::candle_csv::sha(format!("fixture-page-{index}").as_bytes()),
                response_at: "2026-09-10T00:00:00Z".into(), ..Default::default()
            };
            persist_provider_proof(root_str, &format!("b26-encoding-{index}"), &mut proof).unwrap();
            raw_bytes += std::fs::metadata(root.join(&proof.raw_response_ref)).unwrap().len();
            let mut received = crate::ls_rest::parse_g3203_candles(&payload);
            crate::ls_overseas_chart::relabel_minute_bars_to_interval_start(&mut received, 1);
            candles.extend(crate::us_candle_store::settled_store_bars(&received, "1m", Utc::now().timestamp()));
            pages.push(proof);
        }
        let coordinate = "candle-store/us/1m/AAPL.csv";
        let path = root.join(coordinate);
        let rows = crate::candle_provenance::attribute_with(root_str, coordinate, &candles, "1m", pages).unwrap();
        let proof_bytes = std::fs::metadata(crate::candle_provenance::path(root_str, &rows[0].proof_id)).unwrap().len();
        let csv_bytes: usize = rows.iter().map(|row| row.encode().len()).sum();
        let permit = crate::series_ledger_store::runtime_write(root_str).unwrap();
        assert_eq!(crate::candle_wal::merge_runtime(&permit, root_str, &path, rows.as_slice(), "1m", crate::candle_wal::MergeMode::Upsert).unwrap(), 1320);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), csv_bytes as u64);
        let wal = std::fs::read(crate::candle_wal::wal_path(root_str, coordinate)).unwrap();
        assert!(wal.starts_with(b"NCW2"));
        crate::candle_wal::test_committed_receipt(root_str, coordinate);
        let req = RunRequest { market: "us".into(), symbols: vec!["AAPL".into()], ..Default::default() };
        let consumed = super::super::data_loader::filter_backtest_minutes(candles, &req, crate::backtester::CandleInterval::Minute(1));
        assert_eq!(starts.len(), 1320);
        assert_eq!(consumed.len(), 960);
        assert_eq!(crate::us_session::local_yyyymmdd_hhmmss_from_epoch(consumed[0].ts), ("20260909".into(), "040000".into()));
        assert_eq!(crate::us_session::local_yyyymmdd_hhmmss_from_epoch(consumed[959].ts), ("20260909".into(), "195900".into()));
        println!("B26 encoders: raw_pages=3 raw_rows={} raw_bytes={raw_bytes} csv_rows={} csv_bytes={csv_bytes} proof_bytes={proof_bytes} active_wal_bytes={} consumed_rows={}", starts.len(), rows.len(), wal.len(), consumed.len());
        drop(permit);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn badrow_shared_fixture_preserves_snapshot_and_rejects_warmup_only() {
        let fixture: Value = serde_json::from_str(include_str!("../../../../../tests/fixtures/provider-gaps.json")).unwrap();
        let root = std::env::temp_dir().join(format!("badrow-u4-{}", crate::candle_wal::tx_id()));
        let write = |name: &str, bytes: &[u8]| { let path = root.join(name); std::fs::create_dir_all(path.parent().unwrap()).unwrap(); std::fs::write(path, bytes).unwrap(); };
        write("shared/provider-bad-rows/state.json", &serde_json::to_vec(&fixture["state"]).unwrap());
        for (name, value) in fixture["pages"].as_object().unwrap() { write(name, value.as_str().unwrap().as_bytes()); }
        let calendar = crate::candle_expectations::tests::period_calendar("20260731", "20260821");
        write("shared/market-calendar/market-ledger.json", &serde_json::to_vec(&serde_json::json!({"schema_version":2,
            "generated_at":"2026-11-02T00:00:00Z","entries":calendar.0.values().collect::<Vec<_>>()})).unwrap());
        let bars: Vec<_> = fixture["normal_dates"].as_array().unwrap().iter().map(|d| {
            let ts = NaiveDate::parse_from_str(d.as_str().unwrap(), "%Y-%m-%d").unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
            Candle::new(ts,100.,100.,100.,100.,10.) }).collect();
        write("candle-store/krx/D/005930.csv", bars.iter().map(|c| crate::candle_csv::Row::legacy(*c).encode()).collect::<String>().as_bytes());
        let root_s = root.to_str().unwrap();
        let mut req = RunRequest { symbols: vec!["005930".into()], start_date:"2026-08-03".into(),end_date:"2026-08-21".into(),interval:"1d".into(), ..Default::default() };
        req.provider_gap_context = Some(std::sync::Arc::new(GapContext::capture(root_s).unwrap()));
        let loaded = super::super::data_loader::load_candle_map(root_s, &req).await.unwrap();
        assert_eq!(loaded.request_signal_count, 5);
        let saved = req.provider_gap_context.as_ref().unwrap().result();
        assert_eq!((saved.unhandled_count,saved.approved_excluded_count,saved.warmup_count),(9,1,0));
        assert_eq!(saved.items.iter().find(|g| g.bucket == "2026-08-04").unwrap().raw_row_sha256s.len(),2);
        // U4-B1: pin execution A, then atomically publish corrected CSV B.
        // A warm cache hit must return A's generation too. Presence may retry,
        // but must never use B to erase a warning from execution input A.
        let (expectations, snapshot) = crate::series_fetch::freshness::load_proven(root_s).unwrap();
        let _ = expectations;
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let physical = crate::historical_reader::HistoricalKey { asset: crate::historical_reader::AssetClass::EquityKr,
            market: "krx".into(), symbol: "005930".into(), timeframe: "D".into() };
        let (input_a, _) = cache.load_required_with_generation(root_s, physical.clone(), "badrow-race", None, None,
            &snapshot, || Ok(bars.clone())).unwrap();
        let (_, generation_a) = cache.load_required_with_generation(root_s, physical, "badrow-race", None, None,
            &snapshot, || panic!("same generation must hit the cache")).unwrap();
        let corrected_ts = NaiveDate::from_ymd_opt(2026, 8, 4).unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
        assert!(!input_a.iter().any(|c| c.ts == corrected_ts));
        let mut corrected = input_a.to_vec();
        corrected.push(Candle::new(corrected_ts,100.,100.,100.,100.,10.));
        corrected.sort_by_key(|c| c.ts);
        write("candle-store/krx/D/005930.next", corrected.iter().map(|c| crate::candle_csv::Row::legacy(*c).encode()).collect::<String>().as_bytes());
        std::fs::rename(root.join("candle-store/krx/D/005930.next"), root.join("candle-store/krx/D/005930.csv")).unwrap();
        let fresh_context = GapContext::capture(root_s).unwrap();
        // A changed backing generation is reported as an indeterminate summary, not a failed run.
        fresh_context.observe(root_s, &req, "005930", "D", &generation_a, None).unwrap();
        assert!(!fresh_context.result().determinate);
        assert_eq!(lines(Some(&fresh_context.result())), vec!["공급자 오류 빈칸: 과거 미측정"]);
        assert_eq!(saved.unhandled_count,9);
        // Restore the original physical fixture for the independent warmup case.
        write("candle-store/krx/D/005930.csv", bars.iter().map(|c| crate::candle_csv::Row::legacy(*c).encode()).collect::<String>().as_bytes());
        write("shared/provider-bad-rows/state.json", b"broken");
        assert_eq!(req.provider_gap_context.as_ref().unwrap().result().unhandled_count,9);
        // A broken state file no longer rejects the run: the summary is indeterminate.
        let broken = GapContext::capture(root_s).unwrap();
        assert!(!broken.result().determinate && broken.result().items.is_empty());
        assert!(lines(Some(&saved)).contains(&"공급자 오류 미처리 빈칸 9개".into()));
        write("shared/provider-bad-rows/state.json", &serde_json::to_vec(&fixture["state"]).unwrap());
        req.end_date = "2026-08-07".into();
        req.provider_gap_context = Some(std::sync::Arc::new(GapContext::capture(root_s).unwrap()));
        let error = super::super::data_loader::load_candle_map(root_s, &req).await.unwrap_err().to_string();
        assert!(error.contains("요청 구간 전체가 공급자 오류 빈칸"), "{error}");
        let warmup = std::collections::HashMap::from([("005930".into(),vec![bars[0]])]);
        assert!(super::super::engine::run_with_series(&req,&warmup,None,None,None,None,&Default::default()).unwrap_err().to_string().contains("요청 구간 전체"));
        assert_eq!(lines(None), vec!["공급자 오류 빈칸: 과거 미측정"]);
        std::fs::remove_dir_all(root).unwrap();
    }
}
