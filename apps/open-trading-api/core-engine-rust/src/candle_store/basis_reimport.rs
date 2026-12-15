//! BT #154 D548: bounded automatic U10 re-download queue for daily D basis
//! changes, plus campaign-independent active-marker reconciliation.
use super::*;
use crate::basis_change;
use crate::candle_store::kis_reimport::{self, Coordinate, RunSpec};
use crate::state::EngineState;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

pub(crate) const QUEUE_CAP: usize = 512;
pub(crate) const DAILY_CALL_CAP: u32 = 4_096; // per provider (LS and KIS independently)
pub(crate) const MAX_ATTEMPTS: u8 = 3;
const RETRY_DELAYS_SECS: [i64; 2] = [300, 1800];
const START_FLOOR: &str = "19850101";
const WORKER_TICK_SECS: u64 = 30;

static QUEUE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(Default::default);

#[cfg(test)]
static TEST_FAIL_NEXT_ENQUEUE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
#[cfg(test)]
pub(crate) fn fail_next_enqueue() {
    TEST_FAIL_NEXT_ENQUEUE.store(true, std::sync::atomic::Ordering::SeqCst);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum QueueState {
    Queued,
    Running,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct QueueItem {
    pub coordinate: String,
    pub market: String,
    pub venue: String,
    pub symbol: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_key: Option<String>,
    pub period: String,
    pub start: String,
    pub target: String,
    pub detected_at: String,
    pub state: QueueState,
    pub attempts: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_attempt_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub updated_at: String,
    #[serde(default)]
    pub(crate) reserved_calls: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct QueueFile {
    pub schema_version: u32,
    pub budget_day: String,
    pub ls_calls_used: u32,
    pub kis_calls_used: u32,
    pub items: BTreeMap<String, QueueItem>,
}
impl Default for QueueFile {
    fn default() -> Self {
        Self {
            schema_version: 1,
            budget_day: String::new(),
            ls_calls_used: 0,
            kis_calls_used: 0,
            items: BTreeMap::new(),
        }
    }
}

fn queue_path(root: &str) -> PathBuf {
    Path::new(root)
        .join("candle-ingestion")
        .join("basis-reimport")
        .join("queue.json")
}

fn load_queue(root: &str) -> Result<QueueFile> {
    match fs::read(queue_path(root)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(QueueFile::default()),
        Err(e) => Err(e.into()),
    }
}

fn save_queue(root: &str, queue: &QueueFile) -> Result<()> {
    crate::backfill_util::write_atomic(
        &queue_path(root),
        &serde_json::to_string_pretty(queue)?,
    )
}

fn queue_key(market: &str, venue: &str, symbol: &str, period: &str) -> String {
    format!("{market}:{venue}:{symbol}:{period}")
}

fn safe_error(message: &str) -> String {
    message.chars().take(160).collect()
}

fn coordinate_path(
    root: &str,
    market: &str,
    venue: &str,
    symbol: &str,
    security_key: Option<&str>,
    fallback: &str,
) -> Result<String> {
    if market == "us" {
        use crate::us_ticker_identity::coords;
        match coords::detect_layout(root) {
            Ok(coords::UsStoreLayout::ByIdV1 { .. }) => {
                if let Some(key) = security_key {
                    let key: crate::us_ticker_identity::UsSecurityKey = key.parse()?;
                    let path = coords::by_id_csv_path(root, "D", &key)?;
                    if let Ok(rel) = path.strip_prefix(root) {
                        return Ok(rel.to_string_lossy().replace('\\', "/"));
                    }
                    return Ok(path.to_string_lossy().into_owned());
                }
                let today = Utc::now().with_timezone(&chrono_tz::America::New_York).date_naive();
                if let Some(path) =
                    crate::us_candle_store::collection_csv_path(root, "D", symbol, None, today, today)
                {
                    if let Ok(rel) = path.strip_prefix(root) {
                        return Ok(rel.to_string_lossy().replace('\\', "/"));
                    }
                }
                Ok(format!("candle-store/us/D/{symbol}.csv"))
            }
            _ => Ok(format!("candle-store/us/D/{symbol}.csv")),
        }
    } else if venue == "index/krx" {
        Ok(format!("candle-store/index/krx/D/{symbol}.csv"))
    } else if matches!(venue, "krx" | "nxt" | "unified") {
        Ok(format!("candle-store/{venue}/D/{symbol}.csv"))
    } else {
        anyhow::bail!("unsupported basis reimport coordinate: {fallback}")
    }
}


fn target_for(
    root: &str,
    coordinate: &str,
    bucket_id: &str,
) -> Result<String> {
    if let Ok(date) = NaiveDate::parse_from_str(
        bucket_id.trim().strip_prefix("D:").unwrap_or(bucket_id.trim()),
        "%Y-%m-%d",
    ) {
        return Ok(date.format("%Y%m%d").to_string());
    }
    if let Ok(date) = NaiveDate::parse_from_str(bucket_id.trim(), "%Y%m%d") {
        return Ok(date.format("%Y%m%d").to_string());
    }
    let path = Path::new(root).join(coordinate);
    let rows = crate::candle_csv::read(&path)?;
    let newest = rows
        .last()
        .and_then(|r| chrono::DateTime::from_timestamp(crate::candle_store::normalize_daily_ts(r.candle.ts), 0))
        .map(|at| at.date_naive())
        .context("basis reimport target date unavailable")?;
    Ok(newest.format("%Y%m%d").to_string())
}

fn detected_at_of(state: &UpdateCoordinateState) -> String {
    state
        .basis_change
        .as_ref()
        .map(|b| b.detected_at.clone())
        .filter(|v| !v.is_empty())
        .or_else(|| (!state.last_seen_at.is_empty()).then(|| state.last_seen_at.clone()))
        .unwrap_or_else(|| Utc::now().to_rfc3339())
}

/// Enqueue a D coordinate from an update checkpoint state. Best effort: callers
/// keep the active checkpoint marker if this fails; the 30-second reconcile
/// scanner retries missing active coordinates.
pub(crate) fn enqueue_from_state(
    root: &str,
    state: &UpdateCoordinateState,
    security_key: Option<&str>,
) -> Result<()> {
    if state.timeframe != "D" || !basis_change::active(state) {
        return Ok(());
    }
    #[cfg(test)]
    if TEST_FAIL_NEXT_ENQUEUE.swap(false, std::sync::atomic::Ordering::SeqCst) {
        anyhow::bail!("injected enqueue failure");
    }
    let market = if state.market.eq_ignore_ascii_case("us") {
        "us"
    } else {
        "kr"
    };
    let venue = if market == "us" {
        "us".to_string()
    } else {
        normalize_venue(&state.venue).to_string()
    };
    let symbol = if market == "us" {
        state.symbol.to_ascii_uppercase()
    } else {
        state.symbol.clone()
    };
    let coordinate = coordinate_path(root, market, &venue, &symbol, security_key, &state.venue)?;
    let target = target_for(root, &coordinate, &state.bucket_id)?;
    let key = queue_key(market, &venue, &symbol, "D");
    let _guard = QUEUE_LOCK.lock().unwrap();
    let mut queue = load_queue(root)?;
    if queue.items.contains_key(&key) || queue.items.len() >= QUEUE_CAP {
        return Ok(());
    }
    let now = Utc::now().to_rfc3339();
    queue.items.insert(
        key,
        QueueItem {
            coordinate,
            market: market.into(),
            venue,
            symbol,
            security_key: security_key.map(str::to_string),
            period: "D".into(),
            start: START_FLOOR.into(),
            target,
            detected_at: detected_at_of(state),
            state: QueueState::Queued,
            attempts: 0,
            next_attempt_at: None,
            run_id: None,
            last_error: None,
            updated_at: now,
            reserved_calls: 0,
        },
    );
    save_queue(root, &queue)
}

#[derive(Clone)]
struct ActiveDaily {
    state: UpdateCoordinateState,
    security_key: Option<String>,
}

fn scan_active_daily(root: &str) -> Result<Vec<ActiveDaily>> {
    let store = Path::new(root).join("candle-store");
    let mut active = Vec::new();
    let kr_path = store.join("_update.json");
    if let Ok(bytes) = fs::read(&kr_path) {
        if let Ok(raw) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            for field in ["coordinates", "basis_markers"] {
                if let Some(map) = raw.get(field).and_then(|v| v.as_object()) {
                    for value in map.values() {
                        let Ok(mut state) =
                            serde_json::from_value::<UpdateCoordinateState>(value.clone())
                        else { continue };
                        if state.market.is_empty() {
                            state.market = "kr".into();
                        }
                        if state.timeframe == "D" && basis_change::active(&state) {
                            active.push(ActiveDaily { state, security_key: None });
                        }
                    }
                }
            }
        }
    }
    let us_path = store.join("_us_update.json");
    if let Ok(bytes) = fs::read(&us_path) {
        if let Ok(raw) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            if let Some(map) = raw.get("isolated").and_then(|v| v.as_object()) {
                for value in map.values() {
                    let Some(state_value) = value.get("state") else { continue };
                    let Ok(mut state) =
                        serde_json::from_value::<UpdateCoordinateState>(state_value.clone())
                    else { continue };
                    if state.market.is_empty() {
                        state.market = "us".into();
                    }
                    if state.venue.is_empty() {
                        state.venue = "regular".into();
                    }
                    if state.timeframe == "D" && basis_change::active(&state) {
                        let security_key = value
                            .get("leg")
                            .and_then(|leg| {
                                leg.get("security_key")
                                    .or_else(|| leg.pointer("/symbol/security_key"))
                            })
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                        active.push(ActiveDaily { state, security_key });
                    }
                }
            }
            if let Some(state_value) = raw.pointer("/inflight/state") {
                if let Ok(mut state) =
                    serde_json::from_value::<UpdateCoordinateState>(state_value.clone())
                {
                    if state.market.is_empty() {
                        state.market = "us".into();
                    }
                    if state.venue.is_empty() {
                        state.venue = "regular".into();
                    }
                    if state.timeframe == "D" && basis_change::active(&state) {
                        let security_key = raw
                            .get("inflight")
                            .and_then(|i| i.get("leg"))
                            .and_then(|leg| {
                                leg.get("security_key")
                                    .or_else(|| leg.pointer("/symbol/security_key"))
                            })
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                        active.push(ActiveDaily { state, security_key });
                    }
                }
            }
        }
    }
    Ok(active)
}

fn reconcile_active(root: &str, queue: &mut QueueFile) -> Result<()> {
    let active = scan_active_daily(root)?;
    let mut keys = BTreeSet::new();
    for entry in &active {
        let market = if entry.state.market.eq_ignore_ascii_case("us") { "us" } else { "kr" };
        let venue = if market == "us" { "us".to_string() } else { normalize_venue(&entry.state.venue).to_string() };
        let symbol = if market == "us" { entry.state.symbol.to_ascii_uppercase() } else { entry.state.symbol.clone() };
        let key = queue_key(market, &venue, &symbol, "D");
        keys.insert(key.clone());
        if queue.items.contains_key(&key) || queue.items.len() >= QUEUE_CAP {
            continue;
        }
        let coordinate = coordinate_path(
            root,
            market,
            &venue,
            &symbol,
            entry.security_key.as_deref(),
            &entry.state.venue,
        )?;
        let target = target_for(root, &coordinate, &entry.state.bucket_id)?;
        queue.items.insert(
            key,
            QueueItem {
                coordinate,
                market: market.into(),
                venue,
                symbol,
                security_key: entry.security_key.clone(),
                period: "D".into(),
                start: START_FLOOR.into(),
                target,
                detected_at: detected_at_of(&entry.state),
                state: QueueState::Queued,
                attempts: 0,
                next_attempt_at: None,
                run_id: None,
                last_error: None,
                updated_at: Utc::now().to_rfc3339(),
                reserved_calls: 0,
            },
        );
    }
    queue.items.retain(|key, _| keys.contains(key));
    Ok(())
}

/// Read-only status map for #150 list items: (`market`,`venue`,`symbol`,`period`)
/// -> `"reimporting"` | `"failed"`. Missing/corrupt queue fails soft (None).
pub(crate) fn status_snapshot(root: &str) -> BTreeMap<(String, String, String, String), &'static str> {
    let Ok(queue) = load_queue(root) else { return BTreeMap::new() };
    queue
        .items
        .into_iter()
        .filter_map(|(_, item)| {
            let status = match item.state {
                QueueState::Queued | QueueState::Running => "reimporting",
                QueueState::Failed => "failed",
            };
            Some((
                (item.market, item.venue, item.symbol, item.period),
                status,
            ))
        })
        .collect()
}

