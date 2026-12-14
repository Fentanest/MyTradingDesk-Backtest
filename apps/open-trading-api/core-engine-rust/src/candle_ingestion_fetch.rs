//! Checked provider adapters for the Track E candle queue.
//!
//! Each invocation fetches at most one provider page and returns its durable
//! cursor. Re-dispatch continues from that cursor, keeping rate leases and file
//! writes outside one another. Domestic timestamps use KST, t3518 uses ET via
//! the established parser, and CME charts use America/Chicago including DST.
//! Inferring a KRX future code was rejected: t9943 resolves it before chart use.
//! KIS `FHKBJ773701C0` live evidence on 2026-09-02 also proved that its current
//! no-trade row has open/high/low/volume zero while `bond_prpr` carries the last
//! price. That exact raw row is a typed skip; coercing it into a candle was
//! rejected because it would manufacture a market bar.
//! V1a's 17 classified t3518 source defects are repaired only when the full raw
//! JSON equals the checked contract entry. A changed/corrected LS row falls
//! through untouched; an unlisted invalid row reaches the strict integrity gate.
//! N1 replaces the old `complete: bool` with an outcome that can only carry
//! completion alongside an explicit provider end proof. A missing or stationary
//! cursor after a non-empty page is a typed fetch error, never history exhaustion.
//! Every accepted provider response is hashed from the exact relayed bytes; the
//! queue stores those bytes content-addressed and retains them until an explicit
//! operator purge (there is no automatic retention cleanup).
//! N1 E index refreshes always start at the latest page and stop only when that
//! page meets the exact canonical `store_to` timestamp. Reusing an old terminal
//! cursor or treating an absent/stalled cursor as the store boundary was rejected:
//! neither proves that the missing tail has joined the existing series.
//! N14-D routes confirmed equity W/M/Y pages through the shared durable weekend
//! admission while D/minute pages remain independent and non-blocking.

use anyhow::{anyhow, Context, Result};
use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc, Weekday};
use chrono_tz::{America::Chicago, America::New_York, Asia::Seoul};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::candle::Candle;
use crate::candle_ingestion::{
    EndProof, FetchError, FetchOutcome, FetchedSeed, IngestionRequest, ProviderProof,
};
use crate::candle_integrity::{
    ProviderRepairKind, ProviderRowRepair, ProviderRowSkip, ProviderSkipKind,
};
use crate::state::EngineState;

pub(super) async fn fetch(
    state: &EngineState,
    request: &IngestionRequest,
) -> std::result::Result<FetchOutcome<FetchedSeed>, FetchError> {
    match request.key.asset.as_str() {
        "equity_kr" => fetch_domestic_equity(state, request).await,
        "equity_us" => fetch_overseas_equity(state, request).await,
        "index_kr" => fetch_domestic_index(state, request).await,
        "index_us" => fetch_overseas_index(state, request).await,
        "derivative_kr" => fetch_domestic_derivative(state, request).await,
        "derivative_overseas" => fetch_overseas_derivative(state, request).await,
        "bond_security" => fetch_bond_security(state, request).await,
        // P1 (2026-10-22): the only bond-yield source was the Toss market
        // indicator chart, which the candle project cannot call (no Toss key,
        // not in the broker direct-call allow-list). Fail explicitly.
        "bond_yield_indicator" => {
            Err(anyhow!(crate::candle_ingestion::BOND_YIELD_PROVIDER_UNAVAILABLE).into())
        }
        other => Err(anyhow!("unsupported ingestion asset {other}").into()),
    }
}

fn ls(state: &EngineState) -> Result<&crate::ls_rest::LsAuth> {
    state
        .ls_auth
        .as_ref()
        .ok_or_else(|| anyhow!("LS ingestion principal unavailable"))
}

