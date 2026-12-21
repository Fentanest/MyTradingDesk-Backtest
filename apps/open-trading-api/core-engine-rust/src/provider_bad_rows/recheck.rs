//! Reservations and requests live in the existing E-CTL ledger. The low-rate
//! timer only registers/reconciles that work; it never calls a provider itself.
use super::*;
use crate::{
    candle_ingestion::{IngestOutcome, IngestionRequest, RequestState},
    collection_targets::{self, Market, NotCollected},
    state::EngineState,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, LazyLock, Weak,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Job {
    pub item: Item,
    pub automatic: bool,
    pub ledger_request_id: String,
    pub queued_at: String,
    pub reservations: Vec<String>,
    pub finished: bool,
    pub pending: Option<PendingPage>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct PendingPage {
    pub rows: Vec<crate::candle::Candle>,
    pub resolved_symbol: String,
    pub proof: crate::candle_ingestion::ProviderProof,
    pub complete: bool,
    pub cursor: String,
}
type LiveEntry = (Weak<AtomicBool>, String);
static LIVE: LazyLock<Mutex<BTreeMap<String, LiveEntry>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));
pub(crate) fn live(root: &str) -> bool {
    LIVE.lock()
        .ok()
        .and_then(|m| m.get(root).and_then(|(w, _)| w.upgrade()))
        .is_some_and(|v| v.load(Ordering::Acquire))
}
pub(crate) fn started_at(root: &str) -> Option<String> {
    LIVE.lock().ok().and_then(|m| m.get(root).map(|(_, at)| at.clone()))
}
fn request(item: &Item, id: &str, now: DateTime<Utc>, watermark: Option<String>) -> Refetch {
    Refetch {
        observation_revision: item.observation_revision,
        request_id: id.into(),
        state: RefetchState::Queued,
        queued_at: time(now),
        started_at: None,
        last_attempt_at: watermark,
        completed_at: None,
        next_retry_at: None,
        result: None,
    }
}

/// Automatic recheck "day" is the market's trading date at an instant.
/// KR: KST calendar date (fixed +09:00, 00:00 KST boundary). US: ET trading
/// date from `us_session` (20:00 ET boundary; overnight belongs to the next day).
pub(crate) fn market_trading_date(market: Market, now: DateTime<Utc>) -> String {
    match market {
        Market::Kr => now
            .with_timezone(&crate::util::kst_offset())
            .date_naive()
            .to_string(),
        Market::Us => crate::us_session::at(now.timestamp()).trading_date,
    }
}

fn automatic_id(item: &Item, market: Market, now: DateTime<Utc>) -> String {
    format!(
        "op-auto-{}",
        &crate::candle_csv::sha(
            format!("{}:{}", item.id, market_trading_date(market, now)).as_bytes()
        )[..48]
    )
}

pub(crate) fn require_minute_policy_locked(root: &str, market: Market, o: &Observation) -> Result<()> {
    if minute_ncnt(&o.period).is_some() {
        let decision = collection_targets::evaluate_minute_leg_locked(root, market, &o.symbol, &o.period);
        if let Some(reason) = decision.refusal() {
            tracing::info!(market = %o.market, symbol = %o.symbol, period = %o.period,
                reason, "provider bad row recheck refused");
            return Err(NotCollected { reason: reason.into() }.into());
        }
    }
    Ok(())
}

