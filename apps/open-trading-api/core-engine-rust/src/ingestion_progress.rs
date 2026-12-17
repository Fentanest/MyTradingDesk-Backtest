//! BT #70-B3 — per (market, venue, timeframe) collection progress, depth and
//! backfill ETA. Read-only projection of the on-disk candle store.
//!
//! The disk scan (file count + first/last row timestamp per CSV) runs on
//! `spawn_blocking`, is cached for 60 s per data root and is single-flight: a
//! per-root async mutex is held across the scan, so concurrent callers wait for
//! one scan instead of repeating it, and no global lock is held during IO.
//! ETA is only reported while a backfill is really running and has throughput.
use crate::collection_targets::{self, Market};
use axum::{extract::{RawQuery, State}, http::StatusCode, Json};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(60);
const KR_TF: &[&str] = &["D", "W", "M", "Y", "1m"];
const US_TF: &[&str] = &["D", "W", "M", "Y", "1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m"];

type Slot = Arc<tokio::sync::Mutex<Option<(Instant, Value)>>>;
static CACHE: Mutex<Option<HashMap<String, Slot>>> = Mutex::new(None);

pub async fn handler(
    State(engine): State<Arc<crate::state::EngineState>>,
    RawQuery(query): RawQuery,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if query.is_some_and(|q| !q.is_empty()) {
        return Err((StatusCode::BAD_REQUEST, Json(json!({"error": {"code": "invalid_query"}}))));
    }
    projection(&engine.data_root, TTL).await.map(Json).map_err(|_| {
        (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error": {"code": "projection_unavailable"}})))
    })
}

async fn projection(root: &str, ttl: Duration) -> Result<Value, ()> {
    let slot: Slot = {
        let mut map = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        map.get_or_insert_with(HashMap::new).entry(root.to_string()).or_default().clone()
    };
    let mut guard = slot.lock().await; // per-root single flight
    let (mut scan, cached) = match guard.as_ref() {
        Some((at, value)) if at.elapsed() < ttl => (value.clone(), true),
        _ => {
            let r = root.to_string();
            let fresh = tokio::task::spawn_blocking(move || scan_all(&r)).await.map_err(|_| ())?;
            *guard = Some((Instant::now(), fresh.clone()));
            (fresh, false)
        }
    };
    drop(guard);
    // Backfill state is cheap and must not be up to 60 s stale (running/paused flip).
    let r = root.to_string();
    let backfill = tokio::task::spawn_blocking(move || backfill_all(&r)).await.map_err(|_| ())?;
    for market in scan["markets"].as_array_mut().into_iter().flatten() {
        let key = market["market"].as_str().unwrap_or("").to_string();
        market["backfill"] = backfill[&key].clone();
    }
    scan["cached"] = json!(cached);
    Ok(scan)
}

fn scan_all(root: &str) -> Value {
    let markets: Vec<Value> = [Market::Kr, Market::Us].into_iter().map(|m| scan_market(root, m)).collect();
    json!({"schema_version": 1, "observed_at": Utc::now().to_rfc3339(), "markets": markets})
}

fn scan_market(root: &str, market: Market) -> Value {
    let target = collection_targets::projection_targets(root, market).ok().map(|s| s.len() as u64);
    let store = Path::new(root).join("candle-store");
    let mut rows = vec![];
    let mut push = |venue: &str, tf: &str, dirs: Vec<std::path::PathBuf>| {
        let (stored, oldest, newest) = scan_dirs(&dirs, tf, market);
        rows.push(row(market, venue, tf, target, stored, oldest, newest));
    };
    match market {
        Market::Kr => {
            for venue in ["krx", "nxt"] {
                for tf in KR_TF {
                    push(venue, tf, vec![store.join(venue).join(tf)]);
                }
            }
        }
        Market::Us => {
            for tf in US_TF {
                let by_id = scan_dirs(&[store.join("us/by-id").join(tf)], tf, market);
                // Legacy per-symbol files are counted only until by-id holds data.
                let (stored, oldest, newest) = if by_id.0 > 0 { by_id } else { scan_dirs(&[store.join("us").join(tf)], tf, market) };
                rows.push(row(market, "us", tf, target, stored, oldest, newest));
            }
        }
    }
    json!({"market": market.as_str(), "target_daily_symbols": target, "target_minute_symbols": target, "rows": rows})
}

fn row(market: Market, venue: &str, tf: &str, target: Option<u64>, stored: u64, oldest: Option<String>, newest: Option<String>) -> Value {
    let (remaining, pct) = match target {
        Some(t) if t > 0 => (Some(t.saturating_sub(stored)), Some(((stored as f64 / t as f64 * 100.0).min(100.0) * 10.0).round() / 10.0)),
        Some(_) => (Some(0), None),
        None => (None, None),
    };
    json!({"market": market.as_str(), "venue": venue, "timeframe": tf, "target_count": target, "stored_count": stored,
           "remaining_count": remaining, "progress_percent": pct, "oldest_date": oldest, "newest_date": newest})
}

fn scan_dirs(dirs: &[std::path::PathBuf], tf: &str, market: Market) -> (u64, Option<String>, Option<String>) {
    let (mut count, mut oldest, mut newest): (u64, Option<String>, Option<String>) = (0, None, None);
    for entry in dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("csv") || entry.metadata().map_or(true, |m| m.len() == 0) {
            continue;
        }
        count += 1;
        if let Some((first, last)) = edge_dates(&path, tf, market) {
            if oldest.as_ref().map_or(true, |o| first < *o) { oldest = Some(first); }
            if newest.as_ref().map_or(true, |n| last > *n) { newest = Some(last); }
        }
    }
    (count, oldest, newest)
}

