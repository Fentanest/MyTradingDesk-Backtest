//! N16 unknown producer on existing chart routes. Content identities are not
//! capture proof. Missing source/calendar facts stay unavailable; no new broker
//! request, writer, timetable, TTL or positive capability is introduced here.
use crate::{
    intraday_evidence::{Codec, ProducerResult},
    intraday_generation as binding,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{path::Path, sync::OnceLock};

pub fn unavailable(payload: &mut Value, reason: &str) {
    if let Some(o) = payload.as_object_mut() {
        o.remove("intraday_evidence");
        o.insert(
            "intraday_evidence_result".into(),
            serde_json::to_value(ProducerResult {
                error: Some(reason.into()),
                evidence: None,
            })
            .unwrap(),
        );
    }
}
fn codec() -> Result<&'static Codec, &'static str> {
    static CODEC: OnceLock<Result<Codec, &'static str>> = OnceLock::new();
    CODEC
        .get_or_init(|| load_bundle(&crate::calendar_contract::contract_dir()))
        .as_ref()
        .map_err(|e| *e)
}
pub fn load_bundle(dir: &Path) -> Result<Codec, &'static str> {
    use crate::generated_intraday_bundle::*;
    let read = |file: &str, want: &str| -> Result<Vec<u8>, &'static str> {
        let b = std::fs::read(dir.join(file)).map_err(|_| "generation_unavailable:policy")?;
        let got: String = Sha256::digest(&b)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if got != want {
            return Err("generation_unavailable:policy");
        };
        Ok(b)
    };
    let schema = read("intraday-evidence-v1.schema.json", SCHEMA_SHA256)?;
    let us = read("us-session-contract.json", US_CONTRACT_SHA256)?;
    let raw = std::fs::read(dir.join("intraday-evidence-policy-v1.json"))
        .or_else(|_| std::fs::read(dir.join("generated/intraday-evidence-policy-v1.json")))
        .map_err(|_| "generation_unavailable:policy")?;
    let policy: Value =
        serde_json::from_slice(&raw).map_err(|_| "generation_unavailable:policy")?;
    if policy["policy"].as_str() != Some(POLICY_GENERATION) {
        return Err("generation_unavailable:policy");
    };
    Codec::new(&schema, &us).map_err(|_| "invalid_producer_context")
}
/// Build all non-response fields first; the temporary descriptor is internal
/// and is never sent. Only the final content-bound object reaches the codec.
pub struct ProducerClock {
    pub as_of: i64,
    pub fetched_at: Option<i64>,
}
pub fn produce(
    codec: &Codec,
    kind: &str,
    identity: Value,
    generation: Value,
    clock: ProducerClock,
    fetch: Value,
    rows: &Value,
) -> ProducerResult {
    let ProducerClock { as_of, fetched_at } = clock;
    for key in ["calendar", "slot_contract", "policy"] {
        if generation[key].as_str().is_none_or(str::is_empty) {
            return ProducerResult {
                error: Some(format!("generation_unavailable:{key}")),
                evidence: None,
            };
        }
    }
    let mut e = json!({"schema_version":1,"capabilities":[],"status":"unavailable","reason":"evidence_not_available","identity":identity,"as_of_ts":as_of,"data_as_of_ts":null,"fetched_at_ts":fetched_at,"fresh_until_ts":null,"retry_after_ts":null,"generation":generation,"observation":null,"fetch":fetch,"slots":[],"proofs":[],"coverage":{"window_complete":false,"verified_prefix_end_ts":null},"truncated":false,"next_from_ts":null});
    let result = binding::rows(rows).and_then(|rows_hash| binding::response(kind, &e, &rows_hash));
    match result {
        Ok(response) => e["generation"]["response"] = json!(response),
        Err(reason) => {
            return ProducerResult {
                error: Some(reason.into()),
                evidence: None,
            }
        }
    }
    let input = json!({"identity":e["identity"],"generation":e["generation"],"as_of_ts":as_of,"fetched_at_ts":fetched_at,"fetch":e["fetch"]});
    codec.unknown(&input)
}
fn install(payload: &mut Value, result: ProducerResult) {
    if let Some(e) = result.evidence {
        payload
            .as_object_mut()
            .unwrap()
            .remove("intraday_evidence_result");
        payload["intraday_evidence"] = e
    } else {
        unavailable(
            payload,
            result
                .error
                .as_deref()
                .unwrap_or("invalid_producer_context"),
        )
    }
}
pub fn kr_today(payload: &mut Value, consistent: bool) {
    if !consistent {
        unavailable(payload, "generation_changed");
        return;
    }
    let codec = match codec() {
        Ok(c) => c,
        Err(r) => {
            unavailable(payload, r);
            return;
        }
    };
    let calendar = payload["calendar_proof"]["proof_id"].as_str().unwrap_or("");
    let slot = payload["candle_slot_contract_sha256"]
        .as_str()
        .unwrap_or("");
    if payload["calendar_state"] != "KnownOpen" || calendar.is_empty() {
        unavailable(payload, "generation_unavailable:calendar");
        return;
    }
    let (Some(from), Some(to)) = (
        payload["window"]["start_ts"].as_i64(),
        payload["window"]["end_ts"].as_i64(),
    ) else {
        unavailable(payload, "range_not_supported");
        return;
    };
    if from >= to {
        unavailable(payload, "range_not_supported");
        return;
    }
    let venue = payload["venue"].as_str().unwrap_or("");
    let listing = match venue {
        "krx" => "KRX",
        "nxt" => "NXT",
        "unified" => "UNIFIED",
        _ => {
            unavailable(payload, "invalid_producer_context");
            return;
        }
    };
    let as_of = payload["as_of"]
        .as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp());
    let Some(as_of) = as_of else {
        unavailable(payload, "invalid_producer_context");
        return;
    };
    let termination = payload["source_diagnostics"]["provider_termination"]
        .as_str()
        .unwrap_or("unknown");
    let state = match termination {
        "skipped_by_guard" | "source_unavailable" => "not_attempted",
        "provider_error" | "timeout" => "failed",
        "unknown" => "unknown",
        _ => "returned",
    };
    let identity = json!({"provider":"ls","market":"KR","listing_exchange":listing,"symbol":payload["symbol"],"venue":venue,"price_basis":"unknown","source_period":"1m","label_version":"interval_start.v1","trading_date":payload["trading_date"],"from_ts":from,"to_ts":to});
    let generation = json!({"calendar":calendar,"slot_contract":slot,"source":binding::source(&payload["source_generation"]),"evidence":null,"policy":crate::generated_intraday_bundle::POLICY_GENERATION});
    let result = produce(
        codec,
        "kr_today",
        identity,
        generation,
        ProducerClock {
            as_of,
            fetched_at: None,
        },
        json!({"state":state,"stop_reason":termination,"page_chain_hash":null}),
        &payload["candles"],
    );
    install(payload, result)
}
/// Existing legacy/period paths cannot prove a single normalized source window.
/// This transport result is deliberate support status, not a new chart failure.
pub fn unsupported(payload: &mut Value) {
    unavailable(payload, "range_not_supported")
}
#[cfg(test)]
#[path = "intraday_adapter/tests.rs"]
mod tests;

