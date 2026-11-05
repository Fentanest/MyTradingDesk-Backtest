//! Backtest market-data loading.
//!
//! N13-F1 binds every raw candle-store conversion to one proven historical
//! snapshot.  A missing authority generation or canonical read now fails the
//! run instead of leaking an unproved `Vec<Candle>` into the simulator.

#[cfg(test)]
use std::sync::Arc;
use std::{
    collections::HashMap,
    fs::File,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
#[cfg(test)]
use arrow_array::RecordBatch;
use arrow_array::{Float64Array, Int64Array};
#[cfg(test)]
use arrow_schema::{DataType, Field, Schema};
#[cfg(test)]
use chrono::{Datelike, Timelike};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
#[cfg(test)]
use parquet::arrow::ArrowWriter;

use crate::candle::Candle;

use super::{CandleInterval, RunRequest};

struct BacktestBackfillUnavailable;

impl crate::historical_reader::BackfillSink for BacktestBackfillUnavailable {
    fn submit(&self, _request: crate::historical_reader::BackfillRequest) -> Result<(), String> {
        Err("historical_authority_unavailable: backtest loader has no durable backfill sink".into())
    }
}

/// A backtest run binds every raw store conversion to one calendar/contract
/// generation.  The raw readers remain inside `load_required` after the
/// canonical `read_required` validation; callers can never receive an
/// unproved `Vec<Candle>`.
pub(super) struct ProvenHistoricalLoader {
    cache: crate::historical_reader::HistoricalCandleCache,
    snapshot: crate::historical_reader::HistoricalReadSnapshot,
    expectations:
        crate::candle_expectations::ExpectationEngine<crate::candle_expectations::LedgerCalendar>,
    as_of: chrono::DateTime<chrono::Utc>,
    request: RunRequest,
    request_start: i64,
    request_end: i64,
}

/// Market inputs for one proved conversion. The storage coordinate, requested
/// view and bounds travel together; they never imply an engine/cost capability.
struct HistoricalSeriesSpec<'a> {
    asset: crate::historical_reader::AssetClass,
    market: &'a str,
    symbol: &'a str,
    timeframe: &'a str,
    from_ts: Option<i64>,
    to_ts: Option<i64>,
}

/// Market data, not separate loader pipelines. Raw adapters retain each store's
/// codec/finality and availability evidence. Visibility is an explicit input:
/// KR periods use calendar settlement; US raw labels retain their current view.
struct EquityStoreInputs {
    label: crate::minute_backing::MinuteLabel,
    sessions: &'static [&'static str],
    period_session: Option<&'static str>,
    grid_exact: fn(u32) -> bool,
    direct_present: fn(&str, &str, &str, &str) -> bool,
    read_period: fn(&ProvenHistoricalLoader, &str, &crate::historical_reader::HistoricalKey, &HistoricalSeriesSpec<'_>) -> Result<Vec<Candle>, String>,
    backing_error: fn(&HistoricalSeriesSpec<'_>) -> String,
}

fn equity_store_inputs(market: &str) -> Result<EquityStoreInputs, String> {
    use crate::minute_backing::MinuteLabel;
    let (sessions, period_session): (&'static [&'static str], _) = match market {
        "krx" => (&["J"], Some("J")),
        "nxt" => (&["NX"], Some("NX")),
        "unified" => (&["UN"], Some("UN")),
        "us" => return Ok(EquityStoreInputs {
            label: MinuteLabel::Start,
            sessions: &["daytime", "premarket", "regular", "after"],
            period_session: None,
            grid_exact: crate::us_candle_store::minute_aggregation_grid_exact,
            direct_present: |root, _, symbol, period| crate::us_candle_store::coverage(root, period, symbol).is_some(),
            read_period: |_, root, key, spec| Ok(crate::us_candle_store::read_range(root, &key.timeframe, &key.symbol, spec.from_ts, spec.to_ts)),
            backing_error: |spec| format!("historical_data_unavailable: no US backing period for {}/{}", spec.symbol, spec.timeframe),
        }),
        _ => return Err("historical_data_unavailable: unsupported minute axis".into()),
    };
    Ok(EquityStoreInputs {
        label: MinuteLabel::End, sessions, period_session,
        grid_exact: |_| true,
        direct_present: |root, market, symbol, period| {
            crate::historical_reader::HistoricalKey {
                asset: crate::historical_reader::AssetClass::EquityKr,
                market: market.into(), symbol: symbol.into(), timeframe: period.into(),
            }.store_path(root).ok().and_then(|path| std::fs::metadata(path).ok())
                .is_some_and(|metadata| metadata.len() > 0)
        },
        read_period: |loader, root, key, spec| loader.domestic_raw(root, key, spec.timeframe),
        backing_error: |spec| format!("historical_data_unavailable: unsupported timeframe {}", spec.timeframe),
    })
}

impl ProvenHistoricalLoader {
    pub(super) fn capture(data_root: &str, req: &RunRequest) -> Result<Self, String> {
        let (expectations, snapshot) = crate::series_fetch::freshness::load_proven(data_root)
            .map_err(|error| format!("historical_authority_unavailable: {error}"))?;
        Ok(Self {
            cache: crate::historical_reader::HistoricalCandleCache::new(),
            snapshot,
            expectations,
            as_of: chrono::Utc::now(),
            request: req.clone(),
            request_start: request_start_bound_ts(req).map_err(|e| e.to_string())?,
            request_end: request_end_bound_ts(req).map_err(|e| e.to_string())?,
        })
    }

    fn load(
        &self,
        data_root: &str,
        key: crate::historical_reader::HistoricalKey,
        view: String,
        raw_loader: impl FnOnce() -> Result<Vec<Candle>, String>,
    ) -> Result<(Vec<Candle>, crate::historical_reader::HistoricalGeneration), String> {
        self.cache
            .load_required_with_generation(
                data_root,
                key.clone(),
                &view,
                None,
                None,
                &self.snapshot,
                || {
                    crate::historical_reader::read_required(
                        data_root,
                        key,
                        None,
                        None,
                        &BacktestBackfillUnavailable,
                    )
                    .map_err(|error| format!("historical_data_unavailable: {error}"))?;
                    let candles = raw_loader()?;
                    if candles.is_empty() {
                        Err("historical_data_unavailable: proved store conversion is empty".into())
                    } else {
                        Ok(candles)
                    }
                },
            )
            .map(|(candles, generation)| (candles.to_vec(), generation))
            .map_err(|error| {
                let error = error.to_string();
                if error.starts_with("KRX_") { error }
                else { format!("historical_data_unavailable: {error}") }
            })
    }

    #[cfg(test)]
    pub(super) fn domestic(
        &self, data_root: &str, venue: &str, symbol: &str, timeframe: &str,
    ) -> Result<Vec<Candle>, String> {
        self.load_historical_series(data_root, HistoricalSeriesSpec {
            asset: crate::historical_reader::AssetClass::EquityKr,
            market: venue, symbol, timeframe, from_ts: None, to_ts: None,
        })
    }

