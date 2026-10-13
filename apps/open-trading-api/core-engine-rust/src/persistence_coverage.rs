//! N7-§9-H persistence metadata.
//!
//! The current chart readers do not return the M2 evidence from the same
//! canonical read as their candles.  They therefore publish a complete typed
//! unavailable (or empty) object instead of relabelling store presence as
//! certification.  A later positive producer can replace this helper only
//! when it owns the same-read row/evidence binding described by the contract.

use chrono::Utc;
use serde_json::{json, Value};

const DAILY: [&str; 4] = ["D", "W", "M", "Y"];

struct HistoryIdentity<'a> {
    asset: &'a str,
    market: &'a str,
    venue: &'a str,
    symbol: &'a str,
    timeframe: &'a str,
    timezone: &'a str,
}

fn base(
    identity: HistoryIdentity<'_>,
    status: &str,
    coverage_state: &str,
    reason: Option<&str>,
) -> Value {
    json!({
        "schema_version": 1,
        "scope": "returned_confirmed_history",
        "identity": {
            "asset": identity.asset,
            "market": identity.market,
            "venue": identity.venue,
            "symbol": identity.symbol,
            "timeframe": identity.timeframe,
            "market_timezone": identity.timezone
        },
        "requested_range": {"from_ts": null, "to_ts": null},
        "evaluated_range": null,
        "status": status,
        "coverage_state": coverage_state,
        "coverage_complete": false,
        "reason": reason,
        "observed_at": if status == "empty" {
            Value::Null
        } else {
            json!(Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        },
        "historical_rows": null,
        "excluded_live_rows": null,
        "source_mix": null,
        "missing_buckets": null,
        "generation": {"snapshot_id": null, "calendar": null, "slot_contract": null},
        "segments": [],
        "rows_sha256": null,
        "truncated": false
    })
}

fn attach(value: &mut Value, metadata: Value) {
    if let Some(object) = value.as_object_mut() {
        object.insert("persistence_coverage".into(), metadata);
    }
}

pub(crate) fn kr_history(value: &mut Value, symbol: &str, venue: &str, timeframe: &str) {
    let count = value.get("count").and_then(Value::as_u64).unwrap_or(0);
    let (status, state, reason) = if count == 0 {
        ("empty", "empty", Some("not_applicable"))
    } else if venue == "unified" {
        (
            "unavailable",
            "unavailable",
            Some("composite_history_binding_unavailable"),
        )
    } else if !DAILY.contains(&timeframe) {
        (
            "unavailable",
            "unavailable",
            Some("minute_evidence_not_supported"),
        )
    } else {
        (
            "unavailable",
            "unavailable",
            Some("history_binding_unavailable"),
        )
    };
    attach(
        value,
        base(
            HistoryIdentity {
                asset: "equity_kr",
                market: "kr",
                venue,
                symbol,
                timeframe,
                timezone: "Asia/Seoul",
            },
            status,
            state,
            reason,
        ),
    );
}

pub(crate) fn kr_today(value: &mut Value, symbol: &str, venue: &str) {
    attach(
        value,
        base(
            HistoryIdentity {
                asset: "equity_kr",
                market: "kr",
                venue,
                symbol,
                timeframe: "3m",
                timezone: "Asia/Seoul",
            },
            "empty",
            "empty",
            Some("not_applicable"),
        ),
    );
}

pub(crate) fn us_history(value: &mut Value, symbol: &str, timeframe: &str) {
    let count = value.get("count").and_then(Value::as_u64).unwrap_or(0);
    let (status, state, reason) = if count == 0 {
        ("empty", "empty", Some("not_applicable"))
    } else if !DAILY.contains(&timeframe) {
        (
            "unavailable",
            "unavailable",
            Some("minute_evidence_not_supported"),
        )
    } else {
        (
            "unavailable",
            "unavailable",
            Some("history_binding_unavailable"),
        )
    };
    attach(
        value,
        base(
            HistoryIdentity {
                asset: "equity_us",
                market: "us",
                venue: "regular",
                symbol,
                timeframe,
                timezone: "America/New_York",
            },
            status,
            state,
            reason,
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn n7s9_lrh_unavailable_is_complete_and_never_positive() {
        let mut body = json!({"count": 3});
        kr_history(&mut body, "005930", "unified", "D");
        let h = &body["persistence_coverage"];
        assert_eq!(h["schema_version"], 1);
        assert_eq!(h["status"], "unavailable");
        assert_eq!(h["coverage_complete"], false);
        assert_eq!(h["reason"], "composite_history_binding_unavailable");
        assert!(h["segments"].as_array().unwrap().is_empty());
        assert!(h["missing_buckets"].is_null());
    }

    #[test]
    fn n7s9_lrh_minute_and_empty_have_typed_authority() {
        let mut minute = json!({"count": 1});
        us_history(&mut minute, "AAPL", "1m");
        assert_eq!(
            minute["persistence_coverage"]["reason"],
            "minute_evidence_not_supported"
        );
        let mut today = json!({"count": 99});
        kr_today(&mut today, "005930", "krx");
        assert_eq!(today["persistence_coverage"]["status"], "empty");
        assert_eq!(today["persistence_coverage"]["reason"], "not_applicable");
        assert_eq!(today["persistence_coverage"]["identity"]["timeframe"], "3m");
    }

    #[test]
    fn n7s9_lrh_four_h_route_classes_preserve_identity_and_unavailable_meaning() {
        for timeframe in DAILY {
            let mut kr_daily = json!({"count": 1});
            kr_history(&mut kr_daily, "005930", "krx", timeframe);
            let coverage = &kr_daily["persistence_coverage"];
            assert_eq!(coverage["identity"]["timeframe"], timeframe);
            assert_eq!(coverage["status"], "unavailable");
            assert_eq!(coverage["reason"], "history_binding_unavailable");
        }
        let mut kr_minute = json!({"count": 2});
        kr_history(&mut kr_minute, "005930", "krx", "1m");
        assert_eq!(kr_minute["persistence_coverage"]["reason"], "minute_evidence_not_supported");

        let mut today = json!({"count": 2});
        kr_today(&mut today, "005930", "krx");
        assert_eq!(today["persistence_coverage"]["identity"]["timeframe"], "3m");
        assert_eq!(today["persistence_coverage"]["reason"], "not_applicable");

        let mut us = json!({"count": 2});
        us_history(&mut us, "AAPL", "D");
        assert_eq!(us["persistence_coverage"]["identity"]["market"], "us");
        assert_eq!(us["persistence_coverage"]["reason"], "history_binding_unavailable");
    }

    fn fixture_valid(value: &Value) -> bool {
        let required = [
            "schema_version",
            "scope",
            "identity",
            "requested_range",
            "evaluated_range",
            "status",
            "coverage_state",
            "coverage_complete",
            "reason",
            "observed_at",
            "historical_rows",
            "excluded_live_rows",
            "source_mix",
            "missing_buckets",
            "generation",
            "segments",
            "rows_sha256",
            "truncated",
        ];
        let Some(object) = value.as_object() else {
            return false;
        };
        if required.iter().any(|key| !object.contains_key(*key))
            || value["schema_version"] != 1
            || value["scope"] != "returned_confirmed_history"
        {
            return false;
        }
        let requested = &value["requested_range"];
        let nonnegative =
            |entry: &Value| entry.is_null() || entry.as_i64().is_some_and(|number| number >= 0);
        if !nonnegative(&requested["from_ts"]) || !nonnegative(&requested["to_ts"]) {
            return false;
        }
        if !matches!(
            value["status"].as_str(),
            Some("verified" | "partial" | "unavailable" | "conflict" | "empty")
        ) {
            return false;
        }
        let complete = value["coverage_complete"].as_bool();
        if complete.is_none() || !value["segments"].is_array() {
            return false;
        }
        if complete == Some(true) {
            let hash = value["rows_sha256"].as_str().is_some_and(|raw| {
                raw.len() == 64 && raw.bytes().all(|byte| byte.is_ascii_hexdigit())
            });
            return value["status"] == "verified"
                && value["coverage_state"] == "complete"
                && value["reason"].is_null()
                && !value["evaluated_range"].is_null()
                && !value["segments"].as_array().unwrap().is_empty()
                && hash;
        }
        true
    }

    #[test]
    fn n7s9_h_shared_fixture_nullable_enum_and_positive_contract() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../contracts/fixtures/persistence-coverage-v1.json"
        ))
        .unwrap();
        for value in fixture["valid"].as_array().unwrap() {
            assert!(fixture_valid(value));
        }
        let positive = fixture["valid"][1].clone();
        for case in fixture["invalid"].as_array().unwrap() {
            let mut candidate = positive.clone();
            for (key, value) in case["patch"].as_object().unwrap() {
                if value == "__DELETE__" {
                    candidate.as_object_mut().unwrap().remove(key);
                } else {
                    candidate[key] = value.clone();
                }
            }
            assert!(!fixture_valid(&candidate), "{}", case["case"]);
        }
    }
}