pub(crate) fn register(
    state: &EngineState,
    r: &Mutation,
    automatic: bool,
    now: DateTime<Utc>,
) -> Result<Value> {
    // Automatic work honors pause; explicit work retains the same maintenance/write lease.
    let _collector = if automatic { crate::candle_store::collection_gate::collector(&state.data_root)? }
        else { crate::candle_store::collection_gate::writer(&state.data_root)? };
    let _permit = crate::series_ledger_store::runtime_write(&state.data_root)?;
    ensure!(
        safe(&r.ledger_request_id)
            && r.ledger_request_id.starts_with("op-")
            && !r.reason.trim().is_empty(),
        "invalid_mutation"
    );
    let _lock = LOCK
        .lock()
        .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
    let mut doc = load(&state.data_root)?;
    let jobs = state.candle_ingestion.badrow_jobs();
    let replay = jobs
        .iter()
        .filter(|(_, j)| j.ledger_request_id == r.ledger_request_id)
        .map(|(id, j)| json!({"id":j.item.id,"request_id":id}))
        .collect::<Vec<_>>();
    if !replay.is_empty() {
        return Ok(json!({"registered":true,"items":replay,"deduplicated":true}));
    }
    let items = selected(&doc, &r.items)?;
    let existing = items
        .iter()
        .filter_map(|i| {
            let r = i.refetch.as_ref()?;
            matches!(r.state, RefetchState::Queued | RefetchState::Running)
                .then(|| json!({"id":i.id,"request_id":r.request_id}))
        })
        .collect::<Vec<_>>();
    if existing.len() == items.len() {
        return Ok(json!({"registered":true,"items":existing,"deduplicated":true}));
    }
    ensure!(
        jobs.values().filter(|j| !j.finished).count() + items.len() <= BATCH_LIMIT,
        "refetch_capacity_exceeded"
    );
    refetch_guard(&doc, &r.items, now)?;
    // Serialize the whole batch's policy check and durable registration.
    let _targets = collection_targets::lock()?;
    let mut pending = Vec::new();
    for mut item in items {
        let o = &item.observation;
        let market = Market::parse(&o.market).context("invalid_coordinate")?;
        if minute_ncnt(&o.period).is_some() {
            require_minute_policy_locked(&state.data_root, market, o)?;
        } else if automatic {
            if let Some(reason) = collection_targets::admission_locked(&state.data_root, market, &o.symbol).refusal() {
                return Err(NotCollected { reason: reason.into() }.into());
            }
        } else {
            ensure!(collection_targets::normalize_code(market, &o.symbol).is_some(), "invalid_symbol");
        }
        for job in jobs
            .values()
            .filter(|j| coordinate_key(&j.item.observation) == coordinate_key(o))
        {
            ensure!(job.finished, "refetch_already_pending");
            if let Some(at) = job.reservations.last() {
                ensure!(
                    now.signed_duration_since(instant(at)?).num_seconds() >= 60,
                    "refetch_cooldown"
                );
            }
        }
        let id = format!(
            "br{}",
            &crate::candle_csv::sha(
                format!(
                    "{}:{}:{}",
                    r.ledger_request_id, item.id, item.observation_revision
                )
                .as_bytes()
            )[..62]
        );
        let watermark = doc
            .items
            .values()
            .filter(|i| coordinate_key(&i.observation) == coordinate_key(o))
            .filter_map(|i| i.refetch.as_ref()?.last_attempt_at.clone())
            .max();
        item.refetch = Some(request(&item, &id, now, watermark));
        pending.push((
            id,
            Job {
                item,
                automatic,
                ledger_request_id: r.ledger_request_id.clone(),
                queued_at: time(now),
                reservations: vec![],
                finished: false,
                pending: None,
            },
        ));
    }
    // E-CTL is authoritative if a crash interrupts the following metadata save.
    // The worker's pre-send reconciliation restores these exact request IDs.
    state
        .candle_ingestion
        .register_badrow_jobs(pending.clone())?;
    for (_, job) in &pending {
        let item = &job.item;
        event(
            &mut doc,
            item,
            EventKind::RefetchQueued,
            Actor::RecheckService,
            Some(&r.ledger_request_id),
            None,
            now,
        );
        doc.items.insert(item.id.clone(), item.clone());
    }
    doc.revision += 1;
    save_owned(&state.data_root, doc)?;
    Ok(
        json!({"registered":true,"items":pending.iter().map(|(id,j)|json!({"id":j.item.id,"request_id":id})).collect::<Vec<_>>()}),
    )
}