    fn domestic_raw(
        &self, data_root: &str, key: &crate::historical_reader::HistoricalKey,
        timeframe: &str,
    ) -> Result<Vec<Candle>, String> {
        let venue = key.market.as_str();
        let symbol = key.symbol.as_str();
        let period = key.timeframe.as_str();
        if venue == "krx" && matches!(period, "D" | "W" | "M" | "Y") {
            let path = key.store_path(data_root).map_err(|e| e.to_string())?;
            let rows = crate::candle_csv::read(&path).map_err(|e| e.to_string())?;
            let raw = crate::candle_store::collapse_daily_rows(rows.iter().map(|row| row.candle).collect(), period);
            let interval = CandleInterval::parse(timeframe).map_err(|e| e.to_string())?;
            let start = self.request_start.saturating_sub(warmup_span_secs(interval));
            let visible = self.period_visibility(venue, timeframe, raw.clone())?;
            let labels: std::collections::BTreeSet<_> = visible.iter().map(|c| {
                if period == "D" { c.ts } else { domestic_visibility_label(period, c.ts) }
            }).collect();
            let selected: Vec<_> = rows.into_iter().filter(|row| {
                let ts = crate::candle_store::normalize_daily_ts(row.candle.ts);
                if period == "D" { ts >= start && ts <= self.request_end }
                else {
                    let date = chrono::DateTime::from_timestamp(ts, 0).unwrap().date_naive();
                    let label = crate::candle_expectations::logical_date("kr", venue, period, date)
                        .and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
                    labels.contains(&label)
                }
            }).collect();
            crate::candle_wal::krx_finality::require_backtest_final(
                data_root, &format!("candle-store/krx/{period}/{symbol}.csv"), period, &selected,
            ).map_err(|e| e.to_string())?;
            return Ok(raw);
        }
        // The caller has already selected/proved the physical period. A raw
        // adapter must not silently select a different fallback after that.
        Ok(crate::candle_store::read_candles(data_root, venue, period, symbol))
    }

    /// Apply the selected market visibility input after the shared proven read.
    /// Cached candles and their CSV/proof identities retain provider labels.
    pub(super) fn period_visibility(
        &self,
        venue: &str,
        timeframe: &str,
        candles: Vec<Candle>,
    ) -> Result<Vec<Candle>, String> {
        // Identity views also preserve physical aliases (M/Y) that the KR
        // replay interval parser intentionally does not accept.
        if equity_store_inputs(venue)?.period_session.is_none() { return Ok(candles); }
        let interval = CandleInterval::parse(timeframe).map_err(|e| e.to_string())?;
        period_visibility(
            &self.expectations,
            self.as_of,
            venue,
            timeframe,
            candles,
            (
                self.request_start
                    .saturating_sub(warmup_span_secs(interval)),
                self.request_end,
            ),
        )
    }

    #[cfg(test)]
    pub(super) fn us(
        &self, data_root: &str, symbol: &str, timeframe: &str,
        from_ts: Option<i64>, to_ts: Option<i64>,
    ) -> Result<Vec<Candle>, String> {
        self.load_historical_series(data_root, HistoricalSeriesSpec {
            asset: crate::historical_reader::AssetClass::EquityUs,
            market: "us", symbol, timeframe, from_ts, to_ts,
        })
    }

    /// Base and graph operands use the same market input selection.
    pub(super) fn equity(
        &self, data_root: &str, symbol: &str, timeframe: &str,
        from_ts: Option<i64>, to_ts: Option<i64>,
    ) -> Result<Vec<Candle>, String> {
        let venue = self.request.venue_label();
        let (asset, market) = if self.request.is_us() {
            (crate::historical_reader::AssetClass::EquityUs, "us")
        } else { (crate::historical_reader::AssetClass::EquityKr, venue.as_str()) };
        self.load_historical_series(data_root, HistoricalSeriesSpec {
            asset, market, symbol, timeframe, from_ts, to_ts,
        })
    }

    fn load_historical_series(
        &self, data_root: &str, spec: HistoricalSeriesSpec<'_>,
    ) -> Result<Vec<Candle>, String> {
        // Graph aliases are lowercase; US physical ticker coordinates are uppercase.
        // Bind the proof key and raw adapter to the same canonical symbol.
        let us_symbol = spec.symbol.to_ascii_uppercase();
        let spec = HistoricalSeriesSpec {
            symbol: if spec.asset == crate::historical_reader::AssetClass::EquityUs {
                &us_symbol
            } else { spec.symbol },
            ..spec
        };
        let inputs = equity_store_inputs(spec.market)?;
        let period = crate::store_timeframe::backing_period(
            spec.timeframe, inputs.grid_exact,
            |period| (inputs.direct_present)(data_root, spec.market, spec.symbol, period),
        ).ok_or_else(|| (inputs.backing_error)(&spec))?;
        let key = crate::historical_reader::HistoricalKey {
            asset: spec.asset, market: spec.market.into(), symbol: spec.symbol.into(), timeframe: period.clone(),
        };
        // Every ranged conversion has a distinct view. A bounded base load
        // cannot satisfy an unbounded auxiliary load of the same physical key.
        let view_prefix = match spec.asset {
            crate::historical_reader::AssetClass::EquityUs => "backtest:equity-us".to_string(),
            _ => format!("backtest:equity-kr:{}", spec.market),
        };
        let view = format!("{view_prefix}:{}:{:?}:{:?}", spec.timeframe, spec.from_ts, spec.to_ts);
        let (raw, generation) = self.load(data_root, key.clone(), view, || {
            let candles = if let Some(minutes) = crate::candle_store::minute_ncnt(spec.timeframe).filter(|m| *m > 1 && period == "1m") {
                // Read the very same canonical key proved by load(), never a
                // second timeframe chosen independently by the raw adapter.
                let path = key.store_path(data_root).map_err(|e| e.to_string())?;
                let mut base: Vec<_> = crate::candle_csv::read(&path).map_err(|e| e.to_string())?
                    .into_iter().map(|row| row.candle).collect();
                base.retain(|c| spec.from_ts.is_none_or(|ts| c.ts >= ts) && spec.to_ts.is_none_or(|ts| c.ts <= ts));
                self.aggregate_proven_minutes(&base, minutes, &spec)?
            } else {
                (inputs.read_period)(self, data_root, &key, &spec)?
            };
            // Both markets use the existing row-proof verifier. A referenced
            // proof must exist and bind this exact coordinate/content; legacy
            // compatibility and the KRX finality gate above remain unchanged.
            let path = key.store_path(data_root).map_err(|e| e.to_string())?;
            let coordinate = crate::candle_wal::coordinate(data_root, &path).map_err(|e| e.to_string())?;
            let rows = crate::candle_csv::read(&path).map_err(|e| e.to_string())?;
            crate::candle_provenance::verify(data_root, &coordinate, &rows)
                .map_err(|e| format!("historical_data_unavailable: row proof unavailable: {e}"))?;
            Ok(candles)
        })?;
        if let Some(context) = &self.request.provider_gap_context {
            context.observe(data_root, &self.request, spec.symbol, &period, &generation)
                .map_err(|_| "provider_gap_state_unavailable: backing proof unavailable".to_string())?;
        }
        self.period_visibility(spec.market, spec.timeframe, raw)
    }

