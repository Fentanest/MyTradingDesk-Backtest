//! BT-C4: one equity visibility predicate and durable seven-day retirement.
//! A deterministic market/symbol filename avoids scanning the trash for each leg.
use crate::{
    collection_targets::{self as targets, CollectionTargets, Market},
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
    let code = targets::normalize_code(market, code).ok_or_else(|| invalid("invalid_symbol"))?;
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
    if r.state == "deleting" { return Err(conflict("permanent_delete_in_progress")); }
    if !(automatic || r.state == "trashed" && Utc::now() < r.expires_at) {
        return Err(conflict("restore_expired"));
    }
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
        .filter(|r| r.market == market.as_str())
    {
        if known.contains_key(&r.symbol) && targets::listed_or_all(doc, &r.symbol) {
            restore_locked(root, market, &r.symbol, reason, true)?;
        }
    }
    Ok(())
}
/// Physical saved-data discovery. Ledger-only coordinates have no saved file;
/// checking them here would couple this listing to the shared ledger budget.
fn disk_inventory(root: &str, market: Market) -> Result<BTreeMap<String, BTreeSet<String>>> {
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
    Ok(out)
}

/// Retirement also includes ledger-only coordinates for WAL/receipt cleanup.
/// Keep its authority checks even when physical saved-data discovery succeeds.
fn inventory(root: &str, market: Market) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let mut out = disk_inventory(root, market)?;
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
#[derive(Debug, thiserror::Error)]
#[error("{reason}")]
struct Refusal { status: StatusCode, reason: &'static str }
fn invalid(reason: &'static str) -> anyhow::Error { Refusal { status: StatusCode::BAD_REQUEST, reason }.into() }
fn conflict(reason: &'static str) -> anyhow::Error { Refusal { status: StatusCode::CONFLICT, reason }.into() }
#[derive(Debug, thiserror::Error)]
#[error("{cause}")]
struct BatchFailure {
    items: Vec<Value>,
    restored: Vec<String>,
    failed_symbol: String,
    pending: Vec<String>,
    cause: anyhow::Error,
}
fn trash(root: &str, market: Market, codes: &[String]) -> Result<Vec<Record>> {
    let _targets = targets::lock()?;
    if codes.is_empty() { return Err(invalid("empty_symbols")); }
    let inventory = inventory(root, market)?;
    let mut selected = BTreeSet::new();
    for raw in codes {
        let code = targets::normalize_code(market, raw).ok_or_else(|| invalid("invalid_symbol"))?;
        if targets::target_locked(root, market, &code)? {
            return Err(conflict("수집 대상 종목 삭제 불가"));
        }
        if !inventory.contains_key(&code) { return Err(conflict("saved_coordinate_missing")); }
        selected.insert(code);
    }
    let mut result = vec![];
    let selected: Vec<_> = selected.into_iter().collect();
    for (index, code) in selected.iter().enumerate() {
        let item = (|| -> Result<Record> {
        let previous = load(root, market, code)?;
        if let Some(r) = previous.as_ref().filter(|r| r.state != "restored") {
            return Ok(r.clone());
        }
        let now = Utc::now();
        let r = Record {
            id: format!("trash-{}", crate::candle_wal::tx_id()),
            market: market.as_str().into(),
            symbol: code.clone(),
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
        Ok(r)
        })();
        match item {
            Ok(r) => result.push(r),
            Err(cause) => return Err(BatchFailure {
                items: result.iter().map(projected).collect(), restored: vec![],
                failed_symbol: code.clone(), pending: selected[index+1..].to_vec(), cause,
            }.into()),
        }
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
fn error(e: anyhow::Error, path_category: &'static str) -> (StatusCode, Json<Value>) {
    let batch = e.downcast_ref::<BatchFailure>();
    let cause = batch.map_or(&e, |b| &b.cause);
    let refusal = cause.downcast_ref::<Refusal>();
    let status = refusal.map_or(StatusCode::SERVICE_UNAVAILABLE, |r| r.status);
    let reason = refusal.map_or("storage_unavailable", |r| r.reason);
    if refusal.is_none() {
        // Only typed categories: error text/paths may contain user data or secrets.
        let io_kind = cause.downcast_ref::<std::io::Error>().map(|e| e.kind());
        let json_kind = cause.downcast_ref::<serde_json::Error>().map(|e| e.classify());
        let ledger_kind = cause.downcast_ref::<crate::series_ledger_store::StoreError>().map(|e| e.kind);
        let error_kind = if io_kind.is_some() { "io" }
            else if json_kind.is_some() { "json" }
            else if ledger_kind.is_some() { "ledger" }
            else if cause.is::<tokio::task::JoinError>() { "task_join" }
            else { "internal" };
        tracing::warn!(path_category, error_kind, ?io_kind, ?json_kind, ?ledger_kind,
            "candle storage request unavailable");
    }
    let mut body = json!({"status":if refusal.is_some() {"rejected"} else {"unavailable"},"reason":reason,"partial":false});
    if let Some(b) = batch {
        let partial = !b.items.is_empty() || !b.restored.is_empty();
        body["items"] = json!(b.items); body["restored"] = json!(b.restored);
        body["failed"] = json!({"symbol":b.failed_symbol,"reason":reason,"http_status":status.as_u16(),
            "outcome":if refusal.is_some() {"not_applied"} else {"unknown"}});
        body["pending"] = json!(b.pending); body["partial"] = json!(partial);
        if partial { body["status"] = json!("partial"); return (StatusCode::MULTI_STATUS, Json(body)); }
    }
    (status, Json(body))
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
    let m = Market::parse(&m).ok_or_else(|| invalid("unknown_market")).map_err(|e| error(e, "candle_trash/list"))?;
    let all: Vec<_> = records(&s.data_root)
        .map_err(|e| error(e, "candle_trash/list"))?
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
    let m = Market::parse(&m).ok_or_else(|| invalid("unknown_market")).map_err(|e| error(e, "candle_trash/delete"))?;
    let r = tokio::task::spawn_blocking(move || trash(&s.data_root, m, &body.codes))
        .await
        .map_err(|e| error(e.into(), "candle_trash/delete"))?
        .map_err(|e| error(e, "candle_trash/delete"))?;
    Ok(Json(
        json!({"status":"ok","partial":false,"items":r.iter().map(projected).collect::<Vec<_>>()}),
    ))
}
async fn restore_handler(
    State(s): State<Arc<EngineState>>,
    UrlPath(m): UrlPath<String>,
    Json(body): Json<Codes>,
) -> ApiResult {
    let m = Market::parse(&m).ok_or_else(|| invalid("unknown_market")).map_err(|e| error(e, "candle_trash/restore"))?;
    let restored = tokio::task::spawn_blocking(move || restore_batch(&s.data_root, m, &body.codes))
        .await.map_err(|e| error(e.into(), "candle_trash/restore"))?.map_err(|e| error(e, "candle_trash/restore"))?;
    Ok(Json(json!({"status":"ok","partial":false,"restored":restored})))
}
fn restore_batch(root: &str, m: Market, codes: &[String]) -> Result<Vec<String>> {
        let _guard = targets::lock()?;
        if codes.is_empty() { return Err(invalid("empty_symbols")); }
        let codes: Vec<_> = codes.iter().map(|code| targets::normalize_code(m, code)
            .ok_or_else(|| invalid("invalid_symbol"))).collect::<Result<BTreeSet<_>>>()?.into_iter().collect();
        let mut restored = vec![];
        for (index, code) in codes.iter().enumerate() {
            match restore_locked(root, m, code, "user_restore", false) {
                Ok(true) => restored.push(code.clone()),
                Ok(false) => {},
                Err(cause) => return Err(BatchFailure { items: vec![], restored,
                    failed_symbol: code.clone(), pending: codes[index+1..].to_vec(), cause }.into()),
            }
        }
        Ok(restored)

}
async fn saved_handler(
    State(s): State<Arc<EngineState>>,
    UrlPath(m): UrlPath<String>,
    Query(page): Query<Page>,
) -> ApiResult {
    let m = Market::parse(&m).ok_or_else(|| invalid("unknown_market")).map_err(|e| error(e, "candle_data/list"))?;
    let result = tokio::task::spawn_blocking(move || -> Result<Value> {
        saved_page(&s.data_root, m, &page)
    }).await.map_err(|e| error(e.into(), "candle_data/list"))?.map_err(|e| error(e, "candle_data/list"))?;
    Ok(Json(result))
}

fn saved_page(root: &str, market: Market, page: &Page) -> Result<Value> {
    let (rows, observed_at) = saved_rows(root, market)?;
    let hidden = hidden_symbols(root, market)?;
    let targets = targets::projection_targets(root, market);
    let visible: Vec<_> = rows.iter().filter(|(symbol, _)| !hidden.contains(symbol)).collect();
    let items: Vec<_> = visible.iter().skip(page.offset).take(page.limit.unwrap_or(100).min(500))
        .map(|(symbol, files)| -> Result<Value> {
            let files = saved_files(root, files)?;
            let collected = targets.as_ref().ok().map(|codes| codes.contains(symbol));
            Ok(json!({"symbol":symbol,"market":market.as_str(),"coordinates":files,
                "collection_target":collected,"delete_allowed":collected==Some(false),
                "delete_reason":match collected { Some(true)=>Some("수집 대상 종목"),None=>Some("수집 대상 확인 불가"),_=>None }}))
        }).collect::<Result<_>>()?;
    Ok(json!({"total":visible.len(),"items":items,"data_observed_at":observed_at}))
}

type SavedRows = Arc<Vec<(String, Vec<Value>)>>;
type SavedCache = BTreeMap<(String, &'static str), (std::time::Instant, SavedRows, String)>;
static SAVED_CACHE: std::sync::LazyLock<std::sync::Mutex<SavedCache>> = std::sync::LazyLock::new(Default::default);
fn saved_rows(root: &str, market: Market) -> Result<(SavedRows, String)> {
    let key = (root.to_string(), market.as_str());
    if let Some((_, rows, observed_at)) = SAVED_CACHE.lock().unwrap().get(&key)
        .filter(|(at, _, _)| at.elapsed() < std::time::Duration::from_secs(30)) {
        return Ok((rows.clone(), observed_at.clone()));
    }
    // Cache physical inventory only. CSV ranges are read after visibility and
    // pagination, so a first page never opens every saved file in the market.
    // Traversal holds neither TARGETS_LOCK nor cache lock.
    let mut rows = vec![];
    for (symbol, coordinates) in disk_inventory(root, market)? {
        let mut files = vec![];
        for c in coordinates {
            let path = Path::new(root).join(&c);
            match std::fs::metadata(&path) {
                Ok(meta) if meta.len() > 0 => files.push(json!({"coordinate":c,"timeframe":c.split('/').nth(2),"bytes":meta.len()})),
                Ok(_) => {},
                Err(e) if e.kind()==std::io::ErrorKind::NotFound => {},
                Err(e) => return Err(e.into()),
            }
        }
        if !files.is_empty() { rows.push((symbol, files)); }
    }
    let rows = Arc::new(rows);
    let observed_at = Utc::now().to_rfc3339();
    SAVED_CACHE.lock().unwrap().insert(key, (std::time::Instant::now(), rows.clone(), observed_at.clone()));
    Ok((rows, observed_at))
}
fn saved_files(root: &str, files: &[Value]) -> Result<Vec<Value>> {
    let mut result = vec![];
    for file in files {
        let path = Path::new(root).join(file["coordinate"].as_str().context("saved coordinate missing")?);
        match file_range(&path) {
            Ok(range) => {
                let mut file = file.clone();
                file["range"] = range;
                result.push(file);
            }
            Err(e) if e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind()==std::io::ErrorKind::NotFound) => {},
            Err(e) => return Err(e),
        }
    }
    Ok(result)
}

fn hidden_symbols(root: &str, market: Market) -> Result<BTreeSet<String>> {
    Ok(records(root)?.into_iter().filter(|r| r.market == market.as_str() && r.state != "restored")
        .map(|r| r.symbol).collect())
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
                            .unwrap_or(false)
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
pub(crate) struct ObservationFilter<'a> {
    root: &'a str,
    markets: BTreeMap<&'static str, BTreeSet<String>>,
}
impl<'a> ObservationFilter<'a> {
    pub(crate) fn new(root: &'a str) -> Self { Self { root, markets: BTreeMap::new() } }
    pub(crate) fn visible(&mut self, row: &Value) -> Result<bool> {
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
        if !self.markets.contains_key(market.as_str()) {
            let mut allowed = targets::projection_targets(self.root, market)?;
            let hidden = hidden_symbols(self.root, market)?;
            allowed.retain(|symbol| !hidden.contains(symbol));
            self.markets.insert(market.as_str(), allowed);
        }
        Ok(targets::normalize_code(market, code).is_some_and(|code| self.markets[market.as_str()].contains(&code)))
    }
}
#[cfg(test)]
pub(crate) fn observation_visible(root: &str, row: &Value) -> Result<bool> {
    ObservationFilter::new(root).visible(row)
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
    use targets::Admission;

    #[test]
    fn live2_f1_internal_error_logs_categories_without_raw_data() {
        let root = std::env::temp_dir().join(format!("trash-log-{}", crate::candle_wal::tx_id()));
        std::fs::create_dir_all(&root).unwrap();
        let log_path = root.join("warning.log");
        let log = std::fs::File::create(&log_path).unwrap();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::WARN)
            .with_writer(move || log.try_clone().unwrap())
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            let cause = std::io::Error::new(std::io::ErrorKind::PermissionDenied,
                "private-path/user-content-secret");
            let (status, Json(body)) = error(anyhow::Error::new(cause).context("private-context"), "candle_data/list");
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(body, json!({"status":"unavailable","reason":"storage_unavailable","partial":false}));
            assert_eq!(error(invalid("invalid_symbol"), "candle_trash/delete").0, StatusCode::BAD_REQUEST);
        });
        let output = std::fs::read_to_string(&log_path).unwrap();
        assert!(output.contains("WARN") && output.contains("candle_data/list"));
        assert!(output.contains("error_kind=\"io\"") && output.contains("PermissionDenied"));
        assert!(!output.contains("private-") && !output.contains("candle_trash/delete"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn live2_saved_files_remain_visible_under_ledger_budget_contention() {
        let root = std::env::temp_dir().join(format!("live2-saved-{}", crate::candle_wal::tx_id()));
        let owner = crate::series_ledger_store::test_owner(&root);
        let csv = root.join("candle-store/us/D/AAPL.csv");
        std::fs::create_dir_all(csv.parent().unwrap()).unwrap();
        std::fs::write(&csv, "1792713600,10,12,9,11,100\n").unwrap();
        let root_str = root.to_str().unwrap();
        let ledger = serde_json::from_value(json!({
            "schema_version":1,"reconciled_at":"2026-10-23T00:00:00Z",
            "window_start":"20261023","window_end":"20261023","scan_complete":true,
            "stats":{"files_discovered":1,"series_scanned":1,"bytes_read":0,"entries_written":0,
                "limits":{"max_series":1,"max_bytes":1024,"max_entries":1,"max_wall_seconds":30}},
            "series":[{
            "asset":"equity_us","market":"us","venue":"regular","symbol":"AAPL","timeframe":"D",
            "store_ref":"candle-store/us/D/AAPL.csv","dates":[],
            "eligibility":{"listing_start_date":null,"listing_start_proof":"fixture",
                "listing_end_date":null,"listing_end_proof":"fixture","eligibility_start_date":"20261023",
                "eligibility_start_proof":"fixture","eligibility_end_date":null,"eligibility_end_proof":"fixture"}
        }]})).unwrap();
        crate::series_ledger_store::test_materialize_physical(&root, &ledger);
        assert!(inventory(root_str, Market::Us).is_ok());
        let _occupied = owner.metadata.reserve(owner.metadata.remaining()).unwrap();
        assert!(inventory(root_str, Market::Us).is_err()); // retirement still fails closed
        let (rows, _) = saved_rows(root_str, Market::Us).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "AAPL");
        assert_eq!(saved_files(root_str, &rows[0].1).unwrap()[0]["range"]["to_ts"], 1792713600_i64);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saved_page_reads_ranges_only_after_visibility_and_pagination() {
        for (market, venue, codes) in [
            (Market::Kr, "krx", ["000001", "000002", "000003", "000004"]),
            (Market::Us, "us", ["AAA", "BBB", "CCC", "DDD"]),
        ] {
            let root = std::env::temp_dir().join(format!("saved-page-{}", crate::candle_wal::tx_id()));
            let root = root.to_str().unwrap();
            targets::test_admit(root, &codes, &codes);
            let dir = Path::new(root).join(format!("candle-store/{venue}/D"));
            std::fs::create_dir_all(&dir).unwrap();
            let csv = "1792627200,10,12,9,11,100\n1792713600,11,13,10,12,200\n";
            // Hidden and off-page files cannot be decoded: listing the selected
            // page must not open either. Empty files still do not count.
            for code in [codes[0], codes[2]] {
                std::fs::write(dir.join(format!("{code}.csv")), [0xff]).unwrap();
            }
            std::fs::write(dir.join(format!("{}.csv", codes[1])), csv).unwrap();
            std::fs::write(dir.join(format!("{}.csv", codes[3])), "").unwrap();
            save(root, &Record {
                id: "hidden".into(), market: market.as_str().into(), symbol: codes[0].into(),
                coordinates: vec![], deleted_at: Utc::now(), expires_at: Utc::now() + Duration::days(7),
                state: "trashed".into(), reason: None, retired_at: None, restored_at: None,
            }).unwrap();
            let page = Page { offset: 0, limit: Some(1) };
            let response = saved_page(root, market, &page).unwrap();
            assert_eq!(response["total"], 2);
            assert_eq!(response["items"].as_array().unwrap().len(), 1);
            assert_eq!(response["items"][0], json!({
                "symbol": codes[1], "market": market.as_str(),
                "coordinates": [{"coordinate":format!("candle-store/{venue}/D/{}.csv", codes[1]),
                    "timeframe":"D", "bytes":csv.len(),
                    "range":{"from_ts":1792627200_i64,"to_ts":1792713600_i64}}],
                "collection_target":true,"delete_allowed":false,"delete_reason":"수집 대상 종목"
            }));
            let (rows, observed_at) = saved_rows(root, market).unwrap();
            assert_eq!(response["data_observed_at"], observed_at);
            let (cached, _) = saved_rows(root, market).unwrap();
            assert!(Arc::ptr_eq(&rows, &cached));
            // A selected unreadable CSV remains an error, never an empty range.
            assert!(saved_page(root, market, &Page { offset: 1, limit: Some(1) }).is_err());
            targets::set_mode(root, market, targets::Mode::List, |_| Ok(())).unwrap();
            let next = saved_page(root, market, &page).unwrap();
            assert_eq!(next["items"][0]["delete_allowed"], true);
            assert_eq!(std::fs::read(dir.join(format!("{}.csv", codes[1]))).unwrap(), csv.as_bytes());
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn trash_filter_restore_and_target_refusal() {
        let root = std::env::temp_dir().join(format!("trash-{}", crate::candle_wal::tx_id()));
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root = root.to_str().unwrap();
        targets::test_admit(root, &["005930"], &["AAPL"]);
        let c = Path::new(root).join("candle-store/krx/D/005930.csv");
        std::fs::create_dir_all(c.parent().unwrap()).unwrap();
        std::fs::write(&c, "1788739200,1,2,1,2,3\n").unwrap();
        let (rows, _) = saved_rows(root, Market::Kr).unwrap();
        let (cached, _) = saved_rows(root, Market::Kr).unwrap();
        assert!(Arc::ptr_eq(&rows, &cached), "repeated request reuses physical inventory");
        let mut filter = ObservationFilter::new(root);
        let row = json!({"asset":"equity_kr","symbol":"005930"});
        assert!(filter.visible(&row).unwrap());
        assert!(trash(root, Market::Kr, &["005930".into()])
            .unwrap_err()
            .to_string()
            .contains("수집 대상"));
        targets::set_mode(root, Market::Kr, targets::Mode::List, |_| Ok(())).unwrap();
        assert!(filter.visible(&row).unwrap(), "same response reuses its snapshot");
        assert!(!ObservationFilter::new(root).visible(&row).unwrap(), "next response sees target changes");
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
    fn c4_f1_batch_reports_applied_failed_and_pending() {
        let root = std::env::temp_dir().join(format!("c4-batch-{}", crate::candle_wal::tx_id()));
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root = root.to_str().unwrap();
        targets::test_admit(root, &[], &["AAPL", "MSFT", "NVDA"]);
        targets::set_mode(root, Market::Us, targets::Mode::List, |_| Ok(())).unwrap();
        for code in ["AAPL", "MSFT", "NVDA"] {
            let csv = Path::new(root).join(format!("candle-store/us/D/{code}.csv"));
            std::fs::create_dir_all(csv.parent().unwrap()).unwrap();
            std::fs::write(csv, "1788739200,1,2,1,2,3\n").unwrap();
        }
        std::fs::create_dir_all(directory(root)).unwrap();
        std::fs::write(path(root, Market::Us, "MSFT").unwrap(), "{").unwrap();
        let codes = vec!["AAPL".into(), "MSFT".into(), "NVDA".into()];
        let (status, Json(body)) = error(trash(root, Market::Us, &codes).unwrap_err(), "candle_trash/delete");
        assert_eq!(status, StatusCode::MULTI_STATUS);
        assert_eq!(body["items"][0]["symbol"], "AAPL");
        assert_eq!(body["failed"]["reason"], "storage_unavailable");
        assert_eq!(body["failed"]["outcome"], "unknown");
        assert_eq!(body["pending"], json!(["NVDA"]));
        let mut expired = load(root, Market::Us, "AAPL").unwrap().unwrap();
        expired.symbol = "MSFT".into(); expired.expires_at = Utc::now() - Duration::days(1);
        save(root, &expired).unwrap();
        let (status, Json(body)) = error(restore_batch(root, Market::Us, &codes).unwrap_err(), "candle_trash/restore");
        assert_eq!(status, StatusCode::MULTI_STATUS);
        assert_eq!(body["restored"], json!(["AAPL"]));
        assert_eq!(body["failed"]["reason"], "restore_expired");
        assert_eq!(body["failed"]["http_status"], 409);
        assert_eq!(body["pending"], json!(["NVDA"]));
        assert_eq!(error(restore_batch(root, Market::Us, &["../bad".into()]).unwrap_err(), "candle_trash/restore").0, StatusCode::BAD_REQUEST);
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