async fn weekend_period_admission(
    state: &EngineState,
    request: &IngestionRequest,
    venue: &str,
    start: &str,
    end: &str,
) -> Result<Option<crate::weekend_period_queue::PeriodAdmission>> {
    if !matches!(request.key.timeframe.as_str(), "W" | "M" | "Y") {
        return Ok(None);
    }
    if request.key.asset == "equity"
        && crate::weekend_period_queue::domestic_daily_period(
            &request.key.market,
            venue,
            &request.key.timeframe,
        )
    {
        return Ok(None);
    }
    let ls = ls(state)?;
    let capability = ls.weekend_transport_capability().await;
    let physical_ts = NaiveDate::parse_from_str(end, "%Y%m%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|instant| instant.and_utc().timestamp());
    let bucket_id = crate::weekend_period_queue::logical_bucket_id(&request.key.timeframe, end);
    crate::weekend_period_queue::admit_confirmed_period(
        &state.data_root,
        &request.key.market,
        venue,
        &request.key.symbol,
        &request.key.timeframe,
        &bucket_id,
        end,
        physical_ts,
        &format!("{}:{start}:{end}", request.key.market),
        &format!(
            "{}:{}:{}",
            request.key.asset, request.source, request.request_source
        ),
        &request.checkpoint.cursor,
        &request.request_id,
        capability,
    )
}

fn attach_weekend_admission<T>(
    mut outcome: FetchOutcome<T>,
    admission: Option<crate::weekend_period_queue::PeriodAdmission>,
) -> FetchOutcome<T> {
    let proof = match &mut outcome {
        FetchOutcome::Complete { proof, .. }
        | FetchOutcome::NoData { proof, .. }
        | FetchOutcome::Partial { proof, .. } => proof,
    };
    proof.weekend_admission = admission;
    outcome
}

fn isolate_weekend_fetch_error(
    mut error: FetchError,
    admission: Option<&crate::weekend_period_queue::PeriodAdmission>,
) -> FetchError {
    if let Some(admission) = admission {
        if let Some(proof) = error.proof.as_mut() {
            proof.weekend_admission = Some(admission.clone());
        }
    }
    error
}

fn date_floor_at(days: u32, clock: MarketClock) -> String {
    (market_date(clock) - chrono::Duration::days(days as i64))
        .format("%Y%m%d")
        .to_string()
}

fn today_at(clock: MarketClock) -> String {
    match clock {
        MarketClock::Kst => crate::util::today_kst_yyyymmdd(),
        _ => market_date(clock).format("%Y%m%d").to_string(),
    }
}

fn market_date(clock: MarketClock) -> NaiveDate {
    match clock {
        MarketClock::Kst => Utc::now().with_timezone(&Seoul).date_naive(),
        MarketClock::NewYork => Utc::now().with_timezone(&New_York).date_naive(),
        MarketClock::Chicago => Utc::now().with_timezone(&Chicago).date_naive(),
    }
}

fn cursor_pair(cursor: &str) -> (&str, &str) {
    cursor.split_once(':').unwrap_or((cursor, ""))
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
}

fn num(value: &Value, keys: &[&str]) -> f64 {
    keys.iter()
        .find_map(|key| match value.get(*key) {
            Some(Value::String(value)) => value.trim().parse::<f64>().ok(),
            Some(Value::Number(value)) => value.as_f64(),
            _ => None,
        })
        .unwrap_or(0.0)
}

const T3518_REPAIR_CONTRACT: &str = include_str!("../../contracts/index-us-t3518-repairs.json");

#[derive(Deserialize)]
struct T3518RepairContract {
    schema_version: u32,
    repairs: Vec<T3518Repair>,
}

#[derive(Deserialize)]
struct T3518Repair {
    evidence_id: String,
    asset: String,
    source: String,
    kind: String,
    symbol: String,
    timeframe: String,
    timestamp: i64,
    classification: String,
    ls_raw_sha256: String,
    ls_raw: Value,
    replacement: T3518Replacement,
}

#[derive(Deserialize)]
struct T3518Replacement {
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
}

fn canonical_json_sha256(value: &Value) -> Result<String> {
    let encoded = serde_json::to_vec(value).context("serialize raw t3518 evidence")?;
    Ok(hex::encode(Sha256::digest(encoded)))
}

fn apply_t3518_classified_repairs(
    symbol: &str,
    timeframe: &str,
    payload: &Value,
    rows: &mut [Candle],
) -> Result<Vec<ProviderRowRepair>> {
    if !matches!(timeframe, "D" | "W" | "M") {
        return Ok(Vec::new());
    }
    let contract: T3518RepairContract = serde_json::from_str(T3518_REPAIR_CONTRACT)
        .context("parse checked t3518 repair contract")?;
    if contract.schema_version != 1 {
        return Err(anyhow!("unsupported t3518 repair contract schema"));
    }
    let raw_rows = payload
        .get("t3518OutBlock1")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut applied = Vec::new();
    for repair in contract
        .repairs
        .into_iter()
        .filter(|repair| repair.symbol == symbol && repair.timeframe == timeframe)
    {
        if repair.asset != "index_us"
            || repair.source != "ls:t3518"
            || repair.kind != "S"
            || repair.classification != "a_ls_source_contamination"
        {
            return Err(anyhow!("invalid t3518 repair contract scope"));
        }
        if canonical_json_sha256(&repair.ls_raw)? != repair.ls_raw_sha256 {
            return Err(anyhow!(
                "t3518 repair contract raw hash mismatch: {}",
                repair.evidence_id
            ));
        }
        let Some((raw_index, raw)) = raw_rows.iter().enumerate().find(|(_, raw)| {
            **raw == repair.ls_raw
                && canonical_json_sha256(raw).ok().as_deref() == Some(repair.ls_raw_sha256.as_str())
        }) else {
            continue;
        };
        let replacement = Candle::new(
            repair.timestamp,
            repair.replacement.open,
            repair.replacement.high,
            repair.replacement.low,
            repair.replacement.close,
            repair.replacement.volume,
        );
        if !crate::candle_integrity::violations(&[replacement]).is_empty() {
            return Err(anyhow!("invalid KIS replacement in {}", repair.evidence_id));
        }
        let Some(row) = rows.iter_mut().find(|row| row.ts == repair.timestamp) else {
            return Err(anyhow!(
                "t3518 repair raw matched but parsed timestamp is absent: {}",
                repair.evidence_id
            ));
        };
        *row = replacement;
        applied.push(ProviderRowRepair {
            index: raw_index,
            kind: ProviderRepairKind::IndependentProviderReplacement,
            evidence_id: repair.evidence_id,
            raw: raw.clone(),
            replacement,
        });
    }
    Ok(applied)
}

fn expected_out_blocks(tr: &str) -> Vec<String> {
    if tr == "t9943" {
        vec![format!("{tr}OutBlock")]
    } else {
        vec![format!("{tr}OutBlock"), format!("{tr}OutBlock1")]
    }
}

fn request_date(body: &Value, keys: &[&str]) -> String {
    body.as_object()
        .and_then(|root| root.values().find_map(Value::as_object))
        .and_then(|block| keys.iter().find_map(|key| block.get(*key)))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn request_hash(provider: &str, endpoint_tr: &str, body: &Value, cursor_before: &str) -> String {
    let canonical = json!({
        "provider": provider,
        "endpoint_tr": endpoint_tr,
        "body": body,
        "cursor_before": cursor_before,
    });
    hex::encode(Sha256::digest(
        serde_json::to_vec(&canonical).unwrap_or_default(),
    ))
}

fn ls_proof(
    request: &IngestionRequest,
    tr: &str,
    body: &Value,
    page: &crate::ls_rest::IngestionPage,
    cursor_after: &str,
) -> ProviderProof {
    let raw_payload = serde_json::from_str::<Value>(&page.raw_response).unwrap_or(Value::Null);
    let expected = expected_out_blocks(tr);
    let observed = expected
        .iter()
        .filter(|block| page.payload.get(block.as_str()).is_some())
        .cloned()
        .collect();
    let provider_code = if page.raw_response.contains("IGW40011") {
        "IGW40011".to_string()
    } else {
        text(&page.payload, "rsp_cd").to_string()
    };
    ProviderProof {
        provider: "ls".to_string(),
        endpoint_tr: tr.to_string(),
        request_date_start: request_date(body, &["sdate", "fromdt", "start_date"]),
        request_date_end: request_date(body, &["edate", "todt", "end_date"]),
        cursor_before: request.checkpoint.cursor.clone(),
        cursor_after: cursor_after.to_string(),
        tr_cont: page.tr_cont.clone(),
        tr_cont_key: page.tr_cont_key.clone(),
        expected_out_blocks: expected,
        observed_out_blocks: observed,
        http_status: page.http_status,
        provider_code,
        provider_message: if page.payload.is_null() {
            text(&raw_payload, "rsp_msg").to_string()
        } else {
            text(&page.payload, "rsp_msg").to_string()
        },
        response_at: if page.response_at.is_empty() {
            Utc::now().to_rfc3339()
        } else {
            page.response_at.clone()
        },
        request_hash: request_hash("ls", tr, body, &request.checkpoint.cursor),
        raw_response_ref: String::new(),
        response_hash: hex::encode(Sha256::digest(page.raw_response.as_bytes())),
        source_response_hash: String::new(),
        error_sample: String::new(),
        retry_count: page.retries,
        rows_written: 0,
        rows_quarantined: 0,
        partial_resume_cursor: String::new(),
        oldest_observed_date: String::new(),
        end_proof: None,
        raw_response: page.raw_response.clone(),
        weekend_admission: None,
    }
}

// `FetchError` deliberately owns the complete provider proof so the durable
// caller can persist an error without borrowing a page buffer. Boxing only these
// private return sites would add indirection without shrinking the shared type.
#[allow(clippy::result_large_err)]
fn checked_ls_outcome(
    request: &IngestionRequest,
    tr: &str,
    body: &Value,
    page: &crate::ls_rest::IngestionPage,
    cursor_after: String,
    data: FetchedSeed,
) -> std::result::Result<FetchOutcome<FetchedSeed>, FetchError> {
    let mut proof = ls_proof(request, tr, body, page, &cursor_after);
    let no_data = if request.request_source=="provider_bad_row_refetch" {
        page.payload.is_null() || page.payload[format!("{tr}OutBlock1")].as_array().is_some_and(Vec::is_empty)
    } else {data.rows.is_empty() && data.skipped_rows.is_empty()};
    if page.payload.is_null() {
        if proof.provider_code != "IGW40011" {
            return Err(FetchError {
                cause: format!("LS {tr} null response without provider no-data code"),
                proof: Some(proof),
            });
        }
    } else if !matches!(proof.provider_code.as_str(), "00000" | "00001" | "00136") {
        return Err(FetchError {
            cause: format!(
                "LS {tr} provider error {}: {}",
                proof.provider_code, proof.provider_message
            ),
            proof: Some(proof),
        });
    } else if !(tr == "t3518"
        && proof.provider_code == "00000"
        && proof.observed_out_blocks.is_empty()
        && no_data
        && proof.provider_message.contains("자료가 존재하지 않습니다"))
        && proof.observed_out_blocks.len() != proof.expected_out_blocks.len()
    {
        return Err(FetchError {
            cause: format!(
                "LS {tr} schema mismatch: expected {:?}, observed {:?}",
                proof.expected_out_blocks, proof.observed_out_blocks
            ),
            proof: Some(proof),
        });
    }
    if no_data {
        let end_proof = EndProof::ProviderNoData {
            provider_code: proof.provider_code.clone(),
        };
        if strip_continuation_key(&request.checkpoint.cursor).is_empty() {
            return Ok(FetchOutcome::NoData { proof, end_proof });
        }
        return Ok(FetchOutcome::Complete {
            rows: data,
            proof,
            end_proof,
        });
    }
    if page.tr_cont.trim().eq_ignore_ascii_case("N") {
        return Ok(FetchOutcome::Complete {
            rows: data,
            proof,
            end_proof: EndProof::TrContN,
        });
    }
    let cursor_value = strip_continuation_key(&cursor_after);
    let primary_cursor = cursor_value.split(':').next().unwrap_or_default();
    if crate::ls_rest::cursor_is_sentinel(primary_cursor) {
        return Ok(FetchOutcome::Complete {
            rows: data,
            proof,
            end_proof: EndProof::CursorSentinel {
                cursor: primary_cursor.to_string(),
            },
        });
    }
    let old_cursor = strip_continuation_key(&request.checkpoint.cursor);
    if cursor_value.is_empty() || cursor_value == old_cursor {
        let cause = if cursor_value.is_empty() {
            "cursor_missing"
        } else {
            "cursor_stalled"
        };
        proof.partial_resume_cursor = old_cursor.to_string();
        return Err(FetchError {
            cause: format!("LS {tr} {cause} after a non-empty page"),
            proof: Some(proof),
        });
    }
    proof.partial_resume_cursor = cursor_after.clone();
    Ok(FetchOutcome::Partial {
        rows: data,
        resume_cursor: cursor_after,
        cause: "provider_continuation".to_string(),
        proof,
    })
}

// Keep the same owned proof contract while range-finality is reclassified.
#[allow(clippy::result_large_err)]
fn complete_at_requested_range_floor(
    outcome: FetchOutcome<FetchedSeed>,
    required_start_date: Option<&str>,
    oldest_page_date: Option<&str>,
    checkpoint_oldest_date: Option<&str>,
    had_prior_cursor: bool,
) -> std::result::Result<FetchOutcome<FetchedSeed>, FetchError> {
    let Some(required_start_date) = required_start_date else {
        return Ok(outcome);
    };
    let oldest_observed_date = [oldest_page_date, checkpoint_oldest_date]
        .into_iter()
        .flatten()
        .filter(|date| !date.is_empty())
        .min();
    let outcome = match outcome {
        FetchOutcome::Complete {
            rows,
            mut proof,
            end_proof,
        } => {
            proof.oldest_observed_date = oldest_observed_date.unwrap_or_default().to_string();
            FetchOutcome::Complete {
                rows,
                proof,
                end_proof,
            }
        }
        FetchOutcome::NoData {
            mut proof,
            end_proof,
        } => {
            proof.oldest_observed_date = oldest_observed_date.unwrap_or_default().to_string();
            FetchOutcome::NoData { proof, end_proof }
        }
        FetchOutcome::Partial {
            rows,
            resume_cursor,
            cause,
            mut proof,
        } => {
            proof.oldest_observed_date = oldest_observed_date.unwrap_or_default().to_string();
            FetchOutcome::Partial {
                rows,
                resume_cursor,
                cause,
                proof,
            }
        }
    };
    if oldest_observed_date.is_some_and(|date| date > required_start_date)
        || (had_prior_cursor && oldest_observed_date.is_none())
    {
        return match outcome {
            FetchOutcome::Complete {
                rows: _,
                mut proof,
                end_proof,
            } => {
                proof.end_proof = Some(end_proof);
                Err(FetchError {
                    cause: format!(
                        "coverage_unattainable: provider ended at {} before requested {required_start_date}",
                        oldest_observed_date.unwrap_or("unknown")
                    ),
                    proof: Some(proof),
                })
            }
            FetchOutcome::NoData {
                mut proof,
                end_proof,
            } => {
                proof.end_proof = Some(end_proof);
                Err(FetchError {
                    cause: format!(
                        "coverage_unattainable: provider ended at {} before requested {required_start_date}",
                        oldest_observed_date.unwrap_or("unknown")
                    ),
                    proof: Some(proof),
                })
            }
            other => Ok(other),
        };
    }
    Ok(match (oldest_observed_date, outcome) {
        (
            Some(oldest_page_date),
            FetchOutcome::Partial {
                rows,
                mut proof,
                resume_cursor: _,
                cause: _,
            },
        ) if oldest_page_date <= required_start_date => {
            proof.partial_resume_cursor.clear();
            FetchOutcome::Complete {
                rows,
                proof,
                end_proof: EndProof::RequestedRangeCovered {
                    required_start_date: required_start_date.to_string(),
                    oldest_page_date: oldest_page_date.to_string(),
                },
            }
        }
        (_, other) => other,
    })
}

fn ls_raw_end_from_store_start(timestamp: i64, ncnt: u32) -> Option<i64> {
    timestamp.checked_add(i64::from(ncnt) * 60)
}

fn request_range_date(
    request: &IngestionRequest,
    timestamp: Option<i64>,
    clock: MarketClock,
) -> Option<String> {
    let shift = request.request_source == "provider_bad_row_refetch";
    request_range_date_shifted(request, timestamp, clock, shift)
}

/// `shift_to_raw_end`: US minute store labels (interval start) are converted to the LS
/// raw interval-end label before choosing the ET date, so a bar crossing midnight
/// (e.g. 1m 23:59 -> raw 00:00 next day) lands on the date LS actually reports.
fn request_range_date_shifted(
    request: &IngestionRequest,
    timestamp: Option<i64>,
    clock: MarketClock,
    shift_to_raw_end: bool,
) -> Option<String> {
    let mut timestamp = timestamp?;
    // `integrity_recollection` carries a calendar date encoded as UTC midnight
    // (`integrity_date_timestamp`), not a bar time: no raw-end shift, UTC date.
    let integrity = request.request_source == "integrity_recollection";
    if shift_to_raw_end && !integrity && request.key.asset == "equity_us" {
        if let Some(ncnt) = crate::candle_store::minute_ncnt(&request.key.timeframe) {
            timestamp = ls_raw_end_from_store_start(timestamp, ncnt)?;
        }
    }
    let instant = chrono::DateTime::from_timestamp(timestamp, 0)?;
    if integrity
        || (matches!(request.request_source.as_str(), "provider_bad_row_refetch" | "user_registration")
            && !request.key.timeframe.ends_with('m'))
    {
        return Some(instant.format("%Y%m%d").to_string());
    }
    Some(match clock {
        MarketClock::Kst => instant.with_timezone(&Seoul).format("%Y%m%d").to_string(),
        MarketClock::NewYork => instant
            .with_timezone(&New_York)
            .format("%Y%m%d")
            .to_string(),
        MarketClock::Chicago => instant.with_timezone(&Chicago).format("%Y%m%d").to_string(),
    })
}

pub(crate) fn equity_request_dates(
    request: &IngestionRequest,
    clock: MarketClock,
) -> (String, String) {
    let refetch = request.request_source == "provider_bad_row_refetch";
    let start = request_range_date_shifted(request, request.required_start_ts, clock, refetch)
        .unwrap_or_else(|| date_floor_at(request.seed_depth_days, clock));
    // `required_end_ts` is a stored interval start for every source, so the raw
    // end label shift applies regardless of `request_source`.
    let end = request_range_date_shifted(request, request.required_end_ts, clock, true)
        .unwrap_or_else(|| today_at(clock));
    (start, end)
}

async fn fetch_domestic_equity(
    state: &EngineState,
    request: &IngestionRequest,
) -> std::result::Result<FetchOutcome<FetchedSeed>, FetchError> {
    crate::candle_store::kis_pages::fetch_queue(state, request).await
}

async fn fetch_overseas_equity(
    state: &EngineState,
    request: &IngestionRequest,
) -> std::result::Result<FetchOutcome<FetchedSeed>, FetchError> {
    let old_cursor = strip_continuation_key(request.checkpoint.cursor.trim());
    let (cts_date, cts_aux) = cursor_pair(old_cursor);
    let refetch = request.request_source == "provider_bad_row_refetch";
    let (required_start, end) = equity_request_dates(request, MarketClock::NewYork);
    let minute = request.key.timeframe.ends_with('m');
    let start = if (refetch || minute) && required_start == end {
        crate::us_session::shift_yyyymmdd(&required_start, -1) // Equal dates mean unbounded history to LS.
    } else {
        required_start.clone()
    };
    let exchange = crate::us_candle_store::exchcd_for_symbol(&state.data_root, &request.key.symbol)
        .ok_or_else(|| anyhow!("US symbol is absent from canonical universe"))?;
    let (tr, body) = if minute {
        let minutes = request
            .key
            .timeframe
            .trim_end_matches('m')
            .parse::<u32>()
            .map_err(anyhow::Error::from)?;
        (
            "g3203",
            json!({"g3203InBlock": {
                "delaygb": "R",
                "keysymbol": format!("{}{}", exchange, request.key.symbol),
                "exchcd": exchange,
                "symbol": request.key.symbol,
                "ncnt": minutes,
                "qrycnt": crate::ls_rest::OVERSEAS_CHART_PAGE_ROWS,
                "comp_yn": "N",
                "sdate": start,
                "edate": end,
                "cts_date": cts_date,
                "cts_time": cts_aux,
            }}),
        )
    } else {
        (
            "g3204",
            json!({"g3204InBlock": {
                "sujung": "Y",
                "delaygb": "R",
                "keysymbol": format!("{}{}", exchange, request.key.symbol),
                "exchcd": exchange,
                "symbol": request.key.symbol,
                "gubun": crate::ls_rest::ls_period_gubun(&request.key.timeframe),
                "qrycnt": crate::ls_rest::OVERSEAS_CHART_PAGE_ROWS,
                "comp_yn": "N",
                "sdate": start,
                "edate": end,
                "cts_date": cts_date,
                "cts_info": cts_aux,
            }}),
        )
    };
    let admission = weekend_period_admission(state, request, &exchange, &start, &end).await?;
    state.candle_ingestion.reserve_badrow_call(&request.request_id,Utc::now())?;
    let send=async {match admission.as_ref() {
        Some(admission) => {
            ls(state)?
                .call_ingestion_page_windowed(
                    tr,
                    body.clone(),
                    &page_continuation_key(request),
                    !old_cursor.is_empty(),
                    admission.transport_window(),
                )
                .await
        }
        None => {
            let continuation = page_continuation_key(request);
            let fetch = ls(state)?.call_ingestion_page(
                tr,
                body.clone(),
                &continuation,
                !old_cursor.is_empty(),
            );
            // Same signed, task-local exception as canonical fetch_daily.
            // N1 indices, UC-3 and minute/D requests do not acquire this scope.
            if request.key.market == "us"
                && matches!(exchange.as_str(), "81" | "82")
                && matches!(request.key.timeframe.as_str(), "W" | "M" | "Y")
            {
                crate::ls_coordinator::us_equity_period_scope(fetch).await
            } else {
                fetch.await
            }
        }
    }};
    let page_result = if refetch {
        // The durable pending page retains the typed proof below. Keep the
        // transport's generic capture local so live and replay attribute the same proof.
        crate::candle_provenance::scope(crate::ls_rest::single_send_scope(send)).await
    } else {
        send.await
    };
    let page = match page_result {
        Ok(page) => page,
        Err(error) => {
            if let Some(admission) = &admission {
                let _ = admission.retry(Utc::now().timestamp(), "ingestion_transport_failed");
            }
            return Err(error.into());
        }
    };
    let mut provider_rows = if minute {
        crate::ls_rest::parse_g3203_candles(&page.payload)
    } else {
        crate::ls_rest::parse_g3204_candles(&page.payload)
    };
    // Exact refetch coverage uses the raw provider date. Relabeling midnight
    // shifts the stored candle to the previous ET date.
    let oldest_refetch_date = if refetch && minute {
        provider_rows.iter().map(|row| &row.local_date).filter(|date| !date.is_empty()).min().cloned()
    } else {
        None
    };
    if minute {
        let minutes = request
            .key
            .timeframe
            .trim_end_matches('m')
            .parse::<u32>()
            .map_err(anyhow::Error::from)?;
        crate::ls_overseas_chart::relabel_minute_bars_to_interval_start(
            &mut provider_rows,
            minutes,
        );
    }
    let oldest_page_date = oldest_refetch_date.or_else(|| provider_rows
        .iter()
        .map(|row| &row.local_date)
        .filter(|date| !date.is_empty())
        .min()
        .cloned());
    let mut rows = crate::us_candle_store::settled_store_bars(
        &provider_rows,
        &request.key.timeframe,
        Utc::now().timestamp(),
    );
    if refetch {
        rows.retain(|row|Some(row.ts)==request.required_end_ts);
    }
    let block_name = format!("{tr}OutBlock");
    let block = page.payload.get(&block_name).unwrap_or(&Value::Null);
    let next = format!(
        "{}:{}",
        text(block, "cts_date"),
        text(block, if minute { "cts_time" } else { "cts_info" })
    )
    .trim_matches(':')
    .to_string();
    let outcome = checked_ls_outcome(
        request,
        tr,
        &body,
        &page,
        encode_cursor(&next, &page.tr_cont_key),
        FetchedSeed {
            rows,
            skipped_rows: Vec::new(),
            repaired_rows: Vec::new(),
            raw_rows: Vec::new(),
            resolved_symbol: request.key.symbol.clone(),
        },
    )
    .map_err(|error| isolate_weekend_fetch_error(error, admission.as_ref()))?;
    if refetch && provider_rows.iter().any(|row|Some(row.ts)==request.required_end_ts) {
        // This server-owned request covers one exact provider label, not the
        // auxiliary date padding used to avoid LS's equal-date unbounded query.
        let outcome=match outcome {
            FetchOutcome::Partial{rows,mut proof,..}=>{
                proof.partial_resume_cursor.clear();
                FetchOutcome::Complete{rows,proof,end_proof:EndProof::RequestedRangeCovered{
                    required_start_date:required_start.clone(),
                    oldest_page_date:oldest_page_date.clone().unwrap(),
                }}
            }
            other=>other,
        };
        return Ok(attach_weekend_admission(outcome,admission));
    }
    // A terminal response only needs to reach the target date. A partial page
    // on that date can still be followed by the exact time on the next page.
    let range_floor = if (refetch || minute) && !matches!(outcome, FetchOutcome::Partial { .. }) {
        &required_start
    } else {
        &start
    };
    let outcome = complete_at_requested_range_floor(
        outcome,
        Some(range_floor),
        oldest_page_date.as_deref(),
        Some(&request.checkpoint.oldest_provider_date),
        !old_cursor.is_empty(),
    )
    .map_err(|error| isolate_weekend_fetch_error(error, admission.as_ref()))?;
    Ok(attach_weekend_admission(outcome, admission))
}

pub(super) fn complete_at_incremental_store_boundary(
    request: &IngestionRequest,
    outcome: FetchOutcome<FetchedSeed>,
    store_to: Option<i64>,
) -> FetchOutcome<FetchedSeed> {
    let Some(store_to) = store_to else {
        return outcome;
    };
    let matches_boundary = |timestamp: i64| {
        if request.key.timeframe.ends_with('m') {
            // Pages descend newest -> oldest. Reaching the canonical tail or
            // any older bar proves the missing tail has joined the store.
            timestamp <= store_to
        } else if request.key.asset == "index_kr"
            && matches!(request.key.timeframe.as_str(), "W" | "M" | "Y")
        {
            let bucket = |ts| chrono::DateTime::from_timestamp(ts, 0)
                .map(|d| index_bucket_start(&request.key.timeframe, d.date_naive()));
            bucket(timestamp) == bucket(store_to)
        } else {
            crate::candle_store::normalize_daily_ts(timestamp)
                == crate::candle_store::normalize_daily_ts(store_to)
        }
    };
    match outcome {
        FetchOutcome::Partial {
            rows,
            mut proof,
            resume_cursor,
            cause,
        } => {
            let matching_page_timestamp = if request.key.timeframe.ends_with('m') {
                rows.rows
                    .iter()
                    .map(|row| row.ts)
                    .filter(|timestamp| matches_boundary(*timestamp))
                    .max()
            } else {
                rows.rows
                    .iter()
                    .find(|row| matches_boundary(row.ts))
                    .map(|row| row.ts)
            };
            let Some(matching_page_timestamp) = matching_page_timestamp else {
                return FetchOutcome::Partial {
                    rows,
                    resume_cursor,
                    cause,
                    proof,
                };
            };
            proof.partial_resume_cursor.clear();
            FetchOutcome::Complete {
                rows,
                proof,
                end_proof: EndProof::StoreBoundaryReached {
                    store_to_timestamp: store_to,
                    matching_page_timestamp,
                },
            }
        }
        other => other,
    }
}

// U16 keeps store identifiers stable; only the private provider identifier changes.
pub(crate) fn kis_index_code(symbol: &str) -> Result<&'static str> {
    match symbol {
        "001" => Ok("0001"),
        "301" => Ok("1001"),
        "101" => Ok("2001"),
        _ => Err(anyhow!("unsupported domestic index {symbol}")),
    }
}

// Whole calendar buckets prevent a range-aggregating provider from returning
// a silently truncated W/M/Y candle. The floor's partial bucket is excluded.
pub(crate) fn index_bucket_start(period: &str, date: NaiveDate) -> NaiveDate {
    match period {
        "W" => date - chrono::Duration::days(i64::from(date.weekday().num_days_from_monday())),
        "M" => date.with_day(1).unwrap(),
        "Y" => NaiveDate::from_ymd_opt(date.year(), 1, 1).unwrap(),
        _ => date,
    }
}

pub(crate) fn index_next_bucket(period: &str, start: NaiveDate) -> NaiveDate {
    match period {
        "W" => start + chrono::Duration::weeks(1),
        "M" => start.checked_add_months(chrono::Months::new(1)).unwrap(),
        "Y" => start.checked_add_months(chrono::Months::new(12)).unwrap(),
        _ => start.succ_opt().unwrap(),
    }
}

/// A minute bar is complete only once its interval end has been reached.
/// `bar_start + minutes == now` is complete; a bar still forming is excluded.
pub(crate) fn is_intraday_bar_completed(bar_start_ts: i64, minutes: i64, now_ts: i64) -> bool {
    minutes > 0 && bar_start_ts.saturating_add(minutes.saturating_mul(60)) <= now_ts
}

/// Parse KIS `FHKUP03500200` index minute rows into KST interval-start epochs,
/// dropping the still-forming bar and returning rows in ascending time order.
pub(crate) fn parse_domestic_index_minute_rows(
    raw_rows: &[Value],
    minutes: i64,
    now_ts: i64,
) -> Result<(Vec<Candle>, Vec<Value>)> {
    let mut rows = Vec::new();
    let mut accepted_raw = Vec::new();
    for raw_row in raw_rows {
        let local = NaiveDateTime::parse_from_str(
            &format!(
                "{}{}",
                text(raw_row, "stck_bsop_date"),
                text(raw_row, "stck_cntg_hour")
            ),
            "%Y%m%d%H%M%S",
        )?;
        let ts = Seoul
            .from_local_datetime(&local)
            .single()
            .context("invalid KIS index time")?
            .timestamp();
        if !is_intraday_bar_completed(ts, minutes, now_ts) {
            continue;
        }
        let number = |field| -> Result<f64> {
            let value = text(raw_row, field).replace(',', "").parse::<f64>()?;
            anyhow::ensure!(value.is_finite(), "nonfinite KIS index value");
            Ok(value)
        };
        rows.push(Candle::new(
            ts,
            number("bstp_nmix_oprc")?,
            number("bstp_nmix_hgpr")?,
            number("bstp_nmix_lwpr")?,
            number("bstp_nmix_prpr")?,
            number("cntg_vol")?,
        ));
        accepted_raw.push(raw_row.clone());
    }
    let mut paired: Vec<_> = rows.into_iter().zip(accepted_raw).collect();
    paired.sort_by_key(|(row, _)| row.ts);
    Ok(paired.into_iter().unzip())
}

/// LS overseas-index regular session in America/New_York local time.
/// LS minute labels are ET end times, so 09:30:00 through 16:00:00 is the
/// regular session and 16:01 onward is after-hours.
pub(crate) fn is_overseas_index_regular_session_ts(ts: i64) -> bool {
    let Some(utc) = chrono::DateTime::from_timestamp(ts, 0) else {
        return false;
    };
    let et = utc.with_timezone(&New_York);
    let et_secs = i64::from(et.hour()) * 3600 + i64::from(et.minute()) * 60 + i64::from(et.second());
    (9 * 3600 + 30 * 60..=16 * 3600).contains(&et_secs)
}

/// Drop forming and out-of-regular-session overseas-index minute bars from an
/// already parsed `t3518` page. The shared completion and session predicates
/// keep both index markets and the offline cleanup command identical.
pub(crate) fn filter_completed_overseas_index_intraday_rows(
    rows: &mut Vec<Candle>,
    minutes: i64,
    now_ts: i64,
) {
    rows.retain(|candle| {
        is_intraday_bar_completed(candle.ts, minutes, now_ts)
            && is_overseas_index_regular_session_ts(candle.ts)
    });
}

async fn fetch_domestic_index(
    state: &EngineState,
    request: &IngestionRequest,
) -> std::result::Result<FetchOutcome<FetchedSeed>, FetchError> {
    if request.key.market != "krx" {
        return Err(anyhow!("unsupported domestic index market").into());
    }
    let symbol = kis_index_code(&request.key.symbol)?;
    let period = request.key.timeframe.as_str();
    let minutes = if period.ends_with('m') {
        let n = period
            .trim_end_matches('m')
            .parse::<i64>()
            .map_err(anyhow::Error::from)?;
        if !(1..=240).contains(&n) {
            return Err(anyhow!("unsupported KIS index interval").into());
        }
        Some(n)
    } else {
        if !matches!(period, "D" | "W" | "M" | "Y") {
            return Err(anyhow!("unsupported KIS index period").into());
        }
        None
    };
    // A durable seed must retain its date range across midnight/restarts.
    // Explicit consumer bounds take precedence; unbounded seeds use their
    // immutable request creation day, not the clock of each dispatched page.
    let end = match request_range_date(request, request.required_end_ts, MarketClock::Kst) {
        Some(end) => end,
        None => chrono::DateTime::parse_from_rfc3339(&request.created_at)
            .map_err(anyhow::Error::from)?
            .with_timezone(&Seoul)
            .format("%Y%m%d")
            .to_string(),
    };
    let requested_end = NaiveDate::parse_from_str(&end, "%Y%m%d").map_err(anyhow::Error::from)?;
    let mut start = request_range_date(request, request.required_start_ts, MarketClock::Kst)
        .unwrap_or_else(|| {
            (requested_end - chrono::Duration::days(i64::from(request.seed_depth_days)))
                .format("%Y%m%d")
                .to_string()
        });
    let coordinate = format!("candle-store/index/krx/{period}/{}.csv", request.key.symbol);
    if crate::candle_store::period_reset::receiving(&state.data_root, &coordinate)?
        && request.required_start_ts.is_none()
    {
        start = "19850101".into();
    }
    let floor = NaiveDate::parse_from_str(&start, "%Y%m%d").map_err(anyhow::Error::from)?;
    let bucket_floor = index_bucket_start(period, floor);
    let floor = if bucket_floor < floor {
        index_next_bucket(period, bucket_floor)
    } else {
        floor
    };
    // Ask for the entire upper bucket and preserve received provider values.
    let window_end = index_next_bucket(period, index_bucket_start(period, requested_end))
        .pred_opt().unwrap();
    if floor > window_end {
        return Err(anyhow!("invalid KIS index date range").into());
    }
    // Prefix rejects an old LS cursor. No LS stage/cursor can complete a KIS walk.
    let cursor = request.checkpoint.cursor.trim();
    let page_end = if let Some(date) = cursor.strip_prefix("kis-index:") {
        NaiveDate::parse_from_str(date, "%Y%m%d").map_err(anyhow::Error::from)?
    } else {
        if !cursor.is_empty() {
            return Err(anyhow!("U16 legacy index cursor requires from-scratch restart").into());
        }
        window_end
    };
    if page_end < floor || page_end > window_end {
        return Err(anyhow!("invalid KIS index cursor range").into());
    }
    let latest_bucket = index_bucket_start(period, page_end);
    let earliest_bucket = match period {
        "W" => latest_bucket - chrono::Duration::weeks(48),
        "M" => latest_bucket.checked_sub_months(chrono::Months::new(48)).unwrap(),
        "Y" => latest_bucket.checked_sub_months(chrono::Months::new(48 * 12)).unwrap(),
        _ => page_end - chrono::Duration::days(48),
    };
    let page_start = floor.max(earliest_bucket);
    if matches!(period, "W" | "M" | "Y")
        && page_end != index_next_bucket(period, latest_bucket).pred_opt().unwrap()
    {
        return Err(anyhow!("invalid KIS index partial bucket cursor").into());
    }
    let mut query = vec![("period", period.to_string())];
    if minutes.is_some() {
        query.push(("past", "Y".into()));
    } else {
        query.push(("from", page_start.format("%Y%m%d").to_string()));
        query.push(("to", page_end.format("%Y%m%d").to_string()));
    }
    let url = format!(
        "{}/internal/candle-ingestion/domestic-index/{symbol}",
        state.gateway_internal_url.trim_end_matches('/')
    );
    let response = state
        .http
        .get(&url)
        .query(&query)
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(anyhow::Error::from)?;
    let status = response.status().as_u16();
    let raw = response.text().await.map_err(anyhow::Error::from)?;
    let envelope: Value = serde_json::from_str(&raw)?;
    let tr = if minutes.is_some() {
        "FHKUP03500200"
    } else {
        "FHKUP03500100"
    };
    let payload = &envelope["response"];
    let mut proof = gateway_proof(
        request,
        "kis",
        tr,
        &url,
        status,
        &raw,
        payload,
        vec!["output2".into()],
        if payload["output2"].is_array() {
            vec!["output2".into()]
        } else {
            vec![]
        },
        text(payload, "rt_cd"),
        text(payload, "msg1"),
        "",
    );
    proof.request_hash = request_hash(
        "kis",
        tr,
        &json!({"url":url,"query":query,"gateway_request":envelope["request"]}),
        cursor,
    );
    if minutes.is_none() {
        proof.request_date_start = page_start.format("%Y%m%d").to_string();
        proof.request_date_end = page_end.format("%Y%m%d").to_string();
    }
    let parsed = (|| -> Result<(Vec<Candle>, Vec<Value>)> {
        anyhow::ensure!(
            (200..300).contains(&status),
            "KIS index gateway status={status}"
        );
        let broker_raw = envelope["raw_response"]
            .as_str()
            .context("KIS index missing raw response")?;
        anyhow::ensure!(
            envelope["response_sha256"].as_str()
                == Some(crate::candle_csv::sha(broker_raw.as_bytes()).as_str()),
            "KIS index raw hash mismatch"
        );
        anyhow::ensure!(
            serde_json::from_str::<Value>(broker_raw)? == *payload,
            "KIS index raw payload mismatch"
        );
        anyhow::ensure!(
            text(payload, "rt_cd") == "0"
                && envelope["request"]["tr_id"] == tr
                && envelope["request"]["query"]["FID_INPUT_ISCD"] == symbol,
            "KIS index provider/identity mismatch"
        );
        anyhow::ensure!(
            text(&payload["output1"], "bstp_cls_code") == symbol,
            "KIS index response identity mismatch"
        );
        let raw_rows = payload["output2"]
            .as_array()
            .context("KIS index output2 missing")?;
        anyhow::ensure!(
            raw_rows.len()
                <= if minutes.is_some() {
                    102
                } else if period == "D" {
                    49
                } else {
                    50
                },
            "KIS index page exceeds official limit"
        );
        if let Some(n) = minutes {
            return parse_domestic_index_minute_rows(raw_rows, n, Utc::now().timestamp());
        }
        let mut rows = Vec::new();
        let mut accepted_raw = Vec::new();
        for raw_row in raw_rows {
            let date = NaiveDate::parse_from_str(text(raw_row, "stck_bsop_date"), "%Y%m%d")?;
            // Every accepted label belongs to a fully requested bucket.
            anyhow::ensure!(
                date <= page_end && date >= page_start,
                "KIS index date outside requested window"
            );
            let ts = date.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
            let number = |field| -> Result<f64> {
                let n = text(raw_row, field).replace(',', "").parse::<f64>()?;
                anyhow::ensure!(n.is_finite(), "nonfinite KIS index value");
                Ok(n)
            };
            rows.push(Candle::new(
                ts,
                number("bstp_nmix_oprc")?,
                number("bstp_nmix_hgpr")?,
                number("bstp_nmix_lwpr")?,
                number("bstp_nmix_prpr")?,
                number("acml_vol")?,
            ));
            accepted_raw.push(raw_row.clone());
        }
        let mut paired: Vec<_> = rows.into_iter().zip(accepted_raw).collect();
        paired.sort_by_key(|(row, _)| row.ts);
        Ok(paired.into_iter().unzip())
    })();
    let (rows, raw_rows) = parsed.map_err(|error| FetchError {
        cause: format!("{error:#}"),
        proof: Some(proof.clone()),
    })?;
    // Attribute accepted candles to the exact broker bytes, like stock pages.
    // Rejected envelopes above retain their gateway error evidence instead.
    proof.raw_response = envelope["raw_response"].as_str().unwrap().to_owned();
    proof.response_hash = crate::candle_csv::sha(proof.raw_response.as_bytes());
    proof.oldest_observed_date = rows
        .first()
        .and_then(|r| chrono::DateTime::from_timestamp(r.ts, 0))
        .map(|d| {
            if minutes.is_some() {
                d.with_timezone(&Seoul).format("%Y%m%d").to_string()
            } else {
                d.format("%Y%m%d").to_string()
            }
        })
        .unwrap_or_default();
    let data = FetchedSeed {
        rows,
        raw_rows,
        skipped_rows: vec![],
        repaired_rows: vec![],
        resolved_symbol: request.key.symbol.clone(),
    };
    if minutes.is_some() {
        proof.provider_message = "FHKUP03500200: past=Y, ETC=1, maximum 102, no continuation; historical extent/labels: P8 실측 이월".into();
        let end_proof = EndProof::KisIndexMinuteWindow {
            past_data_included: true,
            max_rows: 102,
            observed_rows: payload["output2"].as_array().map_or(0, Vec::len),
            first_timestamp: data.rows.first().map(|r| r.ts),
            last_timestamp: data.rows.last().map(|r| r.ts),
        };
        Ok(FetchOutcome::Complete {
            rows: data,
            proof,
            end_proof,
        })
    } else if page_start == floor {
        Ok(FetchOutcome::Complete {
            rows: data,
            proof,
            end_proof: EndProof::KisIndexDateWindows {
                required_start_date: start,
                required_end_date: end,
                final_window_end: page_end.format("%Y%m%d").to_string(),
                max_rows: 50,
            },
        })
    } else {
        let next = format!(
            "kis-index:{}",
            page_start.pred_opt().unwrap().format("%Y%m%d")
        );
        proof.cursor_after = next.clone();
        proof.partial_resume_cursor = next.clone();
        Ok(FetchOutcome::Partial {
            rows: data,
            proof,
            resume_cursor: next,
            cause: "KIS index bounded date windows (no tr_cont)".into(),
        })
    }
}

async fn fetch_overseas_index(
    state: &EngineState,
    request: &IngestionRequest,
) -> std::result::Result<FetchOutcome<FetchedSeed>, FetchError> {
    let old_cursor = request.checkpoint.cursor.trim();
    let (cts_date, cts_time) = cursor_pair(strip_continuation_key(old_cursor));
    let (jgbn, nmin) = crate::ls_rest::ls_overseas_index_query(&request.key.timeframe)
        .ok_or_else(|| anyhow!("unsupported t3518 timeframe"))?;
    let body = json!({"t3518InBlock": {
        "kind": "S", "symbol": request.key.symbol, "cnt": 500,
        "jgbn": jgbn, "nmin": nmin,
        "cts_date": cts_date, "cts_time": cts_time
    }});
    let target = request_range_date(request, request.required_end_ts, MarketClock::NewYork)
        .unwrap_or_else(|| today_at(MarketClock::NewYork));
    let admission = weekend_period_admission(state, request, "regular", &target, &target).await?;
    let page_result = match admission.as_ref() {
        Some(admission) => {
            ls(state)?
                .call_ingestion_page_windowed(
                    "t3518",
                    body.clone(),
                    &page_continuation_key(request),
                    !old_cursor.is_empty(),
                    admission.transport_window(),
                )
                .await
        }
        None => {
            ls(state)?
                .call_ingestion_page(
                    "t3518",
                    body.clone(),
                    &page_continuation_key(request),
                    !old_cursor.is_empty(),
                )
                .await
        }
    };
    let page = match page_result {
        Ok(page) => page,
        Err(error) => {
            if let Some(admission) = &admission {
                let _ = admission.retry(Utc::now().timestamp(), "ingestion_transport_failed");
            }
            return Err(error.into());
        }
    };
    let raw_rows = page
        .payload
        .get("t3518OutBlock1")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut rows = crate::ls_rest::parse_t3518_candles(&page.payload, &request.key.timeframe);
    let repaired_rows = apply_t3518_classified_repairs(
        &request.key.symbol,
        &request.key.timeframe,
        &page.payload,
        &mut rows,
    )?;
    if jgbn == "3" {
        filter_completed_overseas_index_intraday_rows(
            &mut rows,
            i64::from(nmin),
            Utc::now().timestamp(),
        );
    }
    let block = page.payload.get("t3518OutBlock").unwrap_or(&Value::Null);
    let next = format!("{}:{}", text(block, "cts_date"), text(block, "cts_time"))
        .trim_matches(':')
        .to_string();
    let outcome = checked_ls_outcome(
        request,
        "t3518",
        &body,
        &page,
        encode_cursor(&next, &page.tr_cont_key),
        FetchedSeed {
            rows,
            skipped_rows: Vec::new(),
            repaired_rows,
            raw_rows,
            resolved_symbol: request.key.symbol.clone(),
        },
    )
    .map_err(|error| isolate_weekend_fetch_error(error, admission.as_ref()))?;
    Ok(attach_weekend_admission(
        complete_at_incremental_store_boundary(
            request,
            outcome,
            if old_cursor.is_empty() || request.key.timeframe.ends_with('m') {
                crate::candle_ingestion::incremental_index_store_boundary_async(&state.data_root, request).await?
            } else {
                None
            },
        ),
        admission,
    ))
}

async fn fetch_domestic_derivative(
    state: &EngineState,
    request: &IngestionRequest,
) -> std::result::Result<FetchOutcome<FetchedSeed>, FetchError> {
    let resolved = if request.checkpoint.resolved_symbol.is_empty() {
        let master = ls(state)?
            .call_ingestion_page("t9943", json!({"t9943InBlock":{"gubun":""}}), "", false)
            .await?;
        master
            .payload
            .get("t9943OutBlock")
            .and_then(Value::as_array)
            .and_then(|rows| rows.first())
            .map(|row| text(row, "shcode").to_string())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| anyhow!("t9943 returned no KOSPI200 future contract"))?
    } else {
        request.checkpoint.resolved_symbol.clone()
    };
    let old_cursor = strip_continuation_key(&request.checkpoint.cursor);
    let (cts_date, cts_time) = cursor_pair(old_cursor);
    let (tr, body) = if request.key.timeframe.ends_with('m') {
        let minutes = request
            .key
            .timeframe
            .trim_end_matches('m')
            .parse::<u32>()
            .map_err(anyhow::Error::from)?;
        (
            "t8465",
            json!({"t8465InBlock": {
                "shcode": resolved, "ncnt": minutes, "qrycnt": 500, "nday": "0",
                "sdate": date_floor_at(request.seed_depth_days, MarketClock::Kst), "stime": "",
                "edate": today_at(MarketClock::Kst), "etime": "", "cts_date": cts_date,
                "cts_time": cts_time, "comp_yn": "N"
            }}),
        )
    } else {
        let gubun = match request.key.timeframe.as_str() {
            "W" => "3",
            "M" => "4",
            _ => "2",
        };
        (
            "t8466",
            json!({"t8466InBlock": {
                "shcode": resolved, "gubun": gubun, "qrycnt": 500,
                "sdate": date_floor_at(request.seed_depth_days, MarketClock::Kst),
                "edate": today_at(MarketClock::Kst),
                "cts_date": cts_date, "comp_yn": "N"
            }}),
        )
    };
    let page = ls(state)?
        .call_ingestion_page(
            tr,
            body.clone(),
            &page_continuation_key(request),
            !old_cursor.is_empty(),
        )
        .await?;
    let rows = parse_derivative_page(&page.payload, tr, &request.key.timeframe, MarketClock::Kst);
    let block = page
        .payload
        .get(format!("{tr}OutBlock"))
        .unwrap_or(&Value::Null);
    let next = if request.key.timeframe.ends_with('m') {
        format!("{}:{}", text(block, "cts_date"), text(block, "cts_time"))
    } else {
        text(block, "cts_date").to_string()
    };
    let next = next.trim_matches(':').to_string();
    checked_ls_outcome(
        request,
        tr,
        &body,
        &page,
        encode_cursor(&next, &page.tr_cont_key),
        FetchedSeed {
            rows,
            skipped_rows: Vec::new(),
            repaired_rows: Vec::new(),
            raw_rows: Vec::new(),
            resolved_symbol: resolved,
        },
    )
}

