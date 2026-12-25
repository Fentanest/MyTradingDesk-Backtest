//! U11 today is a fixed-clock raw 1m projection, not a filter over old 3m bars.
//! Received source rows form bars; constituent coverage remains diagnostic.
//! No quote seed, K+N synthesis, fabricated observation clock or writer fallback.
//! Source rows/generation/failure facts travel together; grouping arguments must
//! preserve rejection precedence and the distinction between failed/incomplete.
use crate::{
    candle::Candle,
    candle_expectations::{ExpectationEngine, LiveSlots, Slot, SlotKind},
    candle_store, series_fetch,
    state::EngineState,
};
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub fn query(raw: Option<&str>) -> Result<Option<String>, &'static str> {
    let url = reqwest::Url::parse(&format!("http://localhost/?{}", raw.unwrap_or("")))
        .map_err(|_| "invalid query")?;
    let pairs: Vec<_> = url.query_pairs().collect();
    if !pairs.iter().any(|(k, _)| k == "window") {
        return Ok(None);
    }
    let mut seen = BTreeSet::new();
    for (key, value) in &pairs {
        if !matches!(key.as_ref(), "venue" | "period" | "window")
            || value.is_empty()
            || !seen.insert(key.as_ref())
        {
            return Err("today query permits venue/period/window once");
        }
    }
    let get = |key: &str| {
        pairs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_ref())
    };
    if get("window") != Some("today")
        || get("period") != Some("3m")
        || !matches!(get("venue"), Some("krx" | "nxt" | "unified"))
    {
        return Err("today requires KR venue and period=3m");
    }
    Ok(get("venue").map(str::to_string))
}

#[derive(Clone, Debug)]
pub struct Input {
    pub candle: Candle,
    pub source: String,
    pub generation_id: Option<String>,
    pub end_label: bool,
    pub observed_until: Option<i64>,
    pub complete: bool,
    pub acquired_at: Option<DateTime<Utc>>,
}
pub fn market(venue: &str) -> &'static str {
    match venue {
        "krx" => "J",
        "nxt" => "NX",
        _ => "UN",
    }
}
fn rfc(ts: i64) -> Option<String> {
    DateTime::<Utc>::from_timestamp(ts, 0)
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}
fn valid(c: Candle) -> bool {
    crate::candle_integrity::violations(&[c]).is_empty()
}
fn start(slot: &Slot, grid: &LiveSlots) -> i64 {
    if matches!(slot.kind, SlotKind::SinglePrint { .. }) {
        return slot.ts_end;
    }
    grid.execution_windows
        .iter()
        .filter(|w| w.emission == "Continuous" && w.start_ts < slot.ts_end && w.end_ts > slot.ts)
        .map(|w| w.start_ts.max(slot.ts))
        .min()
        .unwrap_or(slot.ts)
}

pub struct Sources {
    pub inputs: Vec<Input>,
    pub generation: Value,
    pub failed: bool,
    pub incomplete: bool,
}

fn session_slots(venue: &str, date: chrono::NaiveDate) -> anyhow::Result<(LiveSlots, LiveSlots)> {
    let engine = ExpectationEngine::with_calendar((), &crate::calendar_contract::contract_dir(), 0)?;
    Ok((engine.session_live_slots(market(venue),date,"3m")?,engine.session_live_slots(market(venue),date,"1m")?))
}

