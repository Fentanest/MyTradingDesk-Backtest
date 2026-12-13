//! BT #82-A static screener. `POST /api/screener/run` builds a stock universe from
//! on-disk facts only: collection targets, observed lifecycle/identity proofs and
//! stored daily bars. PIT mode never reads current-snapshot attributes, and no
//! market cap or index constituents are fabricated (unsupported fields are 400).
use std::{collections::BTreeMap, path::Path, sync::Arc};

use axum::{extract::State, http::StatusCode, Json};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{candle::Candle, collection_targets, state::EngineState};

const DEFAULT_LIMIT: usize = 500;
const MAX_LIMIT: usize = 5000;
pub(crate) const STALE_DAYS: i64 = 10;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenRequest {
    pub mode: String,
    pub market: String,
    pub as_of: Option<String>,
    pub preset: Option<String>,
    pub exchange: Option<String>,
    pub min_price: Option<f64>,
    pub max_price: Option<f64>,
    pub adv_days: Option<usize>,
    pub min_adv: Option<f64>,
    pub max_adv: Option<f64>,
    pub return_days: Option<usize>,
    pub min_return_pct: Option<f64>,
    pub max_return_pct: Option<f64>,
    pub volatility_days: Option<usize>,
    pub min_volatility_pct: Option<f64>,
    pub max_volatility_pct: Option<f64>,
    pub rsi_days: Option<usize>,
    pub min_rsi: Option<f64>,
    pub max_rsi: Option<f64>,
    pub above_ma_days: Option<usize>,
    pub below_ma_days: Option<usize>,
    pub rank_by: Option<String>,
    pub rank_order: Option<String>,
    pub limit: Option<usize>,
    /// Current catalog value only; rejected in PIT mode.
    pub industry_code: Option<String>,
}

#[derive(Debug)]
pub struct ScreenError(pub StatusCode, pub String);
type Res<T> = Result<T, ScreenError>;
fn bad<T>(message: impl Into<String>) -> Res<T> { Err(ScreenError(StatusCode::BAD_REQUEST, message.into())) }

pub async fn run(State(state): State<Arc<EngineState>>, Json(body): Json<Value>)
    -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let fail = |ScreenError(status, message): ScreenError| (status, Json(json!({"status":"error","message":message})));
    let request: ScreenRequest = serde_json::from_value(body)
        .map_err(|e| fail(ScreenError(StatusCode::BAD_REQUEST, format!("invalid screener request: {e}"))))?;
    let root = state.data_root.clone();
    tokio::task::spawn_blocking(move || screen(&root, &request))
        .await
        .map_err(|e| fail(ScreenError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string())))?
        .map(Json)
        .map_err(fail)
}

/// Numeric filter / rank validation shared by the static screener and the
/// BT #82-B dynamic universe, so both reject exactly the same malformed input.
pub(crate) fn validate_filters(req: &ScreenRequest) -> Res<()> {
    if let Some(order) = &req.rank_order { if !matches!(order.as_str(), "asc" | "desc") { return bad("rank_order must be asc or desc"); } }
    if let Some(by) = &req.rank_by { if !matches!(by.as_str(), "close" | "adv" | "return_pct" | "volatility_pct" | "rsi") { return bad("unknown rank_by"); } }
    for days in [req.adv_days, req.return_days, req.volatility_days, req.rsi_days, req.above_ma_days, req.below_ma_days].into_iter().flatten() {
        if !(1..=2000).contains(&days) { return bad("indicator days must be within 1..=2000"); }
    }
    for (name, days, lo, hi, rank) in [
        ("adv", req.adv_days, req.min_adv, req.max_adv, "adv"),
        ("return", req.return_days, req.min_return_pct, req.max_return_pct, "return_pct"),
        ("volatility", req.volatility_days, req.min_volatility_pct, req.max_volatility_pct, "volatility_pct"),
        ("rsi", req.rsi_days, req.min_rsi, req.max_rsi, "rsi"),
    ] {
        if (lo.is_some() || hi.is_some() || req.rank_by.as_deref() == Some(rank)) && days.is_none() {
            return bad(format!("{name}_days is required when a {name} filter or rank_by={rank} is used"));
        }
        if lo.zip(hi).is_some_and(|(l, h)| l > h) { return bad(format!("{name}: min must not exceed max")); }
    }
    if req.volatility_days == Some(1) { return bad("volatility_days must be at least 2"); }
    if req.min_price.zip(req.max_price).is_some_and(|(l, h)| l > h) { return bad("min_price must not exceed max_price"); }
    Ok(())
}