async fn fetch_overseas_derivative(
    state: &EngineState,
    request: &IngestionRequest,
) -> std::result::Result<FetchOutcome<FetchedSeed>, FetchError> {
    let product = if request.key.symbol.contains("NQ") {
        "NQ"
    } else {
        "ES"
    };
    let resolved = if request.checkpoint.resolved_symbol.is_empty() {
        cme_front_month(product, Utc::now())
    } else {
        request.checkpoint.resolved_symbol.clone()
    };
    let old_cursor = strip_continuation_key(&request.checkpoint.cursor);
    let (cts_date, cts_time) = cursor_pair(old_cursor);
    let (tr, body) = if request.key.timeframe.ends_with('m') {
        let minutes = request
            .key
            .timeframe
            .trim_end_matches('m')
            .parse::<u32>()
            .map_err(anyhow::Error::from)?;
        (
            "o3103",
            json!({"o3103InBlock": {
                "shcode": resolved, "ncnt": minutes, "readcnt": 500,
                "cts_date": cts_date, "cts_time": cts_time
            }}),
        )
    } else {
        let gubun = match request.key.timeframe.as_str() {
            "W" => "1",
            "M" => "2",
            _ => "0",
        };
        (
            "o3108",
            json!({"o3108InBlock": {
                "shcode": resolved, "gubun": gubun, "qrycnt": 500,
                "sdate": date_floor_at(request.seed_depth_days, MarketClock::Chicago),
                "edate": today_at(MarketClock::Chicago),
                "cts_date": cts_date
            }}),
        )
    };
    let page = ls(state)?
        .call_ingestion_page(
            tr,
            body.clone(),
            &page_continuation_key(request),
            !old_cursor.is_empty(),
        )
        .await?;
    let rows = parse_derivative_page(
        &page.payload,
        tr,
        &request.key.timeframe,
        MarketClock::Chicago,
    );
    let block = page
        .payload
        .get(format!("{tr}OutBlock"))
        .unwrap_or(&Value::Null);
    let next = if request.key.timeframe.ends_with('m') {
        format!("{}:{}", text(block, "cts_date"), text(block, "cts_time"))
    } else {
        text(block, "cts_date").to_string()
    };
    let next = next.trim_matches(':').to_string();
    checked_ls_outcome(
        request,
        tr,
        &body,
        &page,
        encode_cursor(&next, &page.tr_cont_key),
        FetchedSeed {
            rows,
            skipped_rows: Vec::new(),
            repaired_rows: Vec::new(),
            raw_rows: Vec::new(),
            resolved_symbol: resolved,
        },
    )
}