    fn aggregate_proven_minutes(
        &self, bars: &[Candle], minutes: u32, spec: &HistoricalSeriesSpec<'_>,
    ) -> Result<Vec<Candle>, String> {
        use crate::candle_expectations::SlotOutcome;
        use crate::minute_backing::MinuteLabel;
        use std::collections::BTreeSet;
        let inputs = equity_store_inputs(spec.market)?;
        let label = inputs.label;
        let sessions = inputs.sessions;
        let mut dates = BTreeSet::new();
        for bar in bars {
            let utc = chrono::DateTime::from_timestamp(bar.ts, 0).ok_or("historical_data_unavailable: invalid minute timestamp")?;
            dates.insert(crate::series_fetch::freshness::trading_date(sessions[0], utc, true)?);
        }
        let mut expected = BTreeSet::new();
        for date in dates {
            for session in sessions {
                match self.expectations.expected_slots(session, date, "1m").map_err(|e| e.to_string())? {
                    SlotOutcome::Available { slots, .. } => {
                        expected.extend(slots.into_iter().filter(|slot| slot.settled_at <= self.as_of.timestamp()).map(|slot| match label {
                            MinuteLabel::Start => slot.ts,
                            MinuteLabel::End => label.bucket(slot.ts_end, 1),
                        }));
                    }
                    SlotOutcome::KnownClosed { .. } => {}
                    SlotOutcome::Unavailable { reason, .. } => return Err(format!("historical_data_unavailable: minute calendar unavailable: {reason}")),
                }
            }
        }
        crate::minute_backing::aggregate_proven_minutes(bars, minutes, label, &expected)
    }

}

fn period_visibility<C: crate::candle_expectations::Calendar>(
    engine: &crate::candle_expectations::ExpectationEngine<C>,
    as_of: chrono::DateTime<chrono::Utc>,
    venue: &str,
    timeframe: &str,
    candles: Vec<Candle>,
    window: (i64, i64),
) -> Result<Vec<Candle>, String> {
    use crate::candle_expectations::{DateRange, PeriodOutcome, PeriodState};
    let period = crate::historical_reader::normalize_timeframe(timeframe);
    let Some(session) = equity_store_inputs(venue)?.period_session else { return Ok(candles); };
    if !crate::candle_expectations::domestic_period("kr", venue, &period) {
        return Ok(candles);
    }
    let mut visible = Vec::with_capacity(candles.len());
    let mut conservative_buckets = 0usize;
    let tf = crate::candle_expectations::Timeframe::parse(&period).map_err(|e| e.to_string())?;
    for mut candle in candles {
        // Official-period labels are UTC-midnight dates, not local instants.
        let date = chrono::DateTime::from_timestamp(candle.ts, 0)
            .ok_or("historical_data_unavailable: invalid period label")?
            .date_naive();
        let (start, end) = tf.bounds(date).map_err(|e| e.to_string())?;
        let bucket_start = crate::candle::kst_naive_to_epoch(start.and_hms_opt(0, 0, 0).unwrap());
        let bucket_end = crate::candle::kst_naive_to_epoch(
            end.succ_opt()
                .ok_or("period overflow")?
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        );
        // Use only calendar boundaries here, never guess a trading day. Include
        // an overlapping boundary bucket, then check its actual visibility below.
        if bucket_end < window.0 || bucket_start > window.1 {
            continue;
        }
        let outcome = engine
            .expected_periods(
                session,
                venue,
                &period,
                DateRange {
                    start: date,
                    end: date,
                    as_of,
                },
            )
            .map_err(|error| format!("historical_data_unavailable: {error}"))?;
        match outcome {
            PeriodOutcome::Available { periods, .. } => {
                if let Some(key) = periods
                    .first()
                    .filter(|key| key.state == PeriodState::Closed)
                {
                    candle.ts = key.settlement_at;
                    if candle.ts >= window.0 && candle.ts <= window.1 {
                        visible.push(candle);
                    }
                }
            }
            PeriodOutcome::Unavailable { .. } => {
                // D1: retain unproved historical periods at the end of their
                // calendar bucket, without assuming any open/closed weekdays.
                candle.ts = bucket_end;
                if candle.ts <= as_of.timestamp() && candle.ts >= window.0 && candle.ts <= window.1
                {
                    conservative_buckets += 1;
                    visible.push(candle);
                }
            }
            PeriodOutcome::KnownClosed { .. } => {
                return Err(format!(
                    "historical_data_unavailable: {venue}/{period}/{date}: row in closed period"
                ));
            }
        }
    }
    tracing::info!(
        venue,
        timeframe,
        conservative_buckets,
        "backtest domestic period visibility: calendar-end fallback buckets"
    );
    Ok(visible)
}

/// Recover a domestic bucket from an availability instant. Calendar-end
/// fallback is exactly next-bucket midnight; settlement is inside the bucket.
pub(super) fn domestic_visibility_label(timeframe: &str, ts: i64) -> i64 {
    let date = chrono::DateTime::from_timestamp(ts - 1, 0)
        .expect("validated period instant")
        .with_timezone(&chrono_tz::Asia::Seoul)
        .date_naive();
    crate::candle_expectations::logical_date(
        "kr",
        "krx",
        &crate::historical_reader::normalize_timeframe(timeframe),
        date,
    )
    .and_hms_opt(0, 0, 0)
    .unwrap()
    .and_utc()
    .timestamp()
}

#[derive(Debug, Clone, Default)]
pub struct CandleLoadSummary {
    pub candles_by_symbol: HashMap<String, Vec<Candle>>,
    pub cache_hits: usize,
    pub cache_misses: usize,
    pub request_signal_count: usize,
}

