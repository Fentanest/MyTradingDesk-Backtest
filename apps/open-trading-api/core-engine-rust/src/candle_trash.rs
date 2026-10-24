//! BT-C4: one equity visibility predicate and durable seven-day retirement.
//! A deterministic market/symbol filename avoids scanning the trash for each leg.
use crate::{
    collection_targets::{self as targets, Admission, CollectionTargets, Market},
    state::EngineState,
};
use anyhow::{anyhow, Context, Result};
use axum::{
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Record {
    pub id: String,
    pub market: String,
    pub symbol: String,
    pub coordinates: Vec<String>,
    pub deleted_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub state: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub retired_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub restored_at: Option<DateTime<Utc>>,
}
fn directory(root: &str) -> PathBuf {
    Path::new(root).join("shared/candle-trash")
}
fn path(root: &str, market: Market, code: &str) -> Result<PathBuf> {
    let code = targets::normalize_code(market, code).context("invalid trash symbol")?;
    Ok(directory(root).join(format!("{}-{code}.json", market.as_str())))
}
fn load(root: &str, market: Market, code: &str) -> Result<Option<Record>> {
    match std::fs::read(path(root, market, code)?) {
        Ok(bytes) => {
            let r: Record = serde_json::from_slice(&bytes).context("trash record malformed")?;
            anyhow::ensure!(
                r.market == market.as_str()
                    && targets::normalize_code(market, code).as_deref() == Some(&r.symbol)
                    && matches!(
                        r.state.as_str(),
                        "trashed" | "deleting" | "deleted" | "restored"
                    ),
                "trash identity/state mismatch"
            );
            Ok(Some(r))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn save(root: &str, r: &Record) -> Result<()> {
    let market = Market::parse(&r.market).context("invalid trash market")?;
    crate::backfill_util::write_atomic(&path(root, market, &r.symbol)?, &serde_json::to_string(r)?)
}
/// Missing record is visible. Any non-restored record stays hidden even after
/// expiry or physical deletion. Malformed/unreadable is UNKNOWN, never visible.
mod predicate;
pub(crate) use predicate::require_visible;
pub(crate) fn is_trashed(root: &str, market: Market, code: &str) -> Result<bool> {
    predicate::is_trashed(root, market.as_str(), code)
}
pub(crate) fn proof_bytes(root: &str, market: Market, code: &str) -> Vec<u8> {
    path(root, market, code)
        .and_then(|p| std::fs::read(p).map_err(Into::into))
        .unwrap_or_else(|e| format!("trash-unavailable:{e}").into_bytes())
}
fn records(root: &str) -> Result<Vec<Record>> {
    let entries = match std::fs::read_dir(directory(root)) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e.into()),
    };
    let mut result = vec![];
    for entry in entries {
        let p = entry?.path();
        if p.extension().is_some_and(|e| e == "json") {
            let r: Record = serde_json::from_slice(&std::fs::read(&p)?)?;
            let m = Market::parse(&r.market).context("invalid trash market")?;
            anyhow::ensure!(p == path(root, m, &r.symbol)?, "trash filename mismatch");
            result.push(load(root, m, &r.symbol)?.context("trash disappeared")?);
        }
    }
    Ok(result)
}
/// Caller holds TARGETS_LOCK. Auto restore may clear a fully retired tombstone
/// for a fresh load; it cannot interrupt an in-progress durable deletion.
pub(crate) fn restore_locked(
    root: &str,
    market: Market,
    code: &str,
    reason: &str,
    automatic: bool,
) -> Result<bool> {
    let Some(mut r) = load(root, market, code)? else {
        return Ok(false);
    };
    if r.state == "restored" {
        return Ok(false);
    }
    anyhow::ensure!(r.state != "deleting", "영구 삭제 정산 중");
    anyhow::ensure!(
        automatic || r.state == "trashed" && Utc::now() < r.expires_at,
        "복원 기간 만료"
    );
    r.state = "restored".into();
    r.reason = Some(reason.into());
    r.restored_at = Some(Utc::now());
    save(root, &r)?;
    crate::candle_store::collection_gate::cancel_retirement_request(root);
    for c in &r.coordinates {
        crate::candle_wal::publish_commit(&Path::new(root).join(c));
    }
    crate::ls_overseas_chart::invalidate_symbol_cache(&r.symbol);
    Ok(true)
}
pub(crate) fn restore_targets_locked(
    root: &str,
    market: Market,
    doc: &CollectionTargets,
    reason: &str,
) -> Result<()> {
    let known = targets::known_symbols(root, market).map_err(|e| anyhow!("{e:?}"))?;
    for r in records(root)?
        .into_iter()
        .filter(|r| r.market == market.as_str() && r.state != "restored")
    {
        if known.contains_key(&r.symbol) && targets::listed_or_all(doc, &r.symbol) {
            restore_locked(root, market, &r.symbol, reason, true)?;
        }
    }
    Ok(())
}
/// Disk canonical paths UNION ledger identities; empty dates retain identity and
/// remain discoverable for WAL/receipt retirement, never counted as saved rows.
fn inventory(root: &str, market: Market) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let venues: &[&str] = if market == Market::Kr {
        &["krx", "nxt", "unified"]
    } else {
        &["us"]
    };
    for venue in venues {
        let base = Path::new(root).join("candle-store").join(venue);
        let dirs = match std::fs::read_dir(&base) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        for dir in dirs {
            let dir = dir?;
            if !dir.file_type()?.is_dir() {
                continue;
            }
            for file in std::fs::read_dir(dir.path())? {
                let file = file?;
                let p = file.path();
                if p.extension().is_none_or(|e| e != "csv") {
                    continue;
                }
                let c = p
                    .strip_prefix(root)?
                    .to_str()
                    .context("coordinate encoding")?
                    .to_string();
                if validate_coordinate(&c).is_err() {
                    continue;
                }
                let code = p.file_stem().unwrap().to_string_lossy().into_owned();
                out.entry(code).or_default().insert(c);
            }
        }
    }
    let owner = crate::series_ledger_store::StoreHandle::for_registered_root(Path::new(root))?;
    let view = owner.try_read_view()?;
    if view.selection() != crate::series_ledger_store::StoreSelection::NoStore {
        for e in view.listing(market.as_str())?.entries() {
            if e.asset != "equity" && e.asset != market.equity_asset() {
                continue;
            }
            let venue = if market == Market::Us { "us" } else { &e.venue };
            let c = format!("candle-store/{venue}/{}/{}.csv", e.timeframe, e.symbol);
            validate_coordinate(&c)?;
            out.entry(e.symbol.clone()).or_default().insert(c);
        }
    }
    Ok(out)
}
pub(crate) fn validate_coordinate(c: &str) -> Result<()> {
    let p: Vec<_> = c.split('/').collect();
    anyhow::ensure!(
        p.len() == 4
            && p[0] == "candle-store"
            && matches!(p[1], "krx" | "nxt" | "unified" | "us")
            && (matches!(p[2], "D" | "W" | "M" | "Y")
                || crate::candle_store::minute_ncnt(p[2]).is_some()),
        "retirement outside equity candles"
    );
    let m = if p[1] == "us" { Market::Us } else { Market::Kr };
    let code = p[3]
        .strip_suffix(".csv")
        .context("invalid retirement filename")?;
    anyhow::ensure!(
        targets::normalize_code(m, code).as_deref() == Some(code),
        "invalid retirement symbol"
    );
    Ok(())
}
fn trash(root: &str, market: Market, codes: &[String]) -> Result<Vec<Record>> {
    let _targets = targets::lock()?;
    anyhow::ensure!(!codes.is_empty(), "empty symbols");
    let inventory = inventory(root, market)?;
    let mut selected = BTreeSet::new();
    for raw in codes {
        let code = targets::normalize_code(market, raw).context("invalid symbol")?;
        anyhow::ensure!(
            !targets::target_locked(root, market, &code)?,
            "수집 대상 종목 삭제 불가: {code}"
        );
        anyhow::ensure!(inventory.contains_key(&code), "저장 좌표 없음: {code}");
        selected.insert(code);
    }
    let mut result = vec![];
    for code in selected {
        let previous = load(root, market, &code)?;
        if let Some(r) = previous.as_ref().filter(|r| r.state != "restored") {
            result.push(r.clone());
            continue;
        }
        let now = Utc::now();
        let r = Record {
            id: format!("trash-{}", crate::candle_wal::tx_id()),
            market: market.as_str().into(),
            symbol: code,
            coordinates: vec![],
            deleted_at: now,
            expires_at: now + Duration::days(7),
            state: "trashed".into(),
            reason: None,
            retired_at: previous.and_then(|r| r.retired_at),
            restored_at: None,
        };
        let mut r = r;
        r.coordinates = inventory[&r.symbol].iter().cloned().collect();
        save(root, &r)?;
        for c in &r.coordinates {
            crate::candle_wal::publish_commit(&Path::new(root).join(c));
        }
        crate::ls_overseas_chart::invalidate_symbol_cache(&r.symbol);
        result.push(r);
    }
    Ok(result)
}
fn projected(r: &Record) -> Value {
    let pending = r.state == "deleting" || r.state == "trashed" && Utc::now() >= r.expires_at;
    let mut v = json!(r);
    v["status"] = json!(if pending {
        "permanent_delete_pending"
    } else {
        &r.state
    });
    v["remaining_seconds"] = json!((r.expires_at - Utc::now()).num_seconds().max(0));
    v
}
/// Single tick is also used by restart/scenario tests. Stop-file is always a
/// deployment boundary, including a previously started retirement.
pub(crate) fn maintain(
    root: &str,
    service: Option<&crate::candle_ingestion::CandleIngestionService>,
) -> Result<()> {
    let _targets = targets::lock()?;
    if crate::candle_store::collection_gate::paused(root) {
        crate::candle_store::collection_gate::cancel_retirement_request(root);
        return Ok(());
    }
    if !records(root)?
        .iter()
        .any(|r| r.state == "deleting" || r.state == "trashed" && Utc::now() >= r.expires_at)
    {
        crate::candle_store::collection_gate::cancel_retirement_request(root);
        return Ok(());
    }
    for mut r in records(root)?
        .into_iter()
        .filter(|r| r.state == "deleting" || r.state == "trashed" && Utc::now() >= r.expires_at)
    {
        let m = Market::parse(&r.market).unwrap();
        let maintenance = match crate::candle_store::collection_gate::retirement_maintenance(
            root, m, &r.symbol,
        ) {
            Ok(v) => v,
            Err(_) => continue,
        };
        maintenance.sync_scope(|| {
            checkpoint_scope(|| -> Result<()> {
                if r.state == "trashed" {
                    let all = inventory(root, m)?;
                    let mut cs: BTreeSet<_> = r.coordinates.iter().cloned().collect();
                    cs.extend(all.get(&r.symbol).into_iter().flatten().cloned());
                    r.coordinates = cs.into_iter().collect();
                    r.state = "deleting".into();
                    r.retired_at = Some(Utc::now());
                    save(root, &r)?;
                }
                crate::candle_store::period_reset::retire(root, &r.id, &r.coordinates, service)?;
                r.state = "deleted".into();
                save(root, &r)
            })
        })?;
    }
    Ok(())
}
pub(crate) fn spawn_maintenance(state: Arc<EngineState>) {
    tokio::spawn(async move {
        loop {
            let state = state.clone();
            let root = state.data_root.clone();
            let outcome = tokio::task::spawn_blocking(move || {
                maintain(&state.data_root, Some(&state.candle_ingestion))
            })
            .await;
            if let Err(e) = outcome.unwrap_or_else(|e| Err(e.into())) {
                crate::candle_store::collection_gate::cancel_retirement_request(&root);
                tracing::warn!("trash maintenance pending: {e:#}");
            }
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
        }
    });
}
#[derive(Deserialize)]
struct Codes {
    codes: Vec<String>,
}
#[derive(Default, Deserialize)]
struct Page {
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}
type ApiResult = std::result::Result<Json<Value>, (StatusCode, Json<Value>)>;
fn error(e: anyhow::Error) -> (StatusCode, Json<Value>) {
    (
        StatusCode::CONFLICT,
        Json(json!({"status":"unavailable", "reason":e.to_string()})),
    )
}
pub(crate) fn routes<S: Clone + Send + Sync + 'static>(state: Arc<EngineState>) -> Router<S> {
    Router::new()
        .route("/api/candle-data/:market", get(saved_handler))
        .route(
            "/api/candle-trash/:market",
            get(list_handler).post(delete_handler),
        )
        .route("/api/candle-trash/:market/restore", post(restore_handler))
        .with_state(state)
}
async fn list_handler(
    State(s): State<Arc<EngineState>>,
    UrlPath(m): UrlPath<String>,
    Query(page): Query<Page>,
) -> ApiResult {
    let m = Market::parse(&m).context("unknown market").map_err(error)?;
    let all: Vec<_> = records(&s.data_root)
        .map_err(error)?
        .into_iter()
        .filter(|r| r.market == m.as_str() && r.state != "restored" && r.state != "deleted")
        .collect();
    Ok(Json(
        json!({"items":all.iter().skip(page.offset).take(page.limit.unwrap_or(100).min(500)).map(projected).collect::<Vec<_>>(),"total":all.len()}),
    ))
}
async fn delete_handler(
    State(s): State<Arc<EngineState>>,
    UrlPath(m): UrlPath<String>,
    Json(body): Json<Codes>,
) -> ApiResult {
    let m = Market::parse(&m).context("unknown market").map_err(error)?;
    let r = tokio::task::spawn_blocking(move || trash(&s.data_root, m, &body.codes))
        .await
        .map_err(|e| error(e.into()))?
        .map_err(error)?;
    Ok(Json(
        json!({"items":r.iter().map(projected).collect::<Vec<_>>()}),
    ))
}
async fn restore_handler(
    State(s): State<Arc<EngineState>>,
    UrlPath(m): UrlPath<String>,
    Json(body): Json<Codes>,
) -> ApiResult {
    let m = Market::parse(&m).context("unknown market").map_err(error)?;
    let _guard = targets::lock().map_err(error)?;
    let mut restored = vec![];
    for code in body.codes {
        if restore_locked(&s.data_root, m, &code, "user_restore", false).map_err(error)? {
            restored.push(code);
        }
    }
    Ok(Json(json!({"restored":restored})))
}
async fn saved_handler(
    State(s): State<Arc<EngineState>>,
    UrlPath(m): UrlPath<String>,
    Query(page): Query<Page>,
) -> ApiResult {
    let m = Market::parse(&m).context("unknown market").map_err(error)?;
    let rows = tokio::task::spawn_blocking(move || -> Result<Vec<Value>> {
        let _guard = targets::lock()?;
        let mut rows = vec![];
        for (symbol, coordinates) in inventory(&s.data_root,m)? {
            if is_trashed(&s.data_root,m,&symbol)? { continue; }
            let mut files = vec![];
            for c in coordinates { match std::fs::metadata(Path::new(&s.data_root).join(&c)) {
                Ok(meta) if meta.len()>0 => files.push(json!({"coordinate":c,"timeframe":c.split('/').nth(2),"bytes":meta.len(),"range":file_range(&Path::new(&s.data_root).join(&c))?})),
                Ok(_) => {}, Err(e) if e.kind()==std::io::ErrorKind::NotFound => {}, Err(e) => return Err(e.into())
            }}
            if files.is_empty() { continue; } // dates=[] identity is not saved data.
            let admission=targets::admission_locked(&s.data_root,m,&symbol);
            rows.push(json!({"symbol":symbol,"market":m.as_str(),"coordinates":files,"collection_target":match admission { Admission::Admitted=>Some(true), Admission::NotTarget=>Some(false), _=>None },
                "delete_allowed":admission==Admission::NotTarget,"delete_reason":match admission {Admission::Admitted=>Some("수집 대상 종목"),Admission::Unknown(_)=>Some("수집 대상 확인 불가"),_=>None}}));
        } Ok(rows)
    }).await.map_err(|e| error(e.into()))?.map_err(error)?;
    Ok(Json(
        json!({"total":rows.len(),"items":rows.into_iter().skip(page.offset).take(page.limit.unwrap_or(100).min(500)).collect::<Vec<_>>()}),
    ))
}