async fn fetch_bond_security(
    state: &EngineState,
    request: &IngestionRequest,
) -> std::result::Result<FetchOutcome<FetchedSeed>, FetchError> {
    let url = format!(
        "{}/internal/candle-ingestion/bond-security/{}",
        state.gateway_internal_url.trim_end_matches('/'),
        request.key.symbol
    );
    let response = state
        .http
        .get(&url)
        .send()
        .await
        .map_err(anyhow::Error::from)?;
    let status = response.status().as_u16();
    let raw = response.text().await.map_err(anyhow::Error::from)?;
    let payload: Value = serde_json::from_str(&raw)?;
    let mut proof = gateway_proof(
        request,
        "kis",
        "FHKBJ773701C0",
        &url,
        status,
        &raw,
        &payload,
        vec!["output|output2".to_string()],
        if payload.get("output").is_some() || payload.get("output2").is_some() {
            vec!["output|output2".to_string()]
        } else {
            Vec::new()
        },
        text(&payload, "rt_cd"),
        text(&payload, "msg1"),
        "provider_end",
    );
    if !(200..300).contains(&status)
        || proof.provider_code != "0"
        || proof.observed_out_blocks.is_empty()
    {
        return Err(FetchError {
            cause: format!(
                "KIS bond chart invalid response: status={status} rt_cd={} expected output/output2",
                proof.provider_code
            ),
            proof: Some(proof),
        });
    }
    let parsed = parse_bond_security(&payload);
    if parsed.rows.is_empty() {
        proof.rows_quarantined = parsed.skipped_rows.len() as u64;
        return Ok(FetchOutcome::NoData {
            proof,
            end_proof: EndProof::ProviderNoData {
                provider_code: "0".to_string(),
            },
        });
    }
    Ok(FetchOutcome::Complete {
        rows: FetchedSeed {
            rows: parsed.rows,
            skipped_rows: parsed.skipped_rows,
            repaired_rows: Vec::new(),
            raw_rows: Vec::new(),
            resolved_symbol: request.key.symbol.clone(),
        },
        proof,
        end_proof: EndProof::SinglePageContract,
    })
}