/// Frozen acquisition facts for the single-day US route. Calendar slots are
/// consulted once before the source leg, never presented as received coverage.
pub struct UsPending {
    snapshot: Option<std::sync::Arc<crate::data_integrity_ledger::live_snapshot::LiveSnapshot>>,
    value: Value,
}
pub fn begin_us(
    data_root: &str,
    day: &str,
    days: Option<u32>,
    minutes: Option<u32>,
    as_of: i64,
) -> UsPending {
    let mut pending = UsPending {
        snapshot: None,
        value: json!({"error":"range_not_supported","as_of":as_of}),
    };
    if days != Some(1) || minutes.is_none() {
        return pending;
    }
    let load = || -> anyhow::Result<_> {
        use crate::candle_expectations::{ExpectationEngine, SlotOutcome};
        let date = chrono::NaiveDate::parse_from_str(day, "%Y%m%d")?;
        let snapshot = crate::data_integrity_ledger::live_snapshot::load(data_root)?;
        let engine = ExpectationEngine::with_loaded_calendar(
            snapshot.clone(),
            &crate::calendar_contract::contract_dir(),
            snapshot.contract.clone(),
            0,
        )?;
        let mut windows = serde_json::Map::new();
        for session in ["daytime", "premarket", "regular", "after"] {
            if let SlotOutcome::Available {
                slots,
                calendar_proof,
            } = engine.expected_slots(session, date, &format!("{}m", minutes.unwrap()))?
            {
                let from = slots.iter().map(|s| s.ts).min();
                let to = slots.iter().map(|s| s.ts_end).max();
                windows.insert(session.into(),json!({"from":from,"to":to,"calendar":calendar_proof.proof_id,"slot":calendar_proof.candle_slot_contract_sha256}));
            }
        }
        if !snapshot.is_current()? {
            anyhow::bail!("changed")
        }
        Ok((
            snapshot,
            json!({"date":date.to_string(),"as_of":as_of,"windows":windows}),
        ))
    };
    match load() {
        Ok((snapshot, value)) => {
            pending.snapshot = Some(snapshot);
            pending.value = value
        }
        Err(_) => pending.value["error"] = json!("generation_unavailable:calendar"),
    };
    pending
}
impl UsPending {
    pub fn finish(mut self) -> Value {
        if self
            .snapshot
            .as_ref()
            .is_some_and(|s| !s.is_current().unwrap_or(false))
        {
            self.value = json!({"error":"generation_changed"})
        };
        self.value
    }
}
pub fn us_chart(payload: &mut Value, acquired: Option<&Value>) {
    let Some(a) = acquired else {
        unsupported(payload);
        return;
    };
    if let Some(reason) = a["error"].as_str() {
        unavailable(payload, reason);
        return;
    }
    let codec = match codec() {
        Ok(c) => c,
        Err(r) => {
            unavailable(payload, r);
            return;
        }
    };
    let session = payload["session"].as_str().unwrap_or("");
    let w = &a["windows"][session];
    let (Some(from), Some(to)) = (w["from"].as_i64(), w["to"].as_i64()) else {
        unsupported(payload);
        return;
    };
    if from >= to {
        unsupported(payload);
        return;
    }
    // The response resolver has an explicit LS listing axis. A guessed default
    // is removed again by with_exchange_basis before the response is returned.
    let listing = match payload["exchcd"].as_str() {
        Some("82") => "NAS",
        _ => {
            unavailable(payload, "invalid_producer_context");
            return;
        }
    };
    let period = payload["period"].as_str().unwrap_or("");
    if !period.ends_with('m') || payload["bar_labeling"] != "interval_start" {
        unsupported(payload);
        return;
    }
    let identity = json!({"provider":"ls","market":"US","listing_exchange":listing,"symbol":payload["symbol"],"venue":session,"price_basis":"unknown","source_period":period,"label_version":"interval_start.v1","trading_date":a["date"],"from_ts":from,"to_ts":to});
    let generation = json!({"calendar":w["calendar"],"slot_contract":w["slot"],"source":null,"evidence":null,"policy":crate::generated_intraday_bundle::POLICY_GENERATION});
    let outcome = payload["live_leg_outcome"].as_str().unwrap_or("unknown");
    let state = match outcome {
        "skipped" => "not_attempted",
        "error" => "failed",
        "bars" | "no_row" => "returned",
        _ => "unknown",
    };
    let stop = if outcome.is_empty() {
        "unknown"
    } else {
        outcome
    };
    let result = produce(
        codec,
        "us_chart",
        identity,
        generation,
        ProducerClock {
            as_of: a["as_of"].as_i64().unwrap_or(0),
            fetched_at: None,
        },
        json!({"state":state,"stop_reason":stop,"page_chain_hash":null}),
        &payload["candles"],
    );
    install(payload, result)
}

