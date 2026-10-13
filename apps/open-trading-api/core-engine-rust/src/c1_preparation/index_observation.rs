//! Typed consumer for the N16-C1A IJ_ measurement wire.
//!
//! This module is intentionally not connected to graph evaluation. Schema 2 is
//! measurement-only and cannot emit `verified`: IJ_ has no calculation date or
//! event sequence, and the official meaning of `time` is unconfirmed. A current
//! provider time therefore never proves current content.

use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexObservationWireError {
    Unavailable,
    UnsupportedSchema,
    UnsupportedClassification,
    InvalidRecord,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    pub process_boot_id: String,
    pub shard_id: i64,
    pub socket_generation: u64,
    pub registration_revision: u64,
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn tick() -> Value {
        serde_json::json!({
            "classification":"index",
            "registration_id":3,
            "upcode":"001",
            "trading_date":"20260921",
            "received_at_ms":1789948800001i64,
            "provider_time":"090000",
            "provider_at_kst_ms":1789948800000i64,
            "provider_time_distance_ms":1,
            "arrival_interval_ms":null,
            "shared_socket_registration_delay_ms":0,
            "session_segment":"regular",
            "binding":{"process_boot_id":"boot","shard_id":0,"socket_generation":1,"registration_revision":3},
            "registration_confirmed_before_frame":true,
            "first_frame_after_registration":true,
            "first_eligible_after_job_activation":true,
            "jisu":"2600.10",
            "cvolume":"1",
            "volume":"10",
            "value":"20",
            "contaminated":false,
            "contamination_reasons":[],
            "freshness_verdict":"not_evaluated"
        })
    }

    fn batch(observations: Vec<Value>) -> Value {
        serde_json::json!({
            "observation_schema":2,
            "observation_classification":"index",
            "observation_status":"ok",
            "observation_last_error_class":"",
            "observation_failures":0,
            "observation_dropped_records":0,
            "job_start_boundary":"process_boot",
            "job_started_at_ms":1789948700000i64,
            "supported_observation_windows":[
                {"upcode":"001","name":"KOSPI","period":"tick_arrival","session_segments":["opening_auction","regular","closing_auction"],"calibration_trading_days":5,"independent_confirmation_trading_days":5},
                {"upcode":"101","name":"KOSPI200","period":"tick_arrival","session_segments":["opening_auction","regular","closing_auction"],"calibration_trading_days":5,"independent_confirmation_trading_days":5},
                {"upcode":"301","name":"KOSDAQ","period":"tick_arrival","session_segments":["opening_auction","regular","closing_auction"],"calibration_trading_days":5,"independent_confirmation_trading_days":5}
            ],
            "unsupported_observation_policy":"reject",
            "measurement_disclaimer":"measurement only",
            "observations":observations,
            "observation_gaps":[],
            "index_observation_targets":[]
        })
    }

    #[test]
    fn n16c1a_legacy_or_unknown_contract_is_not_silent_success() {
        for payload in [
            serde_json::json!({"observation_status":"ok","observation_batches":[{"observation_schema":1,"observation_classification":"index","observation_status":"ok","observations":[]}]}),
            serde_json::json!({"observation_status":"ok","observation_batches":[{"observation_schema":2,"observation_classification":"trade","observation_status":"ok","observations":[]}]}),
        ] {
            assert!(parse_measurement_payload(&payload).is_err());
        }
    }

    #[test]
    fn n16c1a_measurement_wire_never_promotes_verified() {
        let payload = serde_json::json!({"observation_status":"ok","observation_batches":[batch(vec![tick()])]});
        let parsed = parse_measurement_payload(&payload).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].observations.len(), 1);
        assert_eq!(parsed[0].observations[0].freshness_verdict, "not_evaluated");

        let mut promoted = tick();
        promoted["freshness_verdict"] = Value::String("verified".to_string());
        let payload = serde_json::json!({"observation_status":"ok","observation_batches":[batch(vec![promoted])]});
        assert_eq!(
            parse_measurement_payload(&payload),
            Err(IndexObservationWireError::InvalidRecord)
        );
    }

    #[test]
    fn n16c1a_durable_loss_summary_reaches_typed_consumer() {
        let mut value = batch(vec![]);
        value["observation_gaps"] = serde_json::json!([{
            "classification":"index",
            "upcode":"001",
            "started_at_ms":1789948800000i64,
            "ended_at_ms":1789948801000i64,
            "reason":"gap_history_truncated",
            "binding":{"process_boot_id":"boot","shard_id":0,"socket_generation":1,"registration_revision":3},
            "end_binding":null,
            "lost_records":7
        }]);
        let payload = serde_json::json!({"observation_status":"ok","observation_batches":[value]});
        let parsed = parse_measurement_payload(&payload).unwrap();
        assert_eq!(parsed[0].observation_gaps[0].lost_records, Some(7));
        let mut value = payload.clone();
        let gap = &mut value["observation_batches"][0]["observation_gaps"][0];
        gap["lost_records"] = serde_json::json!(2);
        gap["end_binding"] = serde_json::json!({"process_boot_id":"boot","shard_id":0,"socket_generation":2,"registration_revision":3});
        let parsed = parse_measurement_payload(&value).unwrap();
        let gap = &parsed[0].observation_gaps[0];
        assert_eq!(gap.lost_records, Some(2));
        assert_eq!(gap.binding.socket_generation, 1);
        assert_eq!(gap.end_binding.as_ref().unwrap().socket_generation, 2);
    }

    #[test]
    fn n16c1a_actual_go_fallback_output_reaches_typed_consumer() {
        let fallback: Value = serde_json::from_str(include_str!(
            "../../../contracts/index-observation-fallback-gap-v1.fixture.json"
        ))
        .unwrap();
        let mut value = batch(vec![]);
        value["observation_gaps"] = Value::Array(vec![fallback]);
        let payload = serde_json::json!({"observation_status":"ok","observation_batches":[value]});
        let parsed = parse_measurement_payload(&payload).unwrap();
        let gap = &parsed[0].observation_gaps[0];
        assert_eq!(gap.reason, "journal_queue_full");
        assert_eq!(gap.lost_records, Some(2));
        assert_eq!(gap.binding.process_boot_id, "n16c1a-repair");
        // U27-3: retain the consumer check supported by the archived Go output.
        // This fixture has no end_binding; do not fabricate reordered merge output.
        assert_eq!(gap.binding.socket_generation, 1);
    }

}
