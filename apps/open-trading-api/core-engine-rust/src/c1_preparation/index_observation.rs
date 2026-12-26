//! Typed consumer for the N16-C1A IJ_ measurement wire.
//!
//! This module is intentionally not connected to graph evaluation. Schema 2 is
//! measurement-only and cannot emit `verified`: IJ_ has no calculation date or
//! event sequence, and the official meaning of `time` is unconfirmed. A current
//! provider time therefore never proves current content.

#[allow(unused_imports)]
pub use super::observation_core::{
    parse_measurement_payload, Batch, Binding, Gap, IndexObservationWireError, SupportWindow,
    TargetState, Tick,
};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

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