struct Candidate { code: String, name: String, exchange: String, exchange_name: String }

pub fn screen(data_root: &str, req: &ScreenRequest) -> Res<Value> {
    let kr = match req.market.as_str() { "kr" => true, "us" => false, _ => return bad("market must be kr or us") };
    let pit = match req.mode.as_str() { "pit" => true, "current_snapshot" => false, _ => return bad("mode must be pit or current_snapshot") };
    let as_of = match (&req.as_of, pit) {
        (Some(raw), _) => Some(NaiveDate::parse_from_str(raw, "%Y-%m-%d")
            .map_err(|_| ScreenError(StatusCode::BAD_REQUEST, "as_of must be YYYY-MM-DD".into()))?),
        (None, true) => return bad("pit mode requires as_of"),
        (None, false) => None,
    };
    if pit && req.industry_code.is_some() {
        return bad("PIT_UNSUPPORTED_FILTER: industry_code is a current-catalog attribute; use mode=current_snapshot (not usable for backtest PIT)");
    }
    if kr && req.industry_code.is_some() { return bad("industry_code is not available for kr"); }
    if req.preset.as_deref().is_some_and(|p| p != "collection-targets") { return bad("unknown preset"); }
    validate_filters(req)?;
    let limit = req.limit.unwrap_or(DEFAULT_LIMIT);
    if limit == 0 || limit > MAX_LIMIT { return bad(format!("limit must be within 1..={MAX_LIMIT}")); }

    let mut warnings: Vec<String> = Vec::new();
    let market = if kr { collection_targets::Market::Kr } else { collection_targets::Market::Us };
    let (mut candidates, ledger) = if kr { kr_candidates(data_root, &mut warnings)? } else { (us_candidates(data_root, req.industry_code.as_deref()), None) };
    if req.preset.is_some() {
        let doc = collection_targets::load(data_root, market).map_err(|e| ScreenError(StatusCode::SERVICE_UNAVAILABLE, format!("collection targets unavailable: {e:#}")))?;
        if doc.mode == collection_targets::Mode::List {
            let listed: std::collections::BTreeSet<&str> = doc.symbols.iter().map(|s| s.code.as_str()).collect();
            candidates.retain(|c| listed.contains(c.code.as_str()));
        }
    }
    if let Some(exchange) = &req.exchange {
        candidates.retain(|c| c.exchange.eq_ignore_ascii_case(exchange) || c.exchange_name.eq_ignore_ascii_case(exchange));
    }

    let mut excluded = BTreeMap::<&str, usize>::new();
    let official = if kr && pit { official_membership(data_root) } else { BTreeMap::new() };
    let cutoff = as_of.map(|d| d.and_hms_opt(23, 59, 59).expect("valid time").and_utc().timestamp());
    let legacy_us = !kr && pit && !matches!(crate::us_ticker_identity::coords::detect_layout(data_root),
        Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }));
    if legacy_us { warnings.push("US identity-map proof unavailable (legacy store layout): symbol identity at as_of is not proven".into()); }
    let mut rows: Vec<(Candidate, Metrics)> = Vec::new();
    for candidate in candidates {
        if let Some(day) = as_of.filter(|_| pit) {
            let member = if kr { kr_member(&ledger, &official, &candidate.code, day) }
                else { legacy_us || crate::us_ticker_identity::coords::resolve_us_coordinate(data_root, &candidate.code, None, day, day).is_ok() };
            if !member { *excluded.entry("not_member_at_as_of").or_default() += 1; continue; }
        }
        let bars: Vec<Candle> = if kr { crate::candle_store::read_candles(data_root, "krx", "D", &candidate.code) }
            else { crate::us_candle_store::read_range(data_root, "D", &candidate.code, None, cutoff) };
        let bars: Vec<Candle> = bars.into_iter().filter(|c| cutoff.is_none_or(|t| c.ts <= t)).collect();
        let Some(last) = bars.last() else { *excluded.entry("no_daily_bars").or_default() += 1; continue };
        let last_day = DateTime::<Utc>::from_timestamp(last.ts, 0).map(|t| t.date_naive());
        let reference = as_of.unwrap_or_else(|| Utc::now().date_naive());
        if last_day.is_none_or(|d| (reference - d).num_days() > STALE_DAYS) { *excluded.entry("stale_bars").or_default() += 1; continue; }
        match metrics(&bars, req) {
            Some(m) if passes(&m, req) => rows.push((candidate, m)),
            Some(_) => *excluded.entry("filtered").or_default() += 1,
            None => *excluded.entry("insufficient_history").or_default() += 1,
        }
    }
    if let Some(by) = req.rank_by.as_deref() {
        let desc = req.rank_order.as_deref() != Some("asc");
        rows.retain(|(_, m)| m.rank_value(by).is_some());
        rows.sort_by(|a, b| {
            let (x, y) = (a.1.rank_value(by).unwrap_or(0.0), b.1.rank_value(by).unwrap_or(0.0));
            let ord = x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal);
            (if desc { ord.reverse() } else { ord }).then_with(|| a.0.code.cmp(&b.0.code))
        });
    } else {
        rows.sort_by(|a, b| a.0.code.cmp(&b.0.code));
    }
    let matched_count = rows.len();
    rows.truncate(limit);
    if matched_count > limit { warnings.push(format!("result truncated to limit {limit} of {matched_count}")); }
    if !excluded.is_empty() { warnings.push(format!("excluded: {}", serde_json::to_string(&excluded).unwrap_or_default())); }
    let symbols: Vec<Value> = rows.into_iter().map(|(c, m)| json!({
        "code": c.code, "name": c.name, "exchange": c.exchange, "exchange_name": c.exchange_name, "metrics": m.to_json()})).collect();
    Ok(json!({
        "kind": if pit { "static_pit" } else { "current_snapshot" },
        "market": req.market, "as_of": req.as_of, "matched_count": matched_count,
        "symbols": symbols, "warnings": warnings,
    }))
}