pub fn project(
    symbol: &str,
    venue: &str,
    as_of: DateTime<Utc>,
    grid: &LiveSlots,
    source_grid: &LiveSlots,
    sources: Sources,
) -> Value {
    let Sources {
        inputs,
        generation: source_generation,
        failed: source_failed,
        incomplete: source_incomplete,
    } = sources;
    let now = as_of.timestamp();
    let projection = if grid.slots.is_empty() || grid.start_ts.is_some_and(|start| now < start) {
        session_slots(venue,as_of.with_timezone(&chrono_tz::Asia::Seoul).date_naive()).ok()
    } else { None };
    let (bar_grid, bar_source_grid) = projection.as_ref().map(|(g,s)|(g,s)).unwrap_or((grid,source_grid));
    let mut rejected = vec![];
    let mut rows: BTreeMap<i64, Input> = BTreeMap::new();
    let mut conflicts = BTreeSet::new();
    for mut input in inputs {
        let raw_ts = input.candle.ts;
        let slot = bar_source_grid.slots.iter().find(|s| {
            if input.end_label {
                s.ts_end == raw_ts
            } else {
                s.ts == raw_ts
            }
        });
        let rejection = if !valid(input.candle) {
            Some("invalid_ohlcv")
        } else if input.source.is_empty()
            || input.source == "legacy_unattributed"
            || input.generation_id.is_none()
        {
            Some("source_unverified")
        } else if let Some(slot) = slot {
            if raw_ts > now || input.observed_until.is_some_and(|t| t > now) {
                Some("future_observation")
            } else if start(slot, bar_source_grid) > now {
                Some("future_slot")
            } else {
                None
            }
        } else {
            Some("outside_source_slot")
        };
        if let Some(reason) = rejection {
            rejected.push(json!({"ts":raw_ts,"source":input.source,"reason":reason}));
            continue;
        }
        let slot = slot.unwrap();
        // LS end labels are checked against N2's actual boundary helper.
        if input.end_label
            && !matches!(slot.kind, SlotKind::SinglePrint { .. })
            && crate::candle_expectations::boundary_fixed_start(
                raw_ts,
                "1m",
                start(slot, bar_source_grid),
                None,
            )
            .is_err()
        {
            rejected.push(json!({"ts":raw_ts,"source":input.source,"reason":"invalid_end_label"}));
            continue;
        }
        input.candle.ts = slot.ts;
        if let Some(old) = rows.get(&slot.ts) {
            if old.candle != input.candle {
                conflicts.insert(slot.ts);
                rejected
                    .push(json!({"ts":slot.ts,"source":input.source,"reason":"source_conflict"}));
            }
        } else {
            rows.insert(slot.ts, input);
        }
    }
    for ts in conflicts {
        rows.remove(&ts);
    }
    let mut candles = vec![];
    let mut missing = vec![];
    let mut required_count = 0;
    let mut observed_count = 0;
    let mut data_as_of = None;
    let mut unknown_observation = false;
    for slot in &bar_grid.slots {
        if start(slot, bar_grid) > now {
            continue;
        }
        let settled = slot.settled_at <= now;
        if settled {
            required_count += 1;
        }
        let constituents: Vec<_> = bar_source_grid
            .slots
            .iter()
            .filter(|s| {
                if matches!(slot.kind, SlotKind::SinglePrint { .. }) {
                    matches!(s.kind, SlotKind::SinglePrint { .. }) && s.ts_end == slot.ts_end
                } else {
                    !matches!(s.kind, SlotKind::SinglePrint { .. })
                        && s.ts >= slot.ts
                        && s.ts < slot.ts_end
                }
            })
            .filter(|s| settled || start(s, bar_source_grid) <= now)
            .collect();
        let constituents_complete = !constituents.is_empty()
            && constituents.iter().all(|s| {
                rows.get(&s.ts).is_some_and(|r| {
                    r.complete && r.observed_until.is_some_and(|t| t >= s.ts_end && t <= now)
                })
            });
        let available: Vec<_> = constituents
            .iter()
            .filter_map(|s| rows.get(&s.ts))
            .collect();
        let retained_stale = available.iter().any(|row| {
            row.acquired_at
                .is_some_and(|at| as_of.signed_duration_since(at).num_seconds() >= 20)
        });
        let complete = constituents_complete && !retained_stale;
        if !complete {
            missing.push(json!({"ts":slot.ts,"reason":if settled {"missing_required_source_slot"} else {"forming_capture_incomplete"}}));
        }
        if available.is_empty() {
            continue;
        }
        let first = available[0].candle;
        let source_acquired_at = available.iter().filter_map(|r| r.acquired_at).min();
        let mut c = Candle::new(slot.ts, first.open, first.high, first.low, first.close, 0.0);
        let mut sources = BTreeSet::new();
        for row in available {
            c.high = c.high.max(row.candle.high);
            c.low = c.low.min(row.candle.low);
            c.close = row.candle.close;
            c.volume += row.candle.volume;
            sources.insert(row.source.clone());
            if let Some(t) = row.observed_until {
                data_as_of = Some(data_as_of.map_or(t, |v: i64| v.max(t)));
            } else {
                unknown_observation = true;
            }
        }
        if settled && complete {
            observed_count += 1;
        }
        let mut value = serde_json::to_value(c).unwrap();
        value["finality"] = json!(if settled && complete {
            "final"
        } else {
            "forming"
        });
        value["capture_coverage"] = json!(if complete { "complete" } else { "partial" });
        value["stale"] = json!(retained_stale);
        value["source_acquired_at"] = json!(source_acquired_at.map(|at| at.to_rfc3339()));
        value["source"] = json!(sources.into_iter().collect::<Vec<_>>().join("+"));
        candles.push(value);
    }
    let mut status = if source_failed && candles.is_empty() {
        "fetch_failed"
    } else if candles.is_empty() {
        "no_data"
    } else if !missing.is_empty()
        || !rejected.is_empty()
        || source_incomplete
        || source_failed
        || unknown_observation
    {
        "partial"
    } else {
        "available"
    };
    if grid.calendar_state == "Unknown" {
        status = "calendar_unavailable";
    } else if grid.calendar_state == "KnownClosed" {
        status = "closed_day";
    } else if grid.start_ts.is_some_and(|t| now < t) {
        status = "before_open";
    }
    let coverage_status = if status == "available" {
        "complete"
    } else if candles.is_empty() {
        "unavailable"
    } else {
        "partial"
    };
    let day_final = status == "available"
        && grid.end_ts.is_some_and(|t| t <= now)
        && grid.slots.iter().all(|s| s.settled_at <= now);
    let current = grid
        .slots
        .iter()
        .find(|s| start(s, grid) <= now && now < s.ts_end);
    let current_row = current.and_then(|s| candles.iter().find(|c| c["ts"] == s.ts));
    let mut result = json!({"schema_version":1,"mode":"today","symbol":symbol,"market_session":market(venue),
        "venue":venue,"period":"3m","trading_date":as_of.with_timezone(&chrono_tz::Asia::Seoul).date_naive().to_string(),
        "timezone":"Asia/Seoul","as_of":as_of.to_rfc3339_opts(chrono::SecondsFormat::Secs,true),
        "data_as_of":if unknown_observation {None} else {data_as_of.and_then(rfc)},
        "window":{"start_ts":grid.start_ts,"end_ts":grid.end_ts},
        "calendar_state":grid.calendar_state,"calendar_basis":grid.calendar_basis,"calendar_proof":grid.calendar_proof,
        "calendar_axes":grid.calendar_axes,"candle_slot_contract_sha256":grid.calendar_proof.candle_slot_contract_sha256,
        "source_generation":source_generation,"expected_slots":grid.slots,"source_slots":source_grid.slots,
        "execution_windows":grid.execution_windows,"candles":candles,
        "coverage_status":coverage_status,"day_final":day_final,
        "coverage":{"required_count":required_count,"observed_count":observed_count,"missing_slots":missing,"rejected_rows":rejected},
        "window_status":status,"source":"store+ls","empty_kind":if status=="no_data" {"no_data"} else {""},
        "empty_reason":if status=="available" {""} else {status},"error":if source_failed {"today_source_failed"} else {""},
        "current_bar_state":if current.is_none() {"not_expected"} else if current_row.is_some() {"present"} else {"missing_retryable"},
        "current_bar_ts":current_row.map(|c| c["ts"].clone()),"expected_bucket":current.map(|s| s.ts),
        "latest_bar_date":data_as_of.and_then(|ts| DateTime::<Utc>::from_timestamp(ts, 0)).map(|at| at.with_timezone(&chrono_tz::Asia::Seoul).format("%Y%m%d").to_string()),"realtime_asof":as_of.to_rfc3339()});
    if grid.calendar_state != "KnownOpen" || projection.is_some() {
        // Session-contract boundaries above only group received rows. Do not
        // turn them into calendar expectations, completeness counts or proof.
        for key in ["expected_slots","source_slots","execution_windows"] { result[key] = json!([]); }
        result["coverage"]["required_count"] = json!(0);
        result["coverage"]["observed_count"] = json!(0);
        result["coverage"]["missing_slots"] = json!([]);
        result["day_final"] = json!(false);
        result["expected_bucket"] = Value::Null;
        if grid.calendar_state == "Unknown" {
            result["calendar_proof"] = Value::Null;
            result["candle_slot_contract_sha256"] = Value::Null;
            if !source_failed { result["error"] = json!("calendar_unavailable"); }
        }
    }
    result
}