pub async fn load_candle_map(data_root: &str, req: &RunRequest) -> Result<CandleLoadSummary> {
    let mut summary = CandleLoadSummary::default();
    let candle_interval = req.candle_interval()?;
    let proven = ProvenHistoricalLoader::capture(data_root, req).map_err(anyhow::Error::msg)?;
    let cache_root = PathBuf::from(data_root).join("backtest-cache");
    std::fs::create_dir_all(&cache_root)
        .with_context(|| format!("create cache dir: {}", cache_root.display()))?;

    // Venue-qualified cache label so KRX/NXT/통합 caches never collide.
    let axis_label = if req.is_us() {
        req.session_label()
    } else {
        req.venue_label()
    };
    let interval_label = format!(
        "{}_{}_{}",
        req.market_label(),
        axis_label,
        candle_interval.cache_label()
    );
    // 백테스트 base는 LS가 적재한 영속 candle store와 기존 parquet cache만
    // 소비한다. 미적재 종목을 요청 중 KIS REST로 즉시 보강하지 않는다.
    let venue = req.venue_label();
    let store_tf = match candle_interval {
        CandleInterval::Daily => "1d".to_string(),
        CandleInterval::Weekly => "1w".to_string(),
        CandleInterval::Monthly => "1mo".to_string(),
        CandleInterval::Yearly => "1y".to_string(),
        CandleInterval::Minute(m) => format!("{m}m"),
    };
    // 워밍업 프리롤 — 요청 구간보다 앞선 봉을 함께 읽는다.
    //
    // 지표는 과거 N봉이 있어야 값이 나온다. 요청 구간만 읽으면 구간 앞머리가
    // 통째로 死구간이 되고(ROC(60) 이면 첫 60거래일), 그 경계에서 LEAN 과
    // 판정이 갈린다. 지표는 캔들 배열 전체로 계산되므로 **창만 늘리면** 되고,
    // 매매는 `portfolio` 가 요청 시작일부터만 한다.
    //
    // 봉수를 전략별로 정확히 계산하는 대신 넉넉히 잡는다. 캔들 스토어에 일봉
    // 40년치가 있어 더 읽는 비용이 사실상 없고, 모자라면 死구간이 남는다.
    let warmup_span_secs: i64 = warmup_span_secs(candle_interval);
    let (win_start, win_end) = (
        request_start_bound_ts(req)
            .map(|ts| ts - warmup_span_secs)
            .unwrap_or(i64::MIN),
        request_end_bound_ts(req).unwrap_or(i64::MAX),
    );
    for symbol in &req.symbols {
        let raw = proven.equity(data_root, symbol, &store_tf, Some(win_start), Some(win_end))
            .map_err(anyhow::Error::msg)?;
        let stored: Vec<Candle> = filter_request_session(
            raw.into_iter()
                .filter(|c| c.ts >= win_start && c.ts <= win_end)
                .collect(),
            req,
            candle_interval,
        );
        summary.request_signal_count += stored.iter().filter(|c| c.ts >= proven.request_start && c.ts <= proven.request_end).count();
        if !stored.is_empty() {
            summary.cache_hits += 1;
            summary.candles_by_symbol.insert(symbol.clone(), stored);
            continue;
        }
        // Legacy parquet has label timestamps and no settlement authority.
        // It must never reintroduce a period removed by visibility/window checks.
        if !req.is_us()
            && matches!(
                candle_interval,
                CandleInterval::Weekly | CandleInterval::Monthly | CandleInterval::Yearly
            )
        {
            anyhow::bail!("historical_data_unavailable: {symbol} {store_tf} has no settled bars in the requested window; domestic period parquet is not admissible");
        }
        let cache_path = cache_file_path(
            data_root,
            symbol,
            &interval_label,
            &req.start_date,
            &req.end_date,
        );
        let candles = if cache_path.exists() {
            let cached = read_candles_parquet(&cache_path)
                .with_context(|| format!("read cache: {}", cache_path.display()))?;
            if cached.is_empty() {
                std::fs::remove_file(&cache_path).ok();
                summary.cache_misses += 1;
                anyhow::bail!(
                    "historical_data_unavailable: {symbol} {store_tf} candle store/cache is empty; run the LS updater first"
                );
            } else {
                summary.cache_hits += 1;
                cached
            }
        } else {
            summary.cache_misses += 1;
            anyhow::bail!(
                "historical_data_unavailable: {symbol} {store_tf} candle store/cache is unavailable; run the LS updater first"
            );
        };
        if !req.is_us() && venue == "krx" && matches!(candle_interval, CandleInterval::Daily)
        {
            if let Some(first) = candles.iter().filter(|c|
                !crate::candle_wal::krx_finality::archived("D", c.ts).unwrap_or(false)).min_by_key(|c| c.ts) {
                return Err(crate::candle_wal::krx_finality::BacktestFinalityError::new(
                    "KRX_REIMPORT_REQUIRED", symbol, first.ts).into());
            }
        }
        let candles = filter_request_session(candles.into_iter().filter(|c| c.ts >= win_start && c.ts <= win_end).collect(), req, candle_interval);
        summary.request_signal_count += candles.iter().filter(|c| c.ts >= proven.request_start && c.ts <= proven.request_end).count();
        if candles.is_empty() {
            anyhow::bail!(
                "historical_data_unavailable: {symbol} {store_tf} has no {} session bars in the requested ET window",
                req.session_label()
            );
        }
        summary.candles_by_symbol.insert(symbol.clone(), candles);
    }

    if let Some(context) = &req.provider_gap_context { context.set_signal_count(summary.request_signal_count); }
    super::provider_gaps::require_signal(req, &summary.candles_by_symbol)?;
    Ok(summary)
}

fn cache_file_path(
    data_root: &str,
    symbol: &str,
    interval: &str,
    start_date: &str,
    end_date: &str,
) -> PathBuf {
    PathBuf::from(data_root)
        .join("backtest-cache")
        .join(format!(
            "{}_{}_{}_{}_v2.parquet",
            symbol,
            interval,
            normalize_date(start_date),
            normalize_date(end_date)
        ))
}

#[cfg(test)]
fn aggregate_candles(candles: &[Candle], interval_minutes: u32) -> Vec<Candle> {
    if candles.is_empty() || interval_minutes <= 1 {
        return candles.to_vec();
    }

    let mut aggregated = Vec::new();
    let mut current_bucket: Option<Candle> = None;
    let mut current_bucket_ts = 0_i64;

    for candle in candles {
        let bucket_ts = bucket_start_ts(candle.ts, interval_minutes);
        match current_bucket.take() {
            Some(mut bucket) if current_bucket_ts == bucket_ts => {
                bucket.high = bucket.high.max(candle.high);
                bucket.low = bucket.low.min(candle.low);
                bucket.close = candle.close;
                bucket.volume += candle.volume;
                current_bucket = Some(bucket);
            }
            Some(bucket) => {
                aggregated.push(bucket);
                current_bucket_ts = bucket_ts;
                current_bucket = Some(Candle::new(
                    bucket_ts,
                    candle.open,
                    candle.high,
                    candle.low,
                    candle.close,
                    candle.volume,
                ));
            }
            None => {
                current_bucket_ts = bucket_ts;
                current_bucket = Some(Candle::new(
                    bucket_ts,
                    candle.open,
                    candle.high,
                    candle.low,
                    candle.close,
                    candle.volume,
                ));
            }
        }
    }

    if let Some(bucket) = current_bucket.take() {
        aggregated.push(bucket);
    }

    aggregated
}

