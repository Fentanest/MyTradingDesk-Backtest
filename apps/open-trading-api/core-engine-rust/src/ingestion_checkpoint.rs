//! Read-only UI projection. Never deserialize this view back into collector state.
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{fs::File, io::Read, path::Path};

// Admission envelope: 64 MiB campaign metadata + 100,000 coordinate
// records at 4 KiB + EXECUTION_CAP KIS pages at 8 KiB, rounded up to 1 GiB.
// Manifests: 64 MiB metadata + 100,000 records at 16 KiB, rounded to 2 GiB.
// The copied period manifests contain records up to 15,404 bytes (allowed/missing).
// Both US owners use UsUpdateState/UpdateLeg: no retained per-call KIS journal,
// but isolated legs and period completion sets consume the record allowance.
// IMPORTANT: these byte allowances are an admission envelope, NOT enforced
// writer bounds. PageProof.reason, period allowed/missing sets, US carry-over
// isolation and provider diagnostics have no producer byte/count ceiling.
// A universal producer upper bound cannot be claimed without a writer contract.
// Keep the fixed ceiling and the producer-budget regression test together.
pub(crate) const READ_CAP: usize = 1 << 30;
pub(crate) const MANIFEST_CAP: usize = 2 << 30;
// 12,000 symbols × (D + nine minute periods), with headroom.
pub(crate) const US_DAILY_TASK_CAP: usize = 128_000;
#[cfg(test)]
const METADATA_BYTES: usize = 64 << 20;
#[cfg(test)]
const COORDINATES: usize = 100_000;
#[cfg(test)]
const RECORD_BYTES: usize = 4 << 10;
#[cfg(test)]
const PAGE_BYTES: usize = 8 << 10;
#[cfg(test)]
const MANIFEST_RECORD_BYTES: usize = 16 << 10;

