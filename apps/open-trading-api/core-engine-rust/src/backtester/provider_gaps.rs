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
            if chronological_us && !us_minute_in_input(req, ts) { continue; }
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

/// D528 미장 분봉 투입 계약(`data_loader::us_minute_bar_included`)과 같은 판정. 주간거래
/// 주문창(`daytime`)을 고르면 주간 분봉도 투입 대상이고, 그 밖의 창에서는 제외된다.
fn us_minute_in_input(req: &RunRequest, ts: i64) -> bool {
    let minutes = match req.candle_interval() {
        Ok(super::CandleInterval::Minute(minutes)) => minutes,
        _ => 1,
    };
    super::data_loader::us_minute_bar_included(ts, minutes, req.us_minute_input_mode() == "chronological_with_daytime")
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
            let mut sessions: Vec<String> = vec!["premarket".into(), "regular".into(), "after".into()];
            if req.us_minute_input_mode() == "chronological_with_daytime" {
                sessions.insert(0, "daytime".into());
            }
            sessions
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
                            !req.is_us() || (us_minute_in_input(req, slot.ts) && slot.ts + width <= end_bound)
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
pub(crate) use super::data_loader::filter_backtest_minutes;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn us_minute_input_follows_the_d528_daytime_contract() {
        let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        let daytime_bar = at("2026-03-03T02:00:00Z"); // 11:00 KST, Mon 21:00 ET
        let regular_bar = at("2026-03-03T15:00:00Z"); // 10:00 ET
        let closed_bar = at("2026-03-07T15:00:00Z"); // Saturday
        assert_eq!(crate::us_session::at(daytime_bar).code, crate::us_session::DAYTIME);
        let request = |window: Option<&str>| RunRequest {
            market: "us".into(), interval: "5m".into(), session: window.map(Into::into), ..Default::default()
        };
        for window in [None, Some("regular"), Some("premarket"), Some("after")] {
            let req = request(window);
            assert!(!us_minute_in_input(&req, daytime_bar), "{window:?} excludes daytime bars");
            assert!(us_minute_in_input(&req, regular_bar), "{window:?}");
            assert!(!us_minute_in_input(&req, closed_bar), "{window:?} weekend closed");
        }
        let req = request(Some("daytime"));
        assert!(us_minute_in_input(&req, daytime_bar), "daytime order window admits daytime bars");
        assert!(us_minute_in_input(&req, regular_bar));
        assert!(!us_minute_in_input(&req, closed_bar), "weekend closed stays excluded");
    }

    #[tokio::test]
    async fn badrow_shared_fixture_preserves_snapshot_and_rejects_warmup_only() {
        let fixture: Value = serde_json::from_str(include_str!("../../../../../tests/fixtures/provider-gaps.json")).unwrap();
        let root_dir = crate::test_temp::TestTempDir::new("badrow-u4");
        let root = root_dir.to_path_buf();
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
            market: "krx".into(), symbol: "005930".into(), timeframe: "D".into(),
            physical_id: None,
            identity_map_revision: None,
            };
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
