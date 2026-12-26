//! Shared pure C1 preparation, observation, and index measurement wire helpers.
//!
//! Byte-for-byte identical between WTS and BT (D578-XCORE-RUST-009).

#[cfg(test)]
use super::requirements::{Checked, Requirement, Unavailable};
#[cfg(test)]
use crate::{candle::Candle, candle_expectations::Slot};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexObservationWireError {
    Unavailable,
    UnsupportedSchema,
    UnsupportedClassification,
    InvalidRecord,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub process_boot_id: String,
    pub shard_id: i64,
    pub socket_generation: u64,
    pub registration_revision: u64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tick {
    pub classification: String,
    /// Registration number. It is never interpreted as a tick sequence.
    pub registration_id: u64,
    pub upcode: String,
    pub trading_date: Option<String>,
    pub received_at_ms: i64,
    pub provider_time: String,
    pub provider_at_kst_ms: Option<i64>,
    pub provider_time_distance_ms: Option<i64>,
    pub arrival_interval_ms: Option<i64>,
    pub shared_socket_registration_delay_ms: Option<i64>,
    pub session_segment: Option<String>,
    pub binding: Binding,
    pub registration_confirmed_before_frame: bool,
    pub first_frame_after_registration: bool,
    pub first_eligible_after_job_activation: bool,
    pub jisu: String,
    pub cvolume: String,
    pub volume: String,
    pub value: String,
    pub contaminated: bool,
    pub contamination_reasons: Vec<String>,
    pub freshness_verdict: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gap {
    pub classification: String,
    pub upcode: String,
    pub started_at_ms: i64,
    pub ended_at_ms: Option<i64>,
    pub reason: String,
    pub binding: Binding,
    /// End provenance when a fixed summary crosses a process/socket generation.
    pub end_binding: Option<Binding>,
    /// Present on fixed loss summaries; raw gaps omit it. Durability is defined
    /// by the wire contract rather than inferred from this count.
    pub lost_records: Option<u64>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupportWindow {
    pub upcode: String,
    pub name: String,
    pub period: String,
    pub session_segments: Vec<String>,
    pub calibration_trading_days: u64,
    pub independent_confirmation_trading_days: u64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TargetState {
    pub upcode: String,
    pub registration_confirmed: bool,
    pub registration_id: u64,
    pub shared_socket_registration_delay_ms: Option<i64>,
    pub first_frame_after_registration_at_ms: i64,
    pub first_eligible_after_job_activation_at_ms: i64,
    pub last_received_at_ms: i64,
    pub last_error_class: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    pub observation_schema: u64,
    pub observation_classification: String,
    pub observation_status: String,
    pub observation_last_error_class: String,
    pub observation_failures: u64,
    pub observation_dropped_records: u64,
    pub job_start_boundary: String,
    pub job_started_at_ms: i64,
    pub supported_observation_windows: Vec<SupportWindow>,
    pub unsupported_observation_policy: String,
    pub measurement_disclaimer: String,
    pub observations: Vec<Tick>,
    pub observation_gaps: Vec<Gap>,
    pub index_observation_targets: Vec<TargetState>,
}

/// Parse only the explicit index contract. A legacy/equity schema or unknown
/// classification is an error, never an empty-success result.
#[allow(dead_code)]
pub fn parse_measurement_payload(payload: &Value) -> Result<Vec<Batch>, IndexObservationWireError> {
    if payload["observation_status"].as_str() != Some("ok") {
        return Err(IndexObservationWireError::Unavailable);
    }
    let batches = payload["observation_batches"]
        .as_array()
        .ok_or(IndexObservationWireError::InvalidRecord)?;
    let mut output = Vec::new();
    for batch in batches {
        if batch["observation_schema"].as_u64() != Some(2) {
            return Err(IndexObservationWireError::UnsupportedSchema);
        }
        if batch["observation_classification"].as_str() != Some("index") {
            return Err(IndexObservationWireError::UnsupportedClassification);
        }
        if batch["observation_status"].as_str() != Some("ok") {
            return Err(IndexObservationWireError::Unavailable);
        }
        let typed: Batch = serde_json::from_value(batch.clone())
            .map_err(|_| IndexObservationWireError::InvalidRecord)?;
        if typed.job_start_boundary != "process_boot"
            || typed.unsupported_observation_policy != "reject"
            || typed.supported_observation_windows.len() != 3
        {
            return Err(IndexObservationWireError::InvalidRecord);
        }
        for tick in &typed.observations {
            if tick.classification != "index"
                || !matches!(tick.upcode.as_str(), "001" | "101" | "301")
                || tick.registration_id == 0
                || tick.binding.process_boot_id.is_empty()
                || tick.binding.socket_generation == 0
                || tick.binding.registration_revision == 0
                || tick.freshness_verdict != "not_evaluated"
            {
                return Err(IndexObservationWireError::InvalidRecord);
            }
        }
        for gap in &typed.observation_gaps {
            if gap.classification != "index"
                || !matches!(gap.upcode.as_str(), "001" | "101" | "301")
                || gap.binding.process_boot_id.is_empty()
                || gap
                    .end_binding
                    .as_ref()
                    .is_some_and(|binding| binding.process_boot_id.is_empty())
                || gap.lost_records == Some(0)
            {
                return Err(IndexObservationWireError::InvalidRecord);
            }
        }
        output.push(typed);
    }
    Ok(output)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceIdentity {
    pub market: String,
    pub listing_exchange: String,
    pub symbol: String,
    pub venue: String,
    pub tr: String,
    pub source_period: String,
    pub label: String,
    pub price: String,
}

pub fn canonical(v: &Value) -> Vec<u8> {
    fn sorted(v: &Value) -> Value {
        match v {
            Value::Object(m) => {
                let m: BTreeMap<_, _> = m.iter().map(|(k, v)| (k.clone(), sorted(v))).collect();
                serde_json::to_value(m).unwrap()
            }
            Value::Array(a) => Value::Array(a.iter().map(sorted).collect()),
            _ => v.clone(),
        }
    }
    serde_json::to_vec(&sorted(v)).unwrap()
}

pub fn digest(bytes: &[u8]) -> String {
    crate::util::sha256_hex(bytes)
}

pub fn source_key(s: &SourceIdentity) -> String {
    digest(&canonical(&serde_json::to_value(s).unwrap()))
}

#[cfg(test)]
pub fn requirements_revision(
    sources: &[SourceIdentity],
    ast: &Value,
    params: &Value,
    requirements: &Value,
) -> (Vec<u8>, String) {
    let b = canonical(
        &serde_json::json!({"sources":sources,"ast":ast,"params":params,"requirements":requirements}),
    );
    let h = digest(&b);
    (b, h)
}

#[cfg(test)]
pub fn lookup_key(s: &SourceIdentity, revision: &str) -> String {
    format!("{}:{revision}", source_key(s))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anchor {
    pub first_valid_received_at_ms: i64,
    pub effective_start_ms: i64,
    pub source_generation: String,
}

#[cfg(test)]
pub fn first_trade_ns(raw: &Value, source: &SourceIdentity) -> Checked<i128> {
    if raw.is_null() {
        return Err(Unavailable::ObservationStartPending);
    }
    if raw["market"].as_str() != Some(&source.market)
        || raw["code"].as_str() != Some(&source.symbol)
        || raw["tr"].as_str() != Some(&source.tr)
        || raw["channel"].as_str() != Some("trade")
    {
        return Err(Unavailable::Identity);
    }
    // A0 emits listing_exchange for overseas coordinates; domestic trade is a
    // combined feed, so do not fabricate a per-trade J/NX provenance check.
    if source.market == "us" && raw["listing_exchange"].as_str() != Some(&source.listing_exchange) {
        return Err(Unavailable::Identity);
    }
    let at = raw["first_valid_received_at"]
        .as_str()
        .ok_or(Unavailable::ObservationStartPending)?;
    let at = chrono::DateTime::parse_from_rfc3339(at)
        .map_err(|_| Unavailable::ObservationStartPending)?;
    Ok(i128::from(at.timestamp()) * 1_000_000_000 + i128::from(at.timestamp_subsec_nanos()))
}

#[cfg(test)]
pub struct Observation<'a> {
    pub identity: &'a SourceIdentity,
    pub expected_identity: &'a SourceIdentity,
    pub anchor: Option<&'a Anchor>,
    pub rows: &'a [Candle],
    pub slots: &'a [Slot],
    pub now: i64,
    pub capture: &'a str,
    pub explicit_failures: &'a [(i64, i64)],
    pub window_authority: bool,
    pub generation_current: bool,
}

#[cfg(test)]
pub fn eligible<'a>(
    input: &Observation<'a>,
    requirement: &Requirement,
) -> Checked<Vec<&'a Candle>> {
    if input.identity != input.expected_identity {
        return Err(Unavailable::Identity);
    }
    let anchor = input.anchor.ok_or(Unavailable::ObservationStartPending)?;
    if !input.generation_current {
        return Err(Unavailable::Generation);
    }
    if requirement.window_authority && !input.window_authority {
        return Err(Unavailable::WindowAuthority);
    }
    // capture unknown/partial alone is deliberately not a reason to reject.
    let _ = input.capture;
    let slots = input
        .slots
        .iter()
        .filter(|s| {
            s.ts.checked_mul(1000)
                .map(|v| v >= anchor.effective_start_ms)
                .unwrap_or(false)
                && s.settled_at <= input.now
        })
        .collect::<Vec<_>>();
    let needed = usize::try_from(requirement.bars).map_err(|_| Unavailable::RequirementLimit)?;
    if slots.len() < needed {
        return Err(Unavailable::Insufficient);
    }
    let actual = if requirement.recursive {
        slots.len() as u64
    } else {
        requirement.bars
    };
    super::requirements::count(actual)?;
    let wanted = if requirement.recursive {
        &slots[..]
    } else {
        &slots[slots.len() - needed..]
    };
    let mut result = Vec::new();
    for slot in wanted {
        if input.explicit_failures.iter().any(|(a, b)| {
            if slot.ts_end == slot.ts {
                *a <= slot.ts && *b > slot.ts
            } else {
                *a < slot.ts_end && *b > slot.ts
            }
        }) {
            return Err(Unavailable::ExplicitGap);
        }
        let mut rows = input.rows.iter().filter(|r| r.ts == slot.ts);
        let row = rows.next().ok_or(Unavailable::Insufficient)?;
        if rows.next().is_some()
            || ![row.open, row.high, row.low, row.close, row.volume]
                .iter()
                .all(|n| n.is_finite())
            || row.open <= 0.0
            || row.high <= 0.0
            || row.low <= 0.0
            || row.close <= 0.0
            || row.volume < 0.0
            || row.low > row.open.min(row.close)
            || row.high < row.open.max(row.close)
            || row.low > row.high
        {
            return Err(Unavailable::InvalidInput);
        }
        result.push(row);
    }
    Ok(result)
}

/// Assemble target buckets against actual N2 atomic and target grids. Every
/// required atom must exist, be settled and cover exactly the declared bucket.
/// No UTC-date/KST-count reset or partial-tail promotion is used.
#[cfg(test)]
pub fn aggregate_grid(input: &Observation<'_>, targets: &[Slot]) -> Checked<Vec<Candle>> {
    let mut output = Vec::new();
    for target in targets {
        let anchor = input.anchor.ok_or(Unavailable::ObservationStartPending)?;
        if target
            .ts
            .checked_mul(1000)
            .ok_or(Unavailable::InvalidInput)?
            < anchor.effective_start_ms
            || target.settled_at > input.now
        {
            continue;
        }
        let atoms = input
            .slots
            .iter()
            .filter(|s| {
                s.ts >= target.ts
                    && if target.ts == target.ts_end {
                        s.ts == target.ts
                    } else {
                        s.ts < target.ts_end
                    }
            })
            .cloned()
            .collect::<Vec<_>>();
        if atoms.is_empty()
            || atoms[0].ts != target.ts
            || atoms.last().unwrap().ts_end != target.ts_end
            || atoms.windows(2).any(|p| p[0].ts_end != p[1].ts)
        {
            return Err(Unavailable::Insufficient);
        }
        let local = Observation {
            slots: &atoms,
            ..*input
        };
        let rows = eligible(
            &local,
            &Requirement {
                bars: atoms.len() as u64,
                window_authority: false,
                grouped: false,
                recursive: false,
            },
        )?;
        if rows.len() != atoms.len() {
            return Err(Unavailable::Insufficient);
        }
        let first = rows[0];
        let last = rows.last().unwrap();
        let high = rows
            .iter()
            .map(|r| r.high)
            .fold(f64::NEG_INFINITY, f64::max);
        let low = rows.iter().map(|r| r.low).fold(f64::INFINITY, f64::min);
        let volume = rows.iter().map(|r| r.volume).sum::<f64>();
        if !volume.is_finite() {
            return Err(Unavailable::InvalidInput);
        }
        output.push(Candle::new(
            target.ts, first.open, high, low, last.close, volume,
        ));
    }
    Ok(output)
}

/// Values come from the caller's authoritative N2 window, not the first N
/// observed rows. ORB uses a key bound to its requested window length.
#[cfg(test)]
pub fn session_values(
    input: &Observation<'_>,
    window: &[Slot],
    orb: Option<u64>,
) -> Checked<BTreeMap<String, Value>> {
    if !input.window_authority || window.is_empty() {
        return Err(Unavailable::WindowAuthority);
    }
    let anchor = input.anchor.ok_or(Unavailable::ObservationStartPending)?;
    if input.slots.get(..window.len()) != Some(window) {
        return Err(Unavailable::WindowAuthority);
    }
    if anchor.effective_start_ms
        > window[0]
            .ts
            .checked_mul(1000)
            .ok_or(Unavailable::InvalidInput)?
        || window.iter().any(|s| s.settled_at > input.now)
    {
        return Err(Unavailable::WindowAuthority);
    }
    let scoped = Observation {
        slots: window,
        ..*input
    };
    let rows = eligible(
        &scoped,
        &Requirement {
            bars: window.len() as u64,
            window_authority: true,
            grouped: false,
            recursive: false,
        },
    )?;
    let open = rows[0].open;
    let close = rows.last().unwrap().close;
    let high = rows
        .iter()
        .map(|r| r.high)
        .fold(f64::NEG_INFINITY, f64::max);
    let low = rows.iter().map(|r| r.low).fold(f64::INFINITY, f64::min);
    let volume = rows.iter().map(|r| r.volume).sum::<f64>();
    let value = rows.iter().map(|r| r.close * r.volume).sum::<f64>();
    if !volume.is_finite() || !value.is_finite() {
        return Err(Unavailable::InvalidInput);
    }
    let mut out = BTreeMap::from([
        ("open".into(), Value::from(open)),
        ("close".into(), Value::from(close)),
        ("high".into(), Value::from(high)),
        ("low".into(), Value::from(low)),
        ("volume".into(), Value::from(volume)),
        ("value".into(), Value::from(value)),
        ("turnover".into(), Value::from(value)),
        ("change_pct".into(), Value::from((close / open - 1.) * 100.)),
    ]);
    if let Some(n) = orb {
        if n != window.len() as u64 {
            return Err(Unavailable::WindowAuthority);
        };
        out.insert(format!("orb_high:{n}"), Value::from(high));
        out.insert(format!("orb_low:{n}"), Value::from(low));
    }
    Ok(out)
}

/// Preserve A0 boot/socket/registration facts as a content-bound capture tuple.
/// No monotonic counter here is promoted to durable coverage or completeness.
#[cfg(test)]
pub fn capture_fact(raw: &Value, source: &SourceIdentity) -> Checked<(i128, String)> {
    let at = first_trade_ns(raw, source)?;
    if raw["process_boot_id"].as_str().is_none_or(str::is_empty)
        || raw["socket_generation"]
            .as_u64()
            .filter(|n| *n > 0)
            .is_none()
        || raw["registration_revision"]
            .as_u64()
            .filter(|n| *n > 0)
            .is_none()
        || raw["shard_id"].as_u64().is_none()
    {
        return Err(Unavailable::ObservationStartPending);
    }
    let bytes = canonical(
        &serde_json::json!({"source":source,"process_boot_id":raw["process_boot_id"],"socket_generation":raw["socket_generation"],"shard_id":raw["shard_id"],"registration_revision":raw["registration_revision"],"feed_axis":raw["feed_axis"],"first_valid_received_at":raw["first_valid_received_at"]}),
    );
    Ok((at, digest(&bytes)))
}

pub(crate) fn minute_tf_minutes(timeframe: &str) -> Option<u64> {
    let tf = crate::graph_runtime::model::normalize_series_timeframe(timeframe, "1d");
    if !crate::indicator_context::is_intraday_timeframe(&tf) {
        return None;
    }
    let n = tf[..tf.len() - 1].parse::<u64>().ok()?;
    Some(if tf.ends_with('h') { n * 60 } else { n })
}