/// Include restored tombstones only for snapshots originating before retirement.
/// This prevents a disjoint old campaign's next save from resurrecting retired
/// completion keys, including when the user has already re-added the symbol.
pub(crate) fn retired_symbols(root: &str, started_at: &str) -> Result<BTreeSet<String>> {
    Ok(records(root)?
        .into_iter()
        .filter(|r| {
            r.market == "us"
                && (matches!(r.state.as_str(), "deleting" | "deleted")
                    || r.retired_at.is_some_and(|at| {
                        DateTime::parse_from_rfc3339(started_at)
                            .map(|start| start < at)
                            .unwrap_or(true)
                    }))
        })
        .map(|r| r.symbol)
        .collect())
}

// Synchronous checkpoint serialization; nested helpers in the same call may
// reuse it. Retirement takes TARGETS_LOCK first, then this lock, then ledger IO.
static CHECKPOINT_IO: std::sync::Mutex<()> = std::sync::Mutex::new(());
thread_local! { static CHECKPOINT_HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
pub(crate) fn checkpoint_scope<T>(f: impl FnOnce() -> T) -> T {
    if CHECKPOINT_HELD.with(|h| h.get()) {
        return f();
    }
    let _guard = CHECKPOINT_IO.lock().unwrap();
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            CHECKPOINT_HELD.with(|h| h.set(false));
        }
    }
    CHECKPOINT_HELD.with(|h| h.set(true));
    let _clear = Clear;
    f()
}

