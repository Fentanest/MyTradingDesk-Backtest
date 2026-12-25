//! Backtest market-data loading.
//!
//! Canonical rows and file generations bind each run; calendar evidence does
//! not authorize data use. Calculation availability follows the shared clock.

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
use crate::c1_preparation::preparation::{self, Coordinate, PrerollDiagnostic};

use super::{CandleInterval, RunRequest};

struct BacktestBackfillUnavailable;

impl crate::historical_reader::BackfillSink for BacktestBackfillUnavailable {
    fn submit(&self, _request: crate::historical_reader::BackfillRequest) -> Result<(), String> {
        Err("historical_authority_unavailable: backtest loader has no durable backfill sink".into())
    }
}

/// Canonical file generations remain fixed for one backtest read.
pub(super) struct ProvenHistoricalLoader {
    cache: crate::historical_reader::HistoricalCandleCache,
    snapshot: crate::historical_reader::HistoricalReadSnapshot,
    as_of: chrono::DateTime<chrono::Utc>,
    request: RunRequest,
    request_start: i64,
    request_end: i64,
    data_warnings: std::sync::Mutex<Vec<String>>,
    basis_changes: Vec<crate::basis_change::ActiveBasisChange>,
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

/// Probe-side US identity resolution. `Legacy` keeps the pre-migration read;
/// `Unavailable` is the LEAN 2B-2 empty result for a life that cannot serve the
/// request; `ById` carries the single resolved coordinate.
enum UsProbeCoordinate {
    Legacy,
    Unavailable,
    ById(crate::us_ticker_identity::coords::ResolvedUsCoordinate),
}

/// Market data, not separate loader pipelines. Raw adapters retain each store's
/// codec and provider labels. Visibility is an explicit input:
/// W/M/Y use calculation instants; raw date labels remain the daily view.
struct EquityStoreInputs {
    label: crate::minute_backing::MinuteLabel,
    allow_1m_fallback: bool,
    backing_error: fn(&HistoricalSeriesSpec<'_>) -> String,
}

fn equity_store_inputs(market: &str) -> Result<EquityStoreInputs, String> {
    use crate::minute_backing::MinuteLabel;
    match market {
        "krx" | "nxt" | "unified" => {},
        "us" => return Ok(EquityStoreInputs {
            label: MinuteLabel::Start,
            allow_1m_fallback: false,
            backing_error: |spec| format!("historical_data_unavailable: no US backing period for {}/{}", spec.symbol, spec.timeframe),
        }),
        _ => return Err("historical_data_unavailable: unsupported minute axis".into()),
    }
    Ok(EquityStoreInputs {
        label: MinuteLabel::End,
        allow_1m_fallback: true,
        backing_error: |spec| format!("historical_data_unavailable: unsupported timeframe {}", spec.timeframe),
    })
}

/// Convert verified rows of one physical key into the requested period view.
/// Only KR daily-family rows and legacy-layout US daily-family rows reach here
/// with work to do; minute rows keep their provider labels.
fn convert_verified(
    key: &crate::historical_reader::HistoricalKey,
    from_ts: Option<i64>,
    to_ts: Option<i64>,
    verified: Vec<Candle>,
) -> Result<Vec<Candle>, String> {
    let period = key.timeframe.as_str();
    if key.asset == crate::historical_reader::AssetClass::EquityUs
        && crate::candle_store::minute_ncnt(period).is_none()
    {
        let mut rows = verified;
        for row in &mut rows {
            row.ts = crate::candle_store::normalize_daily_ts(row.ts);
        }
        rows.retain(|c| from_ts.is_none_or(|ts| c.ts >= ts) && to_ts.is_none_or(|ts| c.ts <= ts));
        return Ok(crate::candle_store::collapse_daily_rows(rows, period));
    }
    Ok(crate::candle_store::collapse_daily_rows(verified, period))
}

impl ProvenHistoricalLoader {
    pub(super) fn capture(
        data_root: &str,
        req: &RunRequest,
        cache: &crate::historical_reader::HistoricalCandleCache,
    ) -> Result<Self, String> {
        let authority = crate::historical_reader::HistoricalAuthorityProof::capture(data_root)?;
        let snapshot = crate::historical_reader::HistoricalReadSnapshot::new(authority);
        Ok(Self {
            cache: cache.clone(),
            snapshot,
            as_of: chrono::Utc::now(),
            request: req.clone(),
            request_start: request_start_bound_ts(req).map_err(|e| e.to_string())?,
            request_end: request_end_bound_ts(req).map_err(|e| e.to_string())?,
            data_warnings: std::sync::Mutex::new(Vec::new()),
            basis_changes: crate::basis_change::load_active_changes(data_root),
        })
    }

