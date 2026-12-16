//! HALT-1: KRX status evidence after a missing target, never a price/basis override.
//! `not_expected` describes a suspended target; `no_trade_proved` would falsely
//! claim a trade-history proof. NXT is excluded: its independently timed halts
//! cannot be reconstructed from t1405 (docs/open-trading-api/kr-halt-classification.md).
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub source: String,
    pub reason: String,
    pub date: String,
    pub complete: bool,
    pub proof_ids: Vec<String>,
    pub entries: BTreeMap<String, Interval>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Interval {
    pub start: String,
    pub end: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Check {
    pub status: String,
    pub proof_ids: Vec<String>,
    pub attempts: u32,
}

pub(super) fn select(ls_healthy: usize, kis_ready: bool) -> (&'static str, &'static str) {
    if ls_healthy > 0 {
        ("ls", "healthy_ls_preferred")
    } else if kis_ready {
        ("kis", "ls_unavailable_kis_token_ready")
    } else {
        ("none", "no_usable_status_source")
    }
}

fn evidence(root: &str, source: &str, raw: &str, request: Value, headers: Value) -> Result<String> {
    let document = serde_json::json!({"source":source, "collected_at":Utc::now().to_rfc3339(),
        "response_sha256":hex::encode(Sha256::digest(raw.as_bytes())),
        "raw_response":raw, "request":request, "headers":headers});
    let bytes = serde_json::to_string(&document)?;
    let id = hex::encode(Sha256::digest(bytes.as_bytes()));
    crate::backfill_util::write_atomic(
        &store_dir(root)
            .join("halt-evidence")
            .join(format!("{id}.json")),
        &bytes,
    )?;
    Ok(id)
}
fn date(raw: &str) -> Result<String> {
    let parsed = chrono::NaiveDate::parse_from_str(raw, "%Y%m%d")?;
    anyhow::ensure!(
        parsed.format("%Y%m%d").to_string() == raw,
        "invalid halt date"
    );
    Ok(parsed.to_string())
}

// Parse the entire list or none: a malformed page must never turn absence into
// a negative result. Both body CTS and transport continuation belong to LS.
pub(super) fn ls_page(payload: &Value, entries: &mut BTreeMap<String, Interval>) -> Result<String> {
    anyhow::ensure!(payload["rsp_cd"] == "00000", "t1405 provider failure");
    let cursor = payload["t1405OutBlock"]["cts_shcode"]
        .as_str()
        .context("missing t1405 CTS")?
        .trim();
    for row in payload["t1405OutBlock1"]
        .as_array()
        .context("missing t1405 rows")?
    {
        let symbol = row["shcode"]
            .as_str()
            .context("missing halt symbol")?
            .trim();
        anyhow::ensure!(
            symbol.len() == 6 && symbol.bytes().all(|c| c.is_ascii_alphanumeric()),
            "invalid halt symbol"
        );
        let start = date(
            row["date"]
                .as_str()
                .context("missing designation date")?
                .trim(),
        )?;
        let end = row["edate"]
            .as_str()
            .context("missing release date")?
            .trim();
        let end = if end.is_empty() {
            None
        } else {
            Some(date(end)?)
        };
        anyhow::ensure!(
            end.as_ref().is_none_or(|end| end >= &start),
            "invalid halt interval"
        );
        anyhow::ensure!(!entries.contains_key(symbol), "duplicate halt symbol");
        entries.insert(symbol.into(), Interval { start, end });
    }
    Ok(cursor.into())
}

pub(super) async fn collect_ls(state: &EngineState, snapshot: &mut Snapshot) -> Result<()> {
    let ls = state.ls_auth.as_ref().context("LS unavailable")?;
    let mut cursor = String::from(" ");
    let mut key = String::new();
    let mut seen = HashSet::new();
    for page in 0..128 {
        let request =
            serde_json::json!({"t1405InBlock":{"gubun":"0","jongchk":"2","cts_shcode":cursor}});
        let response = ls.halt_page(&request, &key, page > 0).await?;
        snapshot.proof_ids.push(evidence(
            &state.data_root,
            "ls:t1405",
            &response.raw_payload,
            request,
            serde_json::to_value(&response.headers)?,
        )?);
        anyhow::ensure!(
            response.status == 200 && response.result == "success",
            "t1405 transport failure"
        );
        let next = ls_page(
            &serde_json::from_str::<Value>(&response.raw_payload)?,
            &mut snapshot.entries,
        )?;
        let cont = response
            .headers
            .get("tr_cont")
            .map(|s| s.trim())
            .unwrap_or("");
        let next_key = response
            .headers
            .get("tr_cont_key")
            .map(|s| s.trim())
            .unwrap_or("");
        anyhow::ensure!(
            matches!(cont, "N" | "Y"),
            "missing t1405 continuation signal"
        );
        if cont == "N" {
            anyhow::ensure!(next.is_empty(), "t1405 unfinished CTS");
            return Ok(());
        }
        anyhow::ensure!(
            !next.is_empty()
                && !next_key.is_empty()
                && seen.insert((next.clone(), next_key.to_string())),
            "invalid t1405 continuation"
        );
        cursor = next;
        key = next_key.into();
    }
    anyhow::bail!("t1405 page limit")
}

pub(super) async fn prepare(state: &EngineState, target: &str) -> Snapshot {
    let healthy = match &state.ls_auth {
        Some(ls) => ls.halt_key_health().await,
        None => Some(0),
    };
    let Some(healthy) = healthy else {
        // A timeout/restarting or older coordinator is not evidence of no LS
        // keys. Do not probe KIS or freeze its selection for the whole campaign.
        return Snapshot {
            source: "none".into(),
            reason: "ls_health_unverified".into(),
            date: target.into(),
            ..Default::default()
        };
    };
    // LS wins without probing KIS or minting an unnecessary token.
    let kis_ready = if healthy == 0 {
        match state
            .http
            .get(format!(
                "{}/internal/candle-ingestion/domestic-halt/ready",
                state.gateway_internal_url.trim_end_matches('/')
            ))
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await
        {
            Ok(response) if response.status().is_success() => response
                .json::<Value>()
                .await
                .is_ok_and(|v| v["ready"] == true),
            _ => false,
        }
    } else {
        false
    };
    let (source, reason) = select(healthy, kis_ready);
    let mut s = Snapshot {
        source: source.into(),
        reason: reason.into(),
        date: target.into(),
        ..Default::default()
    };
    if Utc::now()
        .with_timezone(&crate::util::kst_offset())
        .date_naive()
        .to_string()
        != target
    {
        s.reason = "status_date_unverified".into();
    } else if source == "ls" {
        if tokio::time::timeout(
            std::time::Duration::from_secs(150),
            collect_ls(state, &mut s),
        )
        .await
        .is_ok_and(|r| r.is_ok())
            && Utc::now()
                .with_timezone(&crate::util::kst_offset())
                .date_naive()
                .to_string()
                == target
        {
            s.complete = true;
        } else {
            s.entries.clear();
            s.reason = "selected_ls_failed_unverified".into();
        }
    } else {
        s.complete = source == "kis";
    }
    s
}

// Only an unknown health observation can reselect. A selected provider's
// evidence failure remains fail-closed and cannot trigger a provider switch.
pub(super) fn selection_pending(p: &UpdateProgress) -> bool {
    p.halt
        .as_ref()
        .is_some_and(|s| s.reason == "ls_health_unverified")
}

pub(super) async fn refresh_selection<E: UpdateExecutor>(
    root: &str,
    p: &mut UpdateProgress,
    e: &mut E,
) -> Result<()> {
    if !selection_pending(p) {
        p.halt = Some(Snapshot {
            date: p.target_date.clone(),
            reason: "initialization_interrupted_unverified".into(),
            ..Default::default()
        });
        save_update_progress(root, p)?;
    }
    // Unknown health is already a durable fail-closed state. Re-observe without
    // projecting/serializing the full campaign every MK-2 idle tick. If this
    // read-only preparation is interrupted, restart can safely observe again.
    let next = e.prepare_halt(&p.target_date).await;
    if next != p.halt {
        p.halt = next;
        save_update_progress(root, p)?;
    }
    Ok(())
}

pub(super) fn applicable(p: &UpdateProgress, task: &UpdateTask) -> bool {
    task.venue == "krx"
        && matches!(task.period.as_str(), "D" | "1m")
        && task.catch_up.is_none()
        && task_target_date(p, task) == p.target_date
        && p.halt.as_ref().is_some_and(|s| s.date == p.target_date)
}
pub(super) fn ls_check(s: &Snapshot, symbol: &str) -> Check {
    let status = if !s.complete {
        "unverified"
    } else if s
        .entries
        .get(symbol)
        .is_some_and(|i| i.start <= s.date && i.end.as_ref().is_none_or(|end| s.date < *end))
    {
        "halted"
    } else {
        "not_halted"
    };
    Check {
        status: status.into(),
        proof_ids: s.proof_ids.clone(),
        attempts: 0,
    }
}
pub(super) fn kis_check(payload: &Value) -> Result<&'static str> {
    anyhow::ensure!(payload["rt_cd"] == "0", "KIS status failure");
    let out = &payload["output"];
    let code = out["iscd_stat_cls_code"]
        .as_str()
        .context("missing KIS status")?;
    let temp = out["temp_stop_yn"]
        .as_str()
        .context("missing temporary halt")?;
    let sltr = out["sltr_yn"]
        .as_str()
        .context("missing liquidation status")?;
    anyhow::ensure!(
        code.len() == 2
            && code.bytes().all(|b| b.is_ascii_digit())
            && matches!(temp, "Y" | "N")
            && matches!(sltr, "Y" | "N"),
        "invalid KIS status fields"
    );
    Ok(if code == "58" || temp == "Y" {
        "halted"
    } else if sltr == "Y" {
        "liquidation"
    } else {
        "not_halted"
    })
}
pub(super) async fn query_kis(state: &EngineState, symbol: &str, target: &str) -> Result<Check> {
    anyhow::ensure!(
        Utc::now()
            .with_timezone(&crate::util::kst_offset())
            .date_naive()
            .to_string()
            == target,
        "KIS current status cannot prove past target"
    );
    let envelope: Value = state
        .http
        .get(format!(
            "{}/internal/candle-ingestion/domestic-halt/{}",
            state.gateway_internal_url.trim_end_matches('/'),
            symbol
        ))
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let raw = envelope["raw_response"]
        .as_str()
        .context("missing KIS raw status")?;
    anyhow::ensure!(
        envelope["response_sha256"] == hex::encode(Sha256::digest(raw.as_bytes())),
        "KIS status hash mismatch"
    );
    let proof = evidence(
        &state.data_root,
        "kis:FHKST01010100",
        raw,
        envelope["request"].clone(),
        Value::Null,
    )?;
    let status = kis_check(&serde_json::from_str::<Value>(raw)?)?;
    Ok(Check {
        status: status.into(),
        proof_ids: vec![proof],
        attempts: 1,
    })
}

