//! Typed bridge from the bounded A0 diagnostic response to one first-trade
//! observation fact. Quote, ACK, filler and ambiguous registrations never
//! become trade-start evidence.

use serde_json::Value;

use super::{
    observation::{canonical, digest, SourceIdentity},
    requirements::{Checked, Unavailable},
};

#[derive(Debug, Clone)]
pub struct Request<'a> {
    pub symbol: &'a str,
    pub listing_exchange: &'a str,
    pub venue: &'a str,
    pub source_period: &'a str,
    pub label: &'a str,
    pub price: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstTrade {
    pub identity: SourceIdentity,
    pub received_ns: i128,
    pub generation: String,
}

fn received_ns(value: &Value) -> Checked<i128> {
    let parsed = value
        .as_str()
        .ok_or(Unavailable::ObservationStartPending)
        .and_then(|raw| {
            chrono::DateTime::parse_from_rfc3339(raw)
                .map_err(|_| Unavailable::ObservationStartPending)
        })?;
    Ok(
        i128::from(parsed.timestamp()) * 1_000_000_000
            + i128::from(parsed.timestamp_subsec_nanos()),
    )
}

fn generation(record: &Value) -> Checked<String> {
    if record["process_boot_id"].as_str().is_none_or(str::is_empty)
        || record["socket_generation"]
            .as_u64()
            .filter(|value| *value > 0)
            .is_none()
        || record["registration_revision"]
            .as_u64()
            .filter(|value| *value > 0)
            .is_none()
        || record["shard_id"].as_i64().is_none()
    {
        return Err(Unavailable::ObservationStartPending);
    }
    Ok(digest(&canonical(&serde_json::json!({
        "process_boot_id": record["process_boot_id"],
        "socket_generation": record["socket_generation"],
        "shard_id": record["shard_id"],
        "registration_revision": record["registration_revision"],
        "market": record["market"],
        "code": record["code"],
        "listing_exchange": record["listing_exchange"],
        "feed_axis": record["feed_axis"],
        "tr": record["tr"],
        "channel": record["channel"],
    }))))
}