#[derive(Clone, Copy)]
enum View {
    Checkpoint,
    Journal,
    Coordinates,
    State,
    Halt,
    Isolations,
    Isolation,
    Leg,
    Symbol,
    BasisChange,
}
impl View {
    fn child(self, key: &str) -> Option<Self> {
        match (self, key) {
            (Self::Checkpoint, "journal") => Some(Self::Journal),
            (Self::Checkpoint, "coordinates") => Some(Self::Coordinates),
            (Self::Checkpoint, "basis_markers") => Some(Self::Coordinates),
            (Self::Checkpoint, "isolated") => Some(Self::Isolations),
            (Self::Checkpoint, "inflight") | (Self::Isolations, _) => Some(Self::Isolation),
            (Self::Coordinates, _) | (Self::Isolation, "state") => Some(Self::State),
            (Self::State, "basis_change") => Some(Self::BasisChange),
            (Self::State, "halt") => Some(Self::Halt),
            (Self::Isolation, "leg") => Some(Self::Leg),
            (Self::Leg, "symbol") => Some(Self::Symbol),
            _ => None,
        }
    }
    fn keep(self, key: &str) -> bool {
        match self {
            Self::Checkpoint => matches!(
                key,
                "campaign_id"
                    | "target_date"
                    | "updated_at"
                    | "started_at"
                    | "finished_at"
                    | "retry_pending"
                    | "breaker_retry_count"
                    | "breaker_next_retry_at"
                    | "requeued_provisional_count"
                    | "execution_settled"
                    | "coverage_complete"
                    | "done"
                    | "unresolved_count"
                    | "denominator"
                    | "frozen_work_ref"
                    | "total"
                    | "settled_count"
                    | "coverage_counts"
                    | "scope_blocks"
                    | "boundary_plans"
                    | "legs_total"
                    | "next_leg"
                    | "boundary_plan"
                    | "superseded_count"
                    | "last_superseded"
                    | "calendar_wait"
                    | "daily_targets"
                    | "skipped_closed_days"
            ),
            Self::State => matches!(
                key,
                "campaign_id"
                    | "asset"
                    | "market"
                    | "venue"
                    | "symbol"
                    | "timeframe"
                    | "bucket_id"
                    | "execution_state"
                    | "coverage_state"
                    | "ls_attempts"
                    | "kis_attempts"
                    | "source"
                    | "next_retry_at"
                    | "last_error_class"
                    | "last_seen_at"
                    | "proof_ids"
                    | "resolved_at"
                    | "was_isolated"
                    | "basis_change"
            ),
            Self::BasisChange => matches!(
                key,
                "detected_at" | "reference_bucket" | "ratio" | "issue_kind"
            ),
            Self::Halt => key == "status",
            Self::Journal => key == "settled",
            Self::Isolation => key == "policy_retired_execution",
            Self::Leg => matches!(key, "period" | "bucket_id" | "target_date" | "security_key"),
            Self::Symbol => key == "symbol",
            _ => false,
        }
    }
}
impl<'de> DeserializeSeed<'de> for View {
    type Value = Value;
    fn deserialize<D: serde::Deserializer<'de>>(self, de: D) -> Result<Value, D::Error> {
        struct Fields(View);
        impl<'de> Visitor<'de> for Fields {
            type Value = Value;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("checkpoint object or null")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Value, E> {
                // A legacy null halt has the same default fields as an omitted check.
                Ok(if matches!(self.0, View::Halt) {
                    Value::Object(Map::new())
                } else {
                    Value::Null
                })
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
                let mut fields = Map::new();
                let mut private_error: Option<String> = None;
                while let Some(key) = map.next_key::<String>()? {
                    if matches!(self.0, View::State) && key == "last_error" {
                        // Derive the public code here; raw diagnostics must not
                        // get cloned into either reader's retained members.
                        private_error = map.next_value()?;
                    } else if matches!(self.0, View::Checkpoint) && key == "stopped_because" {
                        let reason: Option<String> = map.next_value()?;
                        fields.insert(
                            "stopped_reason".into(),
                            super::stopped_reason(reason.as_deref()),
                        );
                    } else if let Some(child) = self.0.child(&key) {
                        fields.insert(key, map.next_value_seed(child)?);
                    } else if self.0.keep(&key) {
                        fields.insert(key, map.next_value::<Value>()?);
                    } else {
                        // In particular kis_pages and its pending provider payload never
                        // become Value trees or get cloned into expected-coordinate members.
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                if matches!(self.0, View::State) {
                    let class = fields
                        .get("last_error_class")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let kind = super::issue_kind_of(class, private_error.as_deref().unwrap_or(""));
                    fields.insert("issue_kind".into(), Value::String(kind.into()));
                }
                Ok(Value::Object(fields))
            }
        }
        de.deserialize_any(Fields(self))
    }
}

pub(crate) fn from_slice(bytes: &[u8]) -> serde_json::Result<Value> {
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let value = View::Checkpoint.deserialize(&mut de)?;
    de.end()?;
    Ok(value)
}

/// D544: a zero-task checkpoint is an accepted completed closed-day skip only
/// when the producer recorded the exact reason and a nonempty, well-formed skip
/// fact list. Any other zero-task checkpoint remains fail-closed.
pub(crate) fn scheduled_confirmed_closed_day_skip(raw: &Value) -> bool {
    if raw.get("stopped_reason").and_then(Value::as_str) != Some("scheduled_confirmed_closed_day") {
        return false;
    }
    let Some(skips) = raw.get("skipped_closed_days").and_then(Value::as_array) else {
        return false;
    };
    !skips.is_empty()
        && skips.iter().all(|skip| {
            skip.get("venue")
                .and_then(Value::as_str)
                .is_some_and(|venue| !venue.is_empty())
                && skip.get("date").and_then(Value::as_str).is_some_and(|date| {
                    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
                })
                && skip.get("reason").and_then(Value::as_str)
                    == Some("scheduled_confirmed_closed_day")
                && skip.get("periods").and_then(Value::as_array).is_some_and(|periods| {
                    !periods.is_empty()
                        && periods
                            .iter()
                            .all(|period| period.as_str().is_some_and(|p| !p.is_empty()))
                })
                && skip.get("proof").and_then(Value::as_object).is_some_and(|proof| {
                    proof
                        .get("proof_id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| !id.is_empty())
                })
        })
}

// The bounded source buffer is dropped before either caller opens the manifest.
// IgnoredAny skips large subtrees without allocating them. Slice parsing also
// avoids the per-byte Read overhead measured above the UI deadline at the cap.
pub(crate) fn read(path: &Path, cap: usize) -> Result<(Value, String), super::Failure> {
    use super::Failure;
    #[cfg(test)]
    {
        *super::READS
            .lock()
            .unwrap()
            .entry(path.to_path_buf())
            .or_default() += 1;
    }
    let file = File::open(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Failure("absent", "checkpoint_absent")
        } else {
            Failure("io_error", "checkpoint_io_error")
        }
    })?;
    let size = file
        .metadata()
        .map_err(|_| Failure("io_error", "checkpoint_io_error"))?
        .len();
    if size > cap as u64 {
        return Err(Failure("too_large", "too_large"));
    }
    let mut bytes = Vec::with_capacity(size as usize + 1);
    file.take(cap as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure("io_error", "checkpoint_io_error"))?;
    if bytes.len() > cap {
        return Err(Failure("too_large", "too_large"));
    }
    let generation = hex::encode(Sha256::digest(&bytes));
    let value = from_slice(&bytes).map_err(|_| Failure("invalid", "malformed_checkpoint"))?;
    Ok((value, generation))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admission_envelope_tracks_collector_budgets() {
        use crate::candle_store::kis_pages::{COORDINATE_CAP, EXECUTION_CAP};
        // A producer budget edit requires an explicit size/memory reassessment,
        // even while the rounded admission ceiling still has spare room.
        assert_eq!((COORDINATE_CAP, EXECUTION_CAP), (512, 65_536));
        let envelope =
            METADATA_BYTES + COORDINATES * RECORD_BYTES + EXECUTION_CAP as usize * PAGE_BYTES;
        assert!(READ_CAP >= envelope);
        assert!(MANIFEST_CAP >= METADATA_BYTES + COORDINATES * MANIFEST_RECORD_BYTES);
    }
    #[test]
    fn skips_private_payloads_without_filling_missing_required_fields() {
        let value = from_slice(br#"{"coordinates":{"k":{"symbol":"005930","kis_pages":{"pages":[{"request":{"large":"unused"}}]},"last_error":"private"}},"isolated":{"k":{"state":{"kis_pages":[1,2,3],"symbol":"AAPL"},"leg":{"symbol":{"symbol":"AAPL","name":"unused"},"security_key":"cik-0000320193__sym-AAPL__g-001","completion":{"allowed":["unused"]}}}},"period_exhausted":{"unused":[1,2,3]},"inflight":{"state":{"symbol":"AAPL"},"leg":{"period":"1m","security_key":"fb__exch-NAS__sym-AAPL__g-002","completion":{"allowed":["unused"]}}}}"#).unwrap();
        assert_eq!(
            value["coordinates"]["k"],
            serde_json::json!({"symbol":"005930","issue_kind":"other"})
        );
        assert!(value["coordinates"]["k"].get("last_error").is_none());
        assert!(value["isolated"]["k"]["state"].get("kis_pages").is_none());
        assert!(value["isolated"]["k"]["leg"].get("completion").is_none());
        assert_eq!(
            value["isolated"]["k"]["leg"]["security_key"],
            "cik-0000320193__sym-AAPL__g-001"
        );
        assert_eq!(
            value["inflight"]["leg"]["security_key"],
            "fb__exch-NAS__sym-AAPL__g-002"
        );
        assert!(value["inflight"]["leg"].get("completion").is_none());
        assert!(value.get("period_exhausted").is_none());
        assert!(value.get("campaign_id").is_none());
        assert!(from_slice(br#"{"coordinates":{"k":{"kis_pages":[}}}"#).is_err());
    }

    #[test]
    fn bt72_view_keeps_every_leg_and_state_field_the_summary_reads() {
        let value = from_slice(
            br#"{"coordinates":{},"isolated":{"k":{"leg":{"period":"D","bucket_id":"D:2026-09-04","target_date":"2026-09-04","security_key":"cik-1__sym-X","symbol":{"symbol":"X","name":"unused"},"completion":{"allowed":["unused"]}},"state":{"bucket_id":"D:2026-09-04","symbol":"X","timeframe":"D","execution_state":"settled","was_isolated":true,"kis_pages":[1],"last_error":"private"}}}}"#,
        )
        .unwrap();
        assert_eq!(
            value["isolated"]["k"]["leg"],
            serde_json::json!({
                "period":"D","bucket_id":"D:2026-09-04","target_date":"2026-09-04",
                "security_key":"cik-1__sym-X","symbol":{"symbol":"X"}
            })
        );
        let state = &value["isolated"]["k"]["state"];
        assert_eq!(state["bucket_id"], "D:2026-09-04");
        assert_eq!(state["symbol"], "X");
        assert_eq!(state["timeframe"], "D");
        assert_eq!(state["execution_state"], "settled");
        assert_eq!(state["was_isolated"], true);
        assert!(state.get("kis_pages").is_none());
        assert!(state.get("last_error").is_none());
    }
}