fn progress(doc: &mut Snapshot) -> &mut RecheckProgress {
    doc.recheck_progress.get_or_insert(RecheckProgress {
        last_tick_at: None,
        last_attempt_at: None,
        last_completed_at: None,
        last_failure_at: None,
        last_failure: None,
    })
}
fn latest(slot: &mut Option<String>, value: String) {
    if slot.as_ref().is_none_or(|old| &value > old) {
        *slot = Some(value);
    }
}
pub(crate) fn before_fetch(state: &EngineState, request: &IngestionRequest) -> Result<()> {
    if request.request_source != "provider_bad_row_refetch" {
        return Ok(());
    }
    let job = state
        .candle_ingestion
        .badrow_jobs()
        .get(&request.request_id)
        .cloned()
        .context("badrow_job_missing")?;
    ensure!(!job.finished, "badrow_job_finished");
    let _lock = LOCK
        .lock()
        .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
    let o = &job.item.observation;
    let market = Market::parse(&o.market).context("invalid_coordinate")?;
    let _admission = if job.automatic {
        collection_targets::admit_equity_locked(&state.data_root, market, &o.symbol)
    } else { collection_targets::admit_requested_equity_locked(market, &o.symbol) }
    .map_err(|_| anyhow!("target_removed"))?;
    if job.pending.is_none() {
        require_minute_policy_locked(&state.data_root, market, o)?;
    }
    let mut doc = load(&state.data_root)?;
    let mut item = doc
        .items
        .get(&job.item.id)
        .cloned()
        .context("item_not_found")?;
    if item
        .refetch
        .as_ref()
        .is_none_or(|r| r.request_id != request.request_id)
    {
        item.refetch = job.item.refetch.clone();
        event(
            &mut doc,
            &job.item,
            EventKind::RefetchQueued,
            Actor::RecheckService,
            Some(&job.ledger_request_id),
            None,
            Utc::now(),
        );
        doc.items.insert(item.id.clone(), item);
        doc.revision += 1;
        save_owned(&state.data_root, doc)?;
    }
    Ok(())
}
pub(crate) fn observed_attempt(
    state: &EngineState,
    request: &IngestionRequest,
    proof: &crate::candle_ingestion::ProviderProof,
) -> Result<()> {
    if request.request_source != "provider_bad_row_refetch" || proof.http_status == 0 {
        return Ok(());
    }
    let at = instant(&proof.response_at)?;
    let _lock = LOCK
        .lock()
        .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
    let mut doc = load(&state.data_root)?;
    let Some(mut item) = doc
        .items
        .values()
        .find(|i| {
            i.refetch
                .as_ref()
                .is_some_and(|r| r.request_id == request.request_id)
        })
        .cloned()
    else {
        return Err(anyhow!("refetch_registration_missing"));
    };
    let r = item.refetch.as_mut().unwrap();
    r.state = RefetchState::Running;
    r.started_at.get_or_insert(time(at));
    latest(&mut r.last_attempt_at, time(at));
    latest(&mut progress(&mut doc).last_attempt_at, time(at));
    doc.items.insert(item.id.clone(), item);
    doc.revision += 1;
    save_owned(&state.data_root, doc)
}