/// Projection entrance: excluded equity is omitted, unknown propagates as
/// unavailable. Other assets (especially investor flows) are outside this policy.
pub(crate) fn observation_visible(root: &str, row: &Value) -> Result<bool> {
    let identity = row
        .get("identity")
        .or_else(|| row.get("key"))
        .unwrap_or(row);
    let asset = identity["asset"].as_str().unwrap_or("");
    let market = Market::from_equity_asset(asset).or_else(|| {
        (asset == "equity")
            .then(|| Market::parse(identity["market"].as_str().unwrap_or("")))
            .flatten()
    });
    let Some(market) = market else {
        return Ok(true);
    };
    let code = identity["symbol"]
        .as_str()
        .context("equity projection symbol missing")?;
    match targets::equity_admission(root, market, code) {
        Admission::Admitted => Ok(true),
        Admission::Trashed | Admission::NotTarget => Ok(false),
        Admission::Unknown(_) => anyhow::bail!("collection visibility unavailable"),
    }
}

pub(crate) fn recover_started(root: &str) -> Result<()> {
    let deleting = records(root)?.iter().any(|r| r.state == "deleting");
    if deleting {
        anyhow::ensure!(
            !crate::candle_store::collection_gate::paused(root),
            "trash settlement pending behind collector stop-file"
        );
        maintain(root, None)?;
        anyhow::ensure!(
            !records(root)?.iter().any(|r| r.state == "deleting"),
            "trash settlement incomplete before WAL replay"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trash_filter_restore_and_target_refusal() {
        let root = std::env::temp_dir().join(format!("trash-{}", crate::candle_wal::tx_id()));
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root = root.to_str().unwrap();
        targets::test_admit(root, &["005930"], &["AAPL"]);
        let c = Path::new(root).join("candle-store/krx/D/005930.csv");
        std::fs::create_dir_all(c.parent().unwrap()).unwrap();
        std::fs::write(&c, "1788739200,1,2,1,2,3\n").unwrap();
        assert!(trash(root, Market::Kr, &["005930".into()])
            .unwrap_err()
            .to_string()
            .contains("수집 대상"));
        targets::set_mode(root, Market::Kr, targets::Mode::List, |_| Ok(())).unwrap();
        let r = trash(root, Market::Kr, &["005930".into()]).unwrap();
        assert_eq!((r[0].expires_at - r[0].deleted_at).num_days(), 7);
        assert!(is_trashed(root, Market::Kr, "005930").unwrap());
        assert!(crate::candle_store::read_candles(root, "krx", "D", "005930").is_empty());
        assert_eq!(
            targets::equity_admission(root, Market::Kr, "005930"),
            Admission::Trashed
        );
        assert!(!observation_visible(
            root,
            &json!({"asset":"equity","market":"kr","symbol":"005930"})
        )
        .unwrap());
        let hash = targets::leg_removed(root, Market::Kr, "005930").unwrap();
        {
            let _guard = targets::lock().unwrap();
            restore_locked(root, Market::Kr, "005930", "user_restore", false).unwrap();
        }
        assert!(!is_trashed(root, Market::Kr, "005930").unwrap());
        assert_ne!(
            targets::leg_removed(root, Market::Kr, "005930").unwrap(),
            hash
        );
        assert_eq!(
            crate::candle_store::read_candles(root, "krx", "D", "005930").len(),
            1
        );
        trash(root, Market::Kr, &["005930".into()]).unwrap();
        targets::add_symbols(root, Market::Kr, &["005930".into()]).unwrap();
        assert_eq!(
            load(root, Market::Kr, "005930")
                .unwrap()
                .unwrap()
                .reason
                .as_deref(),
            Some("target_added")
        );
        // A second trash cycle must still reject an old disjoint campaign's
        // snapshot from before the first permanent retirement.
        let us_csv = Path::new(root).join("candle-store/us/D/AAPL.csv");
        std::fs::create_dir_all(us_csv.parent().unwrap()).unwrap();
        std::fs::write(&us_csv, "1788739200,1,2,1,2,3\n").unwrap();
        targets::set_mode(root, Market::Us, targets::Mode::List, |_| Ok(())).unwrap();
        let mut retired = trash(root, Market::Us, &["AAPL".into()]).unwrap().remove(0);
        retired.state = "deleted".into();
        retired.retired_at = Some(Utc::now() - Duration::seconds(2));
        save(root, &retired).unwrap();
        targets::add_symbols(root, Market::Us, &["AAPL".into()]).unwrap();
        targets::remove_symbol(root, Market::Us, "AAPL", |_| Ok(())).unwrap();
        trash(root, Market::Us, &["AAPL".into()]).unwrap();
        assert!(
            retired_symbols(root, &(Utc::now() - Duration::days(1)).to_rfc3339())
                .unwrap()
                .contains("AAPL")
        );
        std::fs::write(path(root, Market::Kr, "005930").unwrap(), "{").unwrap();
        assert!(require_visible(root, "equity_kr", "005930").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn maintenance_allows_disjoint_us_plan_but_respects_writer_and_stop() {
        use crate::candle_store::collection_gate as gate;
        let root = std::env::temp_dir().join(format!("trash-gate-{}", crate::candle_wal::tx_id()));
        std::fs::create_dir_all(&root).unwrap();
        let root = root.to_str().unwrap();
        let campaign = gate::us_campaign(root, Some(BTreeSet::from(["AAPL".into()]))).unwrap();
        assert!(gate::retirement_maintenance(root, Market::Us, "AAPL").is_err());
        let m = gate::retirement_maintenance(root, Market::Us, "MSFT").unwrap();
        assert!(gate::us_campaign(root, Some(BTreeSet::new())).is_err());
        assert!(gate::writer(root).is_err());
        drop(m);
        let writer = gate::writer(root).unwrap();
        assert!(gate::retirement_maintenance(root, Market::Kr, "005930").is_err());
        assert!(gate::writer(root).is_err());
        drop(writer);
        assert!(gate::retirement_maintenance(root, Market::Kr, "005930").is_ok());
        drop(campaign);
        let stop = Path::new(root).join("candle-ingestion/collectors-paused.json");
        std::fs::create_dir_all(stop.parent().unwrap()).unwrap();
        std::fs::write(stop, "{}").unwrap();
        assert!(gate::retirement_maintenance(root, Market::Us, "MSFT").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}

fn file_range(path: &Path) -> Result<Value> {
    use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
    let mut reader = BufReader::new(std::fs::File::open(path)?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let size = reader.get_ref().metadata()?.len();
    reader.seek(SeekFrom::Start(size.saturating_sub(4096)))?;
    let mut tail = String::new();
    reader.read_to_string(&mut tail)?;
    let stamp = |line: &str| line.split(',').next().and_then(|s| s.parse::<i64>().ok());
    Ok(json!({"from_ts":stamp(&first),"to_ts":tail.lines().last().and_then(stamp)}))
}