#[allow(clippy::too_many_arguments)]
fn gateway_proof(
    request: &IngestionRequest,
    provider: &str,
    endpoint_tr: &str,
    url: &str,
    status: u16,
    raw: &str,
    _payload: &Value,
    expected_out_blocks: Vec<String>,
    observed_out_blocks: Vec<String>,
    provider_code: &str,
    provider_message: &str,
    cursor_after: &str,
) -> ProviderProof {
    let request_doc = json!({"method":"GET", "url":url});
    let timestamp_date = |value: Option<i64>| {
        value
            .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
            .map(|at| at.date_naive().format("%Y%m%d").to_string())
            .unwrap_or_default()
    };
    ProviderProof {
        provider: provider.to_string(),
        endpoint_tr: endpoint_tr.to_string(),
        request_date_start: timestamp_date(request.required_start_ts),
        request_date_end: timestamp_date(request.required_end_ts),
        cursor_before: request.checkpoint.cursor.clone(),
        cursor_after: cursor_after.to_string(),
        expected_out_blocks,
        observed_out_blocks,
        http_status: status,
        provider_code: provider_code.to_string(),
        provider_message: provider_message.to_string(),
        response_at: Utc::now().to_rfc3339(),
        request_hash: request_hash(
            provider,
            endpoint_tr,
            &request_doc,
            &request.checkpoint.cursor,
        ),
        raw_response_ref: String::new(),
        response_hash: hex::encode(Sha256::digest(raw.as_bytes())),
        retry_count: 0,
        rows_written: 0,
        rows_quarantined: 0,
        partial_resume_cursor: String::new(),
        end_proof: None,
        raw_response: raw.to_string(),
        ..ProviderProof::default()
    }
}

fn page_continuation_key(request: &IngestionRequest) -> String {
    request
        .checkpoint
        .cursor
        .split_once('|')
        .map(|(_, key)| key.to_string())
        .unwrap_or_default()
}

fn strip_continuation_key(cursor: &str) -> &str {
    cursor
        .split_once('|')
        .map(|(cursor, _)| cursor)
        .unwrap_or(cursor)
}

fn encode_cursor(cursor: &str, continuation_key: &str) -> String {
    if continuation_key.is_empty() {
        cursor.to_string()
    } else {
        format!("{cursor}|{continuation_key}")
    }
}

#[derive(Clone, Copy)]
pub(crate) enum MarketClock {
    Kst,
    NewYork,
    Chicago,
}

fn parse_derivative_page(
    payload: &Value,
    tr: &str,
    timeframe: &str,
    clock: MarketClock,
) -> Vec<Candle> {
    let block = format!("{tr}OutBlock1");
    let Some(rows) = payload.get(block).and_then(Value::as_array) else {
        return Vec::new();
    };
    let intraday = timeframe.ends_with('m');
    let mut out = rows
        .iter()
        .filter_map(|row| {
            let date = text(row, "date");
            let time = text(row, "time");
            let ts = if intraday {
                parse_market_datetime(date, time, clock)
            } else {
                parse_daily_date(date)
            };
            (ts > 0).then(|| {
                Candle::new(
                    ts,
                    num(row, &["open", "openprice"]),
                    num(row, &["high", "highprice"]),
                    num(row, &["low", "lowprice"]),
                    num(row, &["close", "price", "closeprice"]),
                    num(row, &["jdiff_vol", "volume", "cvolume"]),
                )
            })
        })
        .collect::<Vec<_>>();
    out.sort_by_key(|row| row.ts);
    out.dedup_by_key(|row| row.ts);
    out
}

fn parse_market_datetime(date: &str, time: &str, clock: MarketClock) -> i64 {
    let time = time.get(..6).unwrap_or(time);
    let Ok(naive) = NaiveDateTime::parse_from_str(&format!("{date}{time}"), "%Y%m%d%H%M%S") else {
        return 0;
    };
    match clock {
        MarketClock::Kst => crate::candle::kst_naive_to_epoch(naive),
        MarketClock::NewYork => New_York
            .from_local_datetime(&naive)
            .single()
            .map(|value| value.timestamp())
            .unwrap_or(0),
        MarketClock::Chicago => Chicago
            .from_local_datetime(&naive)
            .single()
            .map(|value| value.timestamp())
            .unwrap_or(0),
    }
}

fn parse_daily_date(date: &str) -> i64 {
    NaiveDate::parse_from_str(date, "%Y%m%d")
        .ok()
        .and_then(|date| date.and_hms_opt(0, 0, 0))
        .map(|value| value.and_utc().timestamp())
        .unwrap_or(0)
}

#[derive(Debug)]
struct ParsedBondSecurity {
    rows: Vec<Candle>,
    skipped_rows: Vec<ProviderRowSkip>,
}

fn strict_num(value: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| match value.get(*key) {
        Some(Value::String(value)) => value.trim().parse::<f64>().ok(),
        Some(Value::Number(value)) => value.as_f64(),
        _ => None,
    })
}

fn is_kis_bond_no_trade_snapshot(row: &Value) -> bool {
    let fields = ["bond_oprc", "bond_hgpr", "bond_lwpr", "acml_vol"];
    let values = fields
        .iter()
        .map(|field| strict_num(row, &[*field]))
        .collect::<Option<Vec<_>>>();
    values.is_some_and(|values| values.into_iter().all(|value| value <= 0.0))
        && strict_num(row, &["bond_prpr"]).is_some_and(|value| value > 0.0)
}