#[cfg(test)]
fn aggregate_calendar_candles(candles: &[Candle], interval: CandleInterval) -> Vec<Candle> {
    if candles.is_empty() {
        return Vec::new();
    }

    let mut aggregated = Vec::new();
    let mut current_bucket: Option<Candle> = None;
    let mut current_key: Option<(i32, u32, u32)> = None;

    for candle in candles {
        let Some(bucket_key) = calendar_bucket_key(candle.ts, interval) else {
            continue;
        };
        match current_bucket.take() {
            Some(mut bucket) if current_key == Some(bucket_key) => {
                bucket.high = bucket.high.max(candle.high);
                bucket.low = bucket.low.min(candle.low);
                bucket.close = candle.close;
                bucket.volume += candle.volume;
                current_bucket = Some(bucket);
            }
            Some(bucket) => {
                aggregated.push(bucket);
                current_key = Some(bucket_key);
                current_bucket = Some(Candle::new(
                    candle.ts,
                    candle.open,
                    candle.high,
                    candle.low,
                    candle.close,
                    candle.volume,
                ));
            }
            None => {
                current_key = Some(bucket_key);
                current_bucket = Some(Candle::new(
                    candle.ts,
                    candle.open,
                    candle.high,
                    candle.low,
                    candle.close,
                    candle.volume,
                ));
            }
        }
    }

    if let Some(bucket) = current_bucket.take() {
        aggregated.push(bucket);
    }

    aggregated
}

#[cfg(test)]
fn calendar_bucket_key(ts: i64, interval: CandleInterval) -> Option<(i32, u32, u32)> {
    let dt = chrono::DateTime::from_timestamp(ts, 0)?;
    let date = dt.date_naive();
    match interval {
        CandleInterval::Weekly => {
            let iso = date.iso_week();
            Some((iso.year(), iso.week(), 0))
        }
        CandleInterval::Monthly => Some((date.year(), date.month(), 0)),
        CandleInterval::Yearly => Some((date.year(), 0, 0)),
        _ => Some((date.year(), date.month(), date.day())),
    }
}

#[cfg(test)]
fn bucket_start_ts(ts: i64, interval_minutes: u32) -> i64 {
    let Some(dt) = chrono::DateTime::from_timestamp(ts, 0) else {
        return ts;
    };
    let naive = dt.naive_utc();
    let bucket_minute = (naive.minute() / interval_minutes) * interval_minutes;
    naive
        .date()
        .and_hms_opt(naive.hour(), bucket_minute, 0)
        .map(|bucket| bucket.and_utc().timestamp())
        .unwrap_or(ts)
}

#[cfg(test)]
fn write_candles_parquet(path: &Path, candles: &[Candle]) -> Result<()> {
    let schema = Arc::new(Schema::new(vec![
        Field::new("ts", DataType::Int64, false),
        Field::new("open", DataType::Float64, false),
        Field::new("high", DataType::Float64, false),
        Field::new("low", DataType::Float64, false),
        Field::new("close", DataType::Float64, false),
        Field::new("volume", DataType::Float64, false),
    ]));

    let batch = RecordBatch::try_new(
        Arc::clone(&schema),
        vec![
            Arc::new(Int64Array::from(
                candles.iter().map(|candle| candle.ts).collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                candles.iter().map(|candle| candle.open).collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                candles.iter().map(|candle| candle.high).collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                candles.iter().map(|candle| candle.low).collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                candles
                    .iter()
                    .map(|candle| candle.close)
                    .collect::<Vec<_>>(),
            )),
            Arc::new(Float64Array::from(
                candles
                    .iter()
                    .map(|candle| candle.volume)
                    .collect::<Vec<_>>(),
            )),
        ],
    )?;

    let file = File::create(path)?;
    let mut writer = ArrowWriter::try_new(file, schema, None)?;
    writer.write(&batch)?;
    writer.close()?;
    Ok(())
}

fn read_candles_parquet(path: &Path) -> Result<Vec<Candle>> {
    let file = File::open(path)?;
    let builder = ParquetRecordBatchReaderBuilder::try_new(file)?;
    let reader = builder.build()?;
    let mut candles = Vec::new();

    for batch in reader {
        let batch = batch?;
        let ts = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .context("ts column")?;
        let open = batch
            .column(1)
            .as_any()
            .downcast_ref::<Float64Array>()
            .context("open column")?;
        let high = batch
            .column(2)
            .as_any()
            .downcast_ref::<Float64Array>()
            .context("high column")?;
        let low = batch
            .column(3)
            .as_any()
            .downcast_ref::<Float64Array>()
            .context("low column")?;
        let close = batch
            .column(4)
            .as_any()
            .downcast_ref::<Float64Array>()
            .context("close column")?;
        let volume = batch
            .column(5)
            .as_any()
            .downcast_ref::<Float64Array>()
            .context("volume column")?;

        for index in 0..batch.num_rows() {
            candles.push(Candle {
                ts: ts.value(index),
                open: open.value(index),
                high: high.value(index),
                low: low.value(index),
                close: close.value(index),
                volume: volume.value(index),
            });
        }
    }

    candles.sort_by_key(|candle| candle.ts);
    Ok(candles)
}

fn normalize_date(input: &str) -> String {
    input.replace('-', "")
}

/// 워밍업 프리롤 폭(초). **단일 시계열·다시계열 로더가 같은 값을 써야** 한다.
///
/// 봉수를 전략별로 정확히 계산하는 대신 넉넉히 잡는다. 캔들 스토어에 일봉
/// 40년치가 있어 더 읽는 비용이 사실상 없고, 모자라면 구간 앞머리가 死구간으로
/// 남아 LEAN 과 판정이 갈린다.
pub(crate) fn warmup_span_secs(candle_interval: CandleInterval) -> i64 {
    match candle_interval {
        CandleInterval::Daily => 400 * 86_400,
        CandleInterval::Weekly => 400 * 7 * 86_400,
        CandleInterval::Monthly => 400 * 31 * 86_400,
        CandleInterval::Yearly => 20 * 365 * 86_400,
        // 분봉은 지표 period 300봉 상당 + 여유. 1분봉이라도 하루 380봉이라
        // 며칠이면 충분하다.
        CandleInterval::Minute(m) => (300i64 * m.max(1) as i64 * 60).max(5 * 86_400),
    }
}

pub(crate) fn start_bound_ts(date: &str) -> Result<i64> {
    parse_date_time(date, "000000")
}

fn end_bound_ts(date: &str) -> Result<i64> {
    parse_date_time(date, "235959")
}

pub(crate) fn request_start_bound_ts(req: &RunRequest) -> Result<i64> {
    request_bound_ts(req, false)
}

pub(crate) fn request_end_bound_ts(req: &RunRequest) -> Result<i64> {
    request_bound_ts(req, true)
}

fn request_bound_ts(req: &RunRequest, end: bool) -> Result<i64> {
    if !req.is_us() {
        return if end {
            end_bound_ts(&req.end_date)
        } else {
            start_bound_ts(&req.start_date)
        };
    }
    let date = if end { &req.end_date } else { &req.start_date };
    let normalized = normalize_date(date);
    let time = if end { "235959" } else { "000000" };
    if req.candle_interval()?.is_intraday() {
        let ts = crate::us_session::local_yyyymmdd_hhmmss_to_epoch(&normalized, time);
        if ts <= 0 {
            anyhow::bail!("invalid US ET date/time: {date} {time}");
        }
        return Ok(ts);
    }
    let naive =
        chrono::NaiveDateTime::parse_from_str(&format!("{normalized}{time}"), "%Y%m%d%H%M%S")
            .with_context(|| format!("invalid US date/time: {date} {time}"))?;
    Ok(naive.and_utc().timestamp())
}