/// First and last row dates of one CSV (first lines + trailing 4 KB only).
fn edge_dates(path: &Path, tf: &str, market: Market) -> Option<(String, String)> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut head = vec![0u8; 512.min(len as usize)];
    file.read_exact(&mut head).ok()?;
    let first = String::from_utf8_lossy(&head).lines().filter_map(ts_of).next()?;
    let start = len.saturating_sub(4096);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut tail = vec![];
    file.read_to_end(&mut tail).ok()?;
    let last = String::from_utf8_lossy(&tail).lines().filter_map(ts_of).last()?;
    Some((date_of(first, tf, market)?, date_of(last, tf, market)?))
}

fn ts_of(line: &str) -> Option<i64> {
    line.split(',').next()?.trim().parse().ok()
}

fn date_of(ts: i64, tf: &str, market: Market) -> Option<String> {
    let utc = Utc.timestamp_opt(ts, 0).single()?;
    let date = if tf.ends_with('m') {
        match market {
            Market::Kr => utc.with_timezone(&chrono_tz::Asia::Seoul).date_naive(),
            Market::Us => utc.with_timezone(&chrono_tz::America::New_York).date_naive(),
        }
    } else {
        utc.date_naive()
    };
    Some(date.to_string())
}

fn backfill_all(root: &str) -> Value {
    let paused = crate::candle_store::collection_gate::paused(root);
    let now = Utc::now();
    let kr = crate::candle_store::current_progress(root);
    let us = crate::us_candle_store::current_progress(root);
    let mut kr_summary = backfill_summary(crate::candle_store::is_running(), paused, kr.done, kr.total, kr.errors, &kr.started_at, &kr.updated_at, kr.finished_at.as_deref(), now);
    if !kr.basis_markers.is_empty() {
        kr_summary["basis_held_count"] = json!(kr.basis_markers.len());
        if let Some(held) = kr.basis_markers.values().max_by_key(|state| &state.last_seen_at) {
            kr_summary["basis_held_reason"] = json!({
                "venue": held.venue,
                "symbol": held.symbol,
                "period": held.timeframe,
                "issue_kind": held.basis_change.as_ref().and_then(|basis| basis.issue_kind.clone()),
                "last_error": if held.last_error.is_empty() { Value::Null } else { json!(held.last_error) },
            });
        }
    }
    json!({
        "kr": kr_summary,
        "us": backfill_summary(crate::us_candle_store::is_running(), paused, us.done, us.total, us.errors, &us.started_at, &us.updated_at, us.finished_at.as_deref(), now),
    })
}