fn estimated_calls(root: &str, item: &QueueItem) -> u32 {
    if item.market == "us" {
        let rows = fs::read_to_string(Path::new(root).join(&item.coordinate))
            .map(|body| body.lines().filter(|l| !l.trim().is_empty()).count())
            .unwrap_or(0);
        ((rows as u32).div_ceil(500) + 1).max(1).min(512)
    } else {
        let start = NaiveDate::parse_from_str(&item.start, "%Y%m%d").unwrap_or(NaiveDate::MIN);
        let target = NaiveDate::parse_from_str(&item.target, "%Y%m%d").unwrap_or(start);
        let days = (target - start).num_days().max(0);
        ((days / 90 + 1) as u32 + 1).max(1).min(512)
    }
}

fn provider_used(queue: &QueueFile, market: &str) -> u32 {
    if market == "us" { queue.ls_calls_used } else { queue.kis_calls_used }
}
fn set_provider_used(queue: &mut QueueFile, market: &str, value: u32) {
    if market == "us" { queue.ls_calls_used = value; } else { queue.kis_calls_used = value; }
}

fn budget_day(now: DateTime<Utc>) -> String {
    now.format("%Y-%m-%d").to_string()
}

fn run_spec(root: &str, item: &QueueItem) -> Result<RunSpec> {
    let h = crate::candle_csv::sha(item.coordinate.as_bytes());
    let attempt = item.attempts.max(1);
    let run_id = format!("auto-d548-{}-r{attempt}", &h[..16]);
    Ok(RunSpec {
        run_id,
        code_version: format!("{}-AUTO-D548", env!("CARGO_PKG_VERSION")),
        coordinates: vec![Coordinate {
            venue: item.venue.clone(),
            period: "D".into(),
            code: item.symbol.clone(),
            start: item.start.clone(),
            target: item.target.clone(),
            path: Some(item.coordinate.clone()),
        }],
        row_exception_approval: None,
        badrow_policy: Some(crate::provider_bad_rows::policy::current(root)?),
    })
}