pub(crate) fn finished(
    state: &EngineState,
    request: &IngestionRequest,
    outcome: Option<&IngestOutcome>,
    failure: Option<&str>,
    now: DateTime<Utc>,
) -> Result<bool> {
    if request.request_source != "provider_bad_row_refetch" {
        return Ok(false);
    }
    let jobs = state.candle_ingestion.badrow_jobs();
    let job = jobs
        .get(&request.request_id)
        .context("badrow_job_missing")?;
    let requests = state.candle_ingestion.snapshot();
    let persisted = requests
        .iter()
        .find(|r| r.request_id == request.request_id)
        .context("badrow_request_missing")?;
    let terminal =
        outcome.is_some_and(|o| o.complete) || failure.is_some() || job.reservations.len() >= 2;
    if !terminal {
        return Ok(false);
    }
    let _lock = LOCK
        .lock()
        .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
    let mut doc = load(&state.data_root)?;
    let mut current = doc
        .items
        .get(&job.item.id)
        .cloned()
        .context("item_not_found")?;
    if current
        .refetch
        .as_ref()
        .is_some_and(|r| r.request_id == request.request_id && r.result.is_some())
    {
        state
            .candle_ingestion
            .finish_badrow_job(&request.request_id)?;
        return Ok(true);
    }
    let target_revision = job.item.observation_revision;
    let mut target = if current.observation_revision == target_revision {
        current.clone()
    } else {
        doc.events
            .iter()
            .rev()
            .find(|e| e.item_id == current.id && e.item.observation_revision == target_revision)
            .map(|e| e.item.clone())
            .unwrap_or_else(|| job.item.clone())
    };
    let mut r = current
        .refetch
        .clone()
        .filter(|r| r.request_id == request.request_id)
        .or_else(|| job.item.refetch.clone())
        .context("refetch_registration_missing")?;
    let proof = latest_proof(&state.data_root, &request.request_id)?;
    let (status, result, reason) = if let Some(error) = failure {
        let reason = if error.contains("window") || error.contains("boundary_wait") {
            RecheckReason::WindowClosed
        } else if error.contains("target") || error.contains("not_collected") {
            RecheckReason::TargetRemoved
        } else if error.contains("cap") {
            RecheckReason::BudgetExhausted
        } else if error.contains("basis") {
            RecheckReason::PriceBasisConflict
        } else if error.contains("credential") || error.contains("token") {
            RecheckReason::CredentialRejected
        } else {
            RecheckReason::ProviderUnavailable
        };
        (
            if matches!(
                reason,
                RecheckReason::WindowClosed
                    | RecheckReason::TargetRemoved
                    | RecheckReason::BudgetExhausted
            ) {
                RefetchState::Deferred
            } else {
                RefetchState::Failed
            },
            if matches!(
                reason,
                RecheckReason::WindowClosed
                    | RecheckReason::TargetRemoved
                    | RecheckReason::BudgetExhausted
            ) {
                RefetchOutcome::Blocked
            } else {
                RefetchOutcome::Failed
            },
            Some(reason),
        )
    } else if target.status == Status::ResolvedByProvider {
        (
            RefetchState::Completed,
            RefetchOutcome::ResolvedByProvider,
            None,
        )
    } else if let Some(c) = &target.correction {
        (
            RefetchState::Completed,
            if c.state == CorrectionState::WalPending {
                RefetchOutcome::NormalStoredWalPending
            } else {
                RefetchOutcome::NormalStoredFinalityPending
            },
            None,
        )
    } else if proof.as_ref().is_some_and(|p| {
        p.response_hash == target.observation.response_sha256
            || doc
                .items
                .get(&target.id)
                .is_some_and(|i| i.observation.response_sha256 == p.response_hash)
    }) {
        (RefetchState::Completed, RefetchOutcome::StillInvalid, None)
    } else if proof
        .as_ref()
        .map(|p| target_row_present(&state.data_root, p, &target))
        .transpose()?
        .unwrap_or(false)
    {
        (
            RefetchState::Deferred,
            RefetchOutcome::Blocked,
            Some(RecheckReason::PendingSettlement),
        )
    } else {
        (
            RefetchState::Unconfirmed,
            if outcome.is_some_and(|o| o.complete) {
                RefetchOutcome::RowAbsent
            } else {
                RefetchOutcome::RangeNotReached
            },
            None,
        )
    };
    let artifact = json!({"request":persisted,"target_observation_revision":target_revision,"proof":proof,"outcome":result,"correction":target.correction,"resolution":target.resolution});
    let bytes = serde_json::to_string(&artifact)?;
    let hash = crate::candle_csv::sha(bytes.as_bytes());
    crate::candle_provenance::immutable(
        &Path::new(&state.data_root)
            .join("shared/provider-bad-rows/results")
            .join(format!("{}-{hash}.json", request.request_id)),
        &bytes,
    )?;
    r.state = status;
    r.completed_at = Some(time(now));
    r.next_retry_at = if status == RefetchState::Completed {
        target.next_check_at.clone()
    } else if job.reservations.is_empty() {
        Some(time(now + Duration::minutes(1)))
    } else {
        job.reservations
            .last()
            .and_then(|at| instant(at).ok())
            .map(|at| time(at + Duration::days(7)))
    };
    r.result = Some(RefetchResult {
        outcome: result,
        reason,
        result_ref: proof.as_ref().map(|_| ResultReference {
            request_id: request.request_id.clone(),
            artifact_sha256: hash,
        }),
        response_sha256: proof.as_ref().map(|p| p.response_hash.clone()),
        provider_document_id: proof.as_ref().map(|p| p.document.clone()),
    });
    r.validate()?;
    target.refetch = Some(r.clone());
    validate_refetch_result(&target, &r)?;
    event(
        &mut doc,
        &target,
        EventKind::RefetchFinished,
        Actor::RecheckService,
        Some(&job.ledger_request_id),
        None,
        now,
    );
    if current.observation_revision == target_revision {
        current = target;
    } else {
        current.refetch = Some(r);
    }
    doc.items.insert(current.id.clone(), current);
    let p = progress(&mut doc);
    latest(&mut p.last_completed_at, time(now));
    if status == RefetchState::Failed {
        p.last_failure_at = Some(time(now));
        p.last_failure = reason;
    }
    doc.revision += 1;
    save_owned(&state.data_root, doc)?;
    state
        .candle_ingestion
        .finish_badrow_job(&request.request_id)?;
    Ok(true)
}

