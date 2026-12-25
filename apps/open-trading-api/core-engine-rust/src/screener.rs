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

fn parse_ledger_date(raw: &str) -> Option<NaiveDate> {
    let trimmed = raw.trim();
    NaiveDate::parse_from_str(trimmed, "%Y%m%d")
        .or_else(|_| NaiveDate::parse_from_str(trimmed, "%Y-%m-%d"))
        .ok()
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
    for code in official_membership(data_root).keys() {
        by_code.entry(code.clone()).or_insert_with(|| Candidate {
            code: code.clone(),
            name: String::new(),
            exchange: String::new(),
            exchange_name: String::new(),
        });
    }
    Ok((by_code.into_values().collect(), ledger))
}

fn kr_member(ledger: &Option<crate::master::DomesticLifecycleLedger>, official: &BTreeMap<String, (NaiveDate, NaiveDate)>, code: &str, day: NaiveDate) -> bool {
    let at = format!("{day}T23:59:59+00:00");
    if ledger.as_ref().is_some_and(|l| crate::master::lifecycle_generation_at(l, code, &at).is_some()) { return true; }
    official.get(code).is_some_and(|(first, last)| *first <= day && day <= *last)
}

/// Official KRX membership ledger `{symbols:{code:{first_day,last_day}}}` (read-only, optional).
/// Accepts both `YYYYMMDD` (real operational ledger format) and `YYYY-MM-DD`.
fn official_membership(data_root: &str) -> BTreeMap<String, (NaiveDate, NaiveDate)> {
    let path = Path::new(data_root).join("operations/repair-ledger/krx-official-membership.json");
    let Some(doc) = std::fs::read(path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return BTreeMap::new() };
    doc["symbols"].as_object().into_iter().flatten().filter_map(|(code, v)| {
        let first = parse_ledger_date(v["first_day"].as_str()?)?;
        let last = parse_ledger_date(v["last_day"].as_str()?)?;
        Some((code.clone(), (first, last)))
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
/// loads the validated `identity-map.json` once (requiring the `by-id` layout)
/// and resolves ticker attribution and registered `valid_from`/`valid_to` bounds
/// via `resolve_in_map`. A store without proof is an error (fail-closed), never
/// an "everything is a member" fallback.
pub(crate) type MembershipFn = Arc<dyn Fn(&str, NaiveDate) -> bool + Send + Sync>;

pub(crate) fn pit_membership_proof(
    data_root: &str,
    kr: bool,
    pool: &[String],
) -> Result<(MembershipFn, crate::backtester::dynamic_universe::DynamicUniverseProvenance), String> {
    use crate::backtester::dynamic_universe::DynamicUniverseProvenance;
    if kr {
        let mut warnings = Vec::new();
        let (_, ledger) = kr_candidates(data_root, &mut warnings).map_err(|e| e.1)?;
        let official = official_membership(data_root);
        if ledger.is_none() && official.is_empty() {
            return Err("PIT_MEMBERSHIP_UNPROVEN: no KR lifecycle ledger or official membership ledger is available".into());
        }
        let provenance = DynamicUniverseProvenance {
            candidate_pool_source: "kr_official_and_lifecycle_ledger".into(),
            membership_basis: "kr_official_and_lifecycle_ledger".into(),
            us_provisional_candidate_count: None,
            survivorship_note: None,
        };
        Ok((Arc::new(move |code, day| kr_member(&ledger, &official, code, day)), provenance))
    } else {
        if !matches!(crate::us_ticker_identity::coords::detect_layout(data_root),
            Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. })) {
            return Err("PIT_MEMBERSHIP_UNPROVEN: US identity-map proof (by-id layout) is unavailable".into());
        }
        let map = Arc::new(
            crate::us_ticker_identity::IdentityMapStore::new(&crate::us_ticker_identity::coords::identity_dir(data_root))
                .load()
                .map_err(|e| format!("PIT_MEMBERSHIP_UNPROVEN: US identity map unreadable: {e}"))?,
        );
        let us_provisional_count = count_us_provisional_candidates(&map, pool);
        let delisted_missing_price_count = count_us_delisted_without_candles(data_root, &map, pool);
        let mut notes = Vec::new();
        if us_provisional_count > 0 {
            notes.push(format!(
                "미장 후보군 중 {us_provisional_count}종목은 US identity-map에서 상장·폐지 경계(valid_from/valid_to)가 미확정(provisional_unverified) 상태입니다. identity-map은 티커 식별자 귀속과 등록된 재사용·폐지 경계를 검증하지만, 미확정 종목의 과거 상장 여부는 저장된 일봉 존재에 의존하므로 생존 편향이 남을 수 있습니다."
            ));
        }
        if delisted_missing_price_count > 0 {
            notes.push(format!(
                "과거 상장폐지 확정 종목 중 {delisted_missing_price_count}종목은 과거 가격 데이터 미보유로 시뮬레이션에서 제외됩니다."
            ));
        }
        let survivorship_note = (!notes.is_empty()).then(|| notes.join(" "));
        let provenance = DynamicUniverseProvenance {
            candidate_pool_source: "us_identity_map".into(),
            membership_basis: "us_identity_map_coords".into(),
            us_provisional_candidate_count: Some(us_provisional_count),
            survivorship_note,
        };
        Ok((
            Arc::new(move |code, day| {
                crate::us_ticker_identity::coords::resolve_in_map(&map, code, None, day, day).is_ok()
            }),
            provenance,
        ))
    }
}

fn count_us_provisional_candidates(
    map: &crate::us_ticker_identity::identity_map::IdentityMap,
    pool: &[String],
) -> usize {
    use crate::us_ticker_identity::identity_map::AttributionGrade;
    let mut provisional_symbols: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for r in map.records() {
        if r.grade != AttributionGrade::FinalProven
            || (r.valid_from.is_none() && r.valid_to.is_none())
        {
            provisional_symbols.insert(r.symbol.as_str());
            for alias in r.aliases() {
                provisional_symbols.insert(alias.symbol.as_str());
            }
        }
    }
    pool.iter()
        .filter(|raw| {
            crate::us_ticker_identity::normalize_symbol(raw)
                .is_some_and(|sym| provisional_symbols.contains(sym.as_str()))
        })
        .count()
}

/// BT #125 stage 1: count confirmed delisted US records (`valid_to.is_some()`)
/// in `pool` that have no stored daily candles on disk, so backtest provenance
/// honestly discloses missing historical price data instead of silently dropping them.
fn count_us_delisted_without_candles(
    data_root: &str,
    map: &crate::us_ticker_identity::identity_map::IdentityMap,
    pool: &[String],
) -> usize {
    use crate::us_ticker_identity::{coords, identity_map::ConflictState};
    let pool_set: std::collections::HashSet<String> = pool
        .iter()
        .filter_map(|raw| crate::us_ticker_identity::normalize_symbol(raw))
        .collect();
    let mut missing: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for r in map.records() {
        if r.valid_to.is_none() || r.conflict_state != ConflictState::None {
            continue;
        }
        let mut matched = Vec::new();
        if pool_set.contains(r.symbol.as_str()) {
            matched.push(r.symbol.as_str());
        }
        for alias in r.aliases() {
            if pool_set.contains(alias.symbol.as_str()) {
                matched.push(alias.symbol.as_str());
            }
        }
        if matched.is_empty() {
            continue;
        }
        let has_daily = coords::by_id_csv_path(data_root, "D", r.security_key())
            .is_ok_and(|p| p.exists());
        if !has_daily {
            for sym in matched {
                missing.insert(sym);
            }
        }
    }
    missing.len()
}

/// BT #82-B period-overlapping historical candidate pool (no survivorship narrowing
/// by the current `symbols.json` snapshot or current `collection-targets` list).
/// KR reads `krx-official-membership.json` + `symbol-lifecycle.json` for symbols
/// active on any day in `[start_date, end_date]`; US reads `identity-map.json`
/// records whose `[valid_from, valid_to]` overlaps `[start_date, end_date]` with
/// `conflict_state == None`. Sorted and de-duplicated.
pub(crate) fn dynamic_candidate_pool(
    data_root: &str,
    kr: bool,
    start_date: NaiveDate,
    end_date: NaiveDate,
) -> Result<Vec<String>, String> {
    let mut codes = std::collections::BTreeSet::new();
    if kr {
        let official = official_membership(data_root);
        let dir = Path::new(data_root).join("shared/catalog/kr");
        let ledger = std::fs::read(dir.join("symbol-lifecycle.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<crate::master::DomesticLifecycleLedger>(&b).ok());
        if ledger.is_none() && official.is_empty() {
            return Err("PIT_MEMBERSHIP_UNPROVEN: no KR lifecycle ledger or official membership ledger is available".into());
        }
        for (code, (first, last)) in &official {
            if *first <= end_date && start_date <= *last {
                codes.insert(code.clone());
            }
        }
        if let Some(ledger) = &ledger {
            for (code, entry) in &ledger.symbols {
                let overlaps = entry.generations.iter().any(|g| {
                    let Some(first) = chrono::DateTime::parse_from_rfc3339(&g.first_observed_at)
                        .ok()
                        .map(|dt| dt.date_naive())
                    else {
                        return false;
                    };
                    let inactive = g
                        .inactive_observed_at
                        .as_deref()
                        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                        .map(|dt| dt.date_naive());
                    first <= end_date && inactive.is_none_or(|end| start_date < end)
                });
                if overlaps {
                    codes.insert(code.clone());
                }
            }
        }
    } else {
        use crate::us_ticker_identity::identity_map::ConflictState;
        if !matches!(
            crate::us_ticker_identity::coords::detect_layout(data_root),
            Ok(crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. })
        ) {
            return Err("PIT_MEMBERSHIP_UNPROVEN: US identity-map proof (by-id layout) is unavailable".into());
        }
        let map = crate::us_ticker_identity::IdentityMapStore::new(
            &crate::us_ticker_identity::coords::identity_dir(data_root),
        )
        .load()
        .map_err(|e| format!("PIT_MEMBERSHIP_UNPROVEN: US identity map unreadable: {e}"))?;
        for record in map.records() {
            if record.conflict_state != ConflictState::None {
                continue;
            }
            let from = record
                .effective_lower_bound()
                .unwrap_or(NaiveDate::MIN);
            let to = record.valid_to.unwrap_or(NaiveDate::MAX);
            if from <= end_date && start_date <= to {
                codes.insert(record.symbol.clone());
            }
        }
    }
    Ok(codes.into_iter().collect())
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
            let err = pit_membership_proof(root.to_str().unwrap(), kr, &[]).err().expect("no proof available");
            assert!(err.contains("PIT_MEMBERSHIP_UNPROVEN"), "{err}");
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn kr_official_yyyymmdd_excludes_pre_listing_and_post_delisting_and_includes_delisted_in_pool() {
        let dir = crate::test_temp::TestTempDir::new("s3c-kr-official");
        let root = dir.to_path_buf();
        let catalog = root.join("shared/catalog/kr");
        let repair = root.join("operations/repair-ledger");
        let targets = root.join("shared/collection-targets");
        std::fs::create_dir_all(&catalog).unwrap();
        std::fs::create_dir_all(&repair).unwrap();
        std::fs::create_dir_all(&targets).unwrap();
        // Current catalog & list-mode collection targets ONLY list the surviving stock 005930.
        std::fs::write(catalog.join("symbols.json"), serde_json::to_vec(&json!([
            {"code":"005930","name":"Samsung","market":"KOSPI","security_group":"ST","etf_gubun":"0"}
        ])).unwrap()).unwrap();
        std::fs::write(targets.join("kr.json"), serde_json::to_vec(&json!({
            "version":1,"mode":"list","symbols":[{"code":"005930","name":"Samsung"}]
        })).unwrap()).unwrap();
        // Real operational krx-official-membership.json uses YYYYMMDD (no hyphens).
        std::fs::write(repair.join("krx-official-membership.json"), serde_json::to_vec(&json!({
            "symbols": {
                "000030": {"first_day": "20141119", "last_day": "20190212"},
                "005930": {"first_day": "20100104", "last_day": "20260828"},
                "0001A0": {"first_day": "20260130", "last_day": "20260828"}
            }
        })).unwrap()).unwrap();

        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        // Pool over 2018-01-01..2019-12-31 must include delisted 000030 even though absent from symbols.json & list-mode targets,
        // and must exclude future IPO 0001A0.
        let pool = dynamic_candidate_pool(root.to_str().unwrap(), true, d("2018-01-01"), d("2019-12-31")).unwrap();
        assert_eq!(pool, vec!["000030".to_string(), "005930".to_string()]);

        let (member, prov) = pit_membership_proof(root.to_str().unwrap(), true, &pool).unwrap();
        assert_eq!(prov.membership_basis, "kr_official_and_lifecycle_ledger");
        assert!(prov.survivorship_note.is_none());
        // Listing-year and delisting-year boundaries (catches YYYYMMDD vs YYYY-MM-DD ASCII bug).
        assert!(!member("000030", d("2014-11-18")), "pre-listing must be false");
        assert!(member("000030", d("2014-11-19")), "listing day must be true");
        assert!(member("000030", d("2014-12-01")), "same listing year must be true");
        assert!(member("000030", d("2019-02-12")), "last trading day must be true");
        assert!(!member("000030", d("2019-02-13")), "day after delisting must be false");
        assert!(!member("000030", d("2019-06-01")), "later in delisting year must be false");
        assert!(!member("0001A0", d("2026-01-29")), "pre-IPO must be false");
        assert!(member("0001A0", d("2026-01-30")), "IPO day must be true");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn us_dynamic_pool_and_proof_use_identity_map_bounds_and_flag_provisional() {
        use crate::us_ticker_identity::coords::{identity_dir, publish_layout_marker};
        use crate::us_ticker_identity::identity_map::{AttributionGrade, IdentityMapStore, IdentityRecord, ValidityBasis};

        let dir = crate::test_temp::TestTempDir::new("s3c-us-idmap");
        let root = dir.to_path_buf();
        let root_str = root.to_str().unwrap();
        publish_layout_marker(root_str, "generation-1").unwrap();
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();

        let store = IdentityMapStore::new(&identity_dir(root_str));
        store.initialize_from_registry().unwrap();

        let mut delisted = IdentityRecord::new("OLDX", "NYS", None, None, None, 1).unwrap();
        delisted.grade = AttributionGrade::FinalProven;
        delisted.validity_basis = ValidityBasis::RegistryOverride;
        delisted.valid_from = Some(d("2018-01-01"));
        delisted.valid_to = Some(d("2020-06-30"));
        delisted.evidence_urls = vec!["https://example.com/oldx".into()];

        let mut recent = IdentityRecord::new("NEWX", "NAS", None, None, None, 1).unwrap();
        recent.grade = AttributionGrade::FinalProven;
        recent.validity_basis = ValidityBasis::RegistryOverride;
        recent.valid_from = Some(d("2021-01-04"));
        recent.evidence_urls = vec!["https://example.com/newx".into()];

        let provisional = IdentityRecord::new("PROV", "NAS", None, None, None, 1).unwrap();

        for rec in [delisted, recent, provisional] {
            store.register(rec).unwrap();
        }

        // Pool over 2019-01-01..2020-12-31 includes delisted OLDX + PROV, excludes future IPO NEWX.
        let pool = dynamic_candidate_pool(root_str, false, d("2019-01-01"), d("2020-12-31")).unwrap();
        assert!(pool.contains(&"OLDX".to_string()), "delisted OLDX overlapping window must be in pool");
        assert!(pool.contains(&"PROV".to_string()), "provisional PROV must be in pool");
        assert!(!pool.contains(&"NEWX".to_string()), "future IPO NEWX must be excluded from pool");

        let checked_pool = vec!["OLDX".to_string(), "PROV".to_string()];
        let (member, prov) = pit_membership_proof(root_str, false, &checked_pool).unwrap();
        assert_eq!(prov.membership_basis, "us_identity_map_coords");
        assert_eq!(prov.us_provisional_candidate_count, Some(1));
        assert!(prov.survivorship_note.as_deref().is_some_and(|n| n.contains("provisional_unverified")));

        assert!(!member("OLDX", d("2017-12-31")));
        assert!(member("OLDX", d("2020-06-30")));
        assert!(!member("OLDX", d("2020-07-01")));
        assert!(!member("NEWX", d("2021-01-03")));
        assert!(member("NEWX", d("2021-01-04")));
        assert!(member("PROV", d("2019-06-01")));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    #[ignore = "strictly read-only check against operational data root via MTD_READONLY_REAL_DATA_ROOT"]
    fn readonly_operational_data_membership_check() {
        let root = std::env::var("MTD_READONLY_REAL_DATA_ROOT")
            .expect("set MTD_READONLY_REAL_DATA_ROOT to read-only operational data dir");
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();

        // 1. KR operational ledgers (krx-official-membership.json YYYYMMDD + symbol-lifecycle.json)
        let kr_pool = dynamic_candidate_pool(&root, true, d("2018-01-01"), d("2019-12-31")).unwrap();
        assert!(kr_pool.contains(&"000030".to_string()), "delisted KR 000030 must be in 2018-2019 pool");
        assert!(kr_pool.contains(&"005930".to_string()), "005930 must be in 2018-2019 pool");
        assert!(!kr_pool.contains(&"0001A0".to_string()), "2026 IPO 0001A0 must not be in 2018-2019 pool");
        let (kr_check, kr_prov) = pit_membership_proof(&root, true, &kr_pool).unwrap();
        assert!(!kr_check("000030", d("2014-11-18")));
        assert!(kr_check("000030", d("2014-11-19")));
        assert!(kr_check("000030", d("2014-12-01")));
        assert!(kr_check("000030", d("2019-02-12")));
        assert!(!kr_check("000030", d("2019-02-13")));
        assert!(!kr_check("000030", d("2019-06-01")));
        assert!(!kr_check("0001A0", d("2026-01-29")));
        assert!(kr_check("0001A0", d("2026-01-30")));
        assert!(kr_check("005930", d("2020-06-01")));
        println!(
            "READONLY_KR_OK pool_2018_2019={} basis={} note={:?}",
            kr_pool.len(),
            kr_prov.membership_basis,
            kr_prov.survivorship_note
        );

        // 2. US operational identity-map.json + host layout marker (candle-store/equity/us/.layout-marker.json)
        let marker_raw = std::fs::read_to_string(
            Path::new(&root).join("candle-store/equity/us/.layout-marker.json"),
        ).unwrap();
        let marker_val: Value = serde_json::from_str(&marker_raw).unwrap();
        assert_eq!(marker_val["layout_marker"], "us_by_id_v1");

        let us_map = crate::us_ticker_identity::IdentityMapStore::new(
            &crate::us_ticker_identity::coords::identity_dir(&root),
        ).load().unwrap();
        assert!(crate::us_ticker_identity::coords::resolve_in_map(&us_map, "ACI", None, d("2020-06-25"), d("2020-06-25")).is_err());
        assert!(crate::us_ticker_identity::coords::resolve_in_map(&us_map, "ACI", None, d("2020-06-26"), d("2020-06-26")).is_ok());
        assert!(crate::us_ticker_identity::coords::resolve_in_map(&us_map, "DV", None, d("2021-04-20"), d("2021-04-20")).is_err());
        assert!(crate::us_ticker_identity::coords::resolve_in_map(&us_map, "DV", None, d("2021-04-21"), d("2021-04-21")).is_ok());
        assert!(crate::us_ticker_identity::coords::resolve_in_map(&us_map, "AAPL", None, d("1970-01-01"), d("1970-01-01")).is_ok());
        let prov_count = count_us_provisional_candidates(&us_map, &["ACI".into(), "DV".into(), "AAPL".into()]);
        assert_eq!(prov_count, 1, "ACI/DV are final_proven with valid_from, AAPL is provisional_unverified");
        let conflict_syms: Vec<&str> = us_map.records().iter()
            .filter(|r| r.conflict_state != crate::us_ticker_identity::identity_map::ConflictState::None)
            .map(|r| r.symbol.as_str())
            .collect();
        assert!(!conflict_syms.is_empty());
        assert!(crate::us_ticker_identity::coords::resolve_in_map(&us_map, conflict_syms[0], None, d("2024-01-02"), d("2024-01-02")).is_err());
        println!(
            "READONLY_US_OK total_records={} conflict_records={} sample_prov_count={} marker_gen={}",
            us_map.records().len(),
            conflict_syms.len(),
            prov_count,
            marker_val["active_generation"]
        );
    }
}