async fn execute_item(state: &Arc<EngineState>, item: &QueueItem) -> Result<(u32, String)> {
    let root = state.data_root.as_str();
    let spec = run_spec(root, item)?;
    let root_path = Path::new(root).canonicalize()?;
    let parent = kis_reimport::operator::parent(&root_path)?;
    fs::create_dir_all(&parent)?;
    let ls = if item.market == "us" { state.ls_auth.as_ref() } else { None };
    let manifest = kis_reimport::collect_with_ls(
        &parent,
        &root_path,
        &state.gateway_internal_url,
        &spec,
        ls,
    )
    .await?;
    let calls = manifest.calls.min(u32::MAX as u64) as u32;
    let candidate = manifest.candidates.first().context("auto reimport candidate missing")?;
    if !candidate.comparison.eligible {
        anyhow::bail!("auto_reimport_ineligible: {:?}", candidate.comparison.reasons);
    }
    let _writer = crate::candle_store::collection_gate::writer(root)?;
    let status = kis_reimport::operator::auto_apply(root, &spec.run_id, &spec).await?;
    Ok((calls, status))
}

/// BT #150/#154: one bounded reconciliation pass. Best-effort update-hook enqueue
/// failures leave the active checkpoint marker; the 30-second worker tick calls
/// this to recreate any missing queued item and drop resolved entries.
pub(crate) fn safety_net_once(root: &str) -> Result<usize> {
    let _guard = QUEUE_LOCK.lock().unwrap();
    let mut queue = load_queue(root)?;
    reconcile_active(root, &mut queue)?;
    save_queue(root, &queue)?;
    Ok(queue.items.len())
}