#[allow(clippy::too_many_arguments)]
fn backfill_summary(running: bool, paused: bool, done: usize, total: usize, errors: usize, started: &str, updated: &str, finished: Option<&str>, now: DateTime<Utc>) -> Value {
    let elapsed = DateTime::parse_from_rfc3339(started).ok().map(|s| (now - s.with_timezone(&Utc)).num_seconds());
    let (mut rate, mut eta) = (None, None);
    let status = if paused {
        "paused"
    } else if !running {
        "idle"
    } else if let (true, true, Some(secs)) = (done > 0 && total > done, true, elapsed.filter(|s| *s >= 10)) {
        rate = Some(done as u64 * 3600 / secs as u64);
        eta = Some((total - done) as u64 * secs as u64 / done as u64);
        "running"
    } else {
        "calculating"
    };
    let pct = (total > 0).then(|| ((done as f64 / total as f64 * 100.0).min(100.0) * 10.0).round() / 10.0);
    json!({"running": running && !paused, "done": done, "total": total, "errors": errors, "progress_percent": pct,
           "started_at": started, "updated_at": updated, "finished_at": finished,
           "rate_per_hour": rate, "eta_seconds": eta, "eta_status": status})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, lines: &[&str]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, lines.join("\n") + "\n").unwrap();
    }

    #[test]
    fn counts_depth_and_market_timezone_dates() {
        let root = crate::test_temp::TestTempDir::new("bt70-b3-scan");
        // 2020-01-01T00:00Z and 2020-01-02T00:00Z (UTC dates for D).
        write(&root.join("candle-store/krx/D/000001.csv"), &["1577836800,1,1,1,1,1", "1577923200,1,1,1,1,1"]);
        std::fs::write(root.join("candle-store/krx/D/000002.csv"), "").unwrap();
        // 2020-01-01T20:00Z = 2020-01-02 05:00 KST, = 2020-01-01 15:00 EST.
        write(&root.join("candle-store/krx/1m/000001.csv"), &["1577908800,1,1,1,1,1"]);
        write(&root.join("candle-store/us/by-id/5m/id1.csv"), &["1577908800,1,1,1,1,1"]);
        let (n, old, new) = scan_dirs(&[root.join("candle-store/krx/D")], "D", Market::Kr);
        assert_eq!((n, old.as_deref(), new.as_deref()), (1, Some("2020-01-01"), Some("2020-01-02")));
        let (_, old, _) = scan_dirs(&[root.join("candle-store/krx/1m")], "1m", Market::Kr);
        assert_eq!(old.as_deref(), Some("2020-01-02"));
        let (n, old, _) = scan_dirs(&[root.join("candle-store/us/by-id/5m")], "5m", Market::Us);
        assert_eq!((n, old.as_deref()), (1, Some("2020-01-01")));
    }

    #[test]
    fn row_clamps_and_nulls_progress() {
        assert_eq!(row(Market::Kr, "krx", "D", Some(10), 12, None, None)["progress_percent"], json!(100.0));
        assert_eq!(row(Market::Kr, "krx", "D", Some(10), 12, None, None)["remaining_count"], json!(0));
        assert!(row(Market::Kr, "krx", "D", Some(0), 3, None, None)["progress_percent"].is_null());
        assert_eq!(row(Market::Kr, "krx", "D", Some(8), 2, None, None)["progress_percent"], json!(25.0));
    }

    #[test]
    fn eta_only_when_running_with_throughput() {
        let now = Utc::now();
        let start = (now - chrono::Duration::seconds(100)).to_rfc3339();
        let run = backfill_summary(true, false, 10, 110, 0, &start, &start, None, now);
        assert_eq!((run["eta_status"].as_str(), run["eta_seconds"].as_u64(), run["rate_per_hour"].as_u64()), (Some("running"), Some(1000), Some(360)));
        for (running, paused, done) in [(false, false, 10), (true, true, 10)] {
            let v = backfill_summary(running, paused, done, 110, 0, &start, &start, None, now);
            assert!(v["eta_seconds"].is_null() && v["rate_per_hour"].is_null(), "{v}");
        }
        assert_eq!(backfill_summary(false, false, 10, 110, 0, &start, &start, None, now)["eta_status"], "idle");
        assert_eq!(backfill_summary(true, true, 10, 110, 0, &start, &start, None, now)["eta_status"], "paused");
        assert_eq!(backfill_summary(true, false, 0, 110, 0, &start, &start, None, now)["eta_status"], "calculating");
    }

    #[tokio::test]
    async fn second_call_is_served_from_cache() {
        let root = crate::test_temp::TestTempDir::new("bt70-b3-cache");
        let a = projection(root.as_str(), Duration::from_secs(60)).await.unwrap();
        let b = projection(root.as_str(), Duration::from_secs(60)).await.unwrap();
        assert_eq!((a["cached"].clone(), b["cached"].clone()), (json!(false), json!(true)));
        assert_eq!(b["markets"].as_array().unwrap().len(), 2);
    }
}