    /// One verified disk read per physical key. `transform` receives the rows
    /// already validated by `read_required_verified` (row shape, v2 codec hash,
    /// strictly increasing timestamps); no second read of the same file exists.
    fn load(
        &self,
        data_root: &str,
        key: crate::historical_reader::HistoricalKey,
        view: String,
        transform: impl FnOnce(Vec<Candle>) -> Result<Vec<Candle>, String>,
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
                    let direct_us = key.asset == crate::historical_reader::AssetClass::EquityUs
                        && (crate::candle_store::minute_ncnt(&key.timeframe).is_some()
                            || key.physical_id.is_some());
                    let verified = crate::historical_reader::read_required_verified(
                        data_root, key, &BacktestBackfillUnavailable,
                    ).map_err(|error| format!("historical_data_unavailable: {error}"))?;
                    if verified.iter().any(|row| chrono::DateTime::from_timestamp(row.ts, 0).is_none()) {
                        return Err("historical_data_unavailable: invalid candle timestamp".into());
                    }
                    if direct_us {
                        // Direct minute rows and every `by-id` period carry the
                        // required start labels; session/range selection stays with the caller.
                        return Ok(verified);
                    }
                    let candles = transform(verified)?;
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

    /// Apply the selected market visibility input after the shared proven read.
    /// Cached candles retain provider labels and physical file generations.
    pub(super) fn period_visibility(
        &self,
        venue: &str,
        timeframe: &str,
        candles: Vec<Candle>,
    ) -> Result<Vec<Candle>, String> {
        period_visibility(self.as_of, venue, timeframe, candles, self.request_end)
    }

    pub(super) fn select_rows(
        &self, candles: Vec<Candle>, market: &str, symbol: &str, timeframe: &str, target: &str, required: usize,
    ) -> Result<(Vec<Candle>, PrerollDiagnostic, Option<i64>), String> {
        let coordinate = Coordinate {
            market: market.into(), symbol: symbol.into(), timeframe: timeframe.into(),
            session: if market == "us" {
                "regular".into()
            } else if market == "krx" { "J".into() } else { self.request.session_label() },
            target: target.into(),
        };
        let index = crate::series_fetch::index_target_spec(target).is_some();
        let available = candles.iter().map(|c| preparation::availability(c.ts, market, timeframe, market != "us" && !index))
            .collect::<Result<Vec<_>, _>>()?;
        let selection = preparation::select(
            &available, self.request_start, self.request_end, self.as_of.timestamp(), required, coordinate,
        )?;
        let first_preroll = (selection.diagnostic.acquired_preroll_bars > 0)
            .then(|| candles[selection.range.start].ts);
        let rows = candles.into_iter().skip(selection.range.start).take(selection.range.len()).collect();
        let rows = self.period_visibility(market, timeframe, rows)?;
        Ok((rows, selection.diagnostic, first_preroll))
    }

    pub(super) fn prepared_equity(
        &self, root: &str, symbol: &str, timeframe: &str, target: &str, required: usize,
    ) -> Result<(Vec<Candle>, PrerollDiagnostic), String> {
        let market = if self.request.is_us() { "us".into() } else { self.request.venue_label() };
        let asset = if self.request.is_us() { crate::historical_reader::AssetClass::EquityUs }
            else { crate::historical_reader::AssetClass::EquityKr };
        let spec = HistoricalSeriesSpec {
            asset, market: &market, symbol, timeframe, from_ts: None, to_ts: None,
        };
        let (raw, period, generation) = self.read_historical_series(root, spec)?;
        let (rows, diagnostic, first_preroll) = self.select_rows(raw, &market, symbol, timeframe, target, required)?;
        self.observe(root, symbol, &period, &generation, first_preroll)?;
        self.observe_basis_change(&market, symbol, &period);
        Ok((rows, diagnostic))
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

    pub(super) fn optional_equity(
        &self, root: &str, symbol: &str, timeframe: &str,
    ) -> Result<Vec<Candle>, String> {
        let market=if self.request.is_us(){"us".into()}else{self.request.venue_label()};
        let inputs=equity_store_inputs(&market)?;
        let Some(period) = crate::store_timeframe::backtest_backing_period(timeframe, inputs.allow_1m_fallback) else {
            return Ok(vec![]);
        };
        let probe = self.us_probe_coordinate(root, symbol)?;
        if matches!(probe, UsProbeCoordinate::Unavailable) {
            return Ok(vec![]);
        }
        let mut key = crate::historical_reader::HistoricalKey {
            asset: if self.request.is_us() { crate::historical_reader::AssetClass::EquityUs } else { crate::historical_reader::AssetClass::EquityKr },
            market,
            symbol: if self.request.is_us() { symbol.to_ascii_uppercase() } else { symbol.into() },
            timeframe: period,
            physical_id: None,
            identity_map_revision: None,
        };
        if let UsProbeCoordinate::ById(resolved) = &probe {
            key.physical_id = Some(resolved.security_key().as_str().to_owned());
            key.identity_map_revision = Some(resolved.identity_map_revision);
        }
        if crate::historical_reader::read_optional(root, key, true).map_err(|e| e.to_string())?.is_none() {
            return Ok(vec![]);
        }
        self.equity(root,symbol,timeframe,None,None)
    }

    /// Native candle timestamps define their own buckets. Read only their
    /// labels through the same historical snapshot, including the current label;
    /// final OHLCV is never used to construct a forming value.
    pub(super) fn native_minute_labels(&self, root: &str, symbol: &str, timeframe: &str) -> Result<Vec<i64>, String> {
        let market = if self.request.is_us() { "us".into() } else { self.request.venue_label() };
        equity_store_inputs(&market)?;
        let spec = HistoricalSeriesSpec {asset:if self.request.is_us() {crate::historical_reader::AssetClass::EquityUs} else {crate::historical_reader::AssetClass::EquityKr},
            market:&market,symbol,timeframe,from_ts:None,to_ts:None};
        let probe = self.us_probe_coordinate(root, symbol)?;
        if matches!(probe, UsProbeCoordinate::Unavailable) {
            return Ok(vec![]);
        }
        let mut key = crate::historical_reader::HistoricalKey {asset:spec.asset,market:market.clone(),symbol:symbol.to_ascii_uppercase(),timeframe:timeframe.into(), physical_id: None, identity_map_revision: None };
        if let UsProbeCoordinate::ById(resolved) = &probe {
            key.physical_id = Some(resolved.security_key().as_str().to_owned());
            key.identity_map_revision = Some(resolved.identity_map_revision);
        }
        if crate::historical_reader::read_optional(root,key.clone(),true).map_err(|e|e.to_string())?.is_none(){return Ok(vec![]);}
        let (rows,_) = self.load(root,key.clone(),format!("backtest:native-labels:{timeframe}"),|verified| convert_verified(&key, spec.from_ts, spec.to_ts, verified))?;
        let rows = if let UsProbeCoordinate::ById(resolved) = &probe {
            classify_by_id_rows(root, &resolved.record, timeframe, rows)?
        } else {
            rows
        };
        Ok(filter_backtest_minutes(rows,&self.request,CandleInterval::Minute(crate::candle_store::minute_ncnt(timeframe).unwrap_or(1))).iter().map(|row|row.ts).collect())
    }

    /// Probe-side US coordinate. `Unavailable` is the LEAN 2B-2 contract for an
    /// absent/closed-before-request life; conflicts, ambiguity and map/layout
    /// damage stay fail-closed. Probes never record result warnings.
    fn us_probe_coordinate(
        &self,
        root: &str,
        symbol: &str,
    ) -> Result<UsProbeCoordinate, String> {
        use crate::us_ticker_identity::coords::{self, UsStoreLayout};
        if !self.request.is_us() {
            return Ok(UsProbeCoordinate::Legacy);
        }
        match coords::detect_layout(root).map_err(|error| format!("{error:#}"))? {
            UsStoreLayout::ByIdV1 { .. } => {}
            UsStoreLayout::LegacyV0 | UsStoreLayout::Empty => {
                return Ok(UsProbeCoordinate::Legacy)
            }
        }
        let (start, end) = self.request_dates()?;
        match coords::resolve_us_coordinate(root, symbol, None, start, end) {
            Ok(resolved) => Ok(UsProbeCoordinate::ById(resolved)),
            Err(error)
                if error.code().contains("no_active_ticker_lifecycle")
                    || error
                        .code()
                        .contains("prior_ticker_lifecycle_unregistered") =>
            {
                Ok(UsProbeCoordinate::Unavailable)
            }
            Err(error) => Err(error.to_string()),
        }
    }

    fn request_dates(&self) -> Result<(chrono::NaiveDate, chrono::NaiveDate), String> {
        let parse = |raw: &str| {
            chrono::NaiveDate::parse_from_str(&normalize_date(raw), "%Y%m%d")
                .map_err(|error| format!("historical_data_unavailable: invalid date {raw}: {error}"))
        };
        Ok((parse(&self.request.start_date)?, parse(&self.request.end_date)?))
    }

    fn load_historical_series(
        &self, data_root: &str, spec: HistoricalSeriesSpec<'_>,
    ) -> Result<Vec<Candle>, String> {
        let market = spec.market;
        let symbol = spec.symbol;
        let timeframe = spec.timeframe;
        let (raw, period, generation) = self.read_historical_series(data_root, spec)?;
        self.observe(data_root, symbol, &period, &generation, None)?;
        self.observe_basis_change(market, symbol, &period);
        self.period_visibility(market, timeframe, raw)
    }

    fn read_historical_series(
        &self, data_root: &str, spec: HistoricalSeriesSpec<'_>,
    ) -> Result<(Vec<Candle>, String, crate::historical_reader::HistoricalGeneration), String> {
        use crate::us_ticker_identity::coords::{self, UsStoreLayout};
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
        let period = crate::store_timeframe::backtest_backing_period(spec.timeframe, inputs.allow_1m_fallback)
            .ok_or_else(|| (inputs.backing_error)(&spec))?;
        let mut key = crate::historical_reader::HistoricalKey {
            asset: spec.asset, market: spec.market.into(), symbol: spec.symbol.into(), timeframe: period.clone(),
            physical_id: None,
            identity_map_revision: None,
        };
        // One fail-closed coordinate resolution at entry. An `ByIdV1` store never
        // reads the legacy `{symbol}.csv` nor a `backtest-cache` parquet.
        let resolved = if spec.asset == crate::historical_reader::AssetClass::EquityUs {
            match coords::detect_layout(data_root).map_err(|error| format!("{error:#}"))? {
                UsStoreLayout::ByIdV1 { .. } => {
                    let (start_date, end_date) = self.identity_window(&spec, &period)?;
                    let resolved = coords::resolve_us_coordinate(
                        data_root,
                        spec.symbol,
                        None,
                        start_date,
                        end_date,
                    )
                    .map_err(|error| error.to_string())?;
                    if resolved
                        .warnings
                        .contains(&coords::ResolveWarning::HistoricalLifecycleSelected)
                    {
                        // §3-1 Case 3: a registered closed life that was never
                        // stored is not a generic miss.
                        let path = coords::by_id_csv_path(
                            data_root,
                            &period,
                            resolved.security_key(),
                        )
                        .map_err(|error| format!("{error:#}"))?;
                        let stored = std::fs::metadata(&path).is_ok_and(|meta| meta.len() > 0);
                        if !stored {
                            return Err(
                                "historical_data_unavailable: ticker_lifecycle_unproven".into(),
                            );
                        }
                    }
                    self.record_identity_warnings(&resolved);
                    key.physical_id = Some(resolved.security_key().as_str().to_owned());
                    key.identity_map_revision = Some(resolved.identity_map_revision);
                    Some(resolved)
                }
                UsStoreLayout::LegacyV0 | UsStoreLayout::Empty => None,
            }
        } else {
            None
        };
        // Every ranged conversion has a distinct view. A bounded base load
        // cannot satisfy an unbounded auxiliary load of the same physical key.
        let view_prefix = match spec.asset {
            crate::historical_reader::AssetClass::EquityUs => "backtest:equity-us".to_string(),
            _ => format!("backtest:equity-kr:{}", spec.market),
        };
        let view = format!("{view_prefix}:{}:{:?}:{:?}", spec.timeframe, spec.from_ts, spec.to_ts);
        let us_direct_minutes = spec.market == "us" && crate::candle_store::minute_ncnt(spec.timeframe).is_some();
        let (mut raw, generation) = self.load(data_root, key.clone(), view, |verified| {
            if let Some(minutes) = crate::candle_store::minute_ncnt(spec.timeframe).filter(|m| *m > 1 && period == "1m") {
                // Aggregate the very same verified canonical key rows, never a
                // second read or a timeframe chosen independently.
                let mut base = verified;
                base.retain(|c| spec.from_ts.is_none_or(|ts| c.ts >= ts) && spec.to_ts.is_none_or(|ts| c.ts <= ts));
                Ok(crate::minute_backing::aggregate_minutes(&base, minutes, inputs.label))
            } else {
                convert_verified(&key, spec.from_ts, spec.to_ts, verified)
            }
        }).map_err(|error| {
            if us_direct_minutes {
                format!("historical_data_unavailable: direct {period} input for {}: {error}", spec.symbol)
            } else {
                error
            }
        })?;
        if let Some(resolved) = &resolved {
            raw = filter_by_id_rows(data_root, resolved, &period, raw, spec.from_ts.is_some())?;
            raw.retain(|row| {
                spec.from_ts.is_none_or(|ts| row.ts >= ts)
                    && spec.to_ts.is_none_or(|ts| row.ts <= ts)
            });
            if crate::candle_store::minute_ncnt(&period).is_none() {
                raw = crate::candle_store::collapse_daily_rows(raw, &period);
            }
        }
        if us_direct_minutes {
            // The source was verified. Session and range selection may legitimately be empty.
            raw.retain(|row| spec.from_ts.is_none_or(|ts| row.ts >= ts) && spec.to_ts.is_none_or(|ts| row.ts <= ts));
            raw = filter_backtest_minutes(raw, &self.request, CandleInterval::Minute(crate::candle_store::minute_ncnt(&period).unwrap_or(1)));
        }
        Ok((raw, period, generation))
    }

    /// The request window handed to the single US coordinate resolver.
    fn identity_window(
        &self,
        spec: &HistoricalSeriesSpec<'_>,
        period: &str,
    ) -> Result<(chrono::NaiveDate, chrono::NaiveDate), String> {
        let request_date = |raw: &str| {
            chrono::NaiveDate::parse_from_str(&normalize_date(raw), "%Y%m%d")
                .map_err(|error| format!("historical_data_unavailable: invalid date {raw}: {error}"))
        };
        let start = match spec.from_ts {
            Some(ts) => us_row_date(period, ts)
                .ok_or_else(|| "historical_data_unavailable: invalid start timestamp".to_string())?,
            None => request_date(&self.request.start_date)?,
        };
        let end = match spec.to_ts {
            Some(ts) => us_row_date(period, ts)
                .ok_or_else(|| "historical_data_unavailable: invalid end timestamp".to_string())?,
            None => request_date(&self.request.end_date)?,
        };
        Ok((start, end))
    }

    /// BT #150: the physical equity coordinate was actually used by this
    /// backtest. Emit the shared cross-engine warning if its checkpoint still
    /// carries an active basis mismatch.
    fn observe_basis_change(&self, market: &str, symbol: &str, period: &str) {
        let us = market.eq_ignore_ascii_case("us");
        let storage_market = if us { "us" } else { "kr" };
        let venue = if us {
            "us"
        } else {
            crate::candle_store::normalize_venue(market)
        };
        let symbol = if us {
            symbol.to_ascii_uppercase()
        } else {
            symbol.to_string()
        };
        let Some(item) = self.basis_changes.iter().find(|item| {
            item.market == storage_market
                && item.venue == venue
                && item.symbol == symbol
                && item.period == period
        }) else {
            return;
        };
        let warning = crate::basis_change::warning_text(item);
        let mut guard = self.data_warnings.lock().unwrap();
        if !guard.contains(&warning) {
            guard.push(warning);
        }
    }

    fn record_identity_warnings(&self, resolved: &crate::us_ticker_identity::coords::ResolvedUsCoordinate) {
        use crate::us_ticker_identity::coords::ResolveWarning;
        let mut guard = self.data_warnings.lock().unwrap();
        for warning in &resolved.warnings {
            let code = match warning {
                ResolveWarning::LifecycleClipped => format!(
                    "{}: prior_lifecycle_registered={}",
                    warning.code(),
                    resolved.prior_lifecycle_registered
                ),
                other => other.code().to_string(),
            };
            if !guard.contains(&code) {
                guard.push(code);
            }
        }
    }

    pub(super) fn take_data_warnings(&self) -> Vec<String> {
        std::mem::take(&mut *self.data_warnings.lock().unwrap())
    }

    fn observe(
        &self, data_root: &str, symbol: &str, period: &str,
        generation: &crate::historical_reader::HistoricalGeneration, first_preroll: Option<i64>,
    ) -> Result<(), String> {
        if let Some(context) = &self.request.provider_gap_context {
            context.observe(data_root, &self.request, &symbol.to_ascii_uppercase(), period, generation, first_preroll)
                .map_err(|_| "provider_gap_state_unavailable: backing proof unavailable".to_string())?;
        }
        Ok(())
    }
}

/// Read-time row attribution plus the resolved effective window. Keep only
/// `Keep` rows inside `[effective_start, effective_end]`; the caller folds
/// W/M/Y buckets after applying the optional range, like the legacy US reader.
fn filter_by_id_rows(
    data_root: &str,
    resolved: &crate::us_ticker_identity::coords::ResolvedUsCoordinate,
    period: &str,
    raw: Vec<Candle>,
    clip_start: bool,
) -> Result<Vec<Candle>, String> {
    use crate::us_ticker_identity::coords::{self, RowAttribution};
    let mut kept = Vec::with_capacity(raw.len());
    for candle in raw {
        match coords::classify_row_for_record(data_root, &resolved.record, period, &candle)
            .map_err(|error| format!("{error:#}"))?
        {
            RowAttribution::Keep => {}
            RowAttribution::Quarantine(_) => continue,
        }
        let Some(date) = us_row_date(period, candle.ts) else {
            continue;
        };
        // An unbounded prepared-equity read keeps the same proven life's
        // pre-request warmup bars; only an explicit window clips its start.
        if clip_start && date < resolved.effective_start {
            continue;
        }
        if date > resolved.effective_end {
            continue;
        }
        kept.push(candle);
    }
    Ok(kept)
}

/// Probe reads keep only rows the resolved life owns; they never expose
/// pre-listing, post-delisting or synthetic rows as native labels.
fn classify_by_id_rows(
    data_root: &str,
    record: &crate::us_ticker_identity::identity_map::IdentityRecord,
    period: &str,
    raw: Vec<Candle>,
) -> Result<Vec<Candle>, String> {
    use crate::us_ticker_identity::coords::{self, RowAttribution};
    let mut kept = Vec::with_capacity(raw.len());
    for candle in raw {
        if matches!(
            coords::classify_row_for_record(data_root, record, period, &candle)
                .map_err(|error| format!("{error:#}"))?,
            RowAttribution::Keep
        ) {
            kept.push(candle);
        }
    }
    Ok(kept)
}
/// Daily/period labels are UTC dates; minute rows use the ET date
/// (project-contracts rule 13), matching `coords::classify_row_for_record`.
fn us_row_date(period: &str, ts: i64) -> Option<chrono::NaiveDate> {
    let time = chrono::DateTime::from_timestamp(ts, 0)?;
    Some(if crate::candle_store::minute_ncnt(period).is_some() {
        use chrono::TimeZone;
        chrono_tz::America::New_York
            .timestamp_opt(ts, 0)
            .single()?
            .date_naive()
    } else {
        time.date_naive()
    })
}

fn period_visibility(
    as_of: chrono::DateTime<chrono::Utc>,
    venue: &str,
    timeframe: &str,
    candles: Vec<Candle>,
    end: i64,
) -> Result<Vec<Candle>, String> {
    let period = crate::historical_reader::normalize_timeframe(timeframe);
    let limit = as_of.timestamp().min(end);
    let mut visible = Vec::with_capacity(candles.len());
    for mut candle in candles {
        let settled = preparation::availability(candle.ts, venue, timeframe, venue != "us")?;
        if settled > limit { continue; }
        if matches!(period.as_str(), "W" | "M" | "Y") { candle.ts = settled; }
        visible.push(candle);
    }
    Ok(visible)
}

/// Recover the canonical domestic date label from the calculation instant.
pub(super) fn domestic_visibility_label(timeframe: &str, ts: i64) -> i64 {
    let date = chrono::DateTime::from_timestamp(ts, 0)
        .expect("validated period instant")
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
    pub preroll_diagnostics: Vec<PrerollDiagnostic>,
    /// Identity/lifecycle warnings produced while resolving this load.
    pub data_warnings: Vec<String>,
}

#[cfg(test)]
pub async fn load_candle_map(data_root: &str, req: &RunRequest) -> Result<CandleLoadSummary> {
    load_candle_map_with_cache(
        data_root,
        req,
        &preparation::Requirements::default(),
        &crate::historical_reader::HistoricalCandleCache::new(),
    )
}

/// Async compatibility wrapper for older unit callers; the body is synchronous.
#[allow(dead_code)]
pub(crate) async fn load_candle_map_with_requirements(
    data_root: &str, req: &RunRequest, requirements: &preparation::Requirements,
) -> Result<CandleLoadSummary> {
    load_candle_map_with_cache(
        data_root,
        req,
        requirements,
        &crate::historical_reader::HistoricalCandleCache::new(),
    )
}

/// Uses the caller's shared historical candle cache so one backtest reuses
/// already-loaded series instead of allocating a per-request cache.
pub(crate) fn load_candle_map_with_cache(
    data_root: &str,
    req: &RunRequest,
    requirements: &preparation::Requirements,
    cache: &crate::historical_reader::HistoricalCandleCache,
) -> Result<CandleLoadSummary> {
    let mut summary = CandleLoadSummary::default();
    let candle_interval = req.candle_interval()?;
    let us_by_id = req.is_us()
        && matches!(
            crate::us_ticker_identity::coords::detect_layout(data_root)
                .map_err(anyhow::Error::msg)?,
            crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }
        );
    let proven = ProvenHistoricalLoader::capture(data_root, req, cache).map_err(anyhow::Error::msg)?;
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
    // 미장 분봉은 직접 적재된 원천만 소비한다. 기존 parquet 조회는 그 밖의 경로에 한한다.
    let store_tf = match candle_interval {
        CandleInterval::Daily => "1d".to_string(),
        CandleInterval::Weekly => "1w".to_string(),
        CandleInterval::Monthly => "1mo".to_string(),
        CandleInterval::Yearly => "1y".to_string(),
        CandleInterval::Minute(m) => format!("{m}m"),
    };
    let required = requirements.series("self", &store_tf);
    for symbol in &req.symbols {
        let (stored, diagnostic) = proven.prepared_equity(data_root, symbol, &store_tf, "self", required)
            .map_err(anyhow::Error::msg)?;
        if !stored.is_empty() {
            summary.request_signal_count += stored.len() - diagnostic.acquired_preroll_bars;
            summary.preroll_diagnostics.push(diagnostic);
            summary.cache_hits += 1;
            summary.candles_by_symbol.insert(symbol.clone(), stored);
            continue;
        }
        if candle_interval.is_intraday() {
            // The canonical minute source was read successfully but selected no
            // rows for this symbol. Never fall back to legacy per-period parquet
            // (single-source contract); keep iterating so other symbols and the
            // request-wide provider-gap classification still run.
            summary.cache_misses += 1;
            summary.preroll_diagnostics.push(diagnostic);
            continue;
        }
        if us_by_id {
            // `us_by_id_v1` has one physical series per security key. The legacy
            // `backtest-cache` parquet is never a fallback.
            summary.cache_misses += 1;
            summary.preroll_diagnostics.push(diagnostic);
            continue;
        }
        let cache_path = cache_file_path(
            data_root,
            symbol,
            &interval_label,
            &req.start_date,
            &req.end_date,
        );
        if !cache_path.exists() {
            summary.cache_misses += 1;
            summary.preroll_diagnostics.push(diagnostic);
            // The canonical source was readable. A zero-signal request must
            // reach the existing provider-gap classification below.
            continue;
        }
        // Legacy parquet labels must not expose a period before its calculation clock.
        if !req.is_us()
            && matches!(
                candle_interval,
                CandleInterval::Weekly | CandleInterval::Monthly | CandleInterval::Yearly
            )
        {
            anyhow::bail!("historical_data_unavailable: {symbol} {store_tf} has no settled bars in the requested window; domestic period parquet is not admissible");
        }
        let candles = read_candles_parquet(&cache_path)
            .with_context(|| format!("read cache: {}", cache_path.display()))?;
        if candles.is_empty() {
            std::fs::remove_file(&cache_path).ok();
            summary.cache_misses += 1;
        } else {
            summary.cache_hits += 1;
        }
        let market = if req.is_us() {"us".to_string()} else {req.venue_label()};
        let (candles, diagnostic, _) = proven.select_rows(candles, &market, symbol, &store_tf, "self", required)
            .map_err(anyhow::Error::msg)?;
        summary.request_signal_count += candles.len() - diagnostic.acquired_preroll_bars;
        summary.preroll_diagnostics.push(diagnostic);
        summary.candles_by_symbol.insert(symbol.clone(), candles);
    }

    if let Some(context) = &req.provider_gap_context { context.set_signal_count(summary.request_signal_count); }
    summary.data_warnings = proven.take_data_warnings();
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

    // Same row invariants as the canonical CSV reader (`historical_reader::parse_row`).
    for (index, c) in candles.iter().enumerate() {
        let finite = [c.open, c.high, c.low, c.close, c.volume].into_iter().all(f64::is_finite);
        let valid = c.ts > 0
            && chrono::DateTime::from_timestamp(c.ts, 0).is_some()
            && finite
            && c.open > 0.0 && c.high > 0.0 && c.low > 0.0 && c.close > 0.0
            && c.low <= c.high
            && c.volume >= 0.0
            && (c.volume == 0.0 || (c.low <= c.open.min(c.close) && c.high >= c.open.max(c.close)));
        if !valid {
            anyhow::bail!(
                "historical_data_unavailable: invalid parquet candle row {} in {}",
                index + 1,
                path.display()
            );
        }
    }

    candles.sort_by_key(|candle| candle.ts);
    Ok(candles)
}

fn normalize_date(input: &str) -> String {
    input.replace('-', "")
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
        if !req.candle_interval()?.is_intraday() {
            let date = if end { &req.end_date } else { &req.start_date };
            let date = chrono::NaiveDate::parse_from_str(&normalize_date(date), "%Y%m%d")?;
            let time = if end { (23, 59, 59) } else { (0, 0, 0) };
            return Ok(date.and_hms_opt(time.0, time.1, time.2).unwrap().and_utc().timestamp());
        }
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

/// 미장 분봉 한 칸이 지표 입력에 포함되는가 — WTS `is_us_chronological_minute_bar` 와
/// 같은 계약(`us-minute-daytime-inclusion-contract.json`). 봉 시작·끝 시각의 세션이
/// 모두 열려 있고 같은 거래일이어야 한다. 주간거래 포함 모드(`daytime` 주문창)는
/// `closed`(주말)만 빼고 4세션을 모두 받고, 그 밖의 모드는 프리·정규·애프터만 받는다.
pub(crate) fn us_minute_bar_included(start: i64, minutes: u32, with_daytime: bool) -> bool {
    use crate::us_session::{at, AFTER, CLOSED, PREMARKET, REGULAR};
    let end = start + i64::from(minutes.max(1)) * 60;
    let first = at(start);
    let last = at(end - 1);
    let accepted = |code: &str| {
        if with_daytime {
            code != CLOSED
        } else {
            matches!(code, PREMARKET | REGULAR | AFTER)
        }
    };
    accepted(first.code) && accepted(last.code) && first.trading_date == last.trading_date
}

pub(crate) fn filter_backtest_minutes(
    candles: Vec<Candle>,
    req: &RunRequest,
    interval: CandleInterval,
) -> Vec<Candle> {
    if !req.is_us() || !interval.is_intraday() {
        return candles;
    }
    let minutes = match interval {
        CandleInterval::Minute(minutes) => minutes,
        _ => 1,
    };
    let with_daytime = req.us_minute_input_mode() == "chronological_with_daytime";
    candles
        .into_iter()
        .filter(|candle| us_minute_bar_included(candle.ts, minutes, with_daytime))
        .collect()
}

fn parse_date_time(date: &str, time: &str) -> Result<i64> {
    let date = normalize_date(date);
    let combined = format!("{date}{time}");
    let naive = chrono::NaiveDateTime::parse_from_str(&combined, "%Y%m%d%H%M%S")
        .with_context(|| format!("invalid date/time: {date} {time}"))?;
    // 국내 분봉 날짜·시각은 KST 벽시계다 — 저장 ts 와 같은 절대 시각 기준으로.
    Ok(crate::candle_time::kst_naive_to_epoch(naive))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct PrerollFixture(PathBuf);

    impl PrerollFixture {
        fn new() -> Self {
            Self(std::env::temp_dir().join(format!("sol-bt1-preroll-{}", crate::candle_wal::tx_id())))
        }
        fn path(&self) -> &Path { &self.0 }
    }

    impl Drop for PrerollFixture {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[tokio::test]
    async fn bt1_preroll_uses_the_same_canonical_rows_as_the_lean_fixture() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../backtester/tests/fixtures/preroll_inputs.json"
        )).unwrap();
        let condition = crate::dsl::parse_condition("sma(3) > 0", crate::dsl::Logic::And).unwrap();
        for case in cases {
            let tf = case["timeframe"].as_str().unwrap();
            let market = case["market"].as_str().unwrap();
            let (symbol, session) = if market == "us" { ("AAPL", "regular") } else { ("005930", "J") };
            let store_period = if market != "us" && tf == "15m" { "1m".into() } else {
                crate::historical_reader::normalize_timeframe(tf)
            };
            let root = PrerollFixture::new();
            let path = root.path().join(format!("candle-store/{market}/{store_period}/{symbol}.csv"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let rows = case["labels"].as_array().unwrap().iter().enumerate().map(|(i, ts)| {
                let price = 100.0 + i as f64;
                crate::candle_csv::Row::legacy(Candle::new(ts.as_i64().unwrap(), price, price, price, price, 10.0)).encode()
            }).collect::<String>();
            std::fs::write(path, &rows).unwrap();
            let req = RunRequest { market: market.into(), session: Some(session.into()), symbols: vec![symbol.into()],
                interval: tf.into(), start_date: case["start"].as_str().unwrap().into(),
                end_date: case["end"].as_str().unwrap().into(), ..Default::default() };
            let requirements = preparation::strategy_requirements(tf, [Some(&condition)], None).unwrap();
            let run = load_candle_map_with_requirements(root.path().to_str().unwrap(), &req, &requirements).await.unwrap();
            let diag = &run.preroll_diagnostics[0];
            let actual: Vec<_> = run.candles_by_symbol[symbol].iter().map(|c| bar_available_at(&req, c.ts).unwrap()).collect();
            assert_eq!(serde_json::json!(actual), case["available"], "{market} {tf}");
            let prefix = actual[..diag.acquired_preroll_bars].iter().map(i64::to_string).collect::<Vec<_>>().join(",");
            let json = serde_json::to_value(diag).unwrap();
            for key in ["required_bars", "acquired_preroll_bars", "shortfall_bars", "affected_bars", "excluded_after_end_bars"] {
                assert_eq!(json[key], case[key], "{market} {tf} {key}");
            }
            let digest = crate::candle_csv::sha(prefix.as_bytes());
            assert_eq!(digest, case["prefix_sha256"], "{market} {tf}");
            println!("Native {market} {tf}: prefix {digest} diagnostic {json}");
        }
    }

    #[tokio::test]
    async fn bt1_us_monthly_macd_uses_received_depth_and_leaves_insufficient_values_missing() {
        let source = include_str!("../../../backtester/tests/fixtures/preroll_macd_us_monthly.kis.yaml");
        let input = include_str!("../../../backtester/tests/fixtures/preroll_macd_us_monthly.csv");
        let doc = crate::parser::parse_yaml_str(source).unwrap();
        let (buy, sell, graph) = crate::backtest_api::prepare_strategy(
            &doc, &Default::default(), "1mo", "us",
        ).unwrap();
        let requirements = preparation::strategy_requirements(
            "1mo", [buy.as_ref(), sell.as_ref()], graph.as_ref(),
        ).unwrap();
        for history in [45, 4] {
            let root = PrerollFixture::new();
            let path = root.path().join("candle-store/us/M/AAPL.csv");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let input = input.lines().skip(45 - history).collect::<Vec<_>>().join("\n");
            std::fs::write(path, input + "\n").unwrap();
            let req = RunRequest { market: "us".into(), symbols: vec!["AAPL".into()],
                interval: "1mo".into(), start_date: "2025-07-01".into(), end_date: "2025-12-31".into(),
                initial_capital: 100_000., ..Default::default() };
            let loaded = load_candle_map_with_requirements(root.path().to_str().unwrap(), &req, &requirements).await.unwrap();
            let diag = &loaded.preroll_diagnostics[0];
            assert_eq!(diag.required_bars, 45);
            assert_eq!(diag.acquired_preroll_bars, history);
            assert_eq!(diag.affected_bars, if history == 4 { 6 } else { 0 });
            let closes: Vec<_> = loaded.candles_by_symbol["AAPL"].iter().map(|c| c.close).collect();
            let bull = crate::indicators::macd_divergence_bull(&closes, 12, 26, 9, 3, 20);
            let active = &bull[history..];
            let result = super::super::run(
                &req, &loaded.candles_by_symbol, buy.as_ref(), sell.as_ref(), graph.as_ref(), None,
            ).unwrap();
            if history == 4 {
                assert!(active.iter().all(|v| v.is_nan()));
                assert!(result.trades.is_empty());
            } else {
                assert!(active.iter().all(|v| *v == 1.));
                assert_eq!(result.trades.len(), 1);
            }
            println!("Native monthly MACD: diagnostic={} active_bull={} trades={}",
                serde_json::to_string(diag).unwrap(), serde_json::to_string(active).unwrap(), serde_json::to_string(&result.trades).unwrap());
        }
    }

    #[tokio::test]
    async fn bt1_us_month_end_bound_excludes_july_from_a_mid_july_run() {
        let root = PrerollFixture::new();
        let path = root.path().join("candle-store/us/M/AAPL.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let rows = [("2025-06-01", 100.), ("2025-07-01", 999.)].into_iter().map(|(day, price)|
            crate::candle_csv::Row::legacy(Candle::new(daily_ts(day), price, price, price, price, 10.)).encode()
        ).collect::<String>();
        std::fs::write(path, rows).unwrap();
        let mut req = RunRequest { market: "us".into(), symbols: vec!["AAPL".into()],
            interval: "1mo".into(), start_date: "2025-06-01".into(), end_date: "2025-07-15".into(),
            initial_capital: 10000., ..Default::default() };
        let condition = crate::dsl::parse_condition("close > 0", crate::dsl::Logic::And).unwrap();
        let run = load_candle_map(root.path().to_str().unwrap(), &req).await.unwrap();
        let bars = &run.candles_by_symbol["AAPL"];
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].ts, daily_ts("2025-06-30") + 20 * 3600);
        assert_eq!(bars[0].close, 100.);
        assert_eq!(run.preroll_diagnostics[0].excluded_after_end_bars, 1);
        let result = super::super::run(&req, &run.candles_by_symbol, Some(&condition), None, None, None).unwrap();
        assert!(result.trades[0].time.starts_with("2025-06-30"));
        req.end_date = "2025-07-31".into();
        let full = load_candle_map(root.path().to_str().unwrap(), &req).await.unwrap();
        assert_eq!(full.candles_by_symbol["AAPL"].last().unwrap().close, 999.);
    }