pub fn first_trade(payload: &Value, request: &Request<'_>, now_ns: i128) -> Checked<FirstTrade> {
    if payload["observation_status"].as_str() != Some("ok") {
        return Err(Unavailable::ObservationStartPending);
    }
    let batches = payload["observation_batches"]
        .as_array()
        .ok_or(Unavailable::ObservationStartPending)?;
    let symbol = request.symbol.trim().to_ascii_uppercase();
    let listing = request.listing_exchange.trim().to_ascii_uppercase();
    let venue = request.venue.trim();
    let mut matches = Vec::new();
    for batch in batches {
        if batch["observation_status"].as_str() != Some("ok")
            || batch["truncated"].as_bool() != Some(false)
        {
            return Err(Unavailable::ObservationStartPending);
        }
        let records = batch["observations"]
            .as_array()
            .ok_or(Unavailable::ObservationStartPending)?;
        for record in records {
            if record["code"]
                .as_str()
                .map(str::to_ascii_uppercase)
                .as_deref()
                != Some(symbol.as_str())
                || record["channel"].as_str() != Some("trade")
                || record["evidence_grade"].as_str() != Some("diagnostic_only")
                || !matches!(record["status"].as_str(), Some("active" | "closed"))
            {
                continue;
            }
            let record_listing = record["listing_exchange"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_uppercase();
            if !listing.is_empty() && record_listing != listing {
                continue;
            }
            let record_venue = record["feed_axis"].as_str().unwrap_or_default();
            if !venue.is_empty() && record_venue != venue {
                continue;
            }
            let received = received_ns(&record["first_valid_received_at"])?;
            if received > now_ns {
                return Err(Unavailable::InvalidInput);
            }
            let identity = SourceIdentity {
                market: record["market"]
                    .as_str()
                    .ok_or(Unavailable::Identity)?
                    .to_string(),
                listing_exchange: record_listing,
                symbol: symbol.clone(),
                venue: record_venue.to_string(),
                tr: record["tr"]
                    .as_str()
                    .filter(|value| !value.is_empty())
                    .ok_or(Unavailable::Identity)?
                    .to_string(),
                source_period: request.source_period.to_string(),
                label: request.label.to_string(),
                price: request.price.to_string(),
            };
            matches.push(FirstTrade {
                identity,
                received_ns: received,
                generation: generation(record)?,
            });
        }
    }
    match matches.as_slice() {
        [only] => Ok(only.clone()),
        [] => Err(Unavailable::ObservationStartPending),
        _ => Err(Unavailable::Identity),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(channel: &str, status: &str, at: Value) -> Value {
        serde_json::json!({
            "process_boot_id":"00000000-0000-4000-8000-000000000001",
            "socket_generation":2,
            "shard_id":0,
            "registration_revision":3,
            "market":"kospi",
            "code":"005930",
            "listing_exchange":"KOSPI",
            "feed_axis":"J",
            "tr":"S3_",
            "channel":channel,
            "status":status,
            "evidence_grade":"diagnostic_only",
            "first_valid_received_at":at,
        })
    }

    #[test]
    fn only_valid_trade_establishes_start() {
        let payload = serde_json::json!({
            "observation_status":"ok",
            "observation_batches":[{
                "observation_status":"ok",
                "truncated":false,
                "observations":[
                    record("quote","active",serde_json::json!("2026-09-19T01:00:00Z")),
                    record("trade","active",serde_json::json!("2026-09-19T01:00:00.000500Z"))
                ]
            }]
        });
        let fact = first_trade(
            &payload,
            &Request {
                symbol: "005930",
                listing_exchange: "KOSPI",
                venue: "J",
                source_period: "1m",
                label: "interval_start.v1",
                price: "trade",
            },
            i128::MAX,
        )
        .unwrap();
        assert_eq!(fact.identity.tr, "S3_");
        assert_eq!(fact.received_ns % 1_000_000, 500_000);
    }

    #[test]
    fn ack_quote_truncation_and_ambiguity_do_not_anchor() {
        for payload in [
            serde_json::json!({"observation_status":"ok","observation_batches":[{"observation_status":"ok","truncated":true,"observations":[]}]}),
            serde_json::json!({"observation_status":"ok","observation_batches":[{"observation_status":"ok","truncated":false,"observations":[record("quote","active",Value::Null)]}]}),
            serde_json::json!({"observation_status":"ok","observation_batches":[{"observation_status":"ok","truncated":false,"observations":[record("trade","ambiguous",serde_json::json!("2026-09-19T01:00:00Z"))]}]}),
        ] {
            assert_eq!(
                first_trade(
                    &payload,
                    &Request {
                        symbol: "005930",
                        listing_exchange: "KOSPI",
                        venue: "J",
                        source_period: "1m",
                        label: "interval_start.v1",
                        price: "trade",
                    },
                    i128::MAX,
                ),
                Err(Unavailable::ObservationStartPending)
            );
        }

        let duplicate_registration = serde_json::json!({
            "observation_status":"ok",
            "observation_batches":[
                {"observation_status":"ok","truncated":false,"observations":[record("trade","active",serde_json::json!("2026-09-19T01:00:00Z"))]},
                {"observation_status":"ok","truncated":false,"observations":[record("trade","active",serde_json::json!("2026-09-19T01:00:01Z"))]}
            ]
        });
        assert_eq!(
            first_trade(
                &duplicate_registration,
                &Request {
                    symbol: "005930",
                    listing_exchange: "KOSPI",
                    venue: "J",
                    source_period: "1m",
                    label: "interval_start.v1",
                    price: "trade",
                },
                i128::MAX,
            ),
            Err(Unavailable::Identity)
        );
    }
}