/// Acquisition ownership is immutable: refreshed metadata can only confirm the
/// same grid/contract and original RawDay. Rebinding old rows to a new generation
/// or retrying the broker leg would fabricate acquisition evidence.
pub struct KrRead<'a> {
    pub data_root: &'a str,
    pub symbol: &'a str,
    pub venue: &'a str,
    pub as_of: chrono::DateTime<chrono::Utc>,
    pub grid: &'a crate::candle_expectations::LiveSlots,
    pub source_grid: &'a crate::candle_expectations::LiveSlots,
    pub snapshot: std::sync::Arc<crate::data_integrity_ledger::live_snapshot::LiveSnapshot>,
    pub raw: Option<&'a crate::candle_store::today::RawDay>,
}
#[cfg(test)]
type KrHook = Box<dyn FnMut(&str, &str) + Send>;
#[cfg(test)]
type SharedKrHook = std::sync::Arc<std::sync::Mutex<KrHook>>;
#[cfg(test)]
thread_local! { static KR_HOOK: std::cell::RefCell<Option<SharedKrHook>> = const { std::cell::RefCell::new(None) }; }
#[cfg(test)]
pub(crate) struct KrHookGuard;
#[cfg(test)]
impl Drop for KrHookGuard {
    fn drop(&mut self) {
        KR_HOOK.with(|h| *h.borrow_mut() = None);
    }
}
#[cfg(test)]
pub(crate) fn kr_test_hook(hook: KrHook) -> KrHookGuard {
    attach_kr_hook(std::sync::Arc::new(std::sync::Mutex::new(hook)))
}
/// BT #126: this thread's hook, to be attached on a blocking worker.
#[cfg(test)]
pub(crate) fn current_kr_hook() -> Option<SharedKrHook> {
    KR_HOOK.with(|h| h.borrow().clone())
}
#[cfg(test)]
pub(crate) fn attach_kr_hook(hook: SharedKrHook) -> KrHookGuard {
    KR_HOOK.with(|h| {
        assert!(h.borrow().is_none());
        *h.borrow_mut() = Some(hook);
    });
    KrHookGuard
}
pub(crate) fn kr_phase(data_root: &str, phase: &str) {
    #[cfg(test)]
    if let Some(hook) = current_kr_hook() {
        (hook.lock().unwrap())(data_root, phase);
    }
    #[cfg(not(test))]
    let _ = (data_root, phase);
}
pub fn finish_kr_read(payload: &mut Value, acquired: KrRead<'_>) {
    use crate::candle_expectations::ExpectationEngine;
    let current = |snapshot: &crate::data_integrity_ledger::live_snapshot::LiveSnapshot| {
        kr_phase(acquired.data_root, "metadata_check");
        let calendar = snapshot.is_current().unwrap_or(false);
        let source = acquired.raw.is_none_or(|raw| {
            crate::candle_store::today::generation_is_current(
                acquired.data_root,
                acquired.venue,
                acquired.symbol,
                raw,
            )
        });
        calendar && source
    };
    let mut snapshot = acquired.snapshot.clone();
    kr_phase(acquired.data_root, "before_evidence");
    for attempt in 0..2 {
        if attempt == 1 {
            kr_phase(acquired.data_root, "metadata_reload");
            let refreshed = (|| -> anyhow::Result<_> {
                let next = crate::data_integrity_ledger::live_snapshot::load(acquired.data_root)?;
                let engine = ExpectationEngine::with_loaded_calendar(
                    next.clone(),
                    &crate::calendar_contract::contract_dir(),
                    next.contract.clone(),
                    0,
                )?;
                let date = acquired
                    .as_of
                    .with_timezone(&chrono_tz::Asia::Seoul)
                    .date_naive();
                let market = payload["market_session"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("missing acquired market"))?;
                let grid = engine.expected_live_slots(market, date, "3m")?;
                let source_grid = engine.expected_live_slots(market, date, "1m")?;
                if next.contract.sha256 != acquired.snapshot.contract.sha256
                    || serde_json::to_value(&grid)? != serde_json::to_value(acquired.grid)?
                    || serde_json::to_value(&source_grid)?
                        != serde_json::to_value(acquired.source_grid)?
                {
                    anyhow::bail!("acquired calendar changed");
                }
                Ok(next)
            })();
            match refreshed {
                Ok(next) => snapshot = next,
                Err(_) => break,
            }
        }
        if !current(&snapshot) {
            continue;
        }
        kr_today(payload, true);
        kr_phase(acquired.data_root, "after_evidence");
        if current(&snapshot) {
            return;
        }
    }
    unavailable(payload, "generation_changed");
}
