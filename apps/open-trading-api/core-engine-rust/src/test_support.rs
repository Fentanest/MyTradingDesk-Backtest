//! Shared test-only guards, wait helpers, fixtures, and time helpers.
#![cfg(test)]

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::time::Duration;

use serde_json::Value;

/// Restores process environment variables when dropped, including on panic.
pub(crate) struct EnvGuard {
    saved: Vec<(&'static str, Option<OsString>)>,
}

impl EnvGuard {
    fn empty() -> Self {
        Self { saved: Vec::new() }
    }

    fn remember(&mut self, key: &'static str) -> Option<OsString> {
        let previous = std::env::var_os(key);
        self.saved.push((key, previous.clone()));
        previous
    }

    pub(crate) fn set(key: &'static str, value: impl AsRef<OsStr>) -> Self {
        let mut guard = Self::empty();
        guard.remember(key);
        std::env::set_var(key, value);
        guard
    }


}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (key, previous) in self.saved.iter().rev() {
            if let Some(value) = previous {
                std::env::set_var(key, value);
            } else {
                std::env::remove_var(key);
            }
        }
    }
}

/// Poll `ready` until it returns true, failing the test after `timeout`.
pub(crate) async fn wait_until(timeout: Duration, mut ready: impl FnMut() -> bool) {
    tokio::time::timeout(timeout, async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out after {timeout:?}"));
}

pub(crate) async fn wait_until_named(
    label: &str,
    timeout: Duration,
    mut ready: impl FnMut() -> bool,
) {
    tokio::time::timeout(timeout, async {
        while !ready() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {label}"));
}

/// Capture `tracing` event fields as JSON values.
pub(crate) struct TracingFields(pub serde_json::Map<String, serde_json::Value>);

impl tracing::field::Visit for TracingFields {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0
            .insert(field.name().into(), serde_json::Value::from(value));
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        self.0
            .insert(field.name().into(), serde_json::Value::from(value));
    }

    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        self.0
            .insert(field.name().into(), serde_json::Value::from(value));
    }

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        self.0
            .insert(field.name().into(), serde_json::Value::from(value));
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.insert(
            field.name().into(),
            serde_json::Value::from(format!("{value:?}")),
        );
    }
}

/// Await `io` while a blocking task keeps Tokio's paused clock from advancing.
pub(crate) async fn frozen_io<F: std::future::Future>(io: F) -> F::Output {
    let (release, held) = std::sync::mpsc::channel::<()>();
    let hold = tokio::task::spawn_blocking(move || {
        let _ = held.recv();
    });
    let out = io.await;
    drop(release);
    hold.await.unwrap();
    out
}


/// Attach a synthetic boundary override proof to a market-calendar entry.
pub(crate) fn override_entry_for<I>(
    mut entry: crate::calendar_types::MarketCalendarEntry<I>,
    market: &str,
    timezone: &str,
    windows: &[(&str, &str, &str)],
) -> crate::calendar_types::MarketCalendarEntry<I> {
    use crate::calendar_contract::{boundary_proof_id, BoundaryOverrides, BoundaryWindow, Contract};
    let venue = entry.venue.clone();
    let mut overrides = BoundaryOverrides {
        suppressed_windows: vec![],
        timezone: timezone.into(),
        windows: windows
            .iter()
            .map(|(code, start, end)| BoundaryWindow {
                window_code: (*code).into(),
                start: (*start).into(),
                end: (*end).into(),
            })
            .collect(),
        candle_slot_contract_sha256: Contract::load().unwrap().sha256,
        boundary_proof_id: String::new(),
    };
    overrides.boundary_proof_id = boundary_proof_id(
        market,
        &venue,
        &entry.date,
        &overrides,
        &entry
            .proof
            .source_refs
            .iter()
            .cloned()
            .zip(entry.proof.source_row_hashes.iter().cloned())
            .collect::<Vec<_>>(),
    );
    entry.boundary_overrides = Some(overrides);
    entry
}