#[derive(Default)]
pub(crate) struct Metrics { close: f64, adv: Option<f64>, return_pct: Option<f64>, volatility_pct: Option<f64>, rsi: Option<f64> }
impl Metrics {
    pub(crate) fn rank_value(&self, by: &str) -> Option<f64> {
        match by { "close" => Some(self.close), "adv" => self.adv, "return_pct" => self.return_pct, "volatility_pct" => self.volatility_pct, "rsi" => self.rsi, _ => None }
    }
    fn to_json(&self) -> Value {
        let mut out = serde_json::Map::new();
        out.insert("close".into(), json!(self.close));
        for (key, value) in [("adv", self.adv), ("return_pct", self.return_pct), ("volatility_pct", self.volatility_pct), ("rsi", self.rsi)] {
            if let Some(v) = value { out.insert(key.into(), json!(v)); }
        }
        Value::Object(out)
    }
}

/// Metrics only from bars already cut at `as_of`. `None` = a requested metric lacks history.
pub(crate) fn metrics(bars: &[Candle], req: &ScreenRequest) -> Option<Metrics> {
    let close = bars.last()?.close;
    let mut m = Metrics { close, ..Default::default() };
    let n = bars.len();
    let want = |days: Option<usize>, lo: Option<f64>, hi: Option<f64>, rank: &str| days.is_some() && (lo.is_some() || hi.is_some() || req.rank_by.as_deref() == Some(rank));
    if want(req.adv_days, req.min_adv, req.max_adv, "adv") {
        let d = req.adv_days?;
        if n < d { return None; }
        m.adv = Some(bars[n - d..].iter().map(|c| c.close * c.volume).sum::<f64>() / d as f64);
    }
    if want(req.return_days, req.min_return_pct, req.max_return_pct, "return_pct") {
        let d = req.return_days?;
        if n <= d || bars[n - 1 - d].close == 0.0 { return None; }
        m.return_pct = Some((close / bars[n - 1 - d].close - 1.0) * 100.0);
    }
    if want(req.volatility_days, req.min_volatility_pct, req.max_volatility_pct, "volatility_pct") {
        let d = req.volatility_days?;
        if n <= d || d < 2 { return None; }
        let rets: Vec<f64> = bars[n - d - 1..].windows(2).map(|w| w[1].close / w[0].close - 1.0).collect();
        let mean = rets.iter().sum::<f64>() / rets.len() as f64;
        m.volatility_pct = Some((rets.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (rets.len() - 1) as f64).sqrt() * 100.0);
    }
    if want(req.rsi_days, req.min_rsi, req.max_rsi, "rsi") {
        let d = req.rsi_days?;
        let closes: Vec<f64> = bars.iter().map(|c| c.close).collect();
        if n <= d { return None; }
        m.rsi = Some(*crate::indicators::rsi(&closes, d).last().filter(|v| v.is_finite())?);
    }
    for (days, above) in [(req.above_ma_days, true), (req.below_ma_days, false)] {
        if let Some(d) = days {
            if n < d { return None; }
            let ma = bars[n - d..].iter().map(|c| c.close).sum::<f64>() / d as f64;
            if (close > ma) != above { return Some(Metrics { close: f64::NAN, ..Default::default() }); }
        }
    }
    Some(m)
}

