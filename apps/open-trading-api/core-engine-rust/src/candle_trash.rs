//! Explicit deletion through durable retirement; legacy history remains readable.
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
#[cfg(test)]
use chrono::Duration;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, LazyLock, Mutex},
    time::{Duration as StdDuration, Instant},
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

/// Trash identity: KR keeps its 6/12-character code grammar, while US accepts
/// both a legacy ticker (uppercased, <=16B) and a valid 96B-max `UsSecurityKey`.
/// A key's lower-case `cik-`/`fb__` segments are grammatical, so it is preserved
/// verbatim instead of being corrupted by ticker uppercasing.
pub(crate) fn normalize_identity(market: Market, raw: &str) -> Option<String> {
    let raw = raw.trim();
    if market == Market::Us {
        if let Ok(key) = raw.parse::<crate::us_ticker_identity::UsSecurityKey>() {
            return Some(key.as_str().to_owned());
        }
    }
    targets::normalize_code(market, raw)
}

fn path(root: &str, market: Market, code: &str) -> Result<PathBuf> {
    let code = normalize_identity(market, code).ok_or_else(|| invalid("invalid_symbol"))?;
    Ok(directory(root).join(format!("{}-{code}.json", market.as_str())))
}
fn load(root: &str, market: Market, code: &str) -> Result<Option<Record>> {
    match std::fs::read(path(root, market, code)?) {
        Ok(bytes) => {
            let r: Record = serde_json::from_slice(&bytes).context("trash record malformed")?;
            anyhow::ensure!(
                r.market == market.as_str()
                    && normalize_identity(market, code).as_deref() == Some(&r.symbol)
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
pub(crate) fn is_trashed(root: &str, market: Market, symbol: &str) -> Result<bool> {
    let market_name = market.as_str();
    let symbol = normalize_identity(market, symbol).ok_or_else(|| anyhow!("invalid trash identity"))?;
    let market = market_name;
    let p = Path::new(root)
        .join("shared/candle-trash")
        .join(format!("{market}-{symbol}.json"));
    let bytes = match std::fs::read(p) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let r: serde_json::Value = serde_json::from_slice(&bytes).context("trash record malformed")?;
    anyhow::ensure!(
        r["market"] == market && r["symbol"] == symbol,
        "trash identity mismatch"
    );
    match r["state"].as_str() {
        Some("restored") => Ok(false),
        Some("trashed" | "deleting" | "deleted") => Ok(true),
        _ => anyhow::bail!("trash state unavailable"),
    }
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
    invalidate_saved_rows(root, market);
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
fn equity_venues(market: Market) -> &'static [&'static str] {
    if market == Market::Kr {
        &["krx", "nxt", "unified"]
    } else {
        &["us"]
    }
}

/// Physical saved-data discovery. Ledger-only coordinates have no saved file;
/// checking them here would couple this listing to the shared ledger budget.
fn disk_inventory(root: &str, market: Market) -> Result<BTreeMap<String, BTreeSet<String>>> {
    #[cfg(test)]
    DISK_INVENTORY_HOOK.with(|hook| {
        if let Some(hook) = hook.take() {
            hook();
        }
    });
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for venue in equity_venues(market) {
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
            // `by-id` holds one level of period folders; it is never itself a
            // period folder. Scan its children explicitly instead of skipping
            // them as non-CSV entries.
            let nested_by_id = market == Market::Us
                && *venue == "us"
                && dir.file_name().to_str() == Some("by-id");
            let scan_dirs: Vec<PathBuf> = if nested_by_id {
                std::fs::read_dir(dir.path())?
                    .map(|entry| Ok(entry?.path()))
                    .collect::<Result<_>>()?
            } else {
                vec![dir.path()]
            };
            for scan_dir in scan_dirs {
                if !scan_dir.is_dir() {
                    continue;
                }
                for file in std::fs::read_dir(&scan_dir)? {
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
    }
    Ok(out)
}

/// Retirement also includes ledger-only coordinates for WAL/receipt cleanup.
/// Keep its authority checks even when physical saved-data discovery succeeds.
fn inventory_for_symbols(
    root: &str,
    market: Market,
    selected: &BTreeSet<String>,
) -> Result<BTreeMap<String, BTreeSet<String>>> {
    use crate::series_ledger_store::{StoreHandle, StoreSelection};
    use std::{fs, io::ErrorKind};

    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for venue in equity_venues(market) {
        let base = Path::new(root).join("candle-store").join(venue);
        let dirs = match fs::read_dir(base) {
            Ok(dirs) => dirs,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e.into()),
        };
        for dir in dirs {
            let dir = dir?;
            if !dir.file_type()?.is_dir() {
                continue;
            }
            let name = dir.file_name();
            let Some(base) = name.to_str() else {
                continue;
            };
            let by_id = market == Market::Us && *venue == "us" && base == "by-id";
            let timeframes: Vec<String> = if by_id {
                fs::read_dir(dir.path())?
                    .filter_map(|entry| entry.ok())
                    .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                    .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
                    .collect()
            } else {
                vec![base.to_owned()]
            };
            for timeframe in &timeframes {
                let prefix = if by_id {
                    format!("candle-store/{venue}/by-id/{timeframe}")
                } else {
                    format!("candle-store/{venue}/{timeframe}")
                };
                for code in selected {
                    let c = format!("{prefix}/{code}.csv");
                    if validate_coordinate(&c).is_err() {
                        continue;
                    }
                    match fs::symlink_metadata(Path::new(root).join(&c)) {
                        Ok(meta) if meta.is_file() => {
                            out.entry(code.clone()).or_default().insert(c);
                        }
                        Ok(_) => {}
                        Err(e) if e.kind() == ErrorKind::NotFound => {}
                        Err(e) => return Err(e.into()),
                    }
                }
            }
        }
    }
    // New pages are keyed by hash of the full coordinate. Minute tokens are
    // open-ended, and a historical ledger entry may have no directory or CSV.
    // Until the ledger exposes a complete symbol/period index, listing is the
    // authority for these entries, including validation of every page.
    let owner = StoreHandle::for_registered_root(Path::new(root))?;
    let view = crate::candle_wal::open_read_view_with_retry(&owner)?;
    if view.selection() != StoreSelection::NoStore {
        for e in crate::candle_wal::retry_store_busy_read(|| view.listing(market.as_str()))?
            .entries()
        {
            if e.asset != "equity" && e.asset != market.equity_asset() {
                continue;
            }
            let c = if market == Market::Us
                && e.symbol.parse::<crate::us_ticker_identity::UsSecurityKey>().is_ok()
            {
                format!("candle-store/us/by-id/{}/{}.csv", e.timeframe, e.symbol)
            } else {
                let venue = if market == Market::Us { "us" } else { &e.venue };
                format!("candle-store/{venue}/{}/{}.csv", e.timeframe, e.symbol)
            };
            validate_coordinate(&c)?;
            if selected.contains(&e.symbol) {
                out.entry(e.symbol.clone()).or_default().insert(c);
            }
        }
    }
    Ok(out)
}
pub(crate) fn validate_coordinate(c: &str) -> Result<()> {
    let p: Vec<_> = c.split('/').collect();
    // Five-segment `by-id` coordinate: candle-store/us/by-id/{period}/{key}.csv
    if p.len() == 5 && p[0] == "candle-store" && p[1] == "us" && p[2] == "by-id" {
        anyhow::ensure!(
            crate::us_ticker_identity::coords::valid_period(p[3]),
            "retirement outside equity candles"
        );
        let key = p[4]
            .strip_suffix(".csv")
            .context("invalid retirement filename")?;
        key.parse::<crate::us_ticker_identity::UsSecurityKey>()
            .context("invalid retirement security key")?;
        return Ok(());
    }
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
#[cfg(test)]
fn trash(root: &str, market: Market, codes: &[String]) -> Result<Vec<Record>> {
    delete_saved(root, market, codes, None)
}
fn delete_saved(root: &str, market: Market, codes: &[String], service: Option<&crate::candle_ingestion::CandleIngestionService>) -> Result<Vec<Record>> {
    if codes.is_empty() { return Err(invalid("empty_symbols")); }
    let selected = codes
        .iter()
        .map(|raw| normalize_identity(market, raw).ok_or_else(|| invalid("invalid_symbol")))
        .collect::<Result<BTreeSet<_>>>()?;
    let _targets = targets::lock()?;
    let inventory = inventory_for_symbols(root, market, &selected)?;
    if selected.iter().any(|code| !inventory.contains_key(code)) {
        return Err(conflict("saved_coordinate_missing"));
    }
    let mut result = vec![];
    let selected: Vec<_> = selected.into_iter().collect();
    for (index, code) in selected.iter().enumerate() {
        let item = (|| -> Result<Record> {
        let previous = load(root, market, code)?;
        if let Some(mut r) = previous.as_ref().filter(|r| r.state == "deleting").cloned() {
            retire_record(root, &mut r, service)?;
            return Ok(r);
        }
        let now = Utc::now();
        let r = Record {
            id: format!("trash-{}", crate::candle_wal::tx_id()),
            market: market.as_str().into(),
            symbol: code.clone(),
            coordinates: vec![],
            deleted_at: now,
            expires_at: now,
            state: "deleting".into(),
            reason: None,
            retired_at: Some(now),
            restored_at: None,
        };
        let mut r = r;
        r.coordinates = inventory[&r.symbol].iter().cloned().collect();
        save(root, &r)?;
        retire_record(root, &mut r, service)?;
        for c in &r.coordinates {
            crate::candle_wal::publish_commit(&Path::new(root).join(c));
        }
        crate::ls_overseas_chart::invalidate_symbol_cache(&r.symbol);
        Ok(r)
        })();
        match item {
            Ok(r) => result.push(r),
            Err(cause) => return Err(BatchFailure {
                items: result.iter().map(|r| projected(root, r)).collect(), restored: vec![],
                failed_symbol: code.clone(), pending: selected[index+1..].to_vec(), cause,
            }.into()),
        }
    }
    Ok(result)
}

/// Selected identity-map projection for a `by-id` key. Legacy symbols and KR
/// codes keep their exact JSON shape; only a parseable key that resolves in the
/// map gains the `security_key`/`display_symbol` fields.
fn identity_projection(root: &str, symbol: &str) -> Option<serde_json::Map<String, Value>> {
    let key: crate::us_ticker_identity::UsSecurityKey = symbol.parse().ok()?;
    let store = crate::us_ticker_identity::IdentityMapStore::new(
        &crate::us_ticker_identity::coords::identity_dir(root),
    );
    let map = store.load().ok()?;
    let record = map.record(&key)?;
    let mut extra = serde_json::Map::new();
    extra.insert("security_key".into(), json!(key.as_str()));
    extra.insert("display_symbol".into(), json!(record.symbol));
    if let Some(cik) = record.cik.as_deref() {
        extra.insert("cik".into(), json!(cik));
    }
    Some(extra)
}

/// Ticker used by collection-target projection. An identity-map projection is
/// authoritative (including fund keys and ticker renames); only a legacy
/// `by-id` key without a projection falls back to the key's issuance ticker.
fn resolved_us_ticker(
    symbol: &str,
    extra: Option<&serde_json::Map<String, Value>>,
) -> Option<String> {
    if let Some(extra) = extra {
        return extra
            .get("display_symbol")
            .and_then(|value| value.as_str())
            .map(str::to_owned);
    }
    symbol
        .parse::<crate::us_ticker_identity::UsSecurityKey>()
        .ok()
        .and_then(|key| key.symbol())
}

fn is_not_found(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    })
}

fn projected(root: &str, r: &Record) -> Value {
    let pending = r.state == "deleting" || r.state == "trashed" && Utc::now() >= r.expires_at;
    let mut v = json!(r);
    if let Some(extra) = identity_projection(root, &r.symbol) {
        if let Some(object) = v.as_object_mut() {
            object.extend(extra);
        }
    }
    v["status"] = json!(if pending {
        "permanent_delete_pending"
    } else {
        &r.state
    });
    v["remaining_seconds"] = json!((r.expires_at - Utc::now()).num_seconds().max(0));
    v
}
/// Resume durable deletion intents, including requests made during automatic pause.
pub(crate) fn maintain(
    root: &str,
    service: Option<&crate::candle_ingestion::CandleIngestionService>,
) -> Result<()> {
    use crate::candle_store::collection_gate as gate;
    let _targets = targets::lock()?;
    if gate::is_shutting_down(root) {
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
        if gate::is_shutting_down(root) {
            break;
        }
        if let Err(error) = retire_record(root, &mut r, service) {
            if !error.to_string().starts_with("retirement_") { return Err(error); }
        }
    }
    Ok(())
}
fn retire_record(root: &str, r: &mut Record, service: Option<&crate::candle_ingestion::CandleIngestionService>) -> Result<()> {
    let m = Market::parse(&r.market).context("invalid retirement market")?;
    let maintenance = crate::candle_store::collection_gate::retirement_maintenance(root, m, &r.symbol)?;
    maintenance.sync_scope(|| checkpoint_scope(|| -> Result<()> {
        let selected = BTreeSet::from([r.symbol.clone()]);
        let all = inventory_for_symbols(root, m, &selected)?;
        let mut coordinates: BTreeSet<_> = r.coordinates.iter().cloned().collect();
        coordinates.extend(all.get(&r.symbol).into_iter().flatten().cloned());
        r.coordinates = coordinates.into_iter().collect();
        r.state = "deleting".into();
        r.retired_at = r.retired_at.or(Some(Utc::now()));
        save(root, r)?;
        let retirement =
            crate::candle_store::period_reset::retire(root, &r.id, &r.coordinates, service)
                .and_then(|()| {
                    if targets::path(root, m).try_exists()? {
                        targets::clear_minute_overrides_locked(root, m, &r.symbol)?;
                    }
                    r.state = "deleted".into();
                    save(root, r)
                });
        // Retirement can remove coordinates before returning a later error.
        invalidate_saved_rows(root, m);
        retirement
    }))
}
pub(crate) fn spawn_maintenance(state: Arc<EngineState>) {
    use crate::candle_store::collection_gate as gate;
    tokio::spawn(async move {
        let root = state.data_root.clone();
        while let Ok(writer) = gate::enter_named_writer(&root, "trash_maintenance") {
            let state = state.clone();
            let outcome = tokio::task::spawn_blocking(move || {
                let _writer = writer;
                maintain(&state.data_root, Some(&state.candle_ingestion))
            })
            .await;
            if let Err(e) = outcome.unwrap_or_else(|e| Err(e.into())) {
                crate::candle_store::collection_gate::cancel_retirement_request(&root);
                tracing::warn!("trash maintenance pending: {e:#}");
            }
            tokio::select! {
                _ = gate::wait_for_shutdown(&root) => break,
                _ = tokio::time::sleep(std::time::Duration::from_secs(30)) => {}
            }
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
    #[serde(default)]
    symbol: Option<String>,
}
type ApiResult = std::result::Result<Json<Value>, (StatusCode, Json<Value>)>;
fn error(e: anyhow::Error, path_category: &'static str) -> (StatusCode, Json<Value>) {
    let batch = e.downcast_ref::<BatchFailure>();
    let cause = batch.map_or(&e, |b| &b.cause);
    let cause = cause
        .downcast_ref::<SavedRowsError>()
        .map_or(cause, |e| e.0.as_ref());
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
    let root = s.data_root.as_str();
    let all: Vec<_> = records(&s.data_root)
        .map_err(|e| error(e, "candle_trash/list"))?
        .into_iter()
        .filter(|r| r.market == m.as_str() && r.state != "restored" && r.state != "deleted")
        .collect();
    Ok(Json(
        json!({"items":all.iter().skip(page.offset).take(page.limit.unwrap_or(100).min(500)).map(|r| projected(root, r)).collect::<Vec<_>>(),"total":all.len()}),
    ))
}
async fn delete_handler(
    State(s): State<Arc<EngineState>>,
    UrlPath(m): UrlPath<String>,
    Json(body): Json<Codes>,
) -> ApiResult {
    let m = Market::parse(&m).ok_or_else(|| invalid("unknown_market")).map_err(|e| error(e, "candle_trash/delete"))?;
    let root = s.data_root.clone();
    let r = tokio::task::spawn_blocking(move || delete_saved(&s.data_root, m, &body.codes, Some(&s.candle_ingestion)))
        .await
        .map_err(|e| error(e.into(), "candle_trash/delete"))?
        .map_err(|e| error(e, "candle_trash/delete"))?;
    Ok(Json(
        json!({"status":"ok","partial":false,"items":r.iter().map(|r| projected(&root, r)).collect::<Vec<_>>()}),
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
        let codes: Vec<_> = codes.iter().map(|code| normalize_identity(m, code)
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
    if let Some(raw) = page.symbol.as_deref() {
        return saved_symbol_page(root, market, raw, page);
    }
    let (rows, observed_at) = saved_rows(root, market)?;
    let targets = targets::projection_targets(root, market);
    let visible: Vec<_> = rows.iter().collect();
    let items: Vec<_> = visible.iter().skip(page.offset).take(page.limit.unwrap_or(100).min(500))
        .map(|(symbol, files)| -> Result<Value> {
            let files = saved_files(root, files)?;
            let extra = identity_projection(root, symbol);
            let collected = targets.as_ref().ok().map(|codes| {
                codes.contains(symbol)
                    || (market == Market::Us
                        && resolved_us_ticker(symbol, extra.as_ref())
                            .is_some_and(|ticker| codes.contains(&ticker)))
            });
            let mut item = json!({"symbol":symbol,"market":market.as_str(),"coordinates":files,
                "collection_target":collected,"delete_allowed":true,"delete_reason":null});
            if let Some(extra) = extra {
                if let Some(object) = item.as_object_mut() {
                    object.extend(extra);
                }
            }
            Ok(item)
        }).collect::<Result<_>>()?;
    Ok(json!({"total":visible.len(),"items":items,"data_observed_at":observed_at}))
}

/// O(1) single-symbol stored-data lookup: probes only the target symbol's
/// coordinate paths without scanning any market-wide inventory.
fn saved_symbol_page(root: &str, market: Market, raw: &str, page: &Page) -> Result<Value> {
    let code = normalize_identity(market, raw).ok_or_else(|| invalid("invalid_symbol"))?;
    let observed_at = Utc::now().to_rfc3339();
    let mut rows: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    {
        let mut probe = |row_symbol: &str, coordinate: String| -> Result<()> {
            if validate_coordinate(&coordinate).is_err() {
                return Ok(());
            }
            let path = Path::new(root).join(&coordinate);
            match std::fs::metadata(&path) {
                Ok(meta) if meta.is_file() && meta.len() > 0 => {
                    rows.entry(row_symbol.to_owned())
                        .or_default()
                        .insert(coordinate, meta.len());
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
            Ok(())
        };
        if market == Market::Us && code.parse::<crate::us_ticker_identity::UsSecurityKey>().is_ok() {
            let base = Path::new(root).join("candle-store/us/by-id");
            match std::fs::read_dir(&base) {
                Ok(entries) => {
                    for entry in entries {
                        let entry = entry?;
                        if !entry.file_type()?.is_dir() {
                            continue;
                        }
                        let Some(timeframe) = entry.file_name().to_str().map(str::to_owned) else {
                            continue;
                        };
                        probe(&code, format!("candle-store/us/by-id/{timeframe}/{code}.csv"))?;
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.into()),
            }
        } else {
            for venue in equity_venues(market) {
                let base = Path::new(root).join("candle-store").join(venue);
                let entries = match std::fs::read_dir(&base) {
                    Ok(entries) => entries,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error.into()),
                };
                for entry in entries {
                    let entry = entry?;
                    if !entry.file_type()?.is_dir() {
                        continue;
                    }
                    let name = entry.file_name();
                    let Some(timeframe) = name.to_str() else {
                        continue;
                    };
                    if timeframe == "by-id" {
                        continue;
                    }
                    probe(&code, format!("candle-store/{venue}/{timeframe}/{code}.csv"))?;
                }
            }
            if market == Market::Us {
                let by_id = Path::new(root).join("candle-store/us/by-id");
                match std::fs::read_dir(&by_id) {
                    Ok(entries) => {
                        let mut timeframes = Vec::new();
                        for entry in entries {
                            let entry = entry?;
                            if !entry.file_type()?.is_dir() {
                                continue;
                            }
                            if let Some(timeframe) = entry.file_name().to_str().map(str::to_owned) {
                                timeframes.push(timeframe);
                            }
                        }
                        match crate::us_ticker_identity::IdentityMapStore::new(
                            &crate::us_ticker_identity::coords::identity_dir(root),
                        )
                        .load()
                        {
                            Ok(map) => {
                                let keys: Vec<String> = map
                                    .records()
                                    .iter()
                                    .filter(|record| record.symbol == code)
                                    .map(|record| record.security_key().as_str().to_owned())
                                    .collect();
                                for timeframe in &timeframes {
                                    for key in &keys {
                                        probe(
                                            key,
                                            format!("candle-store/us/by-id/{timeframe}/{key}.csv"),
                                        )?;
                                    }
                                }
                            }
                            Err(error) if is_not_found(&error) => {
                                for timeframe in &timeframes {
                                    let dir = by_id.join(timeframe);
                                    let entries = match std::fs::read_dir(&dir) {
                                        Ok(entries) => entries,
                                        Err(error)
                                            if error.kind() == std::io::ErrorKind::NotFound =>
                                        {
                                            continue
                                        }
                                        Err(error) => return Err(error.into()),
                                    };
                                    for entry in entries {
                                        let entry = entry?;
                                        let name = entry.file_name();
                                        let Some(name) = name.to_str() else {
                                            continue;
                                        };
                                        let Some(stem) = name.strip_suffix(".csv") else {
                                            continue;
                                        };
                                        let Ok(key) =
                                            stem.parse::<crate::us_ticker_identity::UsSecurityKey>()
                                        else {
                                            continue;
                                        };
                                        if key.symbol().as_deref() != Some(code.as_str()) {
                                            continue;
                                        }
                                        probe(
                                            key.as_str(),
                                            format!("candle-store/us/by-id/{timeframe}/{name}"),
                                        )?;
                                    }
                                }
                            }
                            Err(error) => return Err(error),
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
    }
    if rows.is_empty() {
        return Ok(json!({"total": 0, "items": [], "data_observed_at": observed_at}));
    }
    let total = rows.len();
    let limit = page.limit.unwrap_or(100).min(500);
    let mut items = Vec::new();
    for (row_symbol, coordinates) in rows.iter().skip(page.offset).take(limit) {
        let mut files = Vec::new();
        for (coordinate, bytes) in coordinates {
            let segments: Vec<_> = coordinate.split('/').collect();
            let timeframe = if segments.get(2) == Some(&"by-id") { 3 } else { 2 };
            files.push(json!({
                "coordinate": coordinate,
                "timeframe": segments.get(timeframe),
                "bytes": bytes,
            }));
        }
        let extra = identity_projection(root, row_symbol);
        let collected = match targets::is_effective_projection(root, market, row_symbol) {
            Ok(true) => Some(true),
            Ok(false) => {
                let ticker = (market == Market::Us)
                    .then(|| resolved_us_ticker(row_symbol, extra.as_ref()))
                    .flatten()
                    .filter(|ticker| ticker.as_str() != row_symbol.as_str());
                match ticker {
                    Some(ticker) => {
                        targets::is_effective_projection(root, market, &ticker).ok()
                    }
                    None => Some(false),
                }
            }
            Err(_) => None,
        };
        let mut item = json!({"symbol": row_symbol, "market": market.as_str(), "coordinates": saved_files(root, &files)?,
            "collection_target": collected, "delete_allowed": true, "delete_reason": null});
        if let Some(extra) = extra {
            if let Some(object) = item.as_object_mut() {
                object.extend(extra);
            }
        }
        items.push(item);
    }
    Ok(json!({"total": total, "items": items, "data_observed_at": observed_at}))
}

type SavedRows = Arc<Vec<(String, Vec<Value>)>>;
type SavedSnapshot = (SavedRows, String);
type SavedKey = (String, &'static str);
type SavedResult = std::result::Result<SavedSnapshot, SavedRowsError>;

#[derive(Clone, Debug, thiserror::Error)]
#[error("{0}")]
struct SavedRowsError(Arc<anyhow::Error>);

struct SavedFlight {
    generation: u64,
    result: Mutex<Option<SavedResult>>,
    ready: Condvar,
}

#[derive(Default)]
struct SavedCache {
    entries: BTreeMap<SavedKey, (Instant, SavedSnapshot)>,
    inflight: BTreeMap<SavedKey, Arc<SavedFlight>>,
    generation: u64,
}

static SAVED_CACHE: LazyLock<Mutex<SavedCache>> = LazyLock::new(Default::default);

#[cfg(test)]
thread_local! {
    static DISK_INVENTORY_HOOK: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

fn invalidate_saved_rows(root: &str, market: Market) {
    let key = (root.to_string(), market.as_str());
    let mut cache = SAVED_CACHE.lock().unwrap();
    cache.entries.remove(&key);
    cache.inflight.remove(&key);
}

struct SavedFlightLeader {
    key: SavedKey,
    flight: Arc<SavedFlight>,
    result: Option<SavedResult>,
}

impl Drop for SavedFlightLeader {
    fn drop(&mut self) {
        let result = self.result.take().unwrap_or_else(|| {
            Err(SavedRowsError(Arc::new(anyhow!("saved inventory scan interrupted"))))
        });
        let mut cache = SAVED_CACHE.lock().unwrap();
        // Invalidation detaches this flight. Existing waiters still receive
        // its outcome, but only the current generation can fill the cache.
        if cache
            .inflight
            .get(&self.key)
            .is_some_and(|f| f.generation == self.flight.generation)
        {
            cache.inflight.remove(&self.key);
            if let Ok(snapshot) = &result {
                cache.entries.insert(self.key.clone(), (Instant::now(), snapshot.clone()));
            }
        }
        drop(cache);
        *self.flight.result.lock().unwrap() = Some(result);
        self.flight.ready.notify_all();
    }
}

fn saved_rows(root: &str, market: Market) -> Result<SavedSnapshot> {
    saved_rows_with(root, market, || collect_saved_rows(root, market))
}

fn saved_rows_with(
    root: &str,
    market: Market,
    collect: impl FnOnce() -> Result<SavedSnapshot>,
) -> Result<SavedSnapshot> {
    let key = (root.to_string(), market.as_str());
    let mut cache = SAVED_CACHE.lock().unwrap();
    if let Some((_, snapshot)) = cache
        .entries
        .get(&key)
        .filter(|(at, _)| at.elapsed() < StdDuration::from_secs(30))
    {
        return Ok(snapshot.clone());
    }
    if let Some(flight) = cache.inflight.get(&key).cloned() {
        drop(cache);
        let slot = flight.result.lock().unwrap();
        let slot = flight
            .ready
            .wait_while(slot, |result| result.is_none())
            .unwrap();
        return slot.as_ref().unwrap().clone().map_err(Into::into);
    }
    cache.entries.remove(&key);
    cache.generation += 1;
    let flight = Arc::new(SavedFlight {
        generation: cache.generation,
        result: Mutex::new(None),
        ready: Condvar::new(),
    });
    cache.inflight.insert(key.clone(), flight.clone());
    drop(cache);

    let mut leader = SavedFlightLeader {
        key,
        flight,
        result: None,
    };
    let result = collect().map_err(|e| SavedRowsError(Arc::new(e)));
    leader.result = Some(result.clone());
    result.map_err(Into::into)
}

fn collect_saved_rows(root: &str, market: Market) -> Result<SavedSnapshot> {
    // Cache physical inventory only. CSV ranges are read after visibility and
    // pagination, so a first page never opens every saved file in the market.
    // Traversal holds neither TARGETS_LOCK nor cache lock.
    let mut rows = vec![];
    for (symbol, coordinates) in disk_inventory(root, market)? {
        let mut files = vec![];
        for c in coordinates {
            let path = Path::new(root).join(&c);
            let segments: Vec<_> = c.split('/').collect();
            let timeframe = if segments.get(2) == Some(&"by-id") { 3 } else { 2 };
            match std::fs::metadata(&path) {
                Ok(meta) if meta.len() > 0 => files.push(json!({"coordinate":c,"timeframe":segments.get(timeframe),"bytes":meta.len()})),
                Ok(_) => {},
                Err(e) if e.kind()==std::io::ErrorKind::NotFound => {},
                Err(e) => return Err(e.into()),
            }
        }
        if !files.is_empty() { rows.push((symbol, files)); }
    }
    Ok((Arc::new(rows), Utc::now().to_rfc3339()))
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

/// Stored observations remain visible independently of automatic selection/history.
pub(crate) struct ObservationFilter<'a>(std::marker::PhantomData<&'a str>);
impl<'a> ObservationFilter<'a> {
    pub(crate) fn new(_root: &'a str) -> Self { Self(std::marker::PhantomData) }
    pub(crate) fn visible(&mut self, _row: &Value) -> Result<bool> { Ok(true) }
}
#[cfg(test)]
pub(crate) fn observation_visible(root: &str, row: &Value) -> Result<bool> {
    ObservationFilter::new(root).visible(row)
}

pub(crate) fn recover_started(root: &str) -> Result<()> {
    let deleting = records(root)?.iter().any(|r| r.state == "deleting");
    if deleting {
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
    fn live2_f1_internal_error_logs_categories_without_raw_data() {
        let root_dir = crate::test_temp::TestTempDir::new("trash-log");
        let root = root_dir.to_path_buf();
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
            let shared = SavedRowsError(Arc::new(anyhow::Error::new(cause).context("private-context")));
            let (status, Json(body)) = error(shared.into(), "candle_data/list");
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
        let root_dir = crate::test_temp::TestTempDir::new("live2-saved");
        let root = root_dir.to_path_buf();
        let csv = root.join("candle-store/us/D/AAPL.csv");
        std::fs::create_dir_all(csv.parent().unwrap()).unwrap();
        std::fs::write(&csv, "1792713600,10,12,9,11,100\n").unwrap();
        let root_str = root.to_str().unwrap();
        let selected = BTreeSet::from(["AAPL".into()]);
        assert!(trash(root_str, Market::Us, &["AAPL".into()]).is_err());
        assert!(csv.is_file()); // unregistered owner fails closed
        let owner = crate::series_ledger_store::test_owner(&root);
        let ledger = serde_json::from_value(json!({
            "schema_version":1,"reconciled_at":"2026-10-23T00:00:00Z",
            "window_start":"20261023","window_end":"20261023","scan_complete":true,
            "stats":{"files_discovered":1,"series_scanned":1,"bytes_read":0,"entries_written":0,
                "limits":{"max_series":1,"max_bytes":1024,"max_entries":1,"max_wall_seconds":30}},
            "series":[{
            "asset":"equity_us","market":"us","venue":"regular","symbol":"AAPL","timeframe":"17m",
            "store_ref":"candle-store/us/17m/AAPL.csv","dates":[],
            "eligibility":{"listing_start_date":null,"listing_start_proof":"fixture",
                "listing_end_date":null,"listing_end_proof":"fixture","eligibility_start_date":"20261023",
                "eligibility_start_proof":"fixture","eligibility_end_date":null,"eligibility_end_proof":"fixture"}
        }]})).unwrap();
        crate::series_ledger_store::test_materialize_physical(&root, &ledger);
        assert_eq!(
            inventory_for_symbols(root_str, Market::Us, &selected).unwrap()["AAPL"],
            BTreeSet::from(["candle-store/us/D/AAPL.csv".into(), "candle-store/us/17m/AAPL.csv".into()])
        );
        let occupied = owner.metadata.reserve(owner.metadata.remaining()).unwrap();
        assert!(inventory_for_symbols(root_str, Market::Us, &selected).is_err());
        let (rows, _) = saved_rows(root_str, Market::Us).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, "AAPL");
        assert_eq!(saved_files(root_str, &rows[0].1).unwrap()[0]["range"]["to_ts"], 1792713600_i64);
        drop(occupied);
        let active = root.join(crate::series_ledger_store::paths::NAMESPACE).join("ACTIVE.json");
        std::fs::write(active, "{").unwrap();
        assert!(trash(root_str, Market::Us, &["AAPL".into()]).is_err());
        assert!(csv.is_file()); // corrupt New authority fails closed
        assert!(!path(root_str, Market::Us, "AAPL").unwrap().exists());
        invalidate_saved_rows(root_str, Market::Us);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn retirement_probes_only_selected_files_and_invalidates_saved_rows() {
        use std::{ffi::OsStr, fs, os::unix::ffi::OsStrExt};

        let root = crate::test_temp::unique_path("scoped-delete");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root_str = root.to_str().unwrap();
        let dir = root.join("candle-store/us/D");
        fs::create_dir_all(&dir).unwrap();
        let csv = "1788739200,1,2,1,2,3\n";
        for i in 0..256 {
            fs::write(dir.join(format!("OTHER{i}.csv")), csv).unwrap();
        }
        fs::write(dir.join("AAPL.csv"), csv).unwrap();
        assert_eq!(saved_rows(root_str, Market::Us).unwrap().0.len(), 257);

        // The full CSV walk encounters this filename and returns an encoding
        // error. Retirement must never look at it or the other symbols.
        let unrelated = dir.join(OsStr::from_bytes(b"unrelated-\xff.csv"));
        fs::write(&unrelated, csv).unwrap();
        assert!(disk_inventory(root_str, Market::Us).is_err());
        let deleted = trash(root_str, Market::Us, &[" aapl ".into()]).unwrap().remove(0);
        assert_eq!(deleted.coordinates, ["candle-store/us/D/AAPL.csv"]);
        assert!(!dir.join("AAPL.csv").exists());
        assert_eq!(fs::read_to_string(&unrelated).unwrap(), csv);
        fs::remove_file(&unrelated).unwrap();
        let (rows, _) = saved_rows(root_str, Market::Us).unwrap();
        assert_eq!(rows.len(), 256);
        for i in 0..256 {
            assert_eq!(fs::read_to_string(dir.join(format!("OTHER{i}.csv"))).unwrap(), csv);
        }
        invalidate_saved_rows(root_str, Market::Us);
        remove_root_with_retirement_bundle(&root);
    }

    #[test]
    fn retirement_bundle_is_removed_with_its_fixture_root() {
        use std::fs;
        let root_dir = crate::test_temp::TestTempDir::new("retire-sibling-cleanup");
        let path = root_dir.to_path_buf();
        let sibling = fs::canonicalize(&path)
            .unwrap()
            .with_file_name(format!("{}-kis-reimport", path.file_name().unwrap().to_str().unwrap()));
        {
            let _owner = crate::series_ledger_store::test_owner(&path);
            let root = path.to_str().unwrap();
            targets::test_admit(root, &[], &["AAPL"]);
            let csv = path.join("candle-store/us/D/AAPL.csv");
            fs::create_dir_all(csv.parent().unwrap()).unwrap();
            fs::write(&csv, "1788739200,1,2,1,2,3\n").unwrap();
            trash(root, Market::Us, &["AAPL".into()]).unwrap();
            assert!(sibling.is_dir(), "retirement must write the sibling bundle");
        }
        drop(root_dir);
        assert!(!sibling.exists(), "fixture drop must remove the sibling retirement bundle");
    }

    fn remove_root_with_retirement_bundle(root: &Path) {
        let sibling = root.with_file_name(format!(
            "{}-kis-reimport",
            root.file_name().unwrap().to_str().unwrap()
        ));
        for path in [&sibling, root] {
            if let Err(error) = std::fs::remove_dir_all(path) {
                assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
            }
        }
    }

    fn wait_for_saved_waiters(root: &str, count: usize) {
        let key = (root.to_string(), Market::Us.as_str());
        let deadline = Instant::now() + StdDuration::from_secs(10);
        while Instant::now() < deadline {
            if SAVED_CACHE.lock().unwrap().inflight.get(&key)
                .is_some_and(|flight| Arc::strong_count(flight) == 2 + count)
            {
                return;
            }
            std::thread::sleep(StdDuration::from_millis(1));
        }
        panic!("saved inventory waiters did not join the leader");
    }

    #[test]
    fn cold_saved_requests_share_a_scan_and_retry_errors() {
        use std::{
            fs,
            sync::{
                atomic::{AtomicUsize, Ordering},
                mpsc,
            },
            thread,
        };

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum ScanOutcome {
            Success,
            IoError,
            Panic,
        }

        for outcome in [ScanOutcome::Success, ScanOutcome::IoError, ScanOutcome::Panic] {
            let root = crate::test_temp::unique_path("saved-flight");
            let venue = root.join("candle-store/us");
            fs::create_dir_all(venue.parent().unwrap()).unwrap();
            if outcome == ScanOutcome::IoError {
                fs::write(&venue, "").unwrap(); // read_dir fails with a typed I/O error
            }
            let root_str = root.to_str().unwrap().to_owned();
            let scans = Arc::new(AtomicUsize::new(0));
            let (started, scanning) = mpsc::channel();
            let (release, resume) = mpsc::channel();
            let timeout = StdDuration::from_secs(10);
            let leader_root = root_str.clone();
            let leader_scans = scans.clone();
            let leader = thread::spawn(move || {
                DISK_INVENTORY_HOOK.with(|hook| hook.set(Some(Box::new(move || {
                    leader_scans.fetch_add(1, Ordering::Relaxed);
                    started.send(()).unwrap();
                    resume.recv_timeout(timeout).unwrap();
                    assert_ne!(outcome, ScanOutcome::Panic, "synthetic inventory panic");
                }))));
                saved_rows(&leader_root, Market::Us)
            });
            scanning.recv_timeout(timeout).unwrap();
            let (report, outcomes) = mpsc::channel();
            for _ in 0..3 {
                let root = root_str.clone();
                let scans = scans.clone();
                let report = report.clone();
                thread::spawn(move || {
                    DISK_INVENTORY_HOOK.with(|hook| hook.set(Some(Box::new(move || {
                        scans.fetch_add(1, Ordering::Relaxed);
                    }))));
                    report.send(saved_rows(&root, Market::Us)).unwrap();
                });
            }
            wait_for_saved_waiters(&root_str, 3);
            release.send(()).unwrap();
            let leader = leader.join();
            let waiters: Vec<_> = (0..3).map(|_| outcomes.recv_timeout(timeout).unwrap()).collect();
            assert_eq!(scans.load(Ordering::Relaxed), 1);
            match outcome {
                ScanOutcome::Success => {
                    let (rows, at) = leader.unwrap().unwrap();
                    for waiter in waiters {
                        let (other_rows, other_at) = waiter.unwrap();
                        assert!(Arc::ptr_eq(&rows, &other_rows));
                        assert_eq!(at, other_at);
                    }
                }
                ScanOutcome::IoError => {
                    let leader = leader.unwrap().unwrap_err();
                    let leader = leader.downcast_ref::<SavedRowsError>().unwrap();
                    assert!(leader.0.is::<std::io::Error>());
                    for waiter in waiters {
                        let error = waiter.unwrap_err();
                        assert!(Arc::ptr_eq(&leader.0, &error.downcast_ref::<SavedRowsError>().unwrap().0));
                    }
                    fs::remove_file(&venue).unwrap();
                    assert!(saved_rows(&root_str, Market::Us).is_ok());
                }
                ScanOutcome::Panic => {
                    assert!(leader.is_err());
                    for waiter in waiters {
                        assert_eq!(waiter.unwrap_err().to_string(), "saved inventory scan interrupted");
                    }
                    assert!(saved_rows(&root_str, Market::Us).is_ok());
                }
            }
            invalidate_saved_rows(&root_str, Market::Us);
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn retired_inventory_cannot_replace_a_new_cache_generation() {
        use std::{fs, sync::mpsc, thread};

        let root = crate::test_temp::unique_path("saved-generation");
        let _owner = crate::series_ledger_store::test_owner(&root);
        let csv = root.join("candle-store/us/D/AAPL.csv");
        fs::create_dir_all(csv.parent().unwrap()).unwrap();
        fs::write(&csv, "1788739200,1,2,1,2,3\n").unwrap();
        let root_str = root.to_str().unwrap().to_owned();
        let old_root = root_str.clone();
        let (scanned, snapshot_ready) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let timeout = StdDuration::from_secs(10);
        let old = thread::spawn(move || saved_rows_with(&old_root, Market::Us, || {
            let snapshot = collect_saved_rows(&old_root, Market::Us)?;
            scanned.send(()).unwrap();
            resume.recv_timeout(timeout).unwrap();
            Ok(snapshot)
        }));
        snapshot_ready.recv_timeout(timeout).unwrap();
        trash(&root_str, Market::Us, &["AAPL".into()]).unwrap();
        let (current, observed_at) = saved_rows(&root_str, Market::Us).unwrap();
        assert!(current.is_empty());
        release.send(()).unwrap();
        assert_eq!(old.join().unwrap().unwrap().0[0].0, "AAPL");
        let (cached, cached_at) = saved_rows(&root_str, Market::Us).unwrap();
        assert!(Arc::ptr_eq(&current, &cached));
        assert_eq!(observed_at, cached_at);
        invalidate_saved_rows(&root_str, Market::Us);
        remove_root_with_retirement_bundle(&root);
    }

    #[test]
    fn saved_page_reads_ranges_only_after_visibility_and_pagination() {
        for (market, venue, codes) in [
            (Market::Kr, "krx", ["000001", "000002", "000003", "000004"]),
            (Market::Us, "us", ["AAA", "BBB", "CCC", "DDD"]),
        ] {
            let root_dir = crate::test_temp::TestTempDir::new("saved-page");
            let root = root_dir.to_path_buf();
            let root = root.to_str().unwrap();
            targets::test_admit(root, &codes, &codes);
            let dir = Path::new(root).join(format!("candle-store/{venue}/D"));
            std::fs::create_dir_all(&dir).unwrap();
            let csv = "1792627200,10,12,9,11,100\n1792713600,11,13,10,12,200\n";
            // Hidden and off-page files cannot be decoded: listing the selected
            // page must not open either. Empty files still do not count.
            for code in [codes[2]] {
                std::fs::write(dir.join(format!("{code}.csv")), [0xff]).unwrap();
            }
            std::fs::write(dir.join(format!("{}.csv", codes[0])), csv).unwrap();
            std::fs::write(dir.join(format!("{}.csv", codes[1])), csv).unwrap();
            std::fs::write(dir.join(format!("{}.csv", codes[3])), "").unwrap();
            save(root, &Record {
                id: "hidden".into(), market: market.as_str().into(), symbol: codes[0].into(),
                coordinates: vec![], deleted_at: Utc::now(), expires_at: Utc::now() + Duration::days(7),
                state: "trashed".into(), reason: None, retired_at: None, restored_at: None,
            }).unwrap();
            let page = Page { offset: 0, limit: Some(1), symbol: None };
            let response = saved_page(root, market, &page).unwrap();
            assert_eq!(response["total"], 3);
            assert_eq!(response["items"].as_array().unwrap().len(), 1);
            assert_eq!(response["items"][0], json!({
                "symbol": codes[0], "market": market.as_str(),
                "coordinates": [{"coordinate":format!("candle-store/{venue}/D/{}.csv", codes[0]),
                    "timeframe":"D", "bytes":csv.len(),
                    "range":{"from_ts":1792627200_i64,"to_ts":1792713600_i64}}],
                "collection_target":true,"delete_allowed":true,"delete_reason":null
            }));
            let (rows, observed_at) = saved_rows(root, market).unwrap();
            assert_eq!(response["data_observed_at"], observed_at);
            let (cached, _) = saved_rows(root, market).unwrap();
            assert!(Arc::ptr_eq(&rows, &cached));
            // A selected unreadable CSV remains an error, never an empty range.
            assert!(saved_page(root, market, &Page { offset: 2, limit: Some(1), symbol: None }).is_err());
            targets::set_mode(root, market, targets::Mode::List, |_| Ok(())).unwrap();
            let next = saved_page(root, market, &page).unwrap();
            assert_eq!(next["items"][0]["delete_allowed"], true);
            assert_eq!(std::fs::read(dir.join(format!("{}.csv", codes[1]))).unwrap(), csv.as_bytes());
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn w2i_all_mode_deletes_immediately_while_paused_and_history_never_hides_new_rows() {
        for (market, venue, code) in [(Market::Kr,"krx","005930"),(Market::Us,"us","AAPL")] {
            let root_dir = crate::test_temp::TestTempDir::new("w2i-delete");
            let root = root_dir.to_path_buf();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let root = root.to_str().unwrap();
            targets::test_admit(root, &["005930"], &["AAPL"]);
            let c = Path::new(root).join(format!("candle-store/{venue}/D/{code}.csv"));
            std::fs::create_dir_all(c.parent().unwrap()).unwrap();
            let csv = "1788739200,1,2,1,2,3\n";
            std::fs::write(&c,csv).unwrap();
            crate::candle_store::collection_gate::control(root,"drain").unwrap();
            let deleted = trash(root,market,&[code.into()]).unwrap().remove(0);
            assert_eq!(deleted.state,"deleted");
            assert_eq!(deleted.expires_at,deleted.deleted_at);
            assert!(!c.exists(), "requested file is physically retired before return");
            assert!(load(root,market,code).unwrap().is_some(), "deletion history retained");
            // Explicit recollection can write a new normal file despite old history.
            std::fs::write(&c,csv).unwrap();
            assert!(require_visible(root,market.equity_asset(),code).is_ok());
            let rows = if market==Market::Kr {crate::candle_store::read_candles(root,venue,"D",code)}
                else {crate::us_candle_store::read_candles(root,"D",code)};
            assert_eq!(rows.len(),1);
            assert!(observation_visible(root,&json!({"asset":market.equity_asset(),"symbol":code})).unwrap());
            let again = trash(root,market,&[code.into()]).unwrap().remove(0);
            assert_ne!(again.id,deleted.id, "new data requires a fresh retirement receipt");
            assert!(!c.exists());
            assert!(crate::candle_store::collection_gate::paused(root));
            std::fs::remove_dir_all(root).unwrap();
        }
    }
    #[test]
    fn uncover_legacy_ttl_restore_preserves_received_candle_values() {
        for (market, venue, code) in [(Market::Kr, "krx", "005930"), (Market::Us, "us", "AAPL")] {
            let root_dir = crate::test_temp::TestTempDir::new("uncover-legacy-restore");
            let root = root_dir.to_path_buf();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let root = root.to_str().unwrap();
            targets::test_admit(root, &["005930"], &["AAPL"]);
            let coordinate = format!("candle-store/{venue}/D/{code}.csv");
            let canonical = Path::new(root).join(&coordinate);
            std::fs::create_dir_all(canonical.parent().unwrap()).unwrap();
            let csv = b"1788739200,100,125,90,123,12\n";
            std::fs::write(&canonical, csv).unwrap();
            let now = Utc::now();
            save(root, &Record {
                id: "legacy-in-retention".into(), market: market.as_str().into(), symbol: code.into(),
                coordinates: vec![coordinate], deleted_at: now, expires_at: now + Duration::days(7),
                state: "trashed".into(), reason: None, retired_at: None, restored_at: None,
            }).unwrap();
            let (before, _) = saved_rows(root, market).unwrap();
            assert_eq!(restore_batch(root, market, &[code.into()]).unwrap(), vec![code.to_string()]);
            let (after, _) = saved_rows(root, market).unwrap();
            assert!(!Arc::ptr_eq(&before, &after));
            let record = load(root, market, code).unwrap().unwrap();
            assert_eq!(record.state, "restored");
            assert!(record.restored_at.is_some());
            assert_eq!(std::fs::read(&canonical).unwrap(), csv);
            let rows = crate::candle_csv::read(&canonical).unwrap();
            assert_eq!(rows.len(), 1);
            let c = rows[0].candle;
            assert_eq!((c.ts, c.open, c.high, c.low, c.close, c.volume), (1788739200, 100., 125., 90., 123., 12.));
            assert!(!is_trashed(root, market, code).unwrap());
            invalidate_saved_rows(root, market);
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn retired_symbol_not_revived_by_old_campaign_snapshot_after_second_delete() {
        let root_dir = crate::test_temp::TestTempDir::new("retired");
        let root = root_dir.to_path_buf();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let root = root.to_str().unwrap();
        targets::test_admit(root, &[], &["AAPL"]);
        let c = Path::new(root).join("candle-store/us/D/AAPL.csv");
        std::fs::create_dir_all(c.parent().unwrap()).unwrap();
        let csv = "1788739200,1,2,1,2,3\n";
        let old_campaign_start = (Utc::now() - Duration::days(1)).to_rfc3339();
        std::fs::write(&c, csv).unwrap();
        let first = trash(root, Market::Us, &["AAPL".into()]).unwrap().remove(0);
        assert_eq!(first.state, "deleted");
        // Explicit recollection, then a second delete cycle.
        std::fs::write(&c, csv).unwrap();
        let second = trash(root, Market::Us, &["AAPL".into()]).unwrap().remove(0);
        assert_ne!(second.id, first.id);
        assert!(retired_symbols(root, &old_campaign_start).unwrap().contains("AAPL"));
        // After the symbol is re-added (restored record) an old campaign snapshot
        // that started before the retirement must still not revive it, while a
        // campaign that started after the retirement is unaffected.
        let mut restored = load(root, Market::Us, "AAPL").unwrap().unwrap();
        restored.state = "restored".into();
        restored.restored_at = Some(Utc::now());
        save(root, &restored).unwrap();
        assert!(retired_symbols(root, &old_campaign_start).unwrap().contains("AAPL"));
        let after = (Utc::now() + Duration::hours(1)).to_rfc3339();
        assert!(!retired_symbols(root, &after).unwrap().contains("AAPL"));
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn b26_retirement_only_clears_the_deleted_symbols_override() {
        let dir = crate::test_temp::TestTempDir::new("b26-trash");
        let root = dir.as_str();
        let _owner = crate::series_ledger_store::test_owner(root);
        let market = Market::Us;
        targets::test_admit(root, &[], &["AAPL", "MSFT"]);
        let path = targets::path(root, market);
        let mut policy: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        policy["symbol_minute_overrides"] = json!({"AAPL":false,"MSFT":false});
        std::fs::write(&path, serde_json::to_vec(&policy).unwrap()).unwrap();
        assert!(trash(root, market, &["AAPL".into()]).is_err());
        assert_eq!(targets::load(root, market).unwrap().symbol_minute_overrides.len(), 2);
        let csv = dir.join("candle-store/us/D/AAPL.csv");
        std::fs::create_dir_all(csv.parent().unwrap()).unwrap();
        std::fs::write(csv, "1788739200,1,2,1,2,3\n").unwrap();
        assert_eq!(trash(root, market, &["AAPL".into()]).unwrap()[0].state, "deleted");
        let overrides = targets::load(root, market).unwrap().symbol_minute_overrides;
        assert_eq!(overrides, std::collections::BTreeMap::from([("MSFT".into(), false)]));
    }

    #[test]
    fn b33b_s2d_trash_by_id_identity_isolation_and_projection() {
        use crate::us_ticker_identity::identity_map::{IdentityMap, IdentityRecord};

        let dir = crate::test_temp::TestTempDir::new("b33b-s2d-trash");
        let root_path = dir.to_path_buf();
        let root = dir.as_str();
        let _owner = crate::series_ledger_store::test_owner(&root_path);
        targets::test_admit(root, &[], &["GPRO"]);
        let market = Market::Us;

        // 87B is the longest grammatical key (fund, 48B encoded symbol).
        let encoded = "_h_".repeat(16);
        let key_long = format!("cik-0001500435__s-S000061717__u-{encoded}__g-001");
        let key_restore = format!("cik-0001500435__s-S000061717__u-{encoded}__g-002");
        assert_eq!(key_long.len(), 87);
        assert!(key_long.parse::<crate::us_ticker_identity::UsSecurityKey>().is_ok());
        assert!(validate_coordinate(&format!("candle-store/us/by-id/D/{key_long}.csv")).is_ok());
        for len in [96, 97] {
            let over = format!("{key_long}{}", "0".repeat(len - key_long.len()));
            assert!(over.parse::<crate::us_ticker_identity::UsSecurityKey>().is_err());
            assert!(validate_coordinate(&format!("candle-store/us/by-id/D/{over}.csv")).is_err());
        }

        let key_old = "cik-0001500435__sym-GPRO__g-001";
        let key_new = "cik-0001500435__sym-GPRO__g-002";
        for key in [key_long.as_str(), key_old, key_new] {
            let csv = root_path.join(format!("candle-store/us/by-id/D/{key}.csv"));
            std::fs::create_dir_all(csv.parent().unwrap()).unwrap();
            std::fs::write(&csv, "1788739200,1,2,1,2,3\n").unwrap();
        }

        // Two lives of one ticker carry independent minute overrides.
        let targets_path = targets::path(root, market);
        let mut policy: Value = serde_json::from_slice(&std::fs::read(&targets_path).unwrap()).unwrap();
        let mut overrides = serde_json::Map::new();
        overrides.insert(key_old.into(), json!(false));
        overrides.insert(key_new.into(), json!(false));
        policy["symbol_minute_overrides"] = Value::Object(overrides);
        std::fs::write(&targets_path, serde_json::to_vec(&policy).unwrap()).unwrap();

        // 87B key: trash/retire through the same durable path as a ticker.
        let deleted = trash(root, market, &[key_long.clone()]).unwrap().remove(0);
        assert_eq!(deleted.state, "deleted");
        assert!(is_trashed(root, market, &key_long).unwrap());
        assert!(!root_path
            .join(format!("candle-store/us/by-id/D/{key_long}.csv"))
            .exists());

        // 87B key: restore a pending-trash record.
        save(
            root,
            &Record {
                id: "b33b-restore".into(),
                market: "us".into(),
                symbol: key_restore.clone(),
                coordinates: vec![],
                deleted_at: Utc::now(),
                expires_at: Utc::now() + Duration::days(7),
                state: "trashed".into(),
                reason: None,
                retired_at: None,
                restored_at: None,
            },
        )
        .unwrap();
        assert_eq!(
            restore_batch(root, market, &[key_restore.clone()]).unwrap(),
            vec![key_restore]
        );

        // Retiring S_old must not hide or clear S_new's own by-id CSV/override.
        assert_eq!(trash(root, market, &[key_old.into()]).unwrap()[0].state, "deleted");
        assert!(is_trashed(root, market, key_old).unwrap());
        assert!(!is_trashed(root, market, key_new).unwrap());
        assert!(root_path
            .join(format!("candle-store/us/by-id/D/{key_new}.csv"))
            .is_file());
        let doc = targets::load(root, market).unwrap();
        assert_eq!(doc.symbol_minute_overrides.get(key_old), None);
        assert_eq!(doc.symbol_minute_overrides.get(key_new), Some(&false));
        assert!(!targets::is_minute_enabled_in_doc(&doc, market, key_new));

        // Saved-row projection carries the resolved identity without disturbing
        // the legacy `symbol` field.
        let record = IdentityRecord::new("GPRO", "NAS", Some("0001500435"), None, None, 2).unwrap();
        assert_eq!(record.security_key().as_str(), key_new);
        let identity_dir = crate::us_ticker_identity::coords::identity_dir(root);
        std::fs::create_dir_all(&identity_dir).unwrap();
        std::fs::write(
            identity_dir.join("identity-map.json"),
            serde_json::to_vec(&IdentityMap::test_map(vec![record])).unwrap(),
        )
        .unwrap();
        invalidate_saved_rows(root, market);
        let page = saved_page(root, market, &Page { offset: 0, limit: Some(50), symbol: None }).unwrap();
        let item = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["symbol"] == json!(key_new))
            .unwrap();
        assert_eq!(item["security_key"], json!(key_new));
        assert_eq!(item["display_symbol"], json!("GPRO"));
        assert_eq!(item["cik"], json!("0001500435"));
        assert_eq!(item["coordinates"][0]["timeframe"], json!("D"));
    }

    #[test]
    fn c4_f1_batch_reports_applied_failed_and_pending() {
        let root_dir = crate::test_temp::TestTempDir::new("c4-batch");
        let root = root_dir.to_path_buf();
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
        let broken = Path::new(root).join("candle-ingestion/period-reset/coordinates").join(format!("{}.json",crate::candle_csv::sha(b"candle-store/us/D/MSFT.csv")));
        std::fs::create_dir_all(broken.parent().unwrap()).unwrap();
        std::fs::write(broken,"{").unwrap();
        let codes = vec!["AAPL".into(), "MSFT".into(), "NVDA".into()];
        let (status, Json(body)) = error(trash(root, Market::Us, &codes).unwrap_err(), "candle_trash/delete");
        assert_eq!(status, StatusCode::MULTI_STATUS);
        assert_eq!(body["items"][0]["symbol"], "AAPL");
        assert_eq!(body["failed"]["reason"], "storage_unavailable");
        assert_eq!(body["failed"]["outcome"], "unknown");
        assert_eq!(body["pending"], json!(["NVDA"]));
        let mut old = load(root,Market::Us,"AAPL").unwrap().unwrap();
        old.state="trashed".into(); old.expires_at=Utc::now()+Duration::days(7);
        save(root,&old).unwrap();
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
        let root_dir = crate::test_temp::TestTempDir::new("trash-gate");
        let root = root_dir.to_path_buf();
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
        assert!(gate::retirement_maintenance(root, Market::Us, "MSFT").is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn saved_symbol_page_is_o1_accurate_and_matches_list_schema() {
        use std::{ffi::OsStr, fs, os::unix::ffi::OsStrExt};
        let csv = "1792627200,10,12,9,11,100\n1792713600,11,13,10,12,200\n";

        {
            let root_dir = crate::test_temp::TestTempDir::new("saved-symbol-kr");
            let root = root_dir.as_str();
            targets::test_admit(root, &["005930", "000660"], &[]);
            targets::exclude_symbols(root, Market::Kr, &["000660".into()], |_| Ok(())).unwrap();
            let dir = Path::new(root).join("candle-store/krx/D");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("005930.csv"), csv).unwrap();
            fs::write(dir.join("000660.csv"), csv).unwrap();
            let unrelated = dir.join(OsStr::from_bytes(b"unrelated-\xff.csv"));
            fs::write(&unrelated, csv).unwrap();
            assert!(disk_inventory(root, Market::Kr).is_err());
            let response = saved_page(
                root,
                Market::Kr,
                &Page { offset: 0, limit: None, symbol: Some(" 005930 ".into()) },
            )
            .unwrap();
            assert_eq!(response["total"], 1);
            let item = &response["items"][0];
            assert_eq!(item["symbol"], "005930");
            assert_eq!(item["market"], "kr");
            assert_eq!(item["collection_target"], true);
            assert_eq!(item["coordinates"][0]["coordinate"], "candle-store/krx/D/005930.csv");
            assert_eq!(item["coordinates"][0]["timeframe"], "D");
            assert_eq!(
                item["coordinates"][0]["range"],
                json!({"from_ts": 1792627200_i64, "to_ts": 1792713600_i64})
            );
            let excluded = saved_page(
                root,
                Market::Kr,
                &Page { offset: 0, limit: None, symbol: Some("000660".into()) },
            )
            .unwrap();
            assert_eq!(excluded["items"][0]["collection_target"], false);
            let missing = saved_page(
                root,
                Market::Kr,
                &Page { offset: 0, limit: None, symbol: Some("111111".into()) },
            )
            .unwrap();
            assert_eq!(missing["total"], 0);
            assert_eq!(missing["items"], json!([]));
            assert!(missing["data_observed_at"].as_str().is_some_and(|v| !v.is_empty()));

            fs::remove_file(&unrelated).unwrap();
            invalidate_saved_rows(root, Market::Kr);
            let list = saved_page(
                root,
                Market::Kr,
                &Page { offset: 0, limit: Some(50), symbol: None },
            )
            .unwrap();
            let listed = list["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["symbol"] == json!("005930"))
                .unwrap();
            assert_eq!(&response["items"][0], listed);
            invalidate_saved_rows(root, Market::Kr);
        }

        {
            let root_dir = crate::test_temp::TestTempDir::new("saved-symbol-us");
            let root = root_dir.as_str();
            targets::test_admit(root, &[], &["AAPL", "MSFT"]);
            targets::exclude_symbols(root, Market::Us, &["MSFT".into()], |_| Ok(())).unwrap();
            let dir = Path::new(root).join("candle-store/us/D");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("AAPL.csv"), csv).unwrap();
            fs::write(dir.join("MSFT.csv"), csv).unwrap();
            let unrelated = dir.join(OsStr::from_bytes(b"unrelated-\xff.csv"));
            fs::write(&unrelated, csv).unwrap();
            assert!(disk_inventory(root, Market::Us).is_err());
            let response = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: None, symbol: Some(" aapl ".into()) },
            )
            .unwrap();
            assert_eq!(response["total"], 1);
            assert_eq!(response["items"][0]["symbol"], "AAPL");
            assert_eq!(response["items"][0]["collection_target"], true);
            let excluded = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: None, symbol: Some("MSFT".into()) },
            )
            .unwrap();
            assert_eq!(excluded["items"][0]["collection_target"], false);
            fs::remove_file(&unrelated).unwrap();
            invalidate_saved_rows(root, Market::Us);
            let list = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: Some(50), symbol: None },
            )
            .unwrap();
            let listed = list["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["symbol"] == json!("AAPL"))
                .unwrap();
            assert_eq!(&response["items"][0], listed);
            invalidate_saved_rows(root, Market::Us);
        }

        {
            let root_dir = crate::test_temp::TestTempDir::new("saved-symbol-byid");
            let root = root_dir.as_str();
            targets::test_admit(root, &[], &["GPRO"]);
            let key = "cik-0001500435__sym-GPRO__g-001".to_string();
            let dir = Path::new(root).join("candle-store/us/by-id/D");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(format!("{key}.csv")), csv).unwrap();
            let unrelated = dir.join(OsStr::from_bytes(b"unrelated-\xff.csv"));
            fs::write(&unrelated, csv).unwrap();
            assert!(disk_inventory(root, Market::Us).is_err());
            let response = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: None, symbol: Some(key.clone()) },
            )
            .unwrap();
            assert_eq!(response["total"], 1);
            let item = &response["items"][0];
            assert_eq!(item["symbol"], key);
            assert_eq!(item["market"], "us");
            assert_eq!(
                item["coordinates"][0]["coordinate"],
                format!("candle-store/us/by-id/D/{key}.csv")
            );
            assert_eq!(item["coordinates"][0]["timeframe"], "D");
            assert_eq!(item["collection_target"], true);
            assert_eq!(item["delete_allowed"], true);
            assert_eq!(item["delete_reason"], json!(null));
            fs::remove_file(&unrelated).unwrap();
            invalidate_saved_rows(root, Market::Us);
            let list = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: Some(50), symbol: None },
            )
            .unwrap();
            let listed = list["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["symbol"] == json!(key))
                .unwrap();
            assert_eq!(item, listed);
            targets::exclude_symbols(root, Market::Us, &["GPRO".into()], |_| Ok(())).unwrap();
            let excluded = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: None, symbol: Some(key.clone()) },
            )
            .unwrap();
            assert_eq!(excluded["items"][0]["collection_target"], false);
            invalidate_saved_rows(root, Market::Us);
        }
    }

    #[test]
    fn fable_live01_us_by_id_symbol_lookup_and_collection_target() {
        use crate::us_ticker_identity::identity_map::{IdentityMap, IdentityRecord};
        use std::{ffi::OsStr, fs, os::unix::ffi::OsStrExt};
        let csv = "1792627200,10,12,9,11,100\n1792713600,11,13,10,12,200\n";
        let expected_key = "cik-0000320193__sym-AAPL__g-001";
        let record =
            IdentityRecord::new("AAPL", "NAS", Some("0000320193"), None, None, 1).unwrap();
        assert_eq!(record.security_key().as_str(), expected_key);
        let range = json!({"from_ts": 1792627200_i64, "to_ts": 1792713600_i64});

        // (a) Identity-map O(1) lookup by ticker with multiple timeframes.
        {
            let root_dir = crate::test_temp::TestTempDir::new("fable-live01-us-byid-map");
            let root = root_dir.as_str();
            targets::test_admit(root, &[], &["AAPL"]);
            for timeframe in ["D", "1m"] {
                let dir = Path::new(root).join(format!("candle-store/us/by-id/{timeframe}"));
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join(format!("{expected_key}.csv")), csv).unwrap();
            }
            let unrelated = Path::new(root)
                .join("candle-store/us/by-id/D")
                .join(OsStr::from_bytes(b"unrelated-\xff.csv"));
            fs::write(&unrelated, csv).unwrap();
            assert!(disk_inventory(root, Market::Us).is_err());
            let identity_dir = crate::us_ticker_identity::coords::identity_dir(root);
            fs::create_dir_all(&identity_dir).unwrap();
            fs::write(
                identity_dir.join("identity-map.json"),
                serde_json::to_vec(&IdentityMap::test_map(vec![record.clone()])).unwrap(),
            )
            .unwrap();

            let response = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: None, symbol: Some(" aapl ".into()) },
            )
            .unwrap();
            assert_eq!(response["total"], 1);
            let item = &response["items"][0];
            assert_eq!(item["symbol"], expected_key);
            assert_eq!(item["security_key"], expected_key);
            assert_eq!(item["display_symbol"], "AAPL");
            assert_eq!(item["cik"], "0000320193");
            let coordinates = item["coordinates"].as_array().unwrap();
            assert_eq!(coordinates.len(), 2);
            for timeframe in ["D", "1m"] {
                let entry = coordinates
                    .iter()
                    .find(|entry| entry["timeframe"] == json!(timeframe))
                    .unwrap();
                assert_eq!(
                    entry["coordinate"],
                    format!("candle-store/us/by-id/{timeframe}/{expected_key}.csv")
                );
                assert_eq!(entry["bytes"], csv.len());
                assert_eq!(entry["range"], range);
            }
            assert_eq!(item["collection_target"], true);

            fs::remove_file(&unrelated).unwrap();
            invalidate_saved_rows(root, Market::Us);
            let list = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: Some(50), symbol: None },
            )
            .unwrap();
            let listed = list["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["symbol"] == json!(expected_key))
                .unwrap();
            assert_eq!(item, listed);

            targets::exclude_symbols(root, Market::Us, &["AAPL".into()], |_| Ok(())).unwrap();
            let excluded = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: None, symbol: Some("AAPL".into()) },
            )
            .unwrap();
            assert_eq!(excluded["total"], 1);
            assert_eq!(excluded["items"][0]["collection_target"], false);
            invalidate_saved_rows(root, Market::Us);
        }

        // (a-2) No identity-map file: filename fallback still finds the key.
        {
            let root_dir = crate::test_temp::TestTempDir::new("fable-live01-us-byid-nomap");
            let root = root_dir.as_str();
            targets::test_admit(root, &[], &["AAPL"]);
            let dir = Path::new(root).join("candle-store/us/by-id/D");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(format!("{expected_key}.csv")), csv).unwrap();

            let response = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: None, symbol: Some("AAPL".into()) },
            )
            .unwrap();
            assert_eq!(response["total"], 1);
            let item = &response["items"][0];
            assert_eq!(item["symbol"], expected_key);
            assert_eq!(
                item["coordinates"][0]["coordinate"],
                format!("candle-store/us/by-id/D/{expected_key}.csv")
            );
            assert_eq!(item["coordinates"][0]["range"], range);
            assert_eq!(item["collection_target"], true);
            invalidate_saved_rows(root, Market::Us);
        }

        // (b) Direct UsSecurityKey lookup resolves the ticker for collection.
        {
            let root_dir = crate::test_temp::TestTempDir::new("fable-live01-us-byid-key");
            let root = root_dir.as_str();
            targets::test_admit(root, &[], &["AAPL"]);
            let dir = Path::new(root).join("candle-store/us/by-id/D");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(format!("{expected_key}.csv")), csv).unwrap();
            let identity_dir = crate::us_ticker_identity::coords::identity_dir(root);
            fs::create_dir_all(&identity_dir).unwrap();
            fs::write(
                identity_dir.join("identity-map.json"),
                serde_json::to_vec(&IdentityMap::test_map(vec![record])).unwrap(),
            )
            .unwrap();

            let response = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: None, symbol: Some(expected_key.into()) },
            )
            .unwrap();
            assert_eq!(response["total"], 1);
            assert_eq!(
                response["items"][0]["coordinates"][0]["coordinate"],
                format!("candle-store/us/by-id/D/{expected_key}.csv")
            );
            assert_eq!(response["items"][0]["coordinates"][0]["range"], range);
            assert_eq!(response["items"][0]["collection_target"], true);

            targets::exclude_symbols(root, Market::Us, &["AAPL".into()], |_| Ok(())).unwrap();
            let excluded = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: None, symbol: Some(expected_key.into()) },
            )
            .unwrap();
            assert_eq!(excluded["total"], 1);
            assert_eq!(excluded["items"][0]["collection_target"], false);
            invalidate_saved_rows(root, Market::Us);
        }

        // (c) Unknown ticker stays empty even with an undecodable CSV sibling.
        {
            let root_dir = crate::test_temp::TestTempDir::new("fable-live01-us-byid-missing");
            let root = root_dir.as_str();
            targets::test_admit(root, &[], &["AAPL"]);
            let dir = Path::new(root).join("candle-store/us/by-id/D");
            fs::create_dir_all(&dir).unwrap();
            let unrelated = dir.join(OsStr::from_bytes(b"unrelated-\xff.csv"));
            fs::write(&unrelated, csv).unwrap();
            assert!(disk_inventory(root, Market::Us).is_err());
            let response = saved_page(
                root,
                Market::Us,
                &Page { offset: 0, limit: None, symbol: Some("ZZZZZZ".into()) },
            )
            .unwrap();
            assert_eq!(response["total"], 0);
            assert_eq!(response["items"], json!([]));
            invalidate_saved_rows(root, Market::Us);
        }
    }

    #[test]
    fn saved_symbol_page_rejects_invalid_symbols_with_400() {
        let root_dir = crate::test_temp::TestTempDir::new("saved-symbol-invalid");
        let root = root_dir.as_str();
        let long = "A".repeat(17);
        for market in [Market::Kr, Market::Us] {
            for raw in ["", "   ", "../bad", long.as_str()] {
                let err = saved_page(
                    root,
                    market,
                    &Page { offset: 0, limit: None, symbol: Some(raw.to_string()) },
                )
                .unwrap_err();
                let (status, Json(body)) = error(err, "candle_data/list");
                assert_eq!(status, StatusCode::BAD_REQUEST, "{market:?} {raw:?}");
                assert_eq!(body["reason"], "invalid_symbol", "{market:?} {raw:?}");
            }
        }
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