/// Process at most one due queued coordinate. Separate provider budgets, no
/// update RunBudget/checkpoint locks; caller-visible test hook via explicit now.
pub(crate) async fn process_once_at(
    state: &Arc<EngineState>,
    now: DateTime<Utc>,
) -> Result<usize> {
    let root = state.data_root.as_str();
    if crate::candle_store::collection_gate::paused(root)
        || crate::candle_store::collection_gate::is_shutting_down(root)
    {
        return Ok(0);
    }
    let day = budget_day(now);
    let mut chosen: Option<(String, QueueItem, u32)> = None;
    {
        let _guard = QUEUE_LOCK.lock().unwrap();
        let mut queue = load_queue(root)?;
        reconcile_active(root, &mut queue)?;
        if queue.budget_day != day {
            queue.budget_day = day;
            queue.ls_calls_used = 0;
            queue.kis_calls_used = 0;
        }
        let due: Vec<String> = queue
            .items
            .values()
            .filter(|item| item.state != QueueState::Failed)
            .filter(|item| {
                item.next_attempt_at
                    .as_deref()
                    .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
                    .map(|at| at.with_timezone(&Utc) <= now)
                    .unwrap_or(true)
            })
            .map(|item| queue_key(&item.market, &item.venue, &item.symbol, &item.period))
            .collect();
        for key in due {
            let estimate = queue
                .items
                .get(&key)
                .map(|item| estimated_calls(root, item))
                .unwrap_or(1);
            let market = queue
                .items
                .get(&key)
                .map(|item| item.market.clone())
                .unwrap_or_default();
            let used = provider_used(&queue, &market);
            if used.saturating_add(estimate) > DAILY_CALL_CAP {
                continue;
            }
            set_provider_used(&mut queue, &market, used + estimate);
            if let Some(item) = queue.items.get_mut(&key) {
                item.reserved_calls = estimate;
                item.attempts = item.attempts.saturating_add(1);
                item.state = QueueState::Running;
                item.updated_at = now.to_rfc3339();
                item.run_id = Some(format!(
                    "auto-d548-{}-r{}",
                    &crate::candle_csv::sha(item.coordinate.as_bytes())[..16],
                    item.attempts
                ));
                chosen = Some((key.clone(), item.clone(), estimate));
            }
            break;
        }
        save_queue(root, &queue)?;
    }
    let Some((key, mut item, estimate)) = chosen else { return Ok(0) };
    let result = execute_item(state, &item).await;
    let _guard = QUEUE_LOCK.lock().unwrap();
    let mut queue = load_queue(root)?;
    match result {
        Ok((actual, _status)) => {
            let used = provider_used(&queue, &item.market);
            set_provider_used(
                &mut queue,
                &item.market,
                used.saturating_sub(estimate).saturating_add(actual),
            );
            queue.items.remove(&key);
        }
        Err(error) => {
            let actual = {
                let run_dir = kis_reimport::operator::parent(&Path::new(root).canonicalize()?)?
                    .join(item.run_id.as_deref().unwrap_or(""));
                fs::read(run_dir.join("manifest.json"))
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                    .and_then(|v| v["calls"].as_u64())
                    .map(|v| v.min(u32::MAX as u64) as u32)
                    .unwrap_or(estimate)
            };
            let used = provider_used(&queue, &item.market);
            set_provider_used(
                &mut queue,
                &item.market,
                used.saturating_sub(estimate).saturating_add(actual),
            );
            item.last_error = Some(safe_error(&error.to_string()));
            item.updated_at = Utc::now().to_rfc3339();
            item.reserved_calls = 0;
            if item.attempts >= MAX_ATTEMPTS {
                item.state = QueueState::Failed;
                item.next_attempt_at = None;
            } else {
                item.state = QueueState::Queued;
                let delay = RETRY_DELAYS_SECS
                    [(item.attempts.saturating_sub(1) as usize).min(RETRY_DELAYS_SECS.len() - 1)];
                item.next_attempt_at = Some((now + chrono::Duration::seconds(delay)).to_rfc3339());
            }
            queue.items.insert(key, item);
        }
    }
    save_queue(root, &queue)?;
    Ok(1)
}