pub(crate) fn passes(m: &Metrics, req: &ScreenRequest) -> bool {
    if m.close.is_nan() { return false; }
    let within = |v: Option<f64>, lo: Option<f64>, hi: Option<f64>| match v {
        Some(v) => lo.is_none_or(|l| v >= l) && hi.is_none_or(|h| v <= h),
        None => lo.is_none() && hi.is_none(),
    };
    within(Some(m.close), req.min_price, req.max_price)
        && within(m.adv, req.min_adv, req.max_adv)
        && within(m.return_pct, req.min_return_pct, req.max_return_pct)
        && within(m.volatility_pct, req.min_volatility_pct, req.max_volatility_pct)
        && within(m.rsi, req.min_rsi, req.max_rsi)
}

fn kr_candidates(data_root: &str, warnings: &mut Vec<String>) -> Res<(Vec<Candidate>, Option<crate::master::DomesticLifecycleLedger>)> {
    let dir = Path::new(data_root).join("shared/catalog/kr");
    let mut by_code: BTreeMap<String, Candidate> = BTreeMap::new();
    match std::fs::read(dir.join("symbols.json")) {
        Ok(bytes) => {
            let rows: Vec<Value> = serde_json::from_slice(&bytes).map_err(|e| ScreenError(StatusCode::SERVICE_UNAVAILABLE, format!("symbols.json malformed: {e}")))?;
            for r in rows {
                let (Some(code), market) = (r["code"].as_str(), r["market"].as_str().unwrap_or("")) else { continue };
                by_code.insert(code.into(), Candidate { code: code.into(), name: r["name"].as_str().unwrap_or("").into(), exchange: market.to_uppercase(), exchange_name: market.to_uppercase() });
            }
        }
        Err(_) => warnings.push("shared/catalog/kr/symbols.json unavailable".into()),
    }
    let ledger = std::fs::read(dir.join("symbol-lifecycle.json")).ok()
        .and_then(|b| serde_json::from_slice::<crate::master::DomesticLifecycleLedger>(&b).ok());
    if ledger.is_none() { warnings.push("symbol-lifecycle.json unavailable: PIT membership cannot be proven from the observed ledger".into()); }
    for (code, entry) in ledger.iter().flat_map(|l| l.symbols.iter()) {
        if let (false, Some(g)) = (by_code.contains_key(code), entry.generations.last()) {
            by_code.insert(code.clone(), Candidate { code: code.clone(), name: g.name.clone(), exchange: g.market.to_uppercase(), exchange_name: g.market.to_uppercase() });
        }
    }
    Ok((by_code.into_values().collect(), ledger))
}

fn kr_member(ledger: &Option<crate::master::DomesticLifecycleLedger>, official: &BTreeMap<String, (String, String)>, code: &str, day: NaiveDate) -> bool {
    let at = format!("{day}T23:59:59+00:00");
    if ledger.as_ref().is_some_and(|l| crate::master::lifecycle_generation_at(l, code, &at).is_some()) { return true; }
    let key = day.to_string();
    official.get(code).is_some_and(|(first, last)| *first <= key && key <= *last)
}