    #[tokio::test]
    async fn degate_minute_backtest_runs_without_calendar_and_reloads_changed_rows() {
        for (market, venue, symbol, session, start) in [
            ("kr", "krx", "005930", "J", "2026-01-02T00:01:00Z"),
            ("us", "us", "AAPL", "regular", "2026-01-02T14:30:00Z"),
        ] {
            let root_dir = crate::test_temp::TestTempDir::new("degate-minute");
            let root = root_dir.to_path_buf();
            let req = RunRequest { market: market.into(), venue: Some(venue.into()), session: Some(session.into()),
                symbols: vec![symbol.into()], start_date: "2026-01-02".into(), end_date: "2026-01-02".into(),
                interval: "3m".into(), initial_capital: 10000.,
                krx_instruments: crate::backtester::krx_tick::fixture_instruments(), ..Default::default() };
            let ts = chrono::DateTime::parse_from_rfc3339(start).unwrap().timestamp();
            let period = if market == "us" { "3m" } else { "1m" };
            let path = root.join(format!("candle-store/{venue}/{period}/{symbol}.csv"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let mut rows = vec![Candle::new(ts, 10., 12., 9., 11., 2.), Candle::new(ts + 120, 11., 15., 10., 14., 3.)];
            if market == "us" {
                rows = vec![Candle::new(ts, 10., 15., 9., 14., 5.)];
            }
            let write = |rows: &[Candle]| std::fs::write(&path, rows.iter().map(|c| crate::candle_csv::Row::legacy(*c).encode()).collect::<String>()).unwrap();
            write(&rows);
            let data_root = root.to_str().unwrap();
            let loaded = load_candle_map(data_root, &req).await.unwrap();
            let expected_ts = ts + if market == "us" { 0 } else { 120 };
            assert_eq!(loaded.candles_by_symbol[symbol], vec![Candle::new(expected_ts, 10., 15., 9., 14., 5.)]);
            let condition = crate::dsl::parse_condition("close > 0", crate::dsl::Logic::And).unwrap();
            let result = super::super::run(&req, &loaded.candles_by_symbol, Some(&condition), None, None, None).unwrap();
            assert_eq!(result.trades.iter().filter(|t| t.direction == "Buy").count(), 1);
            assert!(!root.join("shared/market-calendar/market-ledger.json").exists());
            let last = rows.last_mut().unwrap();
            last.high = 18.; last.close = 17.;
            write(&rows);
            let reloaded = load_candle_map(data_root, &req).await.unwrap();
            assert_eq!(reloaded.candles_by_symbol[symbol][0].close, 17.);
            assert_eq!(reloaded.candles_by_symbol[symbol][0].volume, 5.);
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn w4c_closed_minutes_exclude_only_the_bucket_after_as_of() {
        for (market,venue,symbol,start) in [("kr","krx","005930","2026-11-11T00:01:00Z"),("us","us","AAPL","2026-11-11T14:30:00Z")] {
            let root_dir = crate::test_temp::TestTempDir::new("w4c-asof");
            let root = root_dir.to_path_buf();
            let ts=chrono::DateTime::parse_from_rfc3339(start).unwrap().timestamp();
            let req=RunRequest {market:market.into(),venue:Some(venue.into()),symbols:vec![symbol.into()],interval:"3m".into(),start_date:"2026-11-11".into(),end_date:"2026-11-11".into(),..Default::default()};
            let path=root.join(format!("candle-store/{venue}/1m/{symbol}.csv"));std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let rows=[Candle::new(ts,10.,12.,9.,11.,2.),Candle::new(ts+120,11.,15.,10.,14.,3.),Candle::new(ts+180,20.,21.,19.,20.,4.)];
            std::fs::write(&path,rows.iter().map(|c|crate::candle_csv::Row::legacy(*c).encode()).collect::<String>()).unwrap();
            if market == "us" {
                let direct = root.join("candle-store/us/3m/AAPL.csv");
                std::fs::create_dir_all(direct.parent().unwrap()).unwrap();
                std::fs::write(direct, [
                    Candle::new(ts, 10., 15., 9., 14., 5.),
                    rows[2],
                ].into_iter().map(|c| crate::candle_csv::Row::legacy(c).encode()).collect::<String>()).unwrap();
            }
            let mut loader=ProvenHistoricalLoader::capture(root.to_str().unwrap(),&req, &crate::historical_reader::HistoricalCandleCache::new()).unwrap();
            let bucket=if market=="us" {ts} else {ts+120};
            loader.as_of=chrono::DateTime::from_timestamp(bucket+if market=="us" {240} else {60},0).unwrap();
            assert_eq!(loader.equity(root.to_str().unwrap(),symbol,"3m",None,None).unwrap(),vec![Candle::new(bucket,10.,15.,9.,14.,5.)]);
            // Finer closed rows remain available for a current forming reference.
            assert_eq!(loader.equity(root.to_str().unwrap(),symbol,"1m",None,None).unwrap().len(),rows.len());
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn chronological_us_minutes_match_shared_fixture_and_keep_order_windows() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../contracts/us-minute-chronological-parity-v1.json"
        )).unwrap();
        let parse = |value: &serde_json::Value| {
            chrono::DateTime::parse_from_rfc3339(value.as_str().unwrap()).unwrap()
        };
        for case in fixture["equity_cases"].as_array().unwrap() {
            let root = PrerollFixture::new();
            let timeframe = format!("{}m", case["minutes"].as_u64().unwrap());
            let path = root.path().join(format!("candle-store/us/{timeframe}/AAPL.csv"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let rows = case["rows"].as_array().unwrap();
            let input: String = rows.iter().map(|row| {
                let values: [f64; 5] = serde_json::from_value(row["ohlcv"].clone()).unwrap();
                let [o, h, l, c, v] = values;
                crate::candle_csv::Row::legacy(Candle::new(parse(&row["start_et"]).timestamp(), o, h, l, c, v)).encode()
            }).collect();
            std::fs::write(path, input).unwrap();
            for order_window in fixture["order_windows"].as_array().unwrap() {
                // D528 (BT #106): the `daytime` window is superseded by
                // us-minute-daytime-inclusion-contract.json (tested separately).
                if order_window == "daytime" {
                    continue;
                }
                let req = RunRequest {
                    market: "us".into(), symbols: vec!["AAPL".into()],
                    interval: timeframe.clone(), session: order_window.as_str().map(str::to_string),
                    start_date: "2024-03-09".into(), end_date: "2024-11-03".into(),
                    initial_capital: 10_000., ..Default::default()
                };
                let data_root = root.path().to_str().unwrap();
                let mut loader = ProvenHistoricalLoader::capture(data_root, &req, &crate::historical_reader::HistoricalCandleCache::new()).unwrap();
                loader.as_of = parse(&case["as_of_et"]).to_utc();
                let (bars, _) = loader.prepared_equity(data_root, "AAPL", &timeframe, "self", 0).unwrap();
                // The sibling contract (extends us-session-contract.json) closes weekend
                // trading dates for every mode. v1 predates that rule: its Sunday
                // 04:00 / 19:55 rows are `closed` by `us_session::at`, so they are dropped
                // from the expected set and the stored v1 digest (which still counts
                // them) can only be compared when no such row exists.
                let weekend_closed = |row: &&serde_json::Value| crate::us_session::at(parse(&row["start_et"]).timestamp()).code == crate::us_session::CLOSED;
                let expected: Vec<_> = rows.iter().filter(|row| row["include"] == true && !weekend_closed(row)).collect();
                let dropped_weekend = rows.iter().filter(|row| row["include"] == true).count() != expected.len();
                assert_eq!(bars.len(), expected.len(), "{}", case["id"]);
                let mut bytes = Vec::new();
                for (bar, row) in bars.iter().zip(&expected) {
                    let visible = bar_available_at(&req, bar.ts).unwrap();
                    assert_eq!(bar.ts, parse(&row["start_et"]).timestamp());
                    assert_eq!(visible, parse(&row["visible_et"]).timestamp());
                    bytes.extend(bar.ts.to_le_bytes());
                    bytes.extend(visible.to_le_bytes());
                    for value in [bar.open, bar.high, bar.low, bar.close, bar.volume] {
                        bytes.extend(value.to_le_bytes());
                    }
                }
                let digest = crate::candle_csv::sha(&bytes);
                if !dropped_weekend {
                    assert_eq!(digest, case["expected_sha256"].as_str().unwrap(), "{}", case["id"]);
                }
                if order_window == "regular" {
                    let state = std::collections::BTreeMap::from([
                        ("__n2_session_timezone".into(), serde_json::json!("America/New_York")),
                        ("__n2_market_session".into(), serde_json::json!("regular")),
                    ]);
                    let volumes = crate::graph_runtime::expression::historical_session_series(&bars, "volume", &state);
                    for (volume, row) in volumes.into_iter().zip(expected.iter().copied()) {
                        if let Some(expected) = row.get("regular_session_volume") {
                            match expected.as_f64() {
                                Some(expected) => assert_eq!(volume, expected, "{}", row["start_et"]),
                                None => assert!(expected.is_null() && volume.is_nan(), "{}: {volume}", row["start_et"]),
                            }
                        }
                    }
                }
                let result = super::super::run(
                    &req, &HashMap::from([("AAPL".into(), bars)]), None, None, None, None,
                ).unwrap();
                let assumptions = serde_json::to_value(result.assumptions).unwrap();
                assert_eq!(assumptions["input_minute_mode"], "chronological_pre_reg_after");
                assert_eq!(assumptions["input_contract_version"], 2);
                assert_eq!(&assumptions["order_window"], order_window);
                assert_eq!(assumptions["session"], order_window.as_str().unwrap_or("regular"));
                println!("{} {digest}", case["id"]);
            }
        }
    }

    /// D528 (BT #106): the L7 sibling contract, byte-identical to WTS, in both input modes.
    #[test]
    fn d528_daytime_inclusion_contract_cases_and_midnight_wrap_parity() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../contracts/us-minute-daytime-inclusion-contract.json"
        )).unwrap();
        let parse = |value: &serde_json::Value| {
            chrono::DateTime::parse_from_rfc3339(value.as_str().unwrap()).unwrap()
        };
        let cases = fixture["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 23);
        for case in cases {
            let start = parse(&case["start_et"]).timestamp();
            let minutes = case["minutes"].as_u64().unwrap() as u32;
            let state = crate::us_session::at(start);
            assert_eq!(state.code, case["expected_session_code"].as_str().unwrap(), "{}", case["id"]);
            assert_eq!(state.trading_date, case["expected_trading_date"].as_str().unwrap(), "{}", case["id"]);
            for (window, key, with_daytime) in [("daytime", "include_when_daytime", true), ("regular", "include_when_non_daytime", false)] {
                let want = case[key].as_bool().unwrap();
                assert_eq!(us_minute_bar_included(start, minutes, with_daytime), want, "{} {window}", case["id"]);
                let req = RunRequest { market: "us".into(), session: Some(window.into()), ..Default::default() };
                let kept = filter_backtest_minutes(
                    vec![Candle::new(start, 1.0, 1.0, 1.0, 1.0, 1.0)], &req, CandleInterval::Minute(minutes),
                );
                assert_eq!(kept.len() == 1, want, "{} {window} via filter", case["id"]);
            }
        }

        let parity = &fixture["daytime_midnight_wrap_parity"];
        let rows = parity["rows"].as_array().unwrap();
        let timeframe = format!("{}m", parity["minutes"].as_u64().unwrap());
        let root = PrerollFixture::new();
        let path = root.path().join(format!("candle-store/us/{timeframe}/AAPL.csv"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let input: String = rows.iter().map(|row| {
            let [o, h, l, c, v]: [f64; 5] = serde_json::from_value(row["ohlcv"].clone()).unwrap();
            crate::candle_csv::Row::legacy(Candle::new(parse(&row["start_et"]).timestamp(), o, h, l, c, v)).encode()
        }).collect();
        std::fs::write(path, input).unwrap();
        for (window, include_key, digest_key) in [
            ("daytime", "include_when_daytime", "expected_sha256_daytime"),
            ("regular", "include_when_non_daytime", "expected_sha256_non_daytime"),
        ] {
            let req = RunRequest {
                market: "us".into(), symbols: vec!["AAPL".into()], interval: timeframe.clone(),
                session: Some(window.into()), start_date: "2026-08-10".into(), end_date: "2026-08-11".into(),
                initial_capital: 10_000., ..Default::default()
            };
            let data_root = root.path().to_str().unwrap();
            let mut loader = ProvenHistoricalLoader::capture(data_root, &req, &crate::historical_reader::HistoricalCandleCache::new()).unwrap();
            loader.as_of = parse(&parity["as_of_et"]).to_utc();
            let (bars, _) = loader.prepared_equity(data_root, "AAPL", &timeframe, "self", 0).unwrap();
            let expected: Vec<_> = rows.iter().filter(|row| row[include_key] == true).collect();
            assert_eq!(bars.len(), expected.len(), "{window}");
            let mut bytes = Vec::new();
            for (bar, row) in bars.iter().zip(&expected) {
                assert_eq!(bar.ts, parse(&row["start_et"]).timestamp());
                let visible = bar_available_at(&req, bar.ts).unwrap();
                assert_eq!(visible, parse(&row["visible_et"]).timestamp());
                bytes.extend(bar.ts.to_le_bytes());
                bytes.extend(visible.to_le_bytes());
                for value in [bar.open, bar.high, bar.low, bar.close, bar.volume] {
                    bytes.extend(value.to_le_bytes());
                }
            }
            assert_eq!(crate::candle_csv::sha(&bytes), parity[digest_key].as_str().unwrap(), "{window}");
            if window == "daytime" {
                let state = std::collections::BTreeMap::from([
                    ("__n2_session_timezone".into(), serde_json::json!("America/New_York")),
                    ("__n2_market_session".into(), serde_json::json!("daytime")),
                ]);
                let volumes = crate::graph_runtime::expression::historical_session_series(&bars, "volume", &state);
                for (volume, row) in volumes.into_iter().zip(&expected) {
                    match row["daytime_session_volume"].as_f64() {
                        Some(want) => assert_eq!(volume, want, "{}", row["start_et"]),
                        None => assert!(volume.is_nan(), "{}: {volume}", row["start_et"]),
                    }
                }
            }
            let result = super::super::run(&req, &HashMap::from([("AAPL".into(), bars)]), None, None, None, None).unwrap();
            let assumptions = serde_json::to_value(result.assumptions).unwrap();
            assert_eq!(
                assumptions["input_minute_mode"],
                if window == "daytime" { "chronological_with_daytime" } else { "chronological_pre_reg_after" },
            );
        }
    }

    #[tokio::test]
    async fn degate_krx_loader_uses_rows_without_finality_proof() {
        use crate::candle_csv::{sha, Row};
        let root_dir = crate::test_temp::TestTempDir::new("f2-backtest");
        let root = root_dir.to_path_buf();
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
        assert_eq!(load_candle_map(data_root, &req).await.unwrap().candles_by_symbol["005930"], vec![row.candle]);
        row.source = "kis".into(); row.price_basis = "adjusted".into();
        for verdict in [None, Some(false), Some(true)] {
            let content = row.content_hash();
            let proof = crate::candle_provenance::Proof { schema_version: 3, coordinate: coordinate.into(),
                source: "kis".into(), price_basis: "adjusted".into(), provider_proofs: vec![],
                row_content_hashes: vec![content.clone()], krx_finality: verdict.map(|v| [(content, v)].into()),
                migrated_from_proof_id: None, migration_plan_sha256: None };
            let bytes = serde_json::to_vec(&proof).unwrap(); row.proof_id = sha(&bytes); row.seal();
            let proof_path = crate::candle_provenance::path(data_root, &row.proof_id);
            std::fs::create_dir_all(proof_path.parent().unwrap()).unwrap();
            std::fs::write(proof_path, bytes).unwrap(); std::fs::write(&path, row.encode()).unwrap();
            let loader = ProvenHistoricalLoader::capture(data_root, &req, &crate::historical_reader::HistoricalCandleCache::new()).unwrap();
            let result = loader.domestic(data_root, "krx", "005930", "1d");
            assert_eq!(result.unwrap(), vec![row.candle]);
        }
        // Missing or corrupt diagnostic files do not remove normal provider rows.
        let proof_path = crate::candle_provenance::path(data_root, &row.proof_id);
        for corrupt in [false, true] {
            if corrupt { std::fs::write(&proof_path, b"broken proof").unwrap(); }
            else { std::fs::remove_file(&proof_path).unwrap(); }
            assert_eq!(ProvenHistoricalLoader::capture(data_root, &req, &crate::historical_reader::HistoricalCandleCache::new()).unwrap()
                .domestic(data_root, "krx", "005930", "1d").unwrap(), vec![row.candle]);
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
        assert_eq!(load_candle_map(data_root, &req).await.unwrap().candles_by_symbol["005930"], vec![row.candle]);
        for venue in ["nxt", "unified"] {
            let path = root.join(format!("candle-store/{venue}/D/005930.csv"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, Row::legacy(row.candle).encode()).unwrap();
            assert_eq!(ProvenHistoricalLoader::capture(data_root, &req, &crate::historical_reader::HistoricalCandleCache::new()).unwrap().domestic(data_root, venue, "005930", "1d").unwrap().len(), 1);
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    /// BT #92: 전달한 공유 캐시를 실제로 쓰는지(히트) 확인한다.
    #[test]
    fn bt92_capture_reuses_the_supplied_historical_cache() {
        use crate::candle_csv::Row;
        let root_dir = crate::test_temp::TestTempDir::new("bt92-cache-reuse");
        let root = root_dir.to_path_buf();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let data_root = root.to_str().unwrap();
        let day = daily_ts("2026-10-23");
        let req = RunRequest {
            symbols: vec!["005930".into()], start_date: "2026-10-23".into(),
            end_date: "2026-10-23".into(), interval: "1d".into(), ..RunRequest::default()
        };
        let path = root.join("candle-store/krx/D/005930.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let row = Row::legacy(Candle::new(day, 100., 101., 99., 100., 1000.));
        std::fs::write(&path, row.encode()).unwrap();

        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let loader = ProvenHistoricalLoader::capture(data_root, &req, &cache).unwrap();
        assert_eq!(loader.domestic(data_root, "krx", "005930", "1d").unwrap(), vec![row.candle]);
        assert!(cache.metrics().entries > 0, "loaded series must be stored in the supplied cache");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn degate_backtest_input_preserves_csv_rows_without_proof_files() {
        use crate::candle_csv::Row;
        let root_dir = crate::test_temp::TestTempDir::new("degate-loader");
        let root = root_dir.to_path_buf();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let path = root.join("candle-store/us/1m/AAPL.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let first = Candle::new(daily_ts("2025-01-02") + 15*3600, 100., 125., 90., 112., 7.);
        let second = Candle::new(first.ts + 60, 112., 130., 105., 120., 0.);
        let mut attributed = Row::legacy(second);
        attributed.source = "ls".into();
        attributed.price_basis = "adjusted".into();
        attributed.proof_id = "1".repeat(64);
        attributed.seal();
        std::fs::write(&path, Row::legacy(first).encode() + &attributed.encode()).unwrap();
        let req = RunRequest { market: "us".into(), symbols: vec!["AAPL".into()],
            start_date: "2025-01-02".into(), end_date: "2025-01-02".into(),
            interval: "1m".into(), ..RunRequest::default() };
        let loaded = load_candle_map(root.to_str().unwrap(), &req).await.unwrap();
        assert_eq!(loaded.candles_by_symbol["AAPL"], vec![first, second]);
        assert!(!root.join("candle-ingestion/row-proofs").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bt151_backtest_loader_survives_parser_hold_and_active_projection() {
        use std::sync::Barrier;
        let (_fixture, owner, root) = crate::series_ledger_store::test_empty_physical_store();
        let path = Path::new(&root).join("candle-store/krx/D/BT1220.csv");
        crate::candle_wal::bt122_fixture::merge_day(&owner, &root, &path, 0).unwrap();
        let coordinate = crate::candle_wal::coordinate(&root, &path).unwrap();
        let req = RunRequest {
            market: "kr".into(),
            venue: Some("krx".into()),
            session: Some("J".into()),
            symbols: vec!["BT1220".into()],
            start_date: "2026-09-01".into(),
            end_date: "2026-09-01".into(),
            interval: "1d".into(),
            initial_capital: 10_000.,
            ..Default::default()
        };
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let loader = ProvenHistoricalLoader::capture(&root, &req, &cache).unwrap();

        let parser_ready = Arc::new(Barrier::new(2));
        let parser_owner = owner.clone();
        let parser_barrier = parser_ready.clone();
        let parser_holder = std::thread::spawn(move || {
            let _parser = parser_owner.parse.lock().unwrap();
            parser_barrier.wait();
            std::thread::sleep(std::time::Duration::from_millis(800));
        });
        let active_ready = Arc::new(Barrier::new(2));
        let active_owner = owner.clone();
        let active_coordinate = coordinate.clone();
        let active_barrier = active_ready.clone();
        let active_holder = std::thread::spawn(move || {
            let guard = active_owner.begin_active_commit(&active_coordinate);
            active_owner.set_projection_pending(&active_coordinate, Some("projection_incomplete"));
            active_barrier.wait();
            std::thread::sleep(std::time::Duration::from_millis(200));
            active_owner.set_projection_pending(&active_coordinate, None);
            drop(guard);
        });
        parser_ready.wait();
        active_ready.wait();
        let rows = loader.domestic(&root, "krx", "BT1220", "1d");
        parser_holder.join().unwrap();
        active_holder.join().unwrap();
        let rows = rows.unwrap_or_else(|error| {
            panic!("backtest data load failed during parser hold/active projection: {error}")
        });
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].ts, crate::candle_wal::bt122_fixture::DAY);
    }

    fn write_rows(path: &Path, rows: &[Candle]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, rows.iter().map(|c| crate::candle_csv::Row::legacy(*c).encode()).collect::<String>()).unwrap();
    }

    fn minute_req(market: &str, symbols: &[&str], interval: &str) -> RunRequest {
        RunRequest { market: market.into(), venue: Some(if market == "us" { "us" } else { "krx" }.into()),
            session: Some(if market == "us" { "regular" } else { "J" }.into()),
            symbols: symbols.iter().map(|s| s.to_string()).collect(),
            start_date: "2026-01-02".into(), end_date: "2026-01-02".into(), interval: interval.into(),
            initial_capital: 10000., krx_instruments: crate::backtester::krx_tick::fixture_instruments(), ..Default::default() }
    }

    #[tokio::test]
    async fn kr_empty_canonical_minute_selection_never_uses_legacy_period_parquet() {
        let root = std::env::temp_dir().join(format!("l9-kr-legacy-{}", crate::candle_wal::tx_id()));
        let data_root = root.to_str().unwrap();
        let req = minute_req("kr", &["005930"], "15m");
        let day = chrono::DateTime::parse_from_rfc3339("2026-01-02T00:00:00Z").unwrap().timestamp();
        let prior = Candle::new(day - 86400 + 60, 10., 12., 9., 11., 2.);
        write_rows(&root.join("candle-store/krx/1m/005930.csv"), &[prior]);
        let label = format!("{}_{}_{}", req.market_label(), req.venue_label(), req.candle_interval().unwrap().cache_label());
        let legacy = cache_file_path(data_root, "005930", &label, &req.start_date, &req.end_date);
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        write_candles_parquet(&legacy, &[Candle::new(day + 900, 1., 999., 1., 999., 9.)]).unwrap();
        let error = load_candle_map(data_root, &req).await.unwrap_err().to_string();
        assert!(error.contains("historical_data_unavailable"), "{error}");
        let rows: Vec<Candle> = (1..=15).map(|m| Candle::new(day + m * 60, 10., 12., 9., 11., 2.)).collect();
        write_rows(&root.join("candle-store/krx/1m/005930.csv"), &[vec![prior], rows].concat());
        let loaded = load_candle_map(data_root, &req).await.unwrap();
        let bars = &loaded.candles_by_symbol["005930"];
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].high, 12.);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn us_symbol_with_empty_selected_range_does_not_block_other_symbols_or_missing_files() {
        let root = std::env::temp_dir().join(format!("l9-us-empty-{}", crate::candle_wal::tx_id()));
        let data_root = root.to_str().unwrap();
        let day = chrono::DateTime::parse_from_rfc3339("2026-01-02T14:30:00Z").unwrap().timestamp();
        let aaa_path = root.join("candle-store/us/5m/AAA.csv");
        write_rows(&root.join("candle-store/us/5m/BBB.csv"), &[Candle::new(day, 10., 15., 9., 14., 5.)]);
        let daytime = chrono::DateTime::parse_from_rfc3339("2026-01-02T20:00:00-05:00").unwrap().timestamp();
        for start in [day - 86400, daytime] {
            write_rows(&aaa_path, &[Candle::new(start, 10., 12., 9., 11., 2.)]);
            let loaded = load_candle_map(data_root, &minute_req("us", &["AAA", "BBB"], "5m")).await.unwrap();
            assert_eq!(loaded.candles_by_symbol["BBB"], vec![Candle::new(day, 10., 15., 9., 14., 5.)]);
            assert_eq!(loaded.request_signal_count, 1);
            assert!(!loaded.candles_by_symbol.contains_key("AAA"));
            assert_eq!(loaded.cache_misses, 1);
            let error = load_candle_map(data_root, &minute_req("us", &["AAA"], "5m")).await.unwrap_err().to_string();
            assert!(error.contains("no eligible signal bars"), "{error}");
        }
        // A direct file that is absent stays a fail-closed input error.
        let missing = load_candle_map(data_root, &minute_req("us", &["CCC"], "5m")).await.unwrap_err().to_string();
        assert!(missing.contains("historical_data_unavailable"), "{missing}");
        assert!(!missing.contains("no eligible signal bars"), "{missing}");
        // A parseable OHLCV prefix with a corrupt v2 hash is a source error, even during daytime.
        std::fs::write(&aaa_path, format!("{daytime},10,12,9,11,2,legacy_unattributed,unknown,,invalid\n")).unwrap();
        let corrupt = load_candle_map(data_root, &minute_req("us", &["AAA", "BBB"], "5m")).await.unwrap_err().to_string();
        assert!(corrupt.contains("candle row_hash mismatch"), "{corrupt}");
        write_rows(&aaa_path, &[Candle::new(i64::MAX, 10., 12., 9., 11., 2.)]);
        let invalid_time = load_candle_map(data_root, &minute_req("us", &["AAA", "BBB"], "5m")).await.unwrap_err().to_string();
        assert!(invalid_time.contains("invalid candle timestamp"), "{invalid_time}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn backtest_minute_backing_requires_us_direct_and_ignores_domestic_legacy_native() {
        use crate::candle_csv::Row;
        for (market, venue, symbol) in [
            ("kr", "krx", "005930"), ("kr", "nxt", "005930"), ("kr", "unified", "005930"),
            ("us", "us", "AAPL"),
        ] {
            let root = PrerollFixture::new();
            let first = Candle::new(daily_ts("2025-01-02") + if market == "us" { 15 * 3600 } else { 60 }, 100., 103., 99., 102., 7.);
            let last = Candle::new(first.ts + 120, 102., 108., 101., 107., 11.);
            let base = root.path().join(format!("candle-store/{venue}/1m/{symbol}.csv"));
            let direct = root.path().join(format!("candle-store/{venue}/15m/{symbol}.csv"));
            std::fs::create_dir_all(base.parent().unwrap()).unwrap();
            std::fs::create_dir_all(direct.parent().unwrap()).unwrap();
            std::fs::write(&base, Row::legacy(first).encode() + &Row::legacy(last).encode()).unwrap();
            let req = RunRequest { market: market.into(), venue: Some(venue.into()), symbols: vec![symbol.into()],
                start_date: "2025-01-02".into(), end_date: "2025-01-02".into(), interval: "15m".into(),
                ..RunRequest::default() };
            let data_root = root.path().to_str().unwrap();
            let load = || ProvenHistoricalLoader::capture(data_root, &req, &crate::historical_reader::HistoricalCandleCache::new()).unwrap()
                .equity(data_root, symbol, "15m", None, None);
            let native = Candle::new(first.ts, 500., 590., 480., 550., 999.);
            if market == "us" {
                let error = load().unwrap_err();
                assert!(error.starts_with("historical_data_unavailable:") && error.contains("15m"), "{error}");
            }
            std::fs::write(&direct, Row::legacy(native).encode()).unwrap();
            let expected = if market == "us" { native } else {
                Candle::new(daily_ts("2025-01-02") + 900, 100., 108., 99., 107., 18.)
            };
            assert_eq!(load().unwrap(), vec![expected], "{market}/{venue}");
            let (selected, duplicate) = if market == "us" { (&direct, native) } else { (&base, first) };
            std::fs::write(selected, Row::legacy(duplicate).encode().repeat(2)).unwrap();
            let error = load().unwrap_err();
            assert!(error.contains("timestamp_not_strictly_increasing"), "{market}/{venue}: {error}");
        }
    }

    #[test]
    fn n13_f1_missing_store_is_unavailable_without_requiring_calendar() {
        let root_dir = crate::test_temp::TestTempDir::new("degate-empty");
        let root = root_dir.to_path_buf();
        let req = RunRequest { start_date: "2026-01-02".into(), end_date: "2026-01-02".into(),
            interval: "1d".into(), ..Default::default() };
        let loader = ProvenHistoricalLoader::capture(root.to_str().unwrap(), &req, &crate::historical_reader::HistoricalCandleCache::new()).unwrap();
        let error = loader.equity(root.to_str().unwrap(), "005930", "1d", None, None).unwrap_err();
        assert!(error.starts_with("historical_data_unavailable:"), "{error}");
        assert!(!root.join("shared/market-calendar/market-ledger.json").exists());
    }

    #[test]
    fn parquet_round_trip_preserves_candles() {
        let base_dir = crate::test_temp::TestTempDir::new("open-trading-api-parquet");
        let base = base_dir.to_path_buf();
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
    fn parquet_rows_must_satisfy_canonical_candle_invariants() {
        let base_dir = crate::test_temp::TestTempDir::new("open-trading-api-parquet-invalid");
        let base = base_dir.to_path_buf();
        std::fs::create_dir_all(&base).unwrap();
        let path = base.join("invalid.parquet");
        for bad in [
            Candle::new(2, 10.0, 9.0, 11.0, 10.0, 100.0),   // low > high
            Candle::new(2, 0.0, 11.0, 9.0, 10.0, 100.0),    // non-positive price
            Candle::new(2, 10.0, 11.0, 9.0, 10.0, -1.0),    // negative volume
            Candle::new(2, 12.0, 11.0, 9.0, 10.0, 100.0),   // open outside range with volume
            Candle::new(2, f64::NAN, 11.0, 9.0, 10.0, 1.0), // non-finite
            Candle::new(0, 10.0, 11.0, 9.0, 10.0, 1.0),     // non-positive timestamp
        ] {
            write_candles_parquet(&path, &[Candle::new(1, 10.0, 11.0, 9.0, 10.5, 100.0), bad]).unwrap();
            let error = read_candles_parquet(&path).unwrap_err().to_string();
            assert!(error.starts_with("historical_data_unavailable: invalid parquet candle row 2"), "{error}");
        }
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
    fn us_request_bounds_and_minute_input_use_et() {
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
        let filtered = filter_backtest_minutes(
            vec![
                Candle::new(pre, 1.0, 1.0, 1.0, 1.0, 1.0),
                Candle::new(regular, 2.0, 2.0, 2.0, 2.0, 2.0),
            ],
            &req,
            CandleInterval::Minute(1),
        );
        assert_eq!(filtered.iter().map(|bar| bar.ts).collect::<Vec<_>>(), vec![pre, regular]);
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
mod b33b_s2b_tests {
    use super::*;

    use crate::us_ticker_identity::coords;
    use crate::us_ticker_identity::identity_map::{
        AttributionGrade, ConflictState, IdentityMapStore, IdentityRecord, ValidityBasis,
    };
    use crate::us_ticker_identity::UsSecurityKey;

    struct ByIdFixture(PathBuf);

    impl ByIdFixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "sol-b33b-s2b-{}",
                crate::candle_wal::tx_id()
            ));
            std::fs::create_dir_all(&root).unwrap();
            coords::initialize_by_id_layout(root.to_str().unwrap(), "generation-1").unwrap();
            Self(root)
        }

        fn root(&self) -> &str {
            self.0.to_str().unwrap()
        }

        fn store(&self) -> IdentityMapStore {
            IdentityMapStore::new(&coords::identity_dir(self.root()))
        }

        fn write(&self, period: &str, key: &UsSecurityKey, candles: &[Candle]) {
            let path = coords::by_id_csv_path(self.root(), period, key).unwrap();
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let rows = candles
                .iter()
                .map(|candle| crate::candle_csv::Row::legacy(*candle).encode())
                .collect::<String>();
            std::fs::write(path, rows).unwrap();
        }

        fn seeded_key(&self, symbol: &str) -> UsSecurityKey {
            self.store()
                .load()
                .unwrap()
                .records()
                .iter()
                .find(|record| record.symbol == symbol)
                .unwrap()
                .security_key()
                .clone()
        }

        fn revision(&self) -> u64 {
            self.store().load().unwrap().revision()
        }
    }

    impl Drop for ByIdFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn date(day: &str) -> chrono::NaiveDate {
        chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap()
    }

    fn day_ts(day: &str) -> i64 {
        date(day).and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp()
    }

    fn day_candle(day: &str) -> Candle {
        Candle::new(day_ts(day), 10.0, 11.0, 9.0, 10.5, 100.0)
    }

    fn flat_candle(day: &str) -> Candle {
        Candle::new(day_ts(day), 10.0, 10.0, 10.0, 10.0, 0.0)
    }

    fn life(
        symbol: &str,
        generation: u16,
        from: &str,
        to: Option<&str>,
    ) -> IdentityRecord {
        let mut record =
            IdentityRecord::new(symbol, "NAS", None, None, None, generation).unwrap();
        record.valid_from = Some(date(from));
        record.valid_to = to.map(date);
        record.validity_basis = ValidityBasis::RegistryOverride;
        record.grade = AttributionGrade::FinalProven;
        record.evidence_urls = vec!["https://example.test/filing".into()];
        record
    }

    fn us_req(symbol: &str, start: &str, end: &str) -> RunRequest {
        RunRequest {
            market: "us".into(),
            symbols: vec![symbol.into()],
            interval: "1d".into(),
            start_date: start.into(),
            end_date: end.into(),
            initial_capital: 100_000.0,
            ..Default::default()
        }
    }

    fn physical_key(
        symbol: &str,
        timeframe: &str,
        key: &UsSecurityKey,
        revision: u64,
    ) -> crate::historical_reader::HistoricalKey {
        crate::historical_reader::HistoricalKey {
            asset: crate::historical_reader::AssetClass::EquityUs,
            market: "us".into(),
            symbol: symbol.into(),
            timeframe: timeframe.into(),
            physical_id: Some(key.as_str().to_owned()),
            identity_map_revision: Some(revision),
        }
    }

    /// §7-4: no legacy `{symbol}.csv` exists; two lives of one ticker resolve to
    /// distinct physical keys, distinct idempotency keys and distinct cache hits.
    #[tokio::test]
    async fn b33b_s2b_two_lives_alternate_without_legacy_files() {
        let fixture = ByIdFixture::new();
        let root = fixture.root();
        let old = life("S2BLIFE", 1, "2020-01-01", Some("2020-12-31"));
        let new = life("S2BLIFE", 2, "2021-01-01", None);
        let old_key = old.security_key().clone();
        let new_key = new.security_key().clone();
        fixture.store().register(old).unwrap();
        fixture.store().register(new).unwrap();

        assert!(!std::path::Path::new(root)
            .join("candle-store/us/D/S2BLIFE.csv")
            .exists());
        fixture.write("D", &old_key, &[day_candle("2020-06-01"), day_candle("2020-12-31")]);
        fixture.write(
            "D",
            &new_key,
            &[
                day_candle("2020-12-31"),
                day_candle("2021-02-01"),
                day_candle("2021-06-01"),
            ],
        );

        // ① whole request inside the registered closed life (case 3).
        let old_load = load_candle_map(root, &us_req("S2BLIFE", "2020-06-01", "2020-12-31"))
            .await
            .unwrap();
        let old_ts: Vec<_> = old_load.candles_by_symbol["S2BLIFE"].iter().map(|c| c.ts).collect();
        assert_eq!(old_ts, vec![day_ts("2020-06-01"), day_ts("2020-12-31")]);
        assert!(old_load
            .data_warnings
            .iter()
            .any(|warning| warning == "us_historical_ticker_lifecycle_selected"));

        // ② the new life (case 1) returns only the new file.
        let new_load = load_candle_map(root, &us_req("S2BLIFE", "2021-01-02", "2021-06-30"))
            .await
            .unwrap();
        let new_ts: Vec<_> = new_load.candles_by_symbol["S2BLIFE"].iter().map(|c| c.ts).collect();
        assert_eq!(new_ts, vec![day_ts("2021-02-01"), day_ts("2021-06-01")]);

        // ③ the crossing request selects only the new life and clips at its start.
        let cross = load_candle_map(root, &us_req("S2BLIFE", "2020-06-01", "2021-06-30"))
            .await
            .unwrap();
        let cross_ts: Vec<_> = cross.candles_by_symbol["S2BLIFE"].iter().map(|c| c.ts).collect();
        assert_eq!(cross_ts, vec![day_ts("2021-02-01"), day_ts("2021-06-01")]);
        assert!(cross.data_warnings.iter().any(|warning| {
            warning == "us_ticker_lifecycle_clipped: prior_lifecycle_registered=true"
        }));

        let revision = fixture.revision();
        let old_physical = physical_key("S2BLIFE", "D", &old_key, revision);
        let new_physical = physical_key("S2BLIFE", "D", &new_key, revision);
        assert_ne!(old_physical.idempotency_key(), new_physical.idempotency_key());
        assert!(old_physical.idempotency_key().contains(old_key.as_str()));
        assert!(new_physical.idempotency_key().contains(new_key.as_str()));

        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let snapshot = crate::historical_reader::HistoricalReadSnapshot::new(
            crate::historical_reader::HistoricalAuthorityProof::capture(root).unwrap(),
        );
        let old_rows = vec![day_candle("2020-06-01")];
        let new_rows = vec![day_candle("2021-02-01")];
        cache
            .load_required_with_generation(
                root,
                old_physical.clone(),
                "b33b-cache",
                None,
                None,
                &snapshot,
                || Ok(old_rows.clone()),
            )
            .unwrap();
        let (_, generation) = cache
            .load_required_with_generation(
                root,
                old_physical,
                "b33b-cache",
                None,
                None,
                &snapshot,
                || -> Result<Vec<Candle>, String> { panic!("warm cache must hit") },
            )
            .unwrap();
        assert!(generation.is_current());
        cache
            .load_required_with_generation(
                root,
                new_physical,
                "b33b-cache",
                None,
                None,
                &snapshot,
                || Ok(new_rows.clone()),
            )
            .unwrap();
        assert_eq!(cache.index_entries(), 2);

        // ④ a registered closed life that was never stored is not a generic miss.
        let old_path = coords::by_id_csv_path(root, "D", &old_key).unwrap();
        std::fs::remove_file(old_path).unwrap();
        let error = load_candle_map(root, &us_req("S2BLIFE", "2020-06-01", "2020-12-31"))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("historical_data_unavailable: ticker_lifecycle_unproven"),
            "{error}"
        );
    }

    /// §7-1/§7-2: unregistered prior life fails closed before listing, SCKT
    /// keeps trading and outside rows, and 0b reports the provisional warning.
    #[tokio::test]
    async fn b33b_s2b_case2b_sckt_and_provisional_warnings() {
        let fixture = ByIdFixture::new();
        let root = fixture.root();

        // GPRO form: only the current life's start is proven.
        let gpro = fixture.seeded_key("GPRO");
        fixture.write("D", &gpro, &[day_candle("2014-07-01")]);
        let before = load_candle_map(root, &us_req("GPRO", "2013-01-02", "2013-12-31"))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            before.contains("prior_ticker_lifecycle_unregistered"),
            "{before}"
        );
        let straddle = load_candle_map(root, &us_req("GPRO", "2013-01-02", "2015-01-02"))
            .await
            .unwrap();
        let rows = &straddle.candles_by_symbol["GPRO"];
        assert!(rows.iter().all(|candle| candle.ts >= day_ts("2014-06-26")));
        assert!(straddle.data_warnings.iter().any(|warning| {
            warning == "us_ticker_lifecycle_clipped: prior_lifecycle_registered=false"
        }));

        // SCKT 0c: the D rows keep genuine trading and outside V0 rows, drop the
        // in-quarantine flat V0; the W file drops the weekend label.
        let sckt = fixture.seeded_key("SCKT");
        fixture.write(
            "D",
            &sckt,
            &[
                flat_candle("2012-06-01"),
                day_candle("2012-06-04"),
                flat_candle("2016-09-01"),
            ],
        );
        fixture.write("W", &sckt, &[day_candle("2012-06-02")]);
        let daily_req = us_req("SCKT", "2012-01-01", "2016-12-31");
        let daily_loader = ProvenHistoricalLoader::capture(root, &daily_req, &crate::historical_reader::HistoricalCandleCache::new()).unwrap();
        let daily = daily_loader.us(root, "SCKT", "1d", None, None).unwrap();
        assert_eq!(daily.len(), 2, "{daily:?}");
        assert_eq!(
            daily.iter().map(|candle| candle.ts).collect::<Vec<_>>(),
            vec![day_ts("2012-06-04"), day_ts("2016-09-01")]
        );
        let weekly_req = us_req("SCKT", "2012-06-01", "2012-06-30");
        let weekly_loader = ProvenHistoricalLoader::capture(root, &weekly_req, &crate::historical_reader::HistoricalCandleCache::new()).unwrap();
        assert!(weekly_loader
            .us(root, "SCKT", "1w", None, None)
            .unwrap()
            .is_empty());

        let provisional =
            IdentityRecord::new("S2BPROV", "NAS", None, None, None, 1).unwrap();
        let provisional_key = provisional.security_key().clone();
        fixture.store().register(provisional).unwrap();
        fixture.write("D", &provisional_key, &[day_candle("2024-05-01")]);
        let summary = load_candle_map(root, &us_req("S2BPROV", "2024-01-02", "2024-12-31"))
            .await
            .unwrap();
        assert_eq!(summary.candles_by_symbol["S2BPROV"].len(), 1);
        assert!(
            summary
                .data_warnings
                .iter()
                .any(|warning| warning == "us_identity_provisional_unverified"),
            "{:?}",
            summary.data_warnings
        );
    }

    /// §3-2: a conflict revision bump invalidates the warm proof immediately and
    /// the next read fails closed instead of reusing the provisional bytes.
    #[tokio::test]
    async fn b33b_s2b_revision_bump_invalidates_and_fails_closed() {
        let fixture = ByIdFixture::new();
        let root = fixture.root();
        let provisional =
            IdentityRecord::new("S2BREV", "NAS", None, None, None, 1).unwrap();
        let key = provisional.security_key().clone();
        fixture.store().register(provisional).unwrap();
        fixture.write("D", &key, &[day_candle("2024-05-01")]);
        let request = us_req("S2BREV", "2024-01-02", "2024-12-31");
        let first = load_candle_map(root, &request).await.unwrap();
        assert!(first
            .data_warnings
            .iter()
            .any(|warning| warning == "us_identity_provisional_unverified"));

        let revision = fixture.revision();
        let physical = physical_key("S2BREV", "D", &key, revision);
        let cache = crate::historical_reader::HistoricalCandleCache::new();
        let snapshot = crate::historical_reader::HistoricalReadSnapshot::new(
            crate::historical_reader::HistoricalAuthorityProof::capture(root).unwrap(),
        );
        let rows = vec![day_candle("2024-05-01")];
        let (_, generation) = cache
            .load_required_with_generation(
                root,
                physical.clone(),
                "b33b-rev",
                None,
                None,
                &snapshot,
                || Ok(rows.clone()),
            )
            .unwrap();
        assert!(generation.is_current());

        fixture
            .store()
            .update(&key, |record| {
                record.conflict_state = ConflictState::PendingBoundaryVerification;
                Ok(())
            })
            .unwrap();
        assert!(!generation.is_current());

        let next_snapshot = crate::historical_reader::HistoricalReadSnapshot::new(
            crate::historical_reader::HistoricalAuthorityProof::capture(root).unwrap(),
        );
        let calls = std::sync::atomic::AtomicUsize::new(0);
        cache
            .load_required_with_generation(
                root,
                physical,
                "b33b-rev",
                None,
                None,
                &next_snapshot,
                || -> Result<Vec<Candle>, String> {
                    calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    Ok(rows.clone())
                },
            )
            .unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);

        let error = load_candle_map(root, &request).await.unwrap_err().to_string();
        assert!(
            error.contains("historical_data_unavailable: pending_boundary_verification"),
            "{error}"
        );
    }

    fn minute_candle(day: &str, time: &str) -> Candle {
        let ts = crate::us_session::local_yyyymmdd_hhmmss_to_epoch(
            &day.replace('-', ""),
            time,
        );
        Candle::new(ts, 10.0, 11.0, 9.0, 10.5, 100.0)
    }

    /// Blockers 1/2: probes read the by-id coordinate and only the resolved
    /// life's rows; prepared-equity warmup bars after `valid_from` survive.
    #[tokio::test]
    async fn b33b_s2b_optional_probes_read_by_id_and_prepared_keeps_warmup() {
        let fixture = ByIdFixture::new();
        let root = fixture.root();
        let old = life("S2BPROB", 1, "2020-01-01", Some("2020-12-31"));
        let new = life("S2BPROB", 2, "2021-01-01", None);
        let old_key = old.security_key().clone();
        let new_key = new.security_key().clone();
        fixture.store().register(old).unwrap();
        fixture.store().register(new).unwrap();
        fixture.write(
            "D",
            &old_key,
            &[day_candle("2020-06-01"), day_candle("2020-06-02")],
        );
        fixture.write("D", &new_key, &[day_candle("2021-02-01")]);
        let pre_life = minute_candle("2019-12-31", "100000");
        let first = minute_candle("2020-06-01", "100000");
        let second = minute_candle("2020-06-02", "100000");
        let unrelated = minute_candle("2021-02-01", "100000");
        fixture.write("1m", &old_key, &[pre_life, first, second]);
        fixture.write("1m", &new_key, &[unrelated]);

        let probe = us_req("S2BPROB", "2020-06-01", "2020-06-30");
        let loader = ProvenHistoricalLoader::capture(root, &probe, &crate::historical_reader::HistoricalCandleCache::new()).unwrap();
        let optional = loader.optional_equity(root, "S2BPROB", "1d").unwrap();
        assert_eq!(
            optional.iter().map(|candle| candle.ts).collect::<Vec<_>>(),
            vec![day_ts("2020-06-01"), day_ts("2020-06-02")]
        );
        let labels = loader.native_minute_labels(root, "S2BPROB", "1m").unwrap();
        assert_eq!(labels, vec![first.ts, second.ts]);

        // Prepared-equity warmup: same proven life before request.start, while
        // the pre-listing row and the later life stay excluded.
        let warmup = life("S2BPREP", 1, "2024-01-01", None);
        let warmup_key = warmup.security_key().clone();
        fixture.store().register(warmup).unwrap();
        fixture.write(
            "D",
            &warmup_key,
            &[
                day_candle("2023-12-15"),
                day_candle("2024-01-10"),
                day_candle("2024-01-20"),
                day_candle("2024-02-01"),
                day_candle("2024-02-02"),
                day_candle("2024-02-05"),
            ],
        );
        let prepared_req = us_req("S2BPREP", "2024-02-01", "2024-02-05");
        let prepared_loader = ProvenHistoricalLoader::capture(root, &prepared_req, &crate::historical_reader::HistoricalCandleCache::new()).unwrap();
        let (rows, diagnostic) = prepared_loader
            .prepared_equity(root, "S2BPREP", "1d", "self", 2)
            .unwrap();
        assert_eq!(diagnostic.acquired_preroll_bars, 2);
        let stamps: Vec<_> = rows.iter().map(|candle| candle.ts).collect();
        assert_eq!(stamps.first(), Some(&day_ts("2024-01-10")));
        assert!(stamps.contains(&day_ts("2024-01-10")));
        assert!(stamps.contains(&day_ts("2024-01-20")));
        assert!(!stamps.contains(&day_ts("2023-12-15")));
        assert!(stamps.contains(&day_ts("2024-02-01")));
        assert!(stamps.contains(&day_ts("2024-02-05")));
    }
}

#[cfg(test)]
#[path = "u28c_tests.rs"]
mod u28c_tests;

/// Replay clocks depend on received bar labels, never calendar completion.
pub(crate) fn prepare_bar_settlements(
    _data_root: &str,
    req: &RunRequest,
    candles: &HashMap<String, Vec<Candle>>,
    _plan: Option<&crate::graph_runtime::model::RuntimeGraphPlan>,
) -> Result<RunRequest, String> {
    let mut prepared = req.clone();
    prepared.bar_settlements = bar_settlements(req, candles)?;
    Ok(prepared)
}

pub(super) fn bar_settlements(
    req: &RunRequest,
    candles: &HashMap<String, Vec<Candle>>,
) -> Result<std::collections::BTreeMap<i64, i64>, String> {
    candles.values().flatten().map(|c| Ok((c.ts, bar_available_at(req, c.ts)?))).collect()
}

pub(super) fn bar_available_at(req: &RunRequest, ts: i64) -> Result<i64, String> {
    match req.candle_interval().map_err(|e| e.to_string())? {
        CandleInterval::Minute(minutes) => Ok(ts + if req.is_us() { i64::from(minutes) * 60 } else { 0 }),
        interval => {
            let tf = match interval { CandleInterval::Daily => "D", CandleInterval::Weekly => "W",
                CandleInterval::Monthly => "M", CandleInterval::Yearly => "Y", _ => unreachable!() };
            crate::backtester::period_available_at(ts, tf, req.is_us())
        },
    }
}

/// Date labels do not become instants when daily-buy accounting reads them.
pub(super) fn bar_trading_date(req: &RunRequest, ts: i64) -> Result<String, String> {
    let at = chrono::DateTime::from_timestamp(ts, 0).ok_or("invalid bar timestamp")?;
    let date = if req.candle_interval().map_err(|e| e.to_string())?.is_intraday() {
        let zone = if req.is_us() { chrono_tz::America::New_York } else { chrono_tz::Asia::Seoul };
        at.with_timezone(&zone).date_naive()
    } else {
        at.date_naive()
    };
    Ok(date.to_string())
}