pub async fn read(state: &EngineState, symbol: &str, venue: &str, as_of: DateTime<Utc>) -> Value {
    read_sources(
        &state.data_root,
        state.ls_auth.as_ref(),
        symbol,
        venue,
        as_of,
    )
    .await
}

/// `finish_kr_read` rechecks `candle_wal` readability (blocking file I/O); run it on
/// the blocking pool. A failed worker leaves the payload fail-closed.
#[allow(clippy::too_many_arguments)]
async fn finish_kr_read_async(
    payload: &mut Value,
    data_root: &str,
    symbol: &str,
    venue: &str,
    as_of: DateTime<Utc>,
    grid: &LiveSlots,
    source_grid: &LiveSlots,
    snapshot: std::sync::Arc<crate::data_integrity_ledger::live_snapshot::LiveSnapshot>,
    raw: &candle_store::today::RawDay,
) {
    let mut moved = std::mem::take(payload);
    let backup = moved.clone();
    let (root, sym, ven) = (data_root.to_owned(), symbol.to_owned(), venue.to_owned());
    let (grid, source_grid, raw) = (grid.clone(), source_grid.clone(), raw.clone());
    #[cfg(test)]
    let (test_clock, test_hook) = (
        crate::series_fetch::today_authority::current_test_clock(),
        crate::intraday_adapter::current_kr_hook(),
    );
    match tokio::task::spawn_blocking(move || {
        // Test fixtures are thread-local; carry them onto the worker (dropped with it).
        #[cfg(test)]
        let _clock_guard = test_clock.map(crate::series_fetch::today_authority::TestClock::attach);
        #[cfg(test)]
        let _hook_guard = test_hook.map(crate::intraday_adapter::attach_kr_hook);
        crate::intraday_adapter::finish_kr_read(
            &mut moved,
            crate::intraday_adapter::KrRead {
                data_root: &root,
                symbol: &sym,
                venue: &ven,
                as_of,
                grid: &grid,
                source_grid: &source_grid,
                snapshot,
                raw: Some(&raw),
            },
        );
        moved
    })
    .await
    {
        Ok(done) => *payload = done,
        Err(error) => {
            #[cfg(test)]
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            let _ = error;
            *payload = backup;
            crate::intraday_adapter::unavailable(payload, "generation_unavailable:worker");
        }
    }
}