// Persist reservation before the one physical status send; a crash spends it.
// The status read and candle sends share a hard ceiling of three per coordinate.
pub(super) async fn check_empty<E: UpdateExecutor>(
    root: &str,
    p: &mut UpdateProgress,
    task: &UpdateTask,
    e: &mut E,
) -> Result<bool> {
    if !applicable(p, task) || e.target_row_stored(root, task, task_target_date(p, task)) {
        return Ok(false);
    }
    let id = coordinate_id(p, task);
    let snapshot = p.halt.as_ref().expect("applicable").clone();
    // On the designation day, earlier real trades may arrive late. Preserve
    // the ordinary provider-empty LS retry budget before declaring no target.
    if snapshot.source == "ls"
        && snapshot
            .entries
            .get(&task.code)
            .is_some_and(|i| i.start == snapshot.date)
        && p.coordinates[&id].kis_attempts < kis_attempt_limit(UpdateErrorKind::Deterministic)
    {
        return Ok(false);
    }
    if p.coordinates[&id].halt.status.is_empty()
        || (p.coordinates[&id].halt.status == "unverified"
            && p.coordinates[&id].halt.attempts == 0
            && snapshot.complete)
    {
        let check = if snapshot.source == "ls" {
            ls_check(&snapshot, &task.code)
        } else if snapshot.source == "kis"
            && task.period == "D"
            && snapshot.complete
            && p.coordinates[&id].kis_attempts < 3
        {
            p.coordinates.get_mut(&id).unwrap().halt = Check {
                status: "unverified".into(),
                attempts: 1,
                ..Default::default()
            };
            save_update_progress(root, p)?;
            e.halt_status(&task.code, &snapshot.date)
                .await
                .unwrap_or(Check {
                    status: "unverified".into(),
                    attempts: 1,
                    ..Default::default()
                })
        } else {
            Check {
                status: "unverified".into(),
                ..Default::default()
            }
        };
        p.coordinates.get_mut(&id).unwrap().halt = check;
        save_update_progress(root, p)?;
    }
    let check = p.coordinates[&id].halt.clone();
    if check.status == "halted" {
        settle_task(
            p,
            task,
            UpdateCoverageState::NotExpected,
            &snapshot.source,
            &check.proof_ids,
            &Utc::now().to_rfc3339(),
        );
        return Ok(true);
    }
    let label = match check.status.as_str() {
        "not_halted" => "정지 아님·봉 없음",
        "liquidation" => "정리매매·봉 없음(진단 전용)",
        _ => "정지 미확인·봉 없음",
    };
    tracing::warn!(coordinate=%task.key, halt_status=%check.status, diagnostic=label, "HALT-1 missing candle");
    Ok(false)
}