fn parse_bond_security(payload: &Value) -> ParsedBondSecurity {
    let rows = payload
        .get("output2")
        .or_else(|| payload.get("output"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut candles = Vec::with_capacity(rows.len());
    let mut skipped_rows = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if is_kis_bond_no_trade_snapshot(row) {
            skipped_rows.push(ProviderRowSkip {
                index,
                kind: ProviderSkipKind::KisBondNoTradeSnapshot,
                raw: row.clone(),
            });
            continue;
        }
        if let Some(candle) = {
            let ts = parse_daily_date(text(row, "stck_bsop_date"));
            (ts > 0).then(|| {
                Candle::new(
                    ts,
                    num(row, &["bond_oprc"]),
                    num(row, &["bond_hgpr"]),
                    num(row, &["bond_lwpr"]),
                    num(row, &["bond_prpr"]),
                    num(row, &["acml_vol"]),
                )
            })
        } {
            candles.push(candle);
        }
    }
    candles.sort_by_key(|row| row.ts);
    candles.dedup_by_key(|row| row.ts);
    ParsedBondSecurity {
        rows: candles,
        skipped_rows,
    }
}

fn cme_front_month(product: &str, now: chrono::DateTime<Utc>) -> String {
    let local_date = now.with_timezone(&Chicago).date_naive();
    let mut year = local_date.year();
    let mut month = [3u32, 6, 9, 12]
        .into_iter()
        .find(|month| *month >= local_date.month())
        .unwrap_or_else(|| {
            year += 1;
            3
        });
    let expiry = third_friday(year, month);
    if local_date >= expiry - chrono::Duration::days(8) {
        (year, month) = match month {
            3 => (year, 6),
            6 => (year, 9),
            9 => (year, 12),
            _ => (year + 1, 3),
        };
    }
    let month_code = match month {
        3 => 'H',
        6 => 'M',
        9 => 'U',
        _ => 'Z',
    };
    format!("{product}{month_code}{:02}", year % 100)
}

fn third_friday(year: i32, month: u32) -> NaiveDate {
    let first = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
    let offset =
        (Weekday::Fri.num_days_from_monday() + 7 - first.weekday().num_days_from_monday()) % 7;
    first + chrono::Duration::days((offset + 14) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::candle_ingestion::{Checkpoint, IngestionKey, RequestState};

    #[test]
    fn b26_kis_minute_refetch_keeps_the_kst_label_date() {
        let mut request = incremental_index_request();
        request.key.asset = "equity_kr".into();
        request.key.timeframe = "1m".into();
        request.request_source = "provider_bad_row_refetch".into();
        let stamp = chrono::DateTime::parse_from_rfc3339("2026-09-09T23:59:00+09:00").unwrap().timestamp();
        request.required_start_ts = Some(stamp);
        request.required_end_ts = Some(stamp);
        assert_eq!(equity_request_dates(&request, MarketClock::Kst), ("20260909".into(), "20260909".into()));
    }

    fn us_minute_request(source: &str, timeframe: &str, start: i64, end: i64) -> IngestionRequest {
        let mut request = incremental_index_request();
        request.key.asset = "equity_us".into();
        request.key.symbol = "AAPL".into();
        request.key.timeframe = timeframe.into();
        request.request_source = source.into();
        request.required_start_ts = Some(start);
        request.required_end_ts = Some(end);
        request
    }

    fn et(date: (i32, u32, u32), hm: (u32, u32)) -> i64 {
        crate::us_session::local_naive_to_epoch(
            NaiveDate::from_ymd_opt(date.0, date.1, date.2)
                .unwrap()
                .and_hms_opt(hm.0, hm.1, 0)
                .unwrap(),
        )
    }

    const NCNT_STARTS: [(&str, u32, (u32, u32)); 6] = [
        ("1m", 1, (23, 59)),
        ("5m", 5, (23, 55)),
        ("15m", 15, (23, 45)),
        ("60m", 60, (23, 0)),
        ("120m", 120, (22, 0)),
        ("240m", 240, (20, 0)),
    ];

    #[test]
    fn bt106_non_refetch_us_minute_end_date_follows_the_raw_midnight_label() {
        for source in ["consumer_store_miss", "user_registration", "seed_manifest"] {
            for (tf, _, hm) in NCNT_STARTS {
                let start = et((2026, 8, 6), hm);
                let request = us_minute_request(source, tf, start, start);
                let (s, e) = equity_request_dates(&request, MarketClock::NewYork);
                assert_eq!(e, "20260807", "{source} {tf} end must be the raw LS date");
                // The start keeps the stored interval-start ET date (no shift to 0807).
                assert_eq!(s, "20260806", "{source} {tf} start");
            }
        }
    }

    #[test]
    fn bt106_integrity_recollection_keeps_its_utc_calendar_date_encoding() {
        // integrity_date_timestamp encodes date D as D 00:00:00Z; it is not a bar time.
        let ts = chrono::NaiveDate::from_ymd_opt(2026, 8, 6).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        for tf in ["1m", "5m", "240m", "D"] {
            let request = us_minute_request("integrity_recollection", tf, ts, ts);
            assert_eq!(
                equity_request_dates(&request, MarketClock::NewYork),
                ("20260806".into(), "20260806".into()),
                "{tf}"
            );
        }
    }

    #[test]
    fn bt106_refetch_keeps_exact_single_bar_dates() {
        let ts = et((2026, 8, 6), (23, 59));
        let request = us_minute_request("provider_bad_row_refetch", "1m", ts, ts);
        assert_eq!(equity_request_dates(&request, MarketClock::NewYork), ("20260807".into(), "20260807".into()));
    }

    fn g3203_payload(rows: &[(i64, u32)]) -> Value {
        // Raw LS labels are interval ends.
        let block: Vec<Value> = rows
            .iter()
            .map(|(start, ncnt)| {
                let (d, t) = crate::us_session::local_yyyymmdd_hhmmss_from_epoch(start + i64::from(*ncnt) * 60);
                json!({"date": d, "loctime": t, "open": "10", "high": "11", "low": "9", "close": "10.5", "exevol": "100", "amount": "1000"})
            })
            .collect();
        json!({"g3203OutBlock1": block})
    }

    #[tokio::test]
    async fn bt106_every_minute_period_roundtrips_daytime_bars_through_the_store() {
        let spring = [(2026, 3, 8), (2026, 3, 9)];
        let fall = [(2026, 11, 1), (2026, 11, 2)];
        for ncnt in [1u32, 3, 5, 10, 15, 30, 60, 120, 240] {
            let span = i64::from(ncnt) * 60;
            let tf = format!("{ncnt}m");
            // (start, expected session, expected trading_date or None)
            let mut cases: Vec<(i64, &str, Option<&str>)> = vec![
                (et((2026, 8, 2), (20, 0)), "daytime", Some("2026-08-03")),
                (et((2026, 8, 3), (20, 0)) - span, "after", Some("2026-08-03")),
                (et((2026, 8, 4), (0, 0)) - span, "daytime", Some("2026-08-04")),
                (et((2026, 8, 7), (20, 0)), "closed", None),
            ];
            for (d, next, td) in [(spring, (2026, 3, 9), "2026-03-09"), (fall, (2026, 11, 2), "2026-11-02")] {
                cases.push((et(d[0], (1, 55)), "closed", None));
                cases.push((et(d[0], (3, 55)), "closed", None));
                cases.push((et(d[0], (20, 0)), "daytime", Some(td)));
                cases.push((et(next, (3, 55)), "daytime", Some(td)));
            }
            // KNOWN LIMIT (reported, not fixed: us_session is outside this bundle): the LS raw
            // label is wall-clock only, so the fall-back (2026-11-01) 01:55 EDT bar whose end label
            // lands in the repeated 01:xx hour cannot round-trip (1h shift). Excluded explicitly,
            // by start instant only; every other bar must round-trip.
            let fall_back_ambiguous = et((2026, 11, 1), (1, 55));
            cases.retain(|(start, _, _)| {
                !(*start == fall_back_ambiguous && {
                    let end = start + span;
                    let (d, t) = crate::us_session::local_yyyymmdd_hhmmss_from_epoch(end);
                    crate::us_session::local_yyyymmdd_hhmmss_to_epoch(&d, &t) != end
                })
            });
            let rows: Vec<(i64, u32)> = cases.iter().map(|(s, _, _)| (*s, ncnt)).collect();
            let mut parsed = crate::ls_rest::parse_g3203_candles(&g3203_payload(&rows));
            assert_eq!(parsed.len(), cases.len(), "{tf} parse");
            crate::ls_overseas_chart::relabel_minute_bars_to_interval_start(&mut parsed, ncnt);
            let mut bars = crate::us_candle_store::settled_store_bars(&parsed, &tf, Utc::now().timestamp());
            assert_eq!(bars.len(), cases.len(), "{tf} settled");
            bars.sort_by_key(|bar| bar.ts);
            for (bar, (start, session, td)) in parsed.iter().zip(&cases) {
                assert_eq!(bar.ts, *start, "{tf} relabel start");
                assert_eq!(bar.session, Some(*session), "{tf} session at {start}");
                if let Some(td) = td {
                    assert_eq!(bar.trading_date, *td, "{tf} trading_date at {start}");
                }
            }
            let root_dir = crate::test_temp::TestTempDir::new("bt106-roundtrip");
            let root = root_dir.as_str().to_owned();
            let _owner = crate::series_ledger_store::test_owner(&root);
            let manifest = crate::us_candle_store::manifest_path(&root);
            crate::backfill_util::create_parent(&manifest).unwrap();
            std::fs::write(
                &manifest,
                serde_json::to_vec(&json!([{"symbol":"AAPL","exchcd":"82","exchange":"NAS","active":true,"source":["test"]}])).unwrap(),
            )
            .unwrap();
            // Attributed write (as the real ingestion path does) so the proof lookup can verify provenance.
            crate::candle_provenance::scope(async {
                let raw = json!({"rsp_cd":"00000","g3203OutBlock1":[]}).to_string();
                crate::candle_provenance::capture(crate::candle_ingestion::ProviderProof {
                    provider: "ls".into(),
                    endpoint_tr: "g3203".into(),
                    response_hash: crate::candle_csv::sha(raw.as_bytes()),
                    raw_response: raw,
                    response_at: Utc::now().to_rfc3339(),
                    http_status: 200,
                    ..Default::default()
                });
                crate::us_candle_store::merge_write(&root, &tf, "AAPL", &bars).await.unwrap();
            })
            .await;
            if ncnt == 1 {
                // The Sunday 20:00 ET daytime bar belongs to the next trading day (2026-08-03).
                let proofs = crate::us_candle_store::committed_target_proofs(&root, "1m", "AAPL", "2026-08-03")
                    .expect("committed proofs for the daytime bar's trading day");
                assert!(!proofs.is_empty(), "daytime bar attributed to 2026-08-03");
                let gaps = crate::us_candle_store::provider_gaps_in_range(&root, "AAPL", "1m", "2026-08-03", "2026-08-03")
                    .expect("gap lookup covers the D-1 20:00 daytime window");
                assert!(gaps.item_ids.is_empty());
            }
            let stored = crate::us_candle_store::read_range(&root, &tf, "AAPL", None, None);
            let mut expected: Vec<i64> = cases.iter().map(|(s, _, _)| *s).collect();
            expected.sort_unstable();
            expected.dedup();
            let got: Vec<i64> = stored.iter().map(|c| c.ts).collect();
            assert_eq!(got, expected, "{tf} stored timestamps");
            for c in &stored {
                let state = crate::us_session::at(c.ts);
                let case = cases.iter().find(|(s, _, _)| *s == c.ts).unwrap();
                assert_eq!(state.code, case.1, "{tf} reread session at {}", c.ts);
                if let Some(td) = case.2 {
                    assert_eq!(state.trading_date, td, "{tf} reread trading_date at {}", c.ts);
                }
            }
        }
    }

    fn incremental_index_request() -> IngestionRequest {
        IngestionRequest {
            request_id: "test-index-us-D".into(),
            key: IngestionKey {
                asset: "index_us".into(),
                market: "us".into(),
                symbol: "SPX".into(),
                timeframe: "D".into(),

                physical_id: None,
                identity_map_revision: None,},
            source: "ls".into(),
            request_source: "consumer_store_miss".into(),
            seed_depth_days: 30,
            required_start_ts: Some(100),
            required_end_ts: Some(400),
            resolver: None,
            state: RequestState::Running,
            attempt: 1,
            progress_percent: 0,
            checkpoint: Checkpoint::default(),
            error: None,
            restarted_from: None,
            created_at: "2026-09-04T00:00:00Z".into(),
            updated_at: "2026-09-04T00:00:00Z".into(),
        }
    }

    #[tokio::test]
    async fn uncover_domestic_index_maps_request_code_and_rejects_unsupported_before_transport() {
        let root_dir = crate::test_temp::TestTempDir::new("uncover-index-map");
        let root = root_dir.to_path_buf();
        let _owner = crate::series_ledger_store::test_owner(&root);
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let requests = seen.clone();
        let app = axum::Router::new().route("/internal/candle-ingestion/domestic-index/:code",
            axum::routing::get(move |axum::extract::Path(code): axum::extract::Path<String>| {
                let requests = requests.clone();
                async move {
                    requests.lock().unwrap().push(code.clone());
                    let response = json!({"rt_cd":"0","output1":{"bstp_cls_code":code},
                        "output2":[{"stck_bsop_date":"20250102","bstp_nmix_oprc":"100.1",
                        "bstp_nmix_hgpr":"105.2","bstp_nmix_lwpr":"99.3","bstp_nmix_prpr":"103.4","acml_vol":"17"}]});
                    let raw = response.to_string();
                    axum::Json(json!({"response":response,"raw_response":raw,
                        "response_sha256":crate::candle_csv::sha(raw.as_bytes()),
                        "request":{"tr_id":"FHKUP03500100","query":{"FID_INPUT_ISCD":code}}}))
                }
            }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener,app).await.unwrap(); });
        let state = EngineState { candles:crate::candle::CandleStore::new(),
            historical_candles:crate::historical_reader::HistoricalCandleCache::new(),
            http:reqwest::Client::new(),ls_auth:None,
            candle_ingestion:std::sync::Arc::new(crate::candle_ingestion::CandleIngestionService::open(root.to_str().unwrap()).unwrap()),
            data_root:root.to_str().unwrap().into(),gateway_internal_url:format!("http://{address}"),
            backtest_jobs:crate::backtester::JobStore::new() };
        let mut request = incremental_index_request();
        request.key = IngestionKey {asset:"index_kr".into(),market:"krx".into(),symbol:"001".into(),timeframe:"D".into(),
               physical_id: None,
               identity_map_revision: None,};
        request.required_start_ts=Some(1_735_689_600);
        request.required_end_ts=Some(1_735_776_000);
        let outcome = fetch(&state,&request).await.unwrap();
        let FetchOutcome::Complete {rows,proof,..} = outcome else {panic!("unexpected outcome: {outcome:?}")};
        assert_eq!(rows.rows,vec![Candle::new(1_735_776_000,100.1,105.2,99.3,103.4,17.)]);
        assert_eq!(rows.resolved_symbol,"001");
        assert_eq!(proof.endpoint_tr,"FHKUP03500100");
        assert_eq!(*seen.lock().unwrap(),vec!["0001"]);
        request.key.symbol="201".into();
        let error=fetch(&state,&request).await.unwrap_err();
        assert!(error.cause.contains("unsupported domestic index 201"),"{error:?}");
        assert_eq!(*seen.lock().unwrap(),vec!["0001"]);
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    // Opus I2 through the actual N1 fetcher and signed coordinator transport.
    #[tokio::test]
    async fn cal0i_fix1_n1_us_equity_period_reaches_transport_without_window() {
        let root_dir = crate::test_temp::TestTempDir::new("cal0i-fix1-n1");
        let root = root_dir.to_path_buf();
        let root = root.to_str().unwrap();
        std::fs::create_dir_all(root).unwrap();
        let _owner = crate::series_ledger_store::test_owner(root);
        let path = crate::us_candle_store::manifest_path(root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            serde_json::to_vec(&json!([
                {"symbol":"AAPL","exchcd":"82","exchange":"NAS","active":true,"source":[]},
                {"symbol":"IBM","exchcd":"81","exchange":"NYS","active":true,"source":[]}
            ]))
            .unwrap(),
        )
        .unwrap();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let requests = seen.clone();
        let app = axum::Router::new().route("/v2/execute", axum::routing::post(move |axum::Json(request): axum::Json<Value>| {
            let requests = requests.clone();
            async move {
                requests.lock().unwrap().push(request.clone());
                let tr = request["tr"].as_str().unwrap();
                let date = &request["body"][format!("{tr}InBlock")]["sdate"];
                axum::Json(json!({"request_id":request["request_id"],"tr":tr,"status":200,"headers":{"tr_cont":"N","tr_cont_key":""},"payload":{"rsp_cd":"00000",(format!("{tr}OutBlock")):{"cts_date":"","cts_info":"","cts_time":""},(format!("{tr}OutBlock1")):[{"date":date,"time":"093000","open":"50","high":"50","low":"50","close":"50","volume":"1","amount":"50"}]},"sent_at":"2026-09-25T20:00:01Z","attempts":1,"result":"success","outcome_unknown":false,"error":null}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let state = EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),

            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{address}"
            ))),
            candle_ingestion: std::sync::Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
            ),
            data_root: root.into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),

            backtest_jobs: crate::backtester::JobStore::new(),

        };
        for symbol in ["AAPL", "IBM"] {
            for timeframe in ["W", "M", "Y", "D", "1m"] {
                let mut request = incremental_index_request();
                request.key.asset = "equity_us".into();
                request.key.symbol = symbol.into();
                request.key.timeframe = timeframe.into();
                request.required_start_ts = Some(1_758_758_400);
                request.required_end_ts = Some(1_790_294_400);
                let outcome = fetch(&state, &request).await;
                assert!(outcome.is_ok(), "N1 {symbol}/{timeframe}: {outcome:?}");
                let wire = seen.lock().unwrap().last().unwrap().clone();
                assert_eq!(
                    wire["confirmed_us_equity_period"]
                        .as_bool()
                        .unwrap_or(false),
                    matches!(timeframe, "W" | "M" | "Y")
                );
                assert!(wire["execution_window"].is_null());
            }
        }
        assert_eq!(seen.lock().unwrap().len(), 10);
        assert!(crate::weekend_period_queue::WeekendPeriodQueue::open(root)
            .unwrap()
            .snapshot()
            .is_empty());
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    // BT #106: the real transport body (g3203InBlock sdate/edate) for non-refetch US minute
    // requests, and the relabeled rows the fetcher returns for midnight-crossing daytime bars.
    #[tokio::test]
    async fn bt106_us_minute_transport_dates_and_daytime_rows_through_fetch() {
        let root_dir = crate::test_temp::TestTempDir::new("bt106-transport");
        let root = root_dir.to_path_buf();
        let root = root.to_str().unwrap();
        std::fs::create_dir_all(root).unwrap();
        let _owner = crate::series_ledger_store::test_owner(root);
        let path = crate::us_candle_store::manifest_path(root);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            serde_json::to_vec(&json!([{"symbol":"AAPL","exchcd":"82","exchange":"NAS","active":true,"source":[]}])).unwrap(),
        )
        .unwrap();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let reply = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, String)>::new()));
        let (requests, labels) = (seen.clone(), reply.clone());
        let app = axum::Router::new().route("/v2/execute", axum::routing::post(move |axum::Json(request): axum::Json<Value>| {
            let (requests, labels) = (requests.clone(), labels.clone());
            async move {
                requests.lock().unwrap().push(request.clone());
                let rows: Vec<Value> = labels.lock().unwrap().iter().map(|(d, t)| json!({"date":d,"loctime":t,"open":"10","high":"11","low":"9","close":"10.5","exevol":"100","amount":"1000"})).collect();
                axum::Json(json!({"request_id":request["request_id"],"tr":"g3203","status":200,"headers":{"tr_cont":"N","tr_cont_key":""},"payload":{"rsp_cd":"00000","g3203OutBlock":{"cts_date":"","cts_time":""},"g3203OutBlock1":rows},"sent_at":"2026-09-25T20:00:01Z","attempts":1,"result":"success","outcome_unknown":false,"error":null}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap(); });
        let state = EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),
            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&format!("http://{address}"))),
            candle_ingestion: std::sync::Arc::new(crate::candle_ingestion::CandleIngestionService::open(root).unwrap()),
            data_root: root.into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        };
        // (timeframe, required ts, raw labels LS returns, expected sdate, expected edate, expected row starts)
        let cases: Vec<(&str, &str, i64, Vec<(&str, &str)>, &str, &str, Vec<i64>)> = vec![
            // (a) one-day request: sdate must differ from edate and reach D-1 20:00.
            ("consumer_store_miss", "1m", et((2026, 8, 6), (12, 0)), vec![("20260805", "200100"), ("20260806", "120100")],
                "20260805", "20260806", vec![et((2026, 8, 5), (20, 0)), et((2026, 8, 6), (12, 0))]),
            // (b) midnight-crossing daytime bars: edate is the raw next-day label.
            ("consumer_store_miss", "1m", et((2026, 8, 6), (23, 59)), vec![("20260807", "000000")],
                "20260806", "20260807", vec![et((2026, 8, 6), (23, 59))]),
            ("consumer_store_miss", "240m", et((2026, 8, 6), (20, 0)), vec![("20260807", "000000")],
                "20260806", "20260807", vec![et((2026, 8, 6), (20, 0))]),
            // (c) Sunday 20:00 ET daytime open, no Saturday bars: a terminal page still completes.
            ("consumer_store_miss", "1m", et((2026, 8, 2), (20, 0)), vec![("20260802", "200100")],
                "20260801", "20260802", vec![et((2026, 8, 2), (20, 0))]),
            // integrity_recollection carries date D as D 00:00:00Z (integrity_date_timestamp).
            ("integrity_recollection", "1m",
                chrono::NaiveDate::from_ymd_opt(2026, 8, 6).unwrap().and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp(),
                vec![("20260805", "200100"), ("20260806", "120100")],
                "20260805", "20260806", vec![et((2026, 8, 5), (20, 0)), et((2026, 8, 6), (12, 0))]),
        ];
        for (source, timeframe, ts, labels, sdate, edate, starts) in cases {
            *reply.lock().unwrap() = labels.iter().map(|(d, t)| (d.to_string(), t.to_string())).collect();
            let request = us_minute_request(source, timeframe, ts, ts);
            let outcome = fetch(&state, &request).await.unwrap_or_else(|e| panic!("{timeframe} {ts}: {e:?}"));
            let wire = seen.lock().unwrap().last().unwrap().clone();
            let block = &wire["body"]["g3203InBlock"];
            assert_eq!(block["sdate"], sdate, "{timeframe} sdate");
            assert_eq!(block["edate"], edate, "{timeframe} edate");
            assert_ne!(block["sdate"], block["edate"] , "{timeframe} sdate must differ from edate or LS reads unbounded history");
            let seed = match outcome {
                FetchOutcome::Complete { rows, .. } => rows,
                other => panic!("{source} {timeframe} {ts}: expected Complete, got {other:?}"),
            };
            let got: Vec<i64> = seed.rows.iter().map(|c| c.ts).collect();
            assert_eq!(got, starts, "{timeframe} relabeled interval-start rows");
        }
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    // 2026-10-22 decision 3: US index weeks (t3518 jgbn=1) follow the 9/28 equity rule
    // and reach the signed transport on a weekday without a weekend window. Before the
    // fix the core refused the request before sending ("requires signed execution window").
    #[tokio::test]
    async fn index_us_weekly_without_calendar_stores_normal_provider_rows() {
        w3c_index_resume(false).await;
    }

    #[tokio::test]
    async fn w3c_old_staging_resume_preserves_all_rows() {
        w3c_index_resume(true).await;
    }

    async fn w3c_index_resume(old_staging: bool) {
        let root_dir = crate::test_temp::TestTempDir::new("idxus-weekly");
        let root = root_dir.to_path_buf();
        let root = root.to_str().unwrap();
        std::fs::create_dir_all(root).unwrap();
        let _owner = crate::series_ledger_store::test_owner(root);
        std::fs::remove_file(std::path::Path::new(root).join("shared/market-calendar/market-ledger.json")).unwrap();
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<Value>::new()));
        let requests = seen.clone();
        let app = axum::Router::new().route("/v2/execute", axum::routing::post(move |axum::Json(request): axum::Json<Value>| {
            let requests = requests.clone();
            async move {
                requests.lock().unwrap().push(request.clone());
                axum::Json(json!({"request_id":request["request_id"],"tr":"t3518","status":200,"headers":{"tr_cont":if old_staging {"N"} else {"Y"},"tr_cont_key":"next"},"payload":{"rsp_cd":"00000","t3518OutBlock":{"cts_date":"20260903","cts_time":"000000"},"t3518OutBlock1":[{"date":"20260904","open":"100.0000","high":"102.0000","low":"99.0000","price":"101.5000","volume":"7"}]},"sent_at":"2026-10-21T20:00:01Z","attempts":1,"result":"success","outcome_unknown":false,"error":null}))
            }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let state = EngineState {
            candles: crate::candle::CandleStore::new(),
            historical_candles: crate::historical_reader::HistoricalCandleCache::new(),

            http: reqwest::Client::new(),
            ls_auth: Some(crate::ls_rest::LsAuth::test_fixture_at(&format!(
                "http://{address}"
            ))),
            candle_ingestion: std::sync::Arc::new(
                crate::candle_ingestion::CandleIngestionService::open(root).unwrap(),
            ),
            data_root: root.into(),
            gateway_internal_url: "http://127.0.0.1:1".into(),
            backtest_jobs: crate::backtester::JobStore::new(),
        };
        let ts = NaiveDate::from_ymd_opt(2026,9,4).unwrap().and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
        let key = IngestionKey { asset:"index_us".into(), market:"us".into(), symbol:"SPI@SPX".into(), timeframe:"W".into(),
                     physical_id: None,
                     identity_map_revision: None,};
        let (id, _) = state.candle_ingestion.register_required(key.clone(), "integrity_recollection", Some(ts-3*86400), Some(ts+3*86400)).unwrap();
        if old_staging {
            let old = Candle::new(ts + 7*86400, 20000., 20200., 19900., 20150., 9.);
            let source = state.candle_ingestion.snapshot().into_iter().find(|r|r.request_id==id).unwrap().source;
            crate::candle_ingestion::stage_page_and_commit(root,&id,&key,"SPI@SPX",&source,&[old],false).await.unwrap();
            let scope = crate::candle_ingestion::ControlScope { request_id:Some(id.clone()), ..Default::default() };
            state.candle_ingestion.start(&scope).unwrap();
            state.candle_ingestion.dispatch_next().unwrap().unwrap();
            state.candle_ingestion.checkpoint(&id,crate::candle_ingestion::Checkpoint {
                cursor:"20260910:000000|next".into(), resolved_symbol:"SPI@SPX".into(), ..Default::default()
            },50,false).unwrap();
        }
        let request = state.candle_ingestion.snapshot().into_iter().find(|r| r.request_id == id).unwrap();
        let result = crate::candle_ingestion::ingest_one(&state, &request).await.unwrap();
        assert_eq!(result.complete, old_staging);
        assert!(result.terminal_error.is_none());
        if !old_staging { assert!(!result.checkpoint.cursor.is_empty()); }
        let path = crate::candle_ingestion::store_path(root, &key, "SPI@SPX").unwrap();
        let mut expected=vec![Candle::new(ts, 10000., 10200., 9900., 10150., 7.)];
        if old_staging { expected.push(Candle::new(ts+7*86400,20000.,20200.,19900.,20150.,9.)); }
        assert_eq!(crate::candle_csv::read(&path).unwrap().iter().map(|r| r.candle).collect::<Vec<_>>(),expected);
        // The received row is canonical while the request stays partial (cursor kept),
        // written through the product commit path with no leftover staging file.
        assert!(!std::path::Path::new(root).join("candle-ingestion/staging").join(format!("{id}.csv")).exists());
        let wire = seen.lock().unwrap().clone();
        assert_eq!(wire.len(), 1, "t3518 W must reach the coordinator: {wire:?}");
        assert_eq!(wire[0]["tr"], "t3518");
        if old_staging {
            assert_eq!(wire[0]["body"]["t3518InBlock"]["cts_date"],"20260910");
            assert_eq!(wire[0]["continuation_key"],"next");
        }
        assert_eq!(wire[0]["body"]["t3518InBlock"]["jgbn"], "1");
        assert!(wire[0]["execution_window"].is_null());
        assert!(crate::weekend_period_queue::WeekendPeriodQueue::open(root)
            .unwrap()
            .snapshot()
            .is_empty());
        server.abort();
        std::fs::remove_dir_all(root).unwrap();
    }

    fn fetched_seed(timestamps: &[i64]) -> FetchedSeed {
        FetchedSeed {
            rows: timestamps
                .iter()
                .map(|ts| Candle::new(*ts, 1.0, 1.0, 1.0, 1.0, 1.0))
                .collect(),
            skipped_rows: Vec::new(),
            repaired_rows: Vec::new(),
            raw_rows: Vec::new(),
            resolved_symbol: "SPX".into(),
        }
    }

    #[test]
    fn incremental_index_stops_only_on_the_exact_store_boundary() {
        let request = incremental_index_request();
        let partial = |timestamps: &[i64]| FetchOutcome::Partial {
            rows: fetched_seed(timestamps),
            resume_cursor: "older-page".into(),
            cause: "provider_continuation".into(),
            proof: ProviderProof {
                partial_resume_cursor: "older-page".into(),
                ..ProviderProof::default()
            },
        };

        let matched = complete_at_incremental_store_boundary(
            &request,
            partial(&[4 * 86_400, 3 * 86_400, 2 * 86_400]),
            Some(2 * 86_400),
        );
        match matched {
            FetchOutcome::Complete {
                proof,
                end_proof:
                    EndProof::StoreBoundaryReached {
                        store_to_timestamp,
                        matching_page_timestamp,
                    },
                ..
            } => {
                assert_eq!(store_to_timestamp, 2 * 86_400);
                assert_eq!(matching_page_timestamp, 2 * 86_400);
                assert!(proof.partial_resume_cursor.is_empty());
            }
            other => panic!("store boundary match must complete: {other:?}"),
        }

        assert!(matches!(
            complete_at_incremental_store_boundary(
                &request,
                partial(&[4 * 86_400, 3 * 86_400]),
                Some(2 * 86_400),
            ),
            FetchOutcome::Partial { .. }
        ));
    }

    #[test]
    fn bounded_recollection_completes_only_after_crossing_the_requested_floor() {
        let partial = || FetchOutcome::Partial {
            rows: fetched_seed(&[1]),
            resume_cursor: "older-page".into(),
            cause: "provider_continuation".into(),
            proof: ProviderProof {
                partial_resume_cursor: "older-page".into(),
                ..ProviderProof::default()
            },
        };
        match complete_at_requested_range_floor(
            partial(),
            Some("20260805"),
            Some("20260805"),
            None,
            false,
        )
        .unwrap()
        {
            FetchOutcome::Complete {
                proof,
                end_proof:
                    EndProof::RequestedRangeCovered {
                        required_start_date,
                        oldest_page_date,
                    },
                ..
            } => {
                assert_eq!(required_start_date, "20260805");
                assert_eq!(oldest_page_date, "20260805");
                assert!(proof.partial_resume_cursor.is_empty());
            }
            other => panic!("requested floor must complete: {other:?}"),
        }
        assert!(matches!(
            complete_at_requested_range_floor(
                partial(),
                Some("20260805"),
                Some("20260806"),
                None,
                false,
            )
            .unwrap(),
            FetchOutcome::Partial { .. }
        ));
        assert!(matches!(
            complete_at_requested_range_floor(partial(), None, Some("20260805"), None, false,)
                .unwrap(),
            FetchOutcome::Partial { .. }
        ));
        let ended_too_shallow = complete_at_requested_range_floor(
            FetchOutcome::Complete {
                rows: fetched_seed(&[1]),
                proof: ProviderProof::default(),
                end_proof: EndProof::TrContN,
            },
            Some("20260805"),
            Some("20260806"),
            None,
            false,
        )
        .unwrap_err();
        assert!(ended_too_shallow.cause.contains("coverage_unattainable"));
        assert!(ended_too_shallow
            .proof
            .and_then(|proof| proof.end_proof)
            .is_some());

        let ended_empty_after_a_shallow_prefix = complete_at_requested_range_floor(
            FetchOutcome::NoData {
                proof: ProviderProof::default(),
                end_proof: EndProof::ProviderNoData {
                    provider_code: "00000".into(),
                },
            },
            Some("20260805"),
            None,
            Some("20260806"),
            true,
        )
        .unwrap_err();
        assert!(ended_empty_after_a_shallow_prefix
            .cause
            .contains("coverage_unattainable"));
    }

    #[test]
    fn derivative_adapters_cover_every_checked_tr_family() {
        for (tr, clock) in [
            ("t2216", MarketClock::Kst),
            ("t8461", MarketClock::Kst),
            ("t8464", MarketClock::Kst),
            ("t8465", MarketClock::Kst),
            ("t8466", MarketClock::Kst),
            ("o3103", MarketClock::Chicago),
            ("o3108", MarketClock::Chicago),
            ("o3117", MarketClock::Chicago),
            ("o3139", MarketClock::Chicago),
        ] {
            let payload = json!({format!("{tr}OutBlock1"): [{
                "date":"20260901", "time":"090000", "open":"10",
                "high":"12", "low":"9", "close":"11", "volume":"3"
            }]});
            let rows = parse_derivative_page(&payload, tr, "1m", clock);
            assert_eq!(rows.len(), 1, "{tr}");
            assert!(rows[0].ts > 0, "{tr}");
        }
    }

    #[test]
    fn cme_front_month_uses_chicago_roll_window() {
        let before = Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap();
        let roll = Utc.with_ymd_and_hms(2026, 9, 11, 12, 0, 0).unwrap();
        assert_eq!(cme_front_month("NQ", before), "NQU26");
        assert_eq!(cme_front_month("NQ", roll), "NQZ26");
    }

    #[test]
    fn bond_parsers_preserve_provider_ohlcv_without_coercion() {
        let kis = json!({"output2":[{
            "stck_bsop_date":"20260901", "bond_oprc":"100", "bond_hgpr":"101",
            "bond_lwpr":"99", "bond_prpr":"100.5", "acml_vol":"7"
        }]});
        assert_eq!(parse_bond_security(&kis).rows[0].close, 100.5);
    }

    #[test]
    fn kis_bond_no_trade_snapshot_is_typed_skip_without_coercion() {
        let kis = json!({"output":[
            {
                "stck_bsop_date":"20260902", "bond_oprc":"0.00",
                "bond_hgpr":"0.00", "bond_lwpr":"0.00",
                "bond_prpr":"10076.00", "acml_vol":"0"
            },
            {
                "stck_bsop_date":"20260901", "bond_oprc":"bad",
                "bond_hgpr":"0.00", "bond_lwpr":"0.00",
                "bond_prpr":"10076.00", "acml_vol":"0"
            }
        ]});
        let parsed = parse_bond_security(&kis);
        assert_eq!(parsed.skipped_rows.len(), 1);
        assert_eq!(
            parsed.skipped_rows[0].kind,
            ProviderSkipKind::KisBondNoTradeSnapshot
        );
        assert_eq!(parsed.skipped_rows[0].raw["stck_bsop_date"], "20260902");
        assert_eq!(parsed.rows.len(), 1);
        assert!(crate::candle_integrity::violations(&parsed.rows)
            .iter()
            .any(|violation| violation.kind
                == crate::candle_integrity::ViolationKind::NonpositivePrice));
    }

    #[test]
    fn t3518_repair_requires_the_exact_classified_raw_row() {
        let contract: T3518RepairContract = serde_json::from_str(T3518_REPAIR_CONTRACT).unwrap();
        let repair = contract
            .repairs
            .into_iter()
            .find(|repair| repair.evidence_id == "v1a-SPI@SPX-D-20080929")
            .unwrap();
        assert_eq!(
            canonical_json_sha256(&repair.ls_raw).unwrap(),
            repair.ls_raw_sha256
        );

        let payload = json!({"t3518OutBlock1": [repair.ls_raw.clone()]});
        let mut rows = crate::ls_rest::parse_t3518_candles(&payload, "D");
        assert_eq!(rows.len(), 1);
        assert!(!crate::candle_integrity::violations(&rows).is_empty());
        let applied = apply_t3518_classified_repairs("SPI@SPX", "D", &payload, &mut rows).unwrap();
        assert_eq!(applied.len(), 1);
        assert_eq!(applied[0].raw, repair.ls_raw);
        assert!(crate::candle_integrity::violations(&rows).is_empty());
        assert_eq!(rows[0].low, 1106.39);

        let mut changed_raw = repair.ls_raw.clone();
        changed_raw["volume"] = Value::String("105909953".to_string());
        let changed_payload = json!({"t3518OutBlock1": [changed_raw]});
        let mut changed_rows = crate::ls_rest::parse_t3518_candles(&changed_payload, "D");
        assert!(apply_t3518_classified_repairs(
            "SPI@SPX",
            "D",
            &changed_payload,
            &mut changed_rows,
        )
        .unwrap()
        .is_empty());
        assert!(!crate::candle_integrity::violations(&changed_rows).is_empty());
    }

    #[test]
    fn bt116_t3518_and_kis_index_minute_labels_and_forming_bar_exclusion() {
        let payload = json!({"t3518OutBlock1": [
            {"date":"20260115","time":"09300000","open":"100.0000","high":"101.5000",
             "low":"99.0000","price":"101.5000","volume":"7"},
            {"date":"20260615","time":"09300000","open":"200.0000","high":"201.0000",
             "low":"199.0000","price":"200.5000","volume":"9"}
        ]});
        for timeframe in ["1m", "5m", "15m", "60m"] {
            let rows = crate::ls_rest::parse_t3518_candles(&payload, timeframe);
            assert_eq!(rows.len(), 2, "{timeframe}");
            // EST and EDT preserve the exact UTC instant through the shared converter.
            assert_eq!(
                rows[0].ts,
                crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260115", "093000"),
                "{timeframe}"
            );
            assert_eq!(
                rows[1].ts,
                crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260615", "093000"),
                "{timeframe}"
            );
            assert_eq!(
                chrono::DateTime::from_timestamp(rows[0].ts, 0)
                    .unwrap()
                    .format("%H:%M")
                    .to_string(),
                "14:30",
                "{timeframe} EST"
            );
            assert_eq!(
                chrono::DateTime::from_timestamp(rows[1].ts, 0)
                    .unwrap()
                    .format("%H:%M")
                    .to_string(),
                "13:30",
                "{timeframe} EDT"
            );
            // Prices are two-decimal index units on the wire; volume is unscaled.
            assert_eq!((rows[0].open, rows[0].close, rows[0].volume), (10_000.0, 10_150.0, 7.0));
            assert_eq!((rows[1].open, rows[1].close, rows[1].volume), (20_000.0, 20_050.0, 9.0));
        }
        let start = crate::us_session::local_yyyymmdd_hhmmss_to_epoch("20260115", "093000");
        assert!(is_intraday_bar_completed(start, 1, start + 60));
        // A bar whose end is still in the future must not be stored.
        assert!(!is_intraday_bar_completed(start, 1, start + 59));
        let mut page = crate::ls_rest::parse_t3518_candles(&payload, "1m");
        filter_completed_overseas_index_intraday_rows(&mut page, 1, start + 60);
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].ts, start);

        let kst = |hour: u32, minute: u32| {
            chrono::DateTime::parse_from_rfc3339(&format!(
                "2026-09-02T{hour:02}:{minute:02}:00+09:00"
            ))
            .unwrap()
            .timestamp()
        };
        let first_start = kst(9, 30);
        let second_start = kst(9, 31);
        let raw = vec![
            json!({"stck_bsop_date":"20260902","stck_cntg_hour":"093100",
                "bstp_nmix_oprc":"301.1","bstp_nmix_hgpr":"302.2",
                "bstp_nmix_lwpr":"300.3","bstp_nmix_prpr":"301.5","cntg_vol":"22"}),
            json!({"stck_bsop_date":"20260902","stck_cntg_hour":"093000",
                "bstp_nmix_oprc":"300.1","bstp_nmix_hgpr":"301.2",
                "bstp_nmix_lwpr":"299.3","bstp_nmix_prpr":"300.5","cntg_vol":"11"}),
        ];
        // At 09:31 KST the 09:31 bar (end 09:32) is still forming and excluded.
        let (rows, accepted_raw) =
            parse_domestic_index_minute_rows(&raw, 1, second_start).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].ts, first_start);
        assert_eq!(rows[0].volume, 11.0);
        assert_eq!(accepted_raw.len(), 1);
        assert_eq!(text(&accepted_raw[0], "stck_cntg_hour"), "093000");
        // Once 09:32 is reached both complete; raw order is reversed, parsed order ascends.
        let (rows, accepted_raw) =
            parse_domestic_index_minute_rows(&raw, 1, second_start + 60).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(accepted_raw.len(), 2);
        assert_eq!(rows[0].ts, first_start);
        assert_eq!(rows[1].ts, second_start);
        assert_eq!(rows[1].volume, 22.0);
        assert!(rows[0].ts < rows[1].ts);
        // Equality at the boundary is a complete bar.
        assert!(is_intraday_bar_completed(second_start, 1, second_start + 60));
        assert!(!is_intraday_bar_completed(second_start, 1, second_start + 59));
    }

    #[test]
    fn bt116_overseas_index_minute_incremental_completes_at_store_boundary_across_pages() {
        let mut request = incremental_index_request();
        request.key.timeframe = "5m".into();
        request.request_source = "seed_manifest".into();
        let store_to = 1_700_000_000i64;
        let partial = |timestamps: &[i64]| FetchOutcome::Partial {
            rows: fetched_seed(timestamps),
            resume_cursor: "older-page".into(),
            cause: "provider_continuation".into(),
            proof: ProviderProof {
                partial_resume_cursor: "older-page".into(),
                ..ProviderProof::default()
            },
        };
        // Exact tail hit ends the descending walk.
        match complete_at_incremental_store_boundary(
            &request,
            partial(&[store_to + 300, store_to, store_to - 300]),
            Some(store_to),
        ) {
            FetchOutcome::Complete {
                proof,
                end_proof:
                    EndProof::StoreBoundaryReached {
                        store_to_timestamp,
                        matching_page_timestamp,
                    },
                ..
            } => {
                assert_eq!(store_to_timestamp, store_to);
                assert_eq!(matching_page_timestamp, store_to);
                assert!(proof.partial_resume_cursor.is_empty());
            }
            other => panic!("exact minute store boundary must complete: {other:?}"),
        }
        // A page that only holds older bars still proves the tail is joined and
        // records the closest boundary bar.
        match complete_at_incremental_store_boundary(
            &request,
            partial(&[store_to - 300, store_to - 600]),
            Some(store_to),
        ) {
            FetchOutcome::Complete {
                end_proof:
                    EndProof::StoreBoundaryReached {
                        matching_page_timestamp,
                        ..
                    },
                ..
            } => assert_eq!(matching_page_timestamp, store_to - 300),
            other => panic!("older minute page must complete: {other:?}"),
        }
        // Only newer bars cannot complete the walk yet.
        assert!(matches!(
            complete_at_incremental_store_boundary(
                &request,
                partial(&[store_to + 300, store_to + 600]),
                Some(store_to),
            ),
            FetchOutcome::Partial { .. }
        ));
    }

    fn ls_page(payload: Value) -> crate::ls_rest::IngestionPage {
        let raw_response = payload.to_string();
        crate::ls_rest::IngestionPage {
            payload,
            tr_cont: "N".into(),
            tr_cont_key: String::new(),
            http_status: 200,
            response_at: "2026-12-15T00:00:00Z".into(),
            retries: 0,
            raw_response,
        }
    }

    #[test]
    fn bt116_t3518_no_data_without_outblocks_is_provider_no_data_not_schema_mismatch() {
        let request = incremental_index_request();
        let body = json!({"t3518InBlock": {
            "kind": "S", "symbol": "NAS@IXIC", "cnt": 500, "jgbn": "3", "nmin": 1
        }});
        let page = ls_page(json!({
            "rsp_cd": "00000",
            "rsp_msg": "자료가 존재하지 않습니다."
        }));
        match checked_ls_outcome(
            &request,
            "t3518",
            &body,
            &page,
            String::new(),
            fetched_seed(&[]),
        )
        .unwrap()
        {
            FetchOutcome::NoData { proof, end_proof } => {
                assert_eq!(proof.provider_code, "00000");
                assert_eq!(
                    end_proof,
                    EndProof::ProviderNoData {
                        provider_code: "00000".into()
                    }
                );
            }
            other => panic!("t3518 empty no-data must be ProviderNoData: {other:?}"),
        }

        let page = ls_page(json!({"rsp_cd": "00000", "rsp_msg": "조회완료"}));
        let error = checked_ls_outcome(
            &request,
            "t3518",
            &body,
            &page,
            String::new(),
            fetched_seed(&[]),
        )
        .unwrap_err();
        assert!(
            error.cause.contains("LS t3518 schema mismatch"),
            "{}",
            error.cause
        );

        let page = ls_page(json!({
            "rsp_cd": "00000",
            "rsp_msg": "자료가 존재하지 않습니다."
        }));
        let error = checked_ls_outcome(
            &request,
            "t3521",
            &body,
            &page,
            String::new(),
            fetched_seed(&[]),
        )
        .unwrap_err();
        assert!(
            error.cause.contains("LS t3521 schema mismatch"),
            "{}",
            error.cause
        );

        let page = ls_page(json!({
            "rsp_cd": "00000",
            "rsp_msg": "자료가 존재하지 않습니다.",
            "t3518OutBlock": {}
        }));
        let error = checked_ls_outcome(
            &request,
            "t3518",
            &body,
            &page,
            String::new(),
            fetched_seed(&[]),
        )
        .unwrap_err();
        assert!(
            error.cause.contains("LS t3518 schema mismatch"),
            "{}",
            error.cause
        );
    }

    #[test]
    fn bt116_t3518_drops_post_1600_et_rows_across_minute_timeframes() {
        let ts_on = |date: &str, label: &str| {
            crate::us_session::local_yyyymmdd_hhmmss_to_epoch(date, label)
        };
        let now_on = |date: &str| ts_on(date, "235959") + 86_400;
        let labels = |items: &[&str]| items.iter().map(|item| item.to_string()).collect::<Vec<_>>();
        let assert_kept = |date: &str, timeframe: &str, input: &[String], expected: &[&str], minutes: i64| {
            let mut rows: Vec<Candle> = input
                .iter()
                .map(|label| Candle::new(ts_on(date, label), 1., 1., 1., 1., 0.))
                .collect();
            filter_completed_overseas_index_intraday_rows(&mut rows, minutes, now_on(date));
            let expected: Vec<i64> = expected.iter().map(|label| ts_on(date, label)).collect();
            let got: Vec<i64> = rows.iter().map(|candle| candle.ts).collect();
            assert_eq!(got, expected, "{date} {timeframe}");
        };

        for date in ["20261214", "20260615"] {
            let mut one_minute = labels(&["155900", "160000"]);
            for minute in 1..=15 {
                one_minute.push(format!("16{minute:02}00"));
            }
            assert_kept(date, "1m", &one_minute, &["155900", "160000"], 1);
            assert_kept(
                date,
                "5m",
                &labels(&["160000", "160500", "161000"]),
                &["160000"],
                5,
            );
            assert_kept(date, "60m", &labels(&["160000", "170000"]), &["160000"], 60);
            assert_kept(date, "120m", &labels(&["160000", "180000"]), &["160000"], 120);
            assert_kept(date, "240m", &labels(&["160000", "200000"]), &["160000"], 240);
        }
    }
}