pub async fn read_sources(
    data_root: &str,
    client: Option<&crate::ls_rest::LsAuth>,
    symbol: &str,
    venue: &str,
    as_of: DateTime<Utc>,
) -> Value {
    let loaded = (|| -> anyhow::Result<_> {
        let snapshot = crate::data_integrity_ledger::live_snapshot::load(data_root)?;
        let engine = ExpectationEngine::with_loaded_calendar(
            snapshot.clone(),
            &crate::calendar_contract::contract_dir(),
            snapshot.contract.clone(),
            0,
        )?;
        if !snapshot.is_current()? {
            anyhow::bail!("calendar changed during load");
        }
        let date = as_of.with_timezone(&chrono_tz::Asia::Seoul).date_naive();
        Ok((
            engine.expected_live_slots(market(venue), date, "3m")?,
            engine.expected_live_slots(market(venue), date, "1m")?,
            snapshot,
        ))
    })();
    let date = as_of.with_timezone(&chrono_tz::Asia::Seoul).date_naive();
    let loaded = loaded.map(|(grid,source_grid,snapshot)|(grid,source_grid,Some(snapshot)))
        .or_else(|_| session_slots(venue,date).map(|(grid,source_grid)|(grid,source_grid,None)));
    let (grid, source_grid, snapshot) = match loaded {
        Ok(g) => g,
        Err(_) => {
            let mut value = json!({"schema_version":1,"mode":"today","symbol":symbol,"market_session":market(venue),
                "venue":venue,"period":"3m","trading_date":as_of.with_timezone(&chrono_tz::Asia::Seoul).date_naive().to_string(),
                "timezone":"Asia/Seoul","as_of":as_of.to_rfc3339_opts(chrono::SecondsFormat::Secs,true),"data_as_of":null,
                "window":{"start_ts":null,"end_ts":null},"calendar_state":"Unknown","calendar_basis":null,"calendar_proof":null,
                "calendar_axes":[],"candle_slot_contract_sha256":null,"source_generation":{"store":[],"provider":[],"feed":[]},
                "expected_slots":[],"source_slots":[],"execution_windows":[],"candles":[],"coverage_status":"unavailable","day_final":false,
                "coverage":{"required_count":0,"observed_count":0,"missing_slots":[],"rejected_rows":[]},"window_status":"calendar_unavailable",
                "empty_kind":"","empty_reason":"calendar_unavailable","error":"calendar_unavailable",
                "current_bar_state":"not_expected","current_bar_ts":null,"expected_bucket":null});
            value["calendar_axes"] = json!(if venue=="unified" {vec!["krx","nxt"]} else {vec![venue]}.into_iter()
                .map(|v| json!({"venue":v,"state":"Unknown","basis":null,"proof_id":null,"boundary_proof_id":null})).collect::<Vec<_>>());
            crate::intraday_adapter::unavailable(&mut value, "generation_unavailable:calendar");
            return value;
        }
    };
    let date = as_of.with_timezone(&chrono_tz::Asia::Seoul).date_naive();
    let from = crate::candle_time::kst_naive_to_epoch(date.and_hms_opt(0, 0, 0).unwrap());
    crate::intraday_adapter::kr_phase(data_root, "raw_read");
    // BT #126: the bounded CSV read does blocking candle_wal readability/file I/O;
    // keep it off the async worker thread.
    let raw = {
        let (root, sym, ven) = (data_root.to_owned(), symbol.to_owned(), venue.to_owned());
        tokio::task::spawn_blocking(move || {
            candle_store::today::read(&root, &ven, &sym, from, from + 86400)
        })
        .await
        .unwrap_or_else(|_| candle_store::today::RawDay {
            rows: vec![],
            generation_id: None,
            termination: "read_failed".into(),
            bytes_read: 0,
            rows_parsed: 0,
        })
    };
    let source = format!(
        "ls_t8452_exchgubun_{}",
        candle_store::ls_exchgubun_for_venue(venue)
    );
    let mut inputs = Vec::new();
    for row in &raw.rows {
        let stored_end_label = matches!(row.source.as_str(), "ls" | "kis");
        inputs.push(Input {
            candle: row.candle,
            source: if row.source == "ls" {
                source.clone()
            } else {
                row.source.clone()
            },
            // P5F4 writer stores KIS with the LS end-label contract. P7 must
            // resolve old KIS rows/pending before this writer/reader resumes.
            generation_id: if stored_end_label {
                raw.generation_id.clone()
            } else {
                None
            },
            end_label: stored_end_label,
            observed_until: if stored_end_label {
                Some(row.candle.ts)
            } else {
                None
            },
            complete: stored_end_label,
            acquired_at: None,
        });
    }
    let base_generation = json!({"store":raw.generation_id.as_ref().map(|g|vec![json!({"venue":venue,"generation_id":g})]).unwrap_or_default(),"provider":[],"feed":[]});
    let mut base = project(
        symbol,
        venue,
        as_of,
        &grid,
        &source_grid,
        Sources {
            inputs: inputs.clone(),
            generation: base_generation,
            failed: false,
            incomplete: !raw.boundary_proven(),
        },
    );
    if base["day_final"] == true {
        base["source_diagnostics"] = json!({"store_termination":raw.termination,"csv_bytes_read":raw.bytes_read,
            "csv_rows_parsed":raw.rows_parsed,"provider_termination":"skipped_by_guard","provider_pages":0});
        if let Some(snapshot) = snapshot {
            finish_kr_read_async(
                &mut base,
                data_root,
                symbol,
                venue,
                as_of,
                &grid,
                &source_grid,
                snapshot,
                &raw,
            )
            .await;
        } else { crate::intraday_adapter::unavailable(&mut base,"generation_unavailable:calendar"); }
        return base;
    }
    crate::intraday_adapter::kr_phase(data_root, "provider_fetch");
    let signal_args = (data_root.to_owned(), symbol.to_owned(), venue.to_owned());
    let provider = series_fetch::fetch_ls_today_minute_from_client_at_with_signal(
        client,
        symbol,
        venue,
        as_of,
        true,
        move || series_fetch::kr_minute_recovery_signal(&signal_args.0, &signal_args.1, &signal_args.2),
    )
    .await;
    for c in &provider.rows {
        inputs.push(Input {
            candle: *c,
            source: source.clone(),
            generation_id: provider.generation_id.clone(),
            end_label: true,
            observed_until: Some(c.ts),
            complete: true,
            acquired_at: provider
                .row_acquired_at
                .iter()
                .find(|(ts, _)| *ts == c.ts)
                .map(|(_, at)| *at),
        });
    }
    let generation = json!({"store":raw.generation_id.as_ref().map(|g|vec![json!({"venue":venue,"generation_id":g})]).unwrap_or_default(),
        "provider":provider.generation_id.as_ref().map(|g|vec![json!({"venue":venue,"generation_id":g})]).unwrap_or_default(),"feed":[]});
    let mut result = project(
        symbol,
        venue,
        as_of,
        &grid,
        &source_grid,
        Sources {
            inputs,
            generation,
            failed: provider.outcome.failure().is_some(),
            incomplete: !provider.boundary_proven
                || !raw.boundary_proven() && raw.termination != "not_found",
        },
    );
    result["source_diagnostics"] = json!({"store_termination":raw.termination,"csv_bytes_read":raw.bytes_read,
        "csv_rows_parsed":raw.rows_parsed,"provider_termination":provider.termination,"provider_pages":provider.pages,
        "provider_failure_reason":provider.failure_reason,
        "provider_retry_after":provider.retry_after.map(|at| DateTime::<Utc>::from(at).to_rfc3339()),
        "provider_prefix_retry_after":provider.prefix_retry_after.map(|at| DateTime::<Utc>::from(at).to_rfc3339()),
        "provider_missing_range":provider.missing_range.map(|(start,end)| json!({"start_ts":start,"end_ts_exclusive":end}))});
    result["provider_failure_reason"] =
        result["source_diagnostics"]["provider_failure_reason"].clone();
    result["provider_retry_after"] = result["source_diagnostics"]["provider_retry_after"].clone();
    result["provider_prefix_retry_after"] =
        result["source_diagnostics"]["provider_prefix_retry_after"].clone();
    result["provider_missing_range"] =
        result["source_diagnostics"]["provider_missing_range"].clone();
    if let Some(retry) = provider.retry_after {
        result["retry_at"] = json!(DateTime::<Utc>::from(retry).to_rfc3339());
    }
    if let Some(snapshot) = snapshot {
        finish_kr_read_async(
            &mut result,
            data_root,
            symbol,
            venue,
            as_of,
            &grid,
            &source_grid,
            snapshot,
            &raw,
        )
        .await;
    } else { crate::intraday_adapter::unavailable(&mut result,"generation_unavailable:calendar"); }
    if let Some(authority) = provider.authority {
        authority.finish(&mut result);
    }
    if result["candles"]
        .as_array()
        .is_some_and(|rows| rows.iter().any(|row| row["stale"] == true))
    {
        result["stale"] = json!(true);
        result["stale_reason"] = json!("retained_prefix_expired");
        result["client_ttl_sec"] = json!(0);
        result["coverage_status"] = json!("partial");
    }
    result
}