pub(super) fn empty_outcome(
    enabled: bool,
    p: &UpdateProgress,
    task: &UpdateTask,
    outcome: std::result::Result<UpdateProviderSuccess, UpdateAttemptError>,
) -> std::result::Result<UpdateProviderSuccess, UpdateAttemptError> {
    if enabled && applicable(p, task) {
        if let Ok(UpdateProviderSuccess::NoTradeProved { proof_ids }) = outcome {
            return Err(UpdateAttemptError {
                kind: UpdateErrorKind::Deterministic,
                error_class: "provider_empty".into(),
                message: "empty candle response without halt evidence".into(),
                retry_after_secs: None,
                proof_ids,
                basis_change: None,
            });
        }
    }
    outcome
}

// Only a HALT-1 daily primary attempt can defer an empty target before merge.
// Existing price-basis guards still run unchanged for every actual target row.
tokio::task_local! { static TARGET_CHECK: bool; }
pub(super) async fn provider_scope<F: Future>(enabled: bool, future: F) -> F::Output {
    TARGET_CHECK.scope(enabled, future).await
}
pub(super) fn missing_target(rows: &[Candle], target: &str) -> bool {
    TARGET_CHECK.try_with(|enabled| *enabled).unwrap_or(false)
        && !rows.iter().any(|row| {
            DateTime::from_timestamp(row.ts, 0)
                .is_some_and(|at| at.format("%Y-%m-%d").to_string() == target)
        })
}