/// Official KRX membership ledger `{symbols:{code:{first_day,last_day}}}` (read-only, optional).
fn official_membership(data_root: &str) -> BTreeMap<String, (String, String)> {
    let path = Path::new(data_root).join("operations/repair-ledger/krx-official-membership.json");
    let Some(doc) = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return BTreeMap::new() };
    doc["symbols"].as_object().into_iter().flatten().filter_map(|(code, v)| {
        Some((code.clone(), (v["first_day"].as_str()?.to_string(), v["last_day"].as_str()?.to_string())))
    }).collect()
}

fn us_candidates(data_root: &str, industry: Option<&str>) -> Vec<Candidate> {
    crate::us_candle_store::load_universe(data_root).into_iter()
        .filter(|s| industry.is_none_or(|i| s.extra.get("industry_code").and_then(Value::as_str) == Some(i)))
        .map(|s| {
            let name = ["name", "name_en"].iter().find_map(|k| s.extra.get(*k).and_then(Value::as_str)).unwrap_or("").to_string();
            let exchange_name = match s.exchange.as_str() { "NAS" => "NASDAQ", "NYS" => "NYSE", "AMS" => "AMEX", other => other }.to_string();
            Candidate { code: s.symbol, name, exchange: s.exchange, exchange_name }
        }).collect()
}

/// BT #82-B: membership proof usable inside a backtest loop. KR uses the
/// observed lifecycle ledger plus the official `first_day/last_day` ledger; US
/// accepts only the by-id identity proof. A store without proof is an error
/// (fail-closed), never an "everything is a member" fallback.
pub(crate) type MembershipFn = Arc<dyn Fn(&str, NaiveDate) -> bool + Send + Sync>;

pub(crate) fn pit_membership_proof(data_root: &str, kr: bool) -> Result<MembershipFn, String> {
    if kr {
        let mut warnings = Vec::new();
        let (_, ledger) = kr_candidates(data_root, &mut warnings).map_err(|e| e.1)?;
        let official = official_membership(data_root);
        if ledger.is_none() && official.is_empty() {
            return Err("PIT_MEMBERSHIP_UNPROVEN: no KR lifecycle ledger or official membership ledger is available".into());
        }
        Ok(Arc::new(move |code, day| kr_member(&ledger, &official, code, day)))
    } else {
        if !matches!(crate::us_ticker_identity::coords::detect_layout(data_root),
            Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. })) {
            return Err("PIT_MEMBERSHIP_UNPROVEN: US identity-map proof (by-id layout) is unavailable".into());
        }
        let root = data_root.to_string();
        Ok(Arc::new(move |code, day| crate::us_ticker_identity::coords::resolve_us_coordinate(&root, code, None, day, day).is_ok()))
    }
}