#[cfg(test)]
mod bt126_tests {
    use super::*;
    use crate::candle_store::today::{
        TODAY_GENERATION_IS_CURRENT_THREADS, TODAY_GENERATION_SIGNAL_THREADS, TODAY_READ_THREADS,
    };

    fn threads(
        log: &crate::candle_store::today::ThreadLog,
        root: &str,
    ) -> Vec<std::thread::ThreadId> {
        log.lock()
            .unwrap()
            .iter()
            .filter(|(r, c, _)| r == root && c == "005930")
            .map(|(_, _, t)| *t)
            .collect()
    }

    fn seed(root: &std::path::Path, through: DateTime<Utc>) {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 9, 4).unwrap();
        let ledger = crate::data_integrity_ledger::MarketCalendarLedger {
            schema_version: 2,
            writer_revision: crate::data_integrity_ledger::HOLIDAY_WRITER_REVISION.into(),
            generated_at: "bt126-synthetic".into(),
            entries: vec![crate::candle_expectations::tests::ordinary("kr", "krx", day)],
        };
        let calendar = root.join("shared/market-calendar/market-ledger.json");
        std::fs::create_dir_all(calendar.parent().unwrap()).unwrap();
        std::fs::write(calendar, serde_json::to_vec(&ledger).unwrap()).unwrap();
        let (_, source) = session_slots("krx", day).unwrap();
        let mut csv = String::new();
        for slot in source.slots.iter().filter(|s| s.ts_end <= through.timestamp()) {
            let mut row = crate::candle_csv::Row {
                candle: Candle::new(slot.ts_end, 100., 103., 99., 102., 10.),
                source: "kis".into(),
                price_basis: "raw".into(),
                proof_id: "a".repeat(64),
                row_hash: String::new(),
            };
            row.seal();
            csv.push_str(&row.encode());
        }
        let path = root.join("candle-store/krx/1m/005930.csv");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, csv).unwrap();
    }

    fn at(time: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(&format!("2026-09-04T{time}+09:00"))
            .unwrap()
            .with_timezone(&Utc)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn bt126_today_read_finish_and_recovery_signal_run_off_tokio_runtime_thread() {
        let runtime_tid = std::thread::current().id();
        // a. complete stored day: provider guard skips, read + finish_kr_read only.
        let day_root = crate::test_temp::TestTempDir::new("bt126-today-final");
        seed(&day_root, at("15:30:00"));
        let root = day_root.to_str().unwrap();
        let done = read_sources(root, None, "005930", "krx", at("16:00:00")).await;
        assert_eq!(
            done["source_diagnostics"]["provider_termination"], "skipped_by_guard",
            "{done}"
        );
        for log in [&TODAY_READ_THREADS, &TODAY_GENERATION_IS_CURRENT_THREADS] {
            let seen = threads(log, root);
            assert!(!seen.is_empty());
            assert!(seen.iter().all(|t| *t != runtime_tid));
        }
        // b. open session: provider leg runs, so the recovery signal runs too.
        let open_root = crate::test_temp::TestTempDir::new("bt126-today-open");
        seed(&open_root, at("09:03:00"));
        let root = open_root.to_str().unwrap();
        let auth = crate::ls_rest::LsAuth::test_fixture_at("http://127.0.0.1:1");
        let _ = read_sources(root, Some(&auth), "005930", "krx", at("09:04:00")).await;
        for log in [
            &TODAY_READ_THREADS,
            &TODAY_GENERATION_IS_CURRENT_THREADS,
            &TODAY_GENERATION_SIGNAL_THREADS,
        ] {
            let seen = threads(log, root);
            assert!(!seen.is_empty());
            assert!(seen.iter().all(|t| *t != runtime_tid));
        }
    }
}