pub(crate) fn filter_request_session(
    candles: Vec<Candle>,
    req: &RunRequest,
    interval: CandleInterval,
) -> Vec<Candle> {
    if !req.is_us() || !interval.is_intraday() {
        return candles;
    }
    let selected = req.session_label();
    candles
        .into_iter()
        .filter(|candle| crate::us_session::at(candle.ts).code == selected)
        .collect()
}

fn parse_date_time(date: &str, time: &str) -> Result<i64> {
    let date = normalize_date(date);
    let combined = format!("{date}{time}");
    let naive = chrono::NaiveDateTime::parse_from_str(&combined, "%Y%m%d%H%M%S")
        .with_context(|| format!("invalid date/time: {date} {time}"))?;
    // 국내 분봉 날짜·시각은 KST 벽시계다 — 저장 ts 와 같은 절대 시각 기준으로.
    Ok(crate::candle::kst_naive_to_epoch(naive))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn krus_proven_minute_backing_keeps_market_labels_and_rejects_gaps() {
        use crate::candle_expectations::SlotOutcome;
        use std::collections::BTreeSet;
        for (market, venue, symbol, day_text) in [
            ("kr", "krx", "005930", "2026-01-02"),
            ("us", "us", "AAPL", "2026-01-02"), // EST
            ("us", "us", "AAPL", "2026-07-01"), // EDT
        ] {
            let root = std::env::temp_dir().join(format!("krus-minute-{}", crate::candle_wal::tx_id()));
            let data_root = root.to_str().unwrap();
            let date = chrono::NaiveDate::parse_from_str(day_text, "%Y-%m-%d").unwrap();
            let sessions: &[&str] = if market == "us" { &["daytime", "premarket", "regular", "after"] } else { &["J"] };
            let dir = root.join("shared/market-calendar");
            std::fs::create_dir_all(&dir).unwrap();
            let entries: Vec<_> = if market == "us" {
                vec![crate::candle_expectations::tests::ordinary(market, "regular", date)]
            } else { vec![crate::candle_expectations::tests::ordinary(market, venue, date)] };
            std::fs::write(dir.join("market-ledger.json"), serde_json::to_vec(&serde_json::json!({
                "schema_version": 2, "generated_at": chrono::Utc::now().to_rfc3339(), "entries": entries,
            })).unwrap()).unwrap();
            let req = RunRequest { market: market.into(), venue: Some(venue.into()),
                symbols: vec![symbol.into()], start_date: day_text.into(), end_date: day_text.into(),
                interval: "3m".into(), ..Default::default() };
            let loader = ProvenHistoricalLoader::capture(data_root, &req).unwrap();
            let label = if market == "us" { crate::minute_backing::MinuteLabel::Start } else { crate::minute_backing::MinuteLabel::End };
            let mut expected = BTreeSet::new();
            for session in sessions {
                let SlotOutcome::Available { slots, .. } = loader.expectations.expected_slots(session, date, "1m").unwrap() else { panic!("fixture calendar unavailable: {market}/{session}"); };
                expected.extend(slots.iter().map(|s| if market == "us" { s.ts } else { label.bucket(s.ts_end, 1) }));
            }
            let bars: Vec<_> = expected.iter().map(|ts| Candle::new(*ts, 100., 101., 99., 100., 1.)).collect();
            let path = if market == "us" { root.join(format!("candle-store/us/1m/{symbol}.csv")) }
                else { root.join(format!("candle-store/{venue}/1m/{symbol}.csv")) };
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let encode = |rows: &[Candle]| rows.iter().map(|c| format!("{},100,101,99,100,1\n", c.ts)).collect::<String>();
            std::fs::write(&path, encode(&bars)).unwrap();
            // A base-view slice must not truncate a later full-lookback operand.
            let first_bucket = label.bucket(bars[0].ts, 3);
            let prefix: Vec<_> = bars.iter().copied().take_while(|c| label.bucket(c.ts, 3) == first_bucket).collect();
            assert_eq!(loader.equity(data_root, symbol, "3m", Some(prefix[0].ts), Some(prefix.last().unwrap().ts)).unwrap(),
                crate::minute_backing::aggregate_minutes(&prefix, 3, label));
            assert_eq!(loader.equity(data_root, symbol, "3m", None, None).unwrap(),
                crate::minute_backing::aggregate_minutes(&bars, 3, label));
            for minutes in [1, 3, 60, 120, 240] {
                let tf = format!("{minutes}m");
                let read = || if market == "us" { loader.us(data_root, symbol, &tf, None, None) }
                    else { loader.domestic(data_root, venue, symbol, &tf) };
                if market == "us" && minutes > 60 {
                    assert!(read().unwrap_err().contains("no US backing period"));
                } else {
                    assert_eq!(read().unwrap(), crate::minute_backing::aggregate_minutes(&bars, minutes, label));
                }
            }
            // A new loader sees the changed source generation, not a cached success.
            let mut gap = bars.clone(); gap.remove(2);
            std::fs::write(&path, encode(&gap)).unwrap();
            let error = ProvenHistoricalLoader::capture(data_root, &req).unwrap().equity(data_root, symbol, "3m", None, None).unwrap_err();
            assert!(error.contains("incomplete 1m"), "{market}: {error}");
            // Native rows keep priority even if the 1m base is incomplete.
            let native = path.parent().unwrap().parent().unwrap().join("3m").join(format!("{symbol}.csv"));
            std::fs::create_dir_all(native.parent().unwrap()).unwrap();
            std::fs::write(native, encode(&bars[..1])).unwrap();
            assert_eq!(ProvenHistoricalLoader::capture(data_root, &req).unwrap().equity(data_root, symbol, "3m", None, None).unwrap(), bars[..1]);
            if market == "us" {
                let last = bars.last().unwrap().ts;
                let error = ProvenHistoricalLoader::capture(data_root, &req).unwrap()
                    .us(data_root, symbol, "3m", Some(last), Some(last)).unwrap_err();
                assert!(error.contains("proved store conversion is empty"), "native proof cannot authorize another 1m source: {error}");
            }
            std::fs::write(dir.join("market-ledger.json"), r#"{"schema_version":2,"generated_at":"2026-01-02T00:00:00Z","entries":[]}"#).unwrap();
            let error = ProvenHistoricalLoader::capture(data_root, &req).unwrap().equity(data_root, symbol, "60m", None, None).unwrap_err();
            assert!(error.contains("minute calendar unavailable"), "{market}: {error}");
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[tokio::test]
    async fn f2_krx_loader_rejects_pending_and_legacy_then_unlocks_with_proof() {
        use crate::candle_csv::{sha, Row};
        let root = std::env::temp_dir().join(format!("f2-backtest-{}", crate::candle_wal::tx_id()));
        let _owner = crate::series_ledger_store::test_owner(&root);
        let data_root = root.to_str().unwrap();
        let day = daily_ts("2026-10-23");
        let req = RunRequest { symbols: vec!["005930".into()], start_date: "2026-10-23".into(),
            end_date: "2026-10-23".into(), interval: "1d".into(), ..RunRequest::default() };
        let coordinate = "candle-store/krx/D/005930.csv";
        let path = root.join(coordinate);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut row = Row::legacy(Candle::new(day, 100., 101., 99., 100., 1000.));
        std::fs::write(&path, row.encode()).unwrap();
        assert!(load_candle_map(data_root, &req).await.unwrap_err().to_string().starts_with("KRX_REIMPORT_REQUIRED:"));
        row.source = "kis".into(); row.price_basis = "adjusted".into();
        for (verdict, expected) in [(None, Some("KRX_REIMPORT_REQUIRED:")), (Some(false), Some("KRX_FINALITY_PENDING:")), (Some(true), None)] {
            let content = row.content_hash();
            let proof = crate::candle_provenance::Proof { schema_version: 3, coordinate: coordinate.into(),
                source: "kis".into(), price_basis: "adjusted".into(), provider_proofs: vec![],
                row_content_hashes: vec![content.clone()], krx_finality: verdict.map(|v| [(content, v)].into()) };
            let bytes = serde_json::to_vec(&proof).unwrap(); row.proof_id = sha(&bytes); row.seal();
            let proof_path = crate::candle_provenance::path(data_root, &row.proof_id);
            std::fs::create_dir_all(proof_path.parent().unwrap()).unwrap();
            std::fs::write(proof_path, bytes).unwrap(); std::fs::write(&path, row.encode()).unwrap();
            let loader = ProvenHistoricalLoader::capture(data_root, &req).unwrap();
            let result = loader.domestic(data_root, "krx", "005930", "1d");
            if let Some(code) = expected {
                let reason = result.unwrap_err();
                assert_eq!(reason, format!("{code} 005930: 2026-10-23"));
                let (_, message) = crate::backtest_api::user_error(&reason, crate::backtest_api::ErrorPath::Job);
                assert!(message.contains("005930: 2026-10-23 봉은"));
            }
            else { assert_eq!(result.unwrap()[0].close, 100.); }
        }
        // Referenced proof storage failure differs from an old proof with no verdict.
        let proof_path = crate::candle_provenance::path(data_root, &row.proof_id);
        for corrupt in [false, true] {
            if corrupt { std::fs::write(&proof_path, b"broken proof").unwrap(); }
            else { std::fs::remove_file(&proof_path).unwrap(); }
            let error = ProvenHistoricalLoader::capture(data_root, &req).unwrap()
                .domestic(data_root, "krx", "005930", "1d").unwrap_err();
            assert_eq!(error, "KRX_PROOF_UNAVAILABLE: 005930: 2026-10-23");
            let (_, message) = crate::backtest_api::user_error(&error, crate::backtest_api::ErrorPath::Preflight);
            assert!(message.contains("운영자에게 증명 저장소"));
        }
        // The request's older window does not inherit refusal from a later row.
        let old = Row::legacy(Candle::new(daily_ts("2015-01-02") - 9*3600, 100., 101., 99., 100., 1000.));
        std::fs::write(&path, old.encode() + &Row::legacy(row.candle).encode()).unwrap();
        let old_req = RunRequest { start_date: "2015-01-02".into(), end_date: "2015-01-02".into(), ..req.clone() };
        assert_eq!(load_candle_map(data_root, &old_req).await.unwrap().candles_by_symbol["005930"][0].ts, daily_ts("2015-01-02"));
        // A pre-proof parquet file cannot fill a post-cutoff canonical gap.
        std::fs::write(&path, old.encode()).unwrap();
        let label = format!("{}_{}_{}", req.market_label(), req.venue_label(), req.candle_interval().unwrap().cache_label());
        let cached = cache_file_path(data_root, "005930", &label, &req.start_date, &req.end_date);
        write_candles_parquet(&cached, &[row.candle]).unwrap();
        assert!(load_candle_map(data_root, &req).await.unwrap_err().to_string().starts_with("KRX_REIMPORT_REQUIRED:"));
        for venue in ["nxt", "unified"] {
            let path = root.join(format!("candle-store/{venue}/D/005930.csv"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, Row::legacy(row.candle).encode()).unwrap();
            assert_eq!(ProvenHistoricalLoader::capture(data_root, &req).unwrap().domestic(data_root, venue, "005930", "1d").unwrap().len(), 1);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn n13_f1_missing_authority_is_typed_unavailable_before_store_conversion() {
        let root = std::env::temp_dir().join(format!(
            "n13-f1-missing-authority-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let error = ProvenHistoricalLoader::capture(root.to_str().unwrap(), &RunRequest::default())
            .err()
            .expect("missing authority must fail closed");
        assert!(
            error.starts_with("historical_authority_unavailable:"),
            "{error}"
        );
    }

    #[test]
    fn parquet_round_trip_preserves_candles() {
        let base = std::env::temp_dir().join(format!(
            "open-trading-api-parquet-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        std::fs::create_dir_all(&base).unwrap();
        let path = base.join("sample.parquet");
        let candles = vec![
            Candle::new(1, 10.0, 11.0, 9.0, 10.5, 100.0),
            Candle::new(2, 10.5, 12.0, 10.0, 11.0, 110.0),
        ];

        write_candles_parquet(&path, &candles).unwrap();
        let loaded = read_candles_parquet(&path).unwrap();

        assert_eq!(loaded.len(), candles.len());
        assert_eq!(loaded[0].ts, candles[0].ts);
        assert_eq!(loaded[1].close, candles[1].close);

        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn aggregates_intraday_bars_into_requested_interval() {
        let candles = vec![
            Candle::new(
                parse_date_time("2024-01-02", "090000").unwrap(),
                10.0,
                10.5,
                9.9,
                10.2,
                100.0,
            ),
            Candle::new(
                parse_date_time("2024-01-02", "090100").unwrap(),
                10.2,
                10.8,
                10.1,
                10.7,
                120.0,
            ),
            Candle::new(
                parse_date_time("2024-01-02", "090400").unwrap(),
                10.7,
                11.0,
                10.6,
                10.9,
                90.0,
            ),
            Candle::new(
                parse_date_time("2024-01-02", "090500").unwrap(),
                10.9,
                11.2,
                10.8,
                11.1,
                80.0,
            ),
        ];

        let aggregated = aggregate_candles(&candles, 5);

        assert_eq!(aggregated.len(), 2);
        assert_eq!(aggregated[0].open, 10.0);
        assert_eq!(aggregated[0].high, 11.0);
        assert_eq!(aggregated[0].low, 9.9);
        assert_eq!(aggregated[0].close, 10.9);
        assert_eq!(aggregated[0].volume, 310.0);
        assert_eq!(aggregated[1].close, 11.1);
    }

    #[test]
    fn us_request_bounds_and_session_filter_use_et() {
        let req = RunRequest {
            krx_instruments: crate::backtester::krx_tick::fixture_instruments(),
            market: "us".to_string(),
            session: Some("premarket".to_string()),
            start_date: "2026-07-01".to_string(),
            end_date: "2026-07-01".to_string(),
            interval: "1m".to_string(),
            ..RunRequest::default()
        };
        assert_eq!(
            request_start_bound_ts(&req).unwrap(),
            crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260701", "000000")
        );
        let pre = crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260701", "080000");
        let regular = crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260701", "100000");
        let filtered = filter_request_session(
            vec![
                Candle::new(pre, 1.0, 1.0, 1.0, 1.0, 1.0),
                Candle::new(regular, 2.0, 2.0, 2.0, 2.0, 2.0),
            ],
            &req,
            CandleInterval::Minute(1),
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].ts, pre);
    }

    #[test]
    fn cache_paths_include_interval_label() {
        let path = cache_file_path("/tmp/data", "005930", "15m", "2024-01-01", "2024-01-31");
        assert!(path.ends_with("backtest-cache/005930_15m_20240101_20240131_v2.parquet"));
    }

    /// 일봉 ts 는 **UTC 자정**이다(날짜 표현). `parse_date_time` 은 국내 분봉
    /// 경계용이라 KST 오프셋을 적용하므로 여기에 쓰면 안 된다 — 쓰면 날짜가
    /// 전날로 밀려 주/월 집계 경계가 어긋난다.
    fn daily_ts(ymd: &str) -> i64 {
        chrono::NaiveDate::parse_from_str(ymd, "%Y-%m-%d")
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp()
    }

    #[test]
    fn aggregates_daily_bars_into_weekly_monthly_and_yearly() {
        let candles = vec![
            Candle::new(daily_ts("2024-01-29"), 10.0, 11.0, 9.5, 10.5, 100.0),
            Candle::new(daily_ts("2024-01-30"), 10.5, 12.0, 10.0, 11.5, 110.0),
            Candle::new(daily_ts("2024-02-01"), 11.5, 13.0, 11.0, 12.5, 120.0),
            Candle::new(daily_ts("2025-01-02"), 12.5, 14.0, 12.0, 13.5, 130.0),
        ];

        let weekly = aggregate_calendar_candles(&candles, CandleInterval::Weekly);
        let monthly = aggregate_calendar_candles(&candles, CandleInterval::Monthly);
        let yearly = aggregate_calendar_candles(&candles, CandleInterval::Yearly);

        assert_eq!(weekly.len(), 2);
        assert_eq!(monthly.len(), 3);
        assert_eq!(yearly.len(), 2);
        assert_eq!(monthly[0].high, 12.0);
        assert_eq!(monthly[0].close, 11.5);
        assert_eq!(yearly[0].high, 13.0);
        assert_eq!(yearly[0].close, 12.5);
    }
}

#[cfg(test)]
#[path = "u28c_tests.rs"]
mod u28c_tests;

/// SPL replay execution clock: the existing calendar engine owns shortened bars
/// and period settlement. Never infer completion as label + nominal duration.
pub(crate) fn prepare_bar_settlements(
    data_root: &str,
    req: &RunRequest,
    candles: &HashMap<String, Vec<Candle>>,
    plan: Option<&crate::graph_runtime::model::RuntimeGraphPlan>,
) -> Result<RunRequest, String> {
    // Daily-buy accounting and wall-clock risk policy consume confirmed completion instants.
    if plan.is_none_or(|p| p.risk.max_daily_buys_per_symbol.is_none() && !(req.is_us() && p.risk.policy.needs_clock())) {
        return Ok(req.clone());
    }
    let (engine, _) = crate::series_fetch::freshness::load_proven(data_root)?;
    let mut prepared = req.clone();
    prepared.bar_settlements = calendar_bar_settlements(&engine, chrono::Utc::now(), req, candles)?;
    Ok(prepared)
}

pub(super) fn calendar_bar_settlements<C: crate::candle_expectations::Calendar>(
    engine: &crate::candle_expectations::ExpectationEngine<C>,
    as_of: chrono::DateTime<chrono::Utc>,
    req: &RunRequest,
    candles: &HashMap<String, Vec<Candle>>,
) -> Result<std::collections::BTreeMap<i64, i64>, String> {
    use crate::candle_expectations::{DateRange, PeriodOutcome, PeriodState, SlotOutcome};
    let interval = req.candle_interval().map_err(|e| e.to_string())?;
    let session = req.session.as_deref().ok_or("RISK_POLICY_UNRESOLVED: settlement requires session")?;
    let mut result = std::collections::BTreeMap::new();
    let labels = candles.values().flatten().map(|c| c.ts).collect::<std::collections::BTreeSet<_>>();
    let mut by_date = std::collections::BTreeMap::<chrono::NaiveDate, Vec<i64>>::new();
    for label in labels {
        let utc = chrono::DateTime::from_timestamp(label, 0).ok_or("invalid bar label")?;
        let date = if interval.is_intraday() {
            crate::series_fetch::freshness::trading_date(session, utc, true)?
        } else if !req.is_us() && !matches!(interval, CandleInterval::Daily) {
            // Domestic W/M/Y replay already uses calendar settlement instants.
            chrono::DateTime::from_timestamp(domestic_visibility_label(&req.interval, label), 0).ok_or("invalid period")?.date_naive()
        } else { utc.date_naive() };
        by_date.entry(date).or_default().push(label);
    }
    for (date, labels) in by_date {
        let mut expected = std::collections::BTreeMap::new();
        if interval.is_intraday() {
            if let SlotOutcome::Available { slots, .. } = engine.expected_slots(session, date, &req.interval).map_err(|e| e.to_string())? {
                for slot in slots.into_iter().filter(|s| s.settled_at <= as_of.timestamp()) {
                    // LS and normalized KIS domestic minutes are interval-end labelled.
                    let label = if req.is_us() { slot.ts } else {
                        // Same right-closed grid as aggregate_stored_minutes, including
                        // partial final buckets (15:19..15:20 -> 15:21 for 3m).
                        let CandleInterval::Minute(minutes) = interval else { unreachable!() };
                        let width = i64::from(minutes) * 60;
                        (slot.ts_end - 1).div_euclid(width) * width + width
                    };
                    expected.insert(label, slot.settled_at);
                }
            }
        } else {
            let tf = match interval { CandleInterval::Daily => "D", CandleInterval::Weekly => "W", CandleInterval::Monthly => "M", CandleInterval::Yearly => "Y", _ => unreachable!() };
            let venue = if req.is_us() { "us".to_string() } else { req.venue_label() };
            if let PeriodOutcome::Available { periods, .. } = engine.expected_periods(session, &venue, tf, DateRange { start: date, end: date, as_of }).map_err(|e| e.to_string())? {
                for period in periods.into_iter().filter(|p| p.state == PeriodState::Closed) {
                    expected.insert(period.physical_ts, period.settlement_at);
                    expected.insert(period.settlement_at, period.settlement_at);
                }
            }
        }
        for label in labels {
            let settled = expected.get(&label).ok_or_else(|| format!("RISK_POLICY_UNRESOLVED: bar_settlements[{label}]: calendar completion unavailable"))?;
            result.insert(label, *settled);
        }
    }
    Ok(result)
}