/// BT #82-B default candidate pool: the stored catalog, narrowed to the
/// collection-targets list when that is in list mode. Sorted and de-duplicated.
pub(crate) fn dynamic_candidate_pool(data_root: &str, kr: bool) -> Result<Vec<String>, String> {
    let mut warnings = Vec::new();
    let mut candidates = if kr { kr_candidates(data_root, &mut warnings).map_err(|e| e.1)?.0 } else { us_candidates(data_root, None) };
    let market = if kr { collection_targets::Market::Kr } else { collection_targets::Market::Us };
    let doc = collection_targets::load(data_root, market).map_err(|e| format!("collection targets unavailable: {e:#}"))?;
    if doc.mode == collection_targets::Mode::List {
        let listed: std::collections::BTreeSet<&str> = doc.symbols.iter().map(|s| s.code.as_str()).collect();
        candidates.retain(|c| listed.contains(c.code.as_str()));
    }
    let mut codes: Vec<String> = candidates.into_iter().map(|c| c.code).collect();
    codes.sort();
    codes.dedup();
    Ok(codes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(v: Value) -> ScreenRequest { serde_json::from_value(v).unwrap() }
    fn day_ts(d: &str) -> i64 { NaiveDate::parse_from_str(d, "%Y-%m-%d").unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp() }

    #[test]
    fn pit_rejects_current_snapshot_only_filters_and_unknown_fields() {
        let err = screen("/nonexistent", &req(json!({"mode":"pit","market":"us","as_of":"2024-01-02","industry_code":"530"}))).unwrap_err();
        assert_eq!(err.0, StatusCode::BAD_REQUEST);
        assert!(err.1.contains("PIT_UNSUPPORTED_FILTER"));
        assert!(serde_json::from_value::<ScreenRequest>(json!({"mode":"pit","market":"kr","as_of":"2024-01-02","min_market_cap":1})).is_err());
        assert_eq!(screen("/nonexistent", &req(json!({"mode":"pit","market":"kr"}))).unwrap_err().0, StatusCode::BAD_REQUEST);
        for body in [
            json!({"min_adv":1.0}), json!({"rank_by":"return_pct"}), json!({"max_volatility_pct":3.0}), json!({"min_rsi":30.0}),
            json!({"volatility_days":1,"max_volatility_pct":3.0}), json!({"min_price":10.0,"max_price":5.0}),
            json!({"return_days":5,"min_return_pct":9.0,"max_return_pct":1.0}),
        ] {
            let mut body = body;
            body["mode"] = json!("pit"); body["market"] = json!("kr"); body["as_of"] = json!("2024-01-02");
            let err = screen("/nonexistent", &req(body.clone())).unwrap_err();
            assert_eq!(err.0, StatusCode::BAD_REQUEST, "{body}");
        }
    }

    #[test]
    fn kr_pit_excludes_symbols_outside_observed_lifecycle_and_computes_metrics() {
        let dir = crate::test_temp::TestTempDir::new("s3a-screener-kr");
        let root = dir.to_path_buf();
        let catalog = root.join("shared/catalog/kr");
        std::fs::create_dir_all(&catalog).unwrap();
        std::fs::write(catalog.join("symbols.json"), serde_json::to_vec(&json!([
            {"code":"AAA111","name":"Alpha","market":"KOSPI","security_group":"ST","etf_gubun":"0"},
            {"code":"BBB222","name":"Beta","market":"KOSDAQ","security_group":"ST","etf_gubun":"0"}])).unwrap()).unwrap();
        let generation = |first: &str| json!({"generation":1,"name":"x","market":"KOSPI","etf_gubun":"0","security_group":"ST","is_spac":false,"first_observed_at":first,"last_observed_at":first});
        std::fs::write(catalog.join("symbol-lifecycle.json"), serde_json::to_vec(&json!({"schema_version":1,"updated_at":"2024-02-01T00:00:00Z","symbols":{
            "AAA111":{"code":"AAA111","generations":[generation("2023-01-01T00:00:00Z")]},
            "BBB222":{"code":"BBB222","generations":[generation("2024-06-01T00:00:00Z")]}}})).unwrap()).unwrap();
        for code in ["AAA111", "BBB222"] {
            let bars: Vec<Candle> = (0..30).map(|i| Candle::new(day_ts("2024-01-01") + i * 86400, 100., 110., 90., 100. + i as f64, 10.)).collect();
            let path = crate::candle_store::csv_path(root.to_str().unwrap(), "krx", "D", code);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text = bars.iter().map(|c| crate::candle_csv::Row::legacy(*c).encode()).collect::<Vec<_>>().join("\n");
            std::fs::write(path, format!("{text}\n")).unwrap();
        }
        let out = screen(root.to_str().unwrap(), &req(json!({"mode":"pit","market":"kr","as_of":"2024-01-20","return_days":5,"min_return_pct":1.0,"rank_by":"return_pct"}))).unwrap();
        assert_eq!(out["kind"], "static_pit");
        assert_eq!(out["matched_count"], 1, "{out}");
        assert_eq!(out["symbols"][0]["code"], "AAA111");
        let ret = out["symbols"][0]["metrics"]["return_pct"].as_f64().unwrap();
        assert!((ret - (119.0 / 114.0 - 1.0) * 100.0).abs() < 1e-9, "{ret}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn dynamic_membership_proof_fails_closed_without_a_ledger_or_by_id_layout() {
        let dir = crate::test_temp::TestTempDir::new("s3c-proof");
        let root = dir.to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        for kr in [true, false] {
            let err = pit_membership_proof(root.to_str().unwrap(), kr).err().expect("no proof available");
            assert!(err.contains("PIT_MEMBERSHIP_UNPROVEN"), "{err}");
        }
        let _ = std::fs::remove_dir_all(root);
    }
}