/// Aggregate candles into calendar-aligned buckets for a strategy timeframe.
pub(crate) fn aggregate_calendar_candles(
    candles: &[crate::candle::Candle],
    timeframe: &str,
) -> Vec<crate::candle::Candle> {
    if candles.is_empty() {
        return Vec::new();
    }
    let mut aggregated = Vec::new();
    let mut current_bucket: Option<crate::candle::Candle> = None;
    let mut current_key: Option<(i32, u32, u32)> = None;
    for candle in candles {
        let Some(bucket_key) = crate::candle_time::calendar_bucket_key(candle.ts, timeframe) else {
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
                current_bucket = Some(crate::candle::Candle::new(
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
                current_bucket = Some(crate::candle::Candle::new(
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


/// `close`-variable comparison condition used by backtester report fixtures.
pub(crate) fn close_cond(op: crate::dsl::RelOp, value: f64) -> crate::dsl::Condition {
    crate::dsl::Condition {
        logic: crate::dsl::Logic::And,
        exprs: vec![crate::dsl::Expr {
            compare_scalar: None,
            compare_operation: None,
            candle_offset_bars: 0,
            left: crate::dsl::Operand::Var("close".to_string()),
            op,
            right: crate::dsl::Operand::Number(value),
        }],
    }
}

pub(crate) fn sample_eligibility(
    listing_start_proof: &str,
    eligibility_start_proof: &str,
) -> crate::data_integrity_ledger::EligibilityEvidence {
    crate::data_integrity_ledger::EligibilityEvidence {
        listing_start_date: Some("2020-01-02".into()),
        listing_start_proof: listing_start_proof.into(),
        listing_end_date: None,
        listing_end_proof: String::new(),
        eligibility_start_date: "2020-01-02".into(),
        eligibility_start_proof: eligibility_start_proof.into(),
        eligibility_end_date: None,
        eligibility_end_proof: String::new(),
    }
}

pub(crate) fn scope_blocked_checkpoint(reason: &str) -> serde_json::Value {
    let mut v =
        serde_json::to_value(crate::candle_store::UpdateProgress::default()).unwrap();
    v["campaign_id"] = serde_json::json!("kr-equity-2026-12-11-1796987400001");
    v["target_date"] = serde_json::json!("2026-12-11");
    v["updated_at"] = serde_json::json!("2026-12-11T11:10:00.001481158+00:00");
    v["unresolved_count"] = serde_json::json!(1);
    v["stopped_because"] = serde_json::json!("scope_blocked");
    v["scope_blocks"] = serde_json::json!({"universe:listing_validity":{"scope":"universe:listing_validity",
        "reason": reason}});
    v["denominator"] = serde_json::Value::Null;
    v["frozen_work_ref"] = serde_json::json!("");
    v["coordinates"] = serde_json::json!({});
    v
}

/// Shared U36 indicator-parameter preflight assertions.
pub(crate) fn assert_preflight_rejected(yaml: &str, overrides: BTreeMap<String, Value>, native: &str) {
    let doc = crate::parser::parse_yaml_str(yaml).unwrap();
    let error = crate::backtest_api::prepare_strategy(&doc, &overrides, "1d", "kr").unwrap_err();
    assert!(error.starts_with("INDICATOR_PARAMETER_INVALID: strategy.indicators[0].params"), "{error}");
    assert!(error.contains("Parameter"), "{error}");
    assert_eq!(crate::strategy::conditions_from_strategy_staged_with_params(&doc, &overrides).unwrap_err(), error);
    assert!(crate::strategy_build::build_custom_strategy_artifact("invalid", native, None)
        .unwrap_err().starts_with("INDICATOR_PARAMETER_INVALID: entry.conditions[0].left"));

    // Use the original unresolved params in the builder graph, including the override.
    let indicator = &doc.strategy.indicators.as_ref().unwrap()[0];
    let graph = serde_json::json!({"entry_trigger":"bar_close", "nodes":[
        {"id":"trigger_bar_close", "kind":"trigger", "data":{"trigger":"bar_close"}},
        {"id":"i", "kind":"indicator", "data":{"indicator_id":indicator.id, "params":indicator.params}}
    ], "edges":[]});
    let builder = serde_json::json!({"algorithm":{"runtimeParams":[{"name":"p","defaultValue":25}], "graph":graph}});
    let graph_error = crate::graph_runtime::model::build_plan_from_builder_state(&builder, &overrides).unwrap_err();
    assert!(graph_error.starts_with("INDICATOR_PARAMETER_INVALID: graph.nodes.i.data.params"), "{graph_error}");
    let mut graph_doc = doc.clone();
    graph_doc.strategy.indicators = None;
    graph_doc.strategy.entry = None;
    graph_doc.strategy.graph = Some(serde_json::from_value(graph).unwrap());
    assert_eq!(crate::backtest_api::prepare_strategy(&graph_doc, &overrides, "1d", "kr").unwrap_err(), graph_error);

}

pub(crate) mod time {
    use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};

    pub(crate) const DAY: i64 = 86_400;

    pub(crate) fn naive(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(year, month, day)
            .and_then(|date| date.and_hms_opt(hour, minute, second))
            .expect("valid wall clock")
    }

    /// Parse either `YYYY-MM-DD` or compact `YYYYMMDD`.
    pub(crate) fn date(raw: &str) -> NaiveDate {
        let format = if raw.contains('-') { "%Y-%m-%d" } else { "%Y%m%d" };
        NaiveDate::parse_from_str(raw, format)
            .unwrap_or_else(|error| panic!("invalid date {raw:?}: {error}"))
    }

    pub(crate) fn instant(raw: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(raw)
            .unwrap_or_else(|error| panic!("invalid RFC3339 instant {raw:?}: {error}"))
            .with_timezone(&Utc)
    }

    pub(crate) fn utc(raw: &str) -> DateTime<Utc> {
        instant(raw)
    }

    pub(crate) fn epoch(raw: &str) -> i64 {
        instant(raw).timestamp()
    }

    pub(crate) fn day_ts(raw: &str) -> i64 {
        date(raw)
            .and_hms_opt(0, 0, 0)
            .expect("midnight")
            .and_utc()
            .timestamp()
    }

    pub(crate) fn day_ts_ymd(year: i32, month: u32, day: u32) -> i64 {
        naive(year, month, day, 0, 0, 0).and_utc().timestamp()
    }

    pub(crate) fn utc_ts(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
    ) -> i64 {
        naive(year, month, day, hour, minute, 0)
            .and_utc()
            .timestamp()
    }

    /// KST wall-clock tuple (same calendar fields as the Korean market).
    pub(crate) fn kst(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
    ) -> NaiveDateTime {
        naive(year, month, day, hour, minute, 0)
    }

    pub(crate) fn minute_ts(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
    ) -> i64 {
        crate::candle_time::kst_naive_to_epoch(kst(year, month, day, hour, minute))
    }

    /// KST instant from compact date (`YYYYMMDD`) and `HHMM`/`HHMMSS`.
    pub(crate) fn kst_ts(date_text: &str, time_text: &str) -> i64 {
        let date = date(date_text);
        let digits = time_text.as_bytes();
        let hour: u32 = time_text[0..2].parse().expect("hour");
        let minute: u32 = time_text[2..4].parse().expect("minute");
        let second: u32 = if digits.len() == 6 {
            time_text[4..6].parse().expect("second")
        } else {
            assert_eq!(digits.len(), 4, "time must be HHMM or HHMMSS: {time_text:?}");
            0
        };
        crate::candle_time::kst_naive_to_epoch(
            date.and_hms_opt(hour, minute, second)
                .expect("valid KST wall clock"),
        )
    }

    pub(crate) fn et_naive(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) -> NaiveDateTime {
        naive(year, month, day, hour, minute, second)
    }

    pub(crate) fn et_ymd(
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    ) -> i64 {
        crate::us_session::local_naive_to_epoch(naive(
            year, month, day, hour, minute, second,
        ))
    }


    pub(crate) fn et_date_time(date_text: &str, time_text: &str) -> i64 {
        crate::us_session::local_yyyymmdd_hhmmss_to_epoch(date_text, time_text)
    }
}