pub(crate) async fn process_once(state: &Arc<EngineState>) -> Result<usize> {
    process_once_at(state, Utc::now()).await
}

pub(crate) fn spawn_worker(state: Arc<EngineState>) {
    tokio::spawn(async move {
        loop {
            if crate::candle_store::collection_gate::is_shutting_down(&state.data_root) {
                break;
            }
            if let Err(error) = process_once(&state).await {
                tracing::warn!(error = %safe_error(&error.to_string()), "basis automatic reimport queue pending");
            }
            tokio::select! {
                _ = crate::candle_store::collection_gate::wait_for_shutdown(&state.data_root) => break,
                _ = tokio::time::sleep(std::time::Duration::from_secs(WORKER_TICK_SECS)) => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basis_change::BasisChange;
    use crate::candle_store::{UpdateCoverageState, UpdateExecutionState, UpdateProgress};

    fn active_state(symbol: &str) -> UpdateCoordinateState {
        UpdateCoordinateState {
            campaign_id: "campaign".into(),
            market: "kr".into(),
            venue: "krx".into(),
            symbol: symbol.into(),
            timeframe: "D".into(),
            bucket_id: "D:2026-09-04".into(),
            basis_change: Some(BasisChange {
                detected_at: "2026-12-15T01:00:00Z".into(),
                reference_bucket: Some("2026-09-04".into()),
                ratio: Some(0.99),
                issue_kind: Some("basis_other".into()),
            }),
            last_error_class: "basis_mismatch".into(),
            coverage_state: UpdateCoverageState::MissingRetryable,
            execution_state: UpdateExecutionState::Settled,
            resolved_at: None,
            was_isolated: true,
            ..Default::default()
        }
    }

    fn write_checkpoint(root: &str, states: &[&str]) {
        let mut progress = UpdateProgress::default();
        for symbol in states {
            progress.coordinates.insert(
                format!("campaign:equity:kr:krx:{symbol}:D:D:2026-09-04"),
                active_state(symbol),
            );
        }
        let path = Path::new(root).join("candle-store/_update.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, serde_json::to_vec(&progress).unwrap()).unwrap();
    }

    #[test]
    fn bt154_best_effort_enqueue_failure_is_recovered_by_safety_net_and_cleared_on_resolution() {
        let dir = crate::test_temp::TestTempDir::new("bt154-safety");
        let root = dir.to_str().unwrap();
        write_checkpoint(root, &["005930"]);
        fail_next_enqueue();
        let error = enqueue_from_state(root, &active_state("005930"), None).unwrap_err();
        assert!(error.to_string().contains("injected enqueue failure"));
        assert_eq!(safety_net_once(root).unwrap(), 1, "30-second safety net must enqueue");
        let statuses = status_snapshot(root);
        assert_eq!(
            statuses.get(&("kr".into(), "krx".into(), "005930".into(), "D".into())),
            Some(&"reimporting")
        );
        // Resolution clears the active checkpoint marker; next reconcile drops the queue item.
        write_checkpoint(root, &[]);
        assert_eq!(safety_net_once(root).unwrap(), 0);
        assert!(status_snapshot(root).is_empty());
    }

    #[test]
    fn bt154_queue_cap_keeps_extra_active_coordinates_out_of_auto_queue() {
        let dir = crate::test_temp::TestTempDir::new("bt154-cap");
        let root = dir.to_str().unwrap();
        write_checkpoint(root, &["000660"]);
        let mut queue = QueueFile {
            budget_day: "2026-12-15".into(),
            ..Default::default()
        };
        for index in 0..QUEUE_CAP {
            let symbol = format!("{index:06}");
            let key = queue_key("kr", "krx", &symbol, "D");
            queue.items.insert(
                key,
                QueueItem {
                    coordinate: format!("candle-store/krx/D/{symbol}.csv"),
                    market: "kr".into(),
                    venue: "krx".into(),
                    symbol,
                    security_key: None,
                    period: "D".into(),
                    start: "19850101".into(),
                    target: "20260904".into(),
                    detected_at: "2026-12-15T01:00:00Z".into(),
                    state: QueueState::Queued,
                    attempts: 0,
                    next_attempt_at: None,
                    run_id: None,
                    last_error: None,
                    updated_at: "2026-12-15T01:00:00Z".into(),
                    reserved_calls: 0,
                },
            );
        }
        save_queue(root, &queue).unwrap();
        enqueue_from_state(root, &active_state("000660"), None).unwrap();
        let after = load_queue(root).unwrap();
        assert_eq!(after.items.len(), QUEUE_CAP, "cap must not be exceeded");
        assert!(!after.items.contains_key(&queue_key("kr", "krx", "000660", "D")));
        // The checkpoint marker remains so #150 visibility is not lost (fail-soft status None).
        assert_eq!(crate::basis_change::load_active_changes(root).len(), 1);
    }
}
