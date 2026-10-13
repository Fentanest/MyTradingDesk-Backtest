//! N16-0a preparation only: schema-driven wire validation and pure verdicts.
//! No production module/route/cache is connected. Trusted facts are a separate
//! input; wire hashes, legacy capture and a single received tick are not proof.
//! Extra fields survive roundtrip. Missing required generations fail producer
//! preparation instead of inventing a revision or silently nulling a string.
#[path = "intraday_json.rs"]
mod wire;
use chrono::{DateTime, Datelike, Duration, Timelike, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Serialize)]
pub struct SlotState {
    pub slot_id: String,
    pub state: String,
}
#[derive(Debug, Serialize)]
pub struct DecodedEvidence {
    pub wire_json: Option<String>,
    pub status: String,
    pub reason: Option<String>,
    pub slots: Vec<SlotState>,
    pub window_complete: bool,
    pub verified_prefix_end_ts: Option<i64>,
    pub evidence: Option<Value>,
}
#[derive(Debug, Serialize)]
pub struct ProducerResult {
    pub error: Option<String>,
    pub evidence: Option<Value>,
}
pub struct Codec {
    schema: Value,
    us: Value,
}
fn hash(s: &str) -> String {
    Sha256::digest(s.as_bytes())
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn n(v: &Value) -> i64 {
    v.as_f64().unwrap_or(0.0) as i64
}
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}
fn array(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn positive(s: &str) -> bool {
    matches!(s, "verified_trade" | "verified_no_trade")
}
/// Compare already-typed candle numbers by value, without changing raw tokens,
/// timestamps, hashes, revisions, field presence, or other row metadata.
fn same_row(authority: &Value, row: &Value) -> bool {
    let (Some(a), Some(b)) = (authority.as_object(), row.as_object()) else {
        return false;
    };
    if a.len() != b.len() {
        return false;
    }
    b.iter().all(|(key, value)| {
        let Some(source) = a.get(key) else {
            return false;
        };
        if matches!(key.as_str(), "ts" | "o" | "h" | "l" | "c" | "v") {
            let (Some(x), Some(y)) = (source.as_f64(), value.as_f64()) else {
                return false;
            };
            x.is_finite()
                && y.is_finite()
                && x == y
                && (key != "ts" || x > 0.0 && x.fract() == 0.0 && x <= 9007199254740991.0)
        } else {
            source == value
        }
    })
}
fn fail(reason: &str, evidence: Option<Value>, status: &str) -> DecodedEvidence {
    DecodedEvidence {
        wire_json: None,
        status: status.into(),
        reason: Some(reason.into()),
        slots: vec![],
        window_complete: false,
        verified_prefix_end_ts: None,
        evidence,
    }
}
/// UTF-8 length-prefixed tuple, domain/version and field order frozen in golden.
/// Null N; and S0:; cannot collide; NUL and non-ASCII are never delimiters.
pub fn slot_id(identity: &Value, slot: &Value, generation: &Value) -> String {
    let mut fields = vec![Some("intraday-slot.v1".to_string())];
    for k in [
        "provider",
        "market",
        "listing_exchange",
        "symbol",
        "venue",
        "price_basis",
        "source_period",
        "label_version",
        "trading_date",
    ] {
        fields.push(Some(s(&identity[k]).into()));
    }
    fields.extend([
        Some(n(&slot["ts"]).to_string()),
        Some(n(&slot["ts_end"]).to_string()),
        Some(s(&generation["slot_contract"]).into()),
        generation["source"].as_str().map(str::to_string),
    ]);
    hash(
        &fields
            .iter()
            .map(|v| match v {
                None => "N;".into(),
                Some(v) => format!("S{}:{v};", v.len()),
            })
            .collect::<String>(),
    )
}
impl Codec {
    fn same_field(a: &Value, b: &Value, field: &Value) -> bool {
        let numeric = field["type"] == "integer"
            || field["type"]
                .as_array()
                .is_some_and(|types| types.iter().any(|x| x == "integer"));
        if !numeric {
            return a == b;
        }
        if a.is_null() || b.is_null() {
            return a.is_null() && b.is_null();
        }
        a.as_f64().is_some_and(|n| {
            n.is_finite()
                && n.fract() == 0.0
                && n.abs() <= 9007199254740991.0
                && b.as_f64() == Some(n)
        })
    }
    fn same_record(&self, a: &Value, b: &Value, definition: &str) -> bool {
        let shape = &self.schema["$defs"][definition];
        self.shape(a, shape)
            && shape["properties"].as_object().is_some_and(|properties| {
                properties
                    .iter()
                    .all(|(key, field)| Self::same_field(&a[key], &b[key], field))
            })
    }
    pub fn new(schema: &[u8], us: &[u8]) -> Result<Self, serde_json::Error> {
        Ok(Self {
            schema: serde_json::from_slice(schema)?,
            us: serde_json::from_slice(us)?,
        })
    }
    fn shape(&self, v: &Value, sch: &Value) -> bool {
        if let Some(r) = sch["$ref"].as_str() {
            return self.shape(v, &self.schema["$defs"][r.rsplit('/').next().unwrap()]);
        }
        if sch.get("anyOf").is_some() {
            return array(&sch["anyOf"]).iter().any(|x| self.shape(v, x));
        }
        let one = vec![sch["type"].clone()];
        let types = sch["type"].as_array().unwrap_or(&one);
        let matched = types.iter().any(|t| match s(t) {
            "null" => v.is_null(),
            "object" => v.is_object(),
            "array" => v.is_array(),
            "string" => v.is_string(),
            "boolean" => v.is_boolean(),
            "integer" => v.as_f64().is_some_and(|x| {
                x.is_finite() && x.fract() == 0.0 && x.abs() <= 9007199254740991.0
            }),
            _ => false,
        });
        if !matched {
            return false;
        }
        if v.is_null() {
            return true;
        }
        if let Some(c) = sch.get("const") {
            if v != c && !(v.is_number() && c.is_number() && v.as_f64() == c.as_f64()) {
                return false;
            }
        }
        if let Some(e) = sch.get("enum") {
            if !array(e).contains(v) {
                return false;
            }
        }
        if let Some(x) = v.as_f64() {
            if sch["minimum"].as_f64().is_some_and(|m| x < m)
                || sch["maximum"].as_f64().is_some_and(|m| x > m)
            {
                return false;
            }
        }
        if let Some(x) = v.as_str() {
            if x.chars().count() < sch["minLength"].as_u64().unwrap_or(0) as usize {
                return false;
            }
            if let Some(p) = sch["pattern"].as_str() {
                let valid = match p {
                    "^[0-9a-f]{64}$" => {
                        x.len() == 64
                            && x.bytes()
                                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    }
                    "^[0-9]{4}-[0-9]{2}-[0-9]{2}$" => {
                        x.len() == 10
                            && x.as_bytes().iter().enumerate().all(|(i, b)| {
                                if i == 4 || i == 7 {
                                    *b == b'-'
                                } else {
                                    b.is_ascii_digit()
                                }
                            })
                    }
                    _ => false,
                };
                if !valid {
                    return false;
                }
            }
        }
        if let Some(a) = v.as_array() {
            if sch["maxItems"]
                .as_u64()
                .is_some_and(|m| a.len() > m as usize)
            {
                return false;
            }
            for (i, x) in a.iter().enumerate() {
                if !self.shape(x, &sch["items"]) || sch["uniqueItems"] == true && a[..i].contains(x)
                {
                    return false;
                }
            }
        }
        if let Some(o) = v.as_object() {
            if array(&sch["required"])
                .iter()
                .any(|k| !o.contains_key(s(k)))
            {
                return false;
            }
            if let Some(props) = sch["properties"].as_object() {
                for (k, t) in props {
                    if let Some(x) = o.get(k) {
                        if !self.shape(x, t) {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }
    fn market_date(&self, ts: i64, market: &str) -> Option<String> {
        let utc = DateTime::<Utc>::from_timestamp(ts, 0)?;
        let zone: Tz = if market == "KR" {
            "Asia/Seoul"
        } else {
            s(&self.us["timezone"])
        }
        .parse()
        .ok()?;
        let local = utc.with_timezone(&zone);
        if !(1..=9999).contains(&local.year()) {
            return None;
        }
        let mut day = local.date_naive();
        let evening = array(&self.us["windows"])
            .iter()
            .filter(|x| x["code"] == "daytime")
            .map(|x| n(&x["start_min"]))
            .max()
            .unwrap_or(0);
        if market == "US" && i64::from(local.hour() * 60 + local.minute()) >= evening {
            day = day.checked_add_signed(Duration::days(1))?;
        }
        Some(day.format("%Y-%m-%d").to_string())
    }
    pub fn decode(&self, raw: Option<&[u8]>, context: Option<&Value>) -> DecodedEvidence {
        let mut result = self.decode_value(raw, context);
        if result.evidence.is_some() {
            result.wire_json = raw
                .and_then(|x| std::str::from_utf8(x).ok())
                .map(str::to_owned);
        }
        result
    }
    fn decode_value(&self, raw: Option<&[u8]>, context: Option<&Value>) -> DecodedEvidence {
        let Some(raw) = raw else {
            return fail("old_server_or_not_supported", None, "unavailable");
        };
        if raw.len() > 2097152 {
            return fail("invalid_evidence", None, "unavailable");
        }
        let e: Value = match wire::projection(raw, &self.schema) {
            Ok(e) => e,
            Err(_) => return fail("invalid_evidence", None, "unavailable"),
        };
        if !e.is_object() {
            return fail("invalid_evidence", None, "unavailable");
        }
        if e["schema_version"]
            .as_f64()
            .is_some_and(|v| v.fract() == 0.0 && v > 1.0 && v <= 9007199254740991.0)
        {
            return fail("unsupported_schema", Some(e), "unavailable");
        }
        if !self.shape(&e, &self.schema) {
            return fail("invalid_evidence", None, "unavailable");
        }
        let id = &e["identity"];
        let gen = &e["generation"];
        let mut timestamps = vec![
            &e["as_of_ts"],
            &e["data_as_of_ts"],
            &e["fetched_at_ts"],
            &e["fresh_until_ts"],
            &e["retry_after_ts"],
        ];
        timestamps.extend(array(&e["slots"]).iter().map(|x| &x["settled_at"]));
        timestamps.extend(array(&e["proofs"]).iter().map(|x| &x["expires_at_ts"]));
        if timestamps
            .iter()
            .any(|ts| !ts.is_null() && self.market_date(n(ts), s(&id["market"])).is_none())
        {
            return fail("invalid_evidence", None, "unavailable");
        }
        if n(&id["from_ts"]) >= n(&id["to_ts"])
            || self
                .market_date(n(&id["from_ts"]), s(&id["market"]))
                .as_deref()
                != id["trading_date"].as_str()
            || self
                .market_date(n(&id["to_ts"]) - 1, s(&id["market"]))
                .as_deref()
                != id["trading_date"].as_str()
        {
            return fail("invalid_evidence", None, "unavailable");
        }
        if !e["data_as_of_ts"].is_null() && n(&e["data_as_of_ts"]) > n(&e["as_of_ts"])
            || !e["fetched_at_ts"].is_null() && n(&e["fetched_at_ts"]) > n(&e["as_of_ts"])
            || !e["fresh_until_ts"].is_null()
                && (e["fetched_at_ts"].is_null()
                    || n(&e["fresh_until_ts"]) < n(&e["fetched_at_ts"]))
        {
            return fail("invalid_evidence", None, "unavailable");
        }
        let Some(ctx) = context else {
            return fail("context_unavailable", Some(e), "unavailable");
        };
        let reject = |r: &str, status: &str| fail(r, Some(e.clone()), status);
        if !self.same_record(&ctx["identity"], id, "identity") {
            return reject("identity_mismatch", "unavailable");
        }
        if !self.same_record(&ctx["generation"], gen, "generation") {
            return reject("generation_changed", "unavailable");
        }
        if array(&ctx["required_capabilities"])
            .iter()
            .any(|x| !array(&e["capabilities"]).contains(x))
        {
            return reject("capability_missing", "unavailable");
        }
        let mut rows = HashMap::new();
        for r in array(&ctx["rows"]) {
            if !r["ts"]
                .as_f64()
                .is_some_and(|v| v > 0.0 && v.fract() == 0.0 && v <= 9007199254740991.0)
            {
                continue;
            }
            if rows.insert(n(&r["ts"]), r).is_some() {
                return reject("duplicate_rows", "conflict");
            }
        }
        let mut proofs = HashMap::new();
        for p in array(&e["proofs"]) {
            if proofs.insert(s(&p["id"]), p).is_some() {
                return reject("duplicate_proofs", "conflict");
            }
            if n(&p["from_ts"]) >= n(&p["to_ts"])
                || n(&p["from_ts"]) < n(&id["from_ts"])
                || n(&p["to_ts"]) > n(&id["to_ts"])
            {
                return fail("invalid_evidence", None, "unavailable");
            }
        }
        let mut ids = HashSet::new();
        let mut times = HashSet::new();
        let slots = array(&e["slots"]);
        for slot in slots {
            if !ids.insert(s(&slot["slot_id"])) || !times.insert(n(&slot["ts"])) {
                return reject("duplicate_slots", "conflict");
            }
            let ts = n(&slot["ts"]);
            let end = n(&slot["ts_end"]);
            if ts < n(&id["from_ts"])
                || ts >= n(&id["to_ts"])
                || end > n(&id["to_ts"])
                || n(&slot["settled_at"]) < end
                || slot["kind"] == "single_print" && end != ts
                || slot["kind"] != "single_print" && end <= ts
                || s(&slot["slot_id"]) != slot_id(id, slot, gen)
                || !slot["row_ts"].is_null() && slot["row_ts"] != slot["ts"]
            {
                return fail("invalid_evidence", None, "unavailable");
            }
        }
        let mut states = vec![];
        for slot in slots {
            let mut state = s(&slot["state"]);
            if state == "before_capture"
                && (ctx["observation_epoch"].is_null()
                    || !self.same_record(
                        &ctx["observation_epoch"],
                        &e["observation"],
                        "observation",
                    )
                    || e["observation"]["effective_start_ms"].is_null()
                    || n(&slot["ts_end"]).checked_mul(1000).is_none_or(|v| {
                        v > 9007199254740991 || v > n(&e["observation"]["effective_start_ms"])
                    }))
            {
                state = "unverified";
            }
            if matches!(state, "known_closed" | "not_yet_expected")
                && !array(&ctx["calendar_slots"])
                    .iter()
                    .any(|x| x["slot_id"] == slot["slot_id"] && x["state"] == state)
            {
                state = "unverified";
            }
            if positive(state) && n(&slot["settled_at"]) > n(&e["as_of_ts"]) {
                state = "unverified";
            }
            if positive(state)
                && !array(&ctx["atomic_slots"]).iter().any(|x| {
                    ["slot_id", "ts", "ts_end", "kind", "settled_at"]
                        .iter()
                        .all(|k| {
                            x.get(*k).is_some()
                                && Self::same_field(
                                    &x[*k],
                                    &slot[*k],
                                    &self.schema["$defs"]["slot"]["properties"][*k],
                                )
                        })
                })
            {
                state = "unverified";
            }
            if positive(state) {
                let mut verified = false;
                for pid in array(&slot["proof_ids"]) {
                    let Some(p) = proofs.get(s(pid)) else {
                        continue;
                    };
                    let Some(a) = array(&ctx["authorities"]).iter().find(|x| x["id"] == *pid)
                    else {
                        continue;
                    };
                    if !self.same_record(&a["identity"], id, "identity")
                        || [
                            "kind",
                            "from_ts",
                            "to_ts",
                            "source_generation",
                            "source_id",
                            "price_basis",
                            "expires_at_ts",
                        ]
                        .iter()
                        .any(|k| {
                            a.get(*k).is_none()
                                || !Self::same_field(
                                    &a[*k],
                                    &p[*k],
                                    &self.schema["$defs"]["proof"]["properties"][*k],
                                )
                        })
                        || p["price_basis"] != id["price_basis"]
                        || p["source_generation"] != gen["source"]
                        || n(&p["from_ts"]) > n(&slot["ts"])
                        || n(&p["to_ts"]) < n(&slot["ts_end"])
                        || !p["expires_at_ts"].is_null()
                            && n(&p["expires_at_ts"]) <= n(&e["as_of_ts"])
                    {
                        continue;
                    }
                    let needed = match s(&p["kind"]) {
                        "provider_row" => "provider_rows.v1",
                        "verified_no_trade" => "no_trade_proof.v1",
                        _ => "capture_intervals.v1",
                    };
                    if !array(&e["capabilities"]).iter().any(|x| x == needed)
                        || state == "verified_no_trade" && p["kind"] != "verified_no_trade"
                        || state == "verified_trade" && p["kind"] == "verified_no_trade"
                    {
                        continue;
                    }
                    let (Some(payload), Some(contract)) =
                        (a["payload_utf8"].as_str(), a["contract_utf8"].as_str())
                    else {
                        continue;
                    };
                    if hash(payload) != p["payload_sha256"]
                        || hash(contract) != p["contract_sha256"]
                        || a["window_verified"] != true
                    {
                        continue;
                    }
                    if state == "verified_trade" {
                        let Some(r) = rows.get(&n(&slot["row_ts"])) else {
                            continue;
                        };
                        if slot["row_ts"].is_null() {
                            continue;
                        }
                        if ["o", "h", "l", "c"]
                            .iter()
                            .any(|k| !r[*k].as_f64().is_some_and(|v| v.is_finite() && v > 0.0))
                            || !r["v"].as_f64().is_some_and(|v| v.is_finite() && v >= 0.0)
                        {
                            continue;
                        }
                        let get = |k: &str| r[k].as_f64().unwrap_or(f64::NAN);
                        if get("h") < get("o").max(get("c")).max(get("l"))
                            || get("l") > get("o").min(get("c")).min(get("h"))
                            || !a["rows"]
                                .as_array()
                                .is_some_and(|values| values.len() == 1 && same_row(&values[0], r))
                        {
                            continue;
                        }
                    }
                    if state == "verified_no_trade"
                        && rows.iter().any(|(ts, row)| {
                            *ts >= n(&slot["ts"])
                                && (*ts < n(&slot["ts_end"])
                                    || slot["ts"] == slot["ts_end"] && *ts == n(&slot["ts"]))
                                && row["v"].as_f64().is_some_and(|v| v.is_finite() && v > 0.0)
                        })
                    {
                        state = "conflict";
                        break;
                    }
                    verified = true;
                }
                if !verified && state != "conflict" {
                    state = "unverified";
                }
            }
            states.push(SlotState {
                slot_id: s(&slot["slot_id"]).into(),
                state: state.into(),
            });
        }
        let mut ordered = slots.iter().collect::<Vec<_>>();
        ordered.sort_by_key(|x| n(&x["ts"]));
        let mut next = n(&id["from_ts"]);
        let mut prefix = None;
        for slot in ordered {
            let state = &states
                .iter()
                .find(|x| x.slot_id == s(&slot["slot_id"]))
                .unwrap()
                .state;
            if n(&slot["ts"]) != next || !positive(state) {
                break;
            }
            next = n(&slot["ts_end"]);
            prefix = Some(next);
        }
        let complete = e["status"] != "conflict"
            && !slots.is_empty()
            && next == n(&id["to_ts"])
            && states.iter().all(|x| positive(&x.state))
            && e["truncated"] == false;
        let conflict = e["status"] == "conflict" || states.iter().any(|x| x.state == "conflict");
        let status = if conflict {
            "conflict"
        } else if complete {
            "available"
        } else if states.iter().any(|x| positive(&x.state)) {
            "partial"
        } else {
            "unavailable"
        };
        let reason = if complete {
            None
        } else if conflict {
            Some("conflicting_evidence".into())
        } else {
            Some(
                e["reason"]
                    .as_str()
                    .unwrap_or("evidence_not_available")
                    .into(),
            )
        };
        DecodedEvidence {
            wire_json: None,
            status: status.into(),
            reason,
            slots: states,
            window_complete: complete,
            verified_prefix_end_ts: prefix,
            evidence: Some(e),
        }
    }
    pub fn unknown(&self, input: &Value) -> ProducerResult {
        let g = &input["generation"];
        for k in ["response", "calendar", "slot_contract", "policy"] {
            if s(&g[k]).is_empty() {
                return ProducerResult {
                    error: Some(format!("generation_unavailable:{k}")),
                    evidence: None,
                };
            }
        }
        let e = json!({"schema_version":1,"capabilities":[],"status":"unavailable","reason":input.get("reason").filter(|v|!v.is_null()).cloned().unwrap_or_else(||json!("evidence_not_available")),"identity":input["identity"],"as_of_ts":input["as_of_ts"],"data_as_of_ts":null,"fetched_at_ts":input["fetched_at_ts"],"fresh_until_ts":null,"retry_after_ts":null,"generation":g,"observation":null,"fetch":input["fetch"],"slots":[],"proofs":[],"coverage":{"window_complete":false,"verified_prefix_end_ts":null},"truncated":false,"next_from_ts":null});
        let context = json!({"identity":e["identity"],"generation":g});
        let bytes = serde_json::to_vec(&e).unwrap();
        let result = self.decode(Some(&bytes), Some(&context));
        if result.evidence.is_none() {
            ProducerResult {
                error: Some("invalid_producer_context".into()),
                evidence: None,
            }
        } else {
            ProducerResult {
                error: None,
                evidence: Some(e),
            }
        }
    }
}