#[derive(Serialize)]
struct ProofRef {
    response_hash: String,
    document: String,
}
fn target_row_present(root: &str, proof: &ProofRef, item: &Item) -> Result<bool> {
    let bytes = std::fs::read(
        Path::new(root)
            .join("candle-ingestion/provider-raw")
            .join(format!("{}.json", proof.response_hash)),
    )?;
    ensure!(
        crate::candle_csv::sha(&bytes) == proof.response_hash,
        "result response changed"
    );
    let payload: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let o = &item.observation;
    let minute = crate::candle_store::minute_ncnt(&o.period).is_some();
    let (block, date_key, time_key) = if o.provider == "kis" {
        ("output2", "stck_bsop_date", "stck_cntg_hour")
    } else if minute {
        ("g3203OutBlock1", "date", "loctime")
    } else {
        ("g3204OutBlock1", "date", "")
    };
    Ok(payload[block].as_array().is_some_and(|rows| {
        rows.iter().any(|row| {
            row[date_key] == o.raw_row[date_key]
                && (!minute || row[time_key] == o.raw_row[time_key])
        })
    }))
}
fn latest_proof(root: &str, id: &str) -> Result<Option<ProofRef>> {
    let directory = Path::new(root).join("candle-ingestion/provider-proofs");
    if !directory.try_exists()? {
        return Ok(None);
    }
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(&format!("{id}-")) || !name.ends_with(".json") {
            continue;
        }
        let bytes = std::fs::read(entry.path())?;
        let p: crate::candle_ingestion::ProviderProof = serde_json::from_slice(&bytes)?;
        candidates.push((
            p.response_at,
            p.response_hash,
            crate::candle_csv::sha(&bytes),
        ));
    }
    candidates.sort();
    Ok(candidates
        .pop()
        .map(|(_, response_hash, document)| ProofRef {
            response_hash,
            document,
        }))
}

pub(crate) fn status(root: &str, id: &str) -> Result<Value> {
    ensure!(safe(id), "item_not_found");
    let doc = load(root)?;
    let item = doc
        .items
        .values()
        .find(|i| i.refetch.as_ref().is_some_and(|r| r.request_id == id))
        .or_else(|| {
            doc.events
                .iter()
                .rev()
                .map(|e| &e.item)
                .find(|i| i.refetch.as_ref().is_some_and(|r| r.request_id == id))
        })
        .context("item_not_found")?;
    Ok(
        json!({"registered":true,"request_id":id,"item_id":item.id,"refetch":item.refetch,"refetch_is_current":item.refetch.as_ref().is_some_and(|r|doc.items.get(&item.id).is_some_and(|i|r.observation_revision==i.observation_revision))}),
    )
}

pub(crate) fn spawn(state: Arc<EngineState>) {
    let token = Arc::new(AtomicBool::new(true));
    {
        let Ok(mut map) = LIVE.lock() else { return };
        if map.get(&state.data_root).and_then(|(w, _)| w.upgrade()).is_some() {
            return;
        }
        map.insert(state.data_root.clone(), (Arc::downgrade(&token), time(Utc::now())));
    }
    tokio::spawn(async move {
        struct Active(Arc<AtomicBool>);
        impl Drop for Active {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _active = Active(token);
        // The first tick waits one period: a tick at boot would contend with
        // startup try-lock admissions (e.g. the US completion ledger migration).
        let period = std::time::Duration::from_secs(60);
        let mut tick = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
        loop {
            tick.tick().await;
            if let Err(error) = tick_once_async(&state, Utc::now()).await {
                tracing::warn!(error_class=%error,"provider bad row recheck tick failed");
            }
            crate::candle_ingestion::spawn_worker(state.clone());
        }
    });
}
#[cfg(test)]
pub(crate) fn tick_once(state: &EngineState, now: DateTime<Utc>) -> Result<()> {
    // Paused/draining/maintenance: skip the whole tick without writing; existing
    // reservations resume on the first tick after resume.
    let Ok(_collector) = crate::candle_store::collection_gate::collector(&state.data_root) else {
        return Ok(());
    };
    let _permit = crate::series_ledger_store::runtime_write(&state.data_root)?;
    tick_with_permit(state, now)
}
/// Production tick: generation contention from concurrent ingestion is absorbed
/// by bounded staggered retries (same admission as the collectors) instead of
/// failing the whole tick with `GenerationBusy`. Other errors fail immediately.
pub(crate) async fn tick_once_async(state: &EngineState, now: DateTime<Utc>) -> Result<()> {
    let Ok(_collector) = crate::candle_store::collection_gate::collector(&state.data_root) else {
        return Ok(());
    };
    let _permit = crate::series_ledger_store::runtime_write_after_contention(&state.data_root).await?;
    tick_with_permit(state, now)
}
fn tick_with_permit(state: &EngineState, now: DateTime<Utc>) -> Result<()> {
    {
        let _lock = LOCK
            .lock()
            .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
        let mut doc = load(&state.data_root)?;
        progress(&mut doc).last_tick_at = Some(time(now));
        doc.revision += 1;
        save_owned(&state.data_root, doc)?;
    }
    let requests = state.candle_ingestion.snapshot();
    for (id, job) in state
        .candle_ingestion
        .badrow_jobs()
        .into_iter()
        .filter(|(_, j)| !j.finished)
    {
        if let Some(request) = requests.iter().find(|r| r.request_id == id) {
            if job.pending.is_some() && !crate::candle_ingestion::worker_running() {
                state.candle_ingestion.requeue_pending_badrow(&id)?;
                continue;
            }
            if matches!(
                request.state,
                RequestState::Completed | RequestState::Failed
            ) {
                finished(
                    state,
                    request,
                    Some(&IngestOutcome {
                        checkpoint: request.checkpoint.clone(),
                        complete: request.state == RequestState::Completed,
                        terminal_error: None,
                    }),
                    request.error.as_ref().map(|e| e.error_class.as_str()),
                    now,
                )?;
            } else {
                let _ = job;
            }
        }
    }
    let doc = load(&state.data_root)?;
    let jobs = state.candle_ingestion.badrow_jobs();
    let candidate = doc.items.values().find_map(|item| {
        if !due(item, now) {
            return None;
        }
        let market = Market::parse(&item.observation.market)?;
        // Completed pre-send deferrals remain due, but their daily ID is
        // already spent. They must not hide later due coordinates.
        if jobs
            .values()
            .any(|job| job.ledger_request_id == automatic_id(item, market, now))
        {
            return None;
        }
        let o = &item.observation;
        let admitted = if minute_ncnt(&o.period).is_some() {
            match collection_targets::evaluate_minute_leg(
                &state.data_root, market, &o.symbol, &o.period,
            )
            .refusal()
            {
                Some(reason) => {
                    tracing::debug!(market = %o.market, symbol = %o.symbol, period = %o.period,
                        reason, "automatic provider bad row recheck skipped");
                    false
                }
                None => true,
            }
        } else {
            collection_targets::automatic_admission(&state.data_root, market, &o.symbol)
                .refusal()
                .is_none()
        };
        admitted.then_some((item, market))
    });
    if let Some((item, market)) = candidate {
        let r = Mutation {
            items: vec![Selection {
                id: item.id.clone(),
                revision: item.revision,
                raw_row_sha256: item.observation.raw_row_sha256.clone(),
            }],
            reason: "scheduled provider-row recheck".into(),
            ledger_request_id: automatic_id(item, market, now),
        };
        register(state, &r, true, now)?;
    }
    Ok(())
}

pub(super) fn due(item: &Item, now: DateTime<Utc>) -> bool {
    item.status != Status::ResolvedByProvider
        && item.observation.date.is_some()
        && item.observation.timestamp.is_some()
        && item
            .next_check_at
            .as_deref()
            .and_then(|at| instant(at).ok())
            .is_some_and(|at| at <= now)
        && item.refetch.as_ref().is_none_or(|r| {
            !matches!(r.state, RefetchState::Queued | RefetchState::Running)
                && r.next_retry_at
                    .as_deref()
                    .and_then(|at| instant(at).ok())
                    .is_none_or(|at| at <= now)
        })
}
