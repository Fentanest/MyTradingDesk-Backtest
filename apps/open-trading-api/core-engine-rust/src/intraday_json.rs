//! Local raw-token projector; arbitrary_precision/global serializers are unchanged.
//! Only schema-owned fields are interpreted. Opaque additions stay in wire_json.
use serde::{
    de::{MapAccess, Visitor},
    Deserialize, Deserializer,
};
use serde_json::{value::RawValue, Map, Value};
use std::fmt;

fn integer(raw: &str) -> Result<i64, ()> {
    let negative = raw.starts_with('-');
    let unsigned = raw.strip_prefix('-').unwrap_or(raw);
    let parts: Vec<_> = unsigned.split(['e', 'E']).collect();
    if parts.is_empty() || parts.len() > 2 {
        return Err(());
    }
    let mut exponent = 0_i64;
    if parts.len() == 2 {
        let minus = parts[1].starts_with('-');
        for c in parts[1].trim_start_matches(['+', '-']).bytes() {
            if !c.is_ascii_digit() {
                return Err(());
            }
            exponent = (exponent * 10 + i64::from(c - b'0')).min(3000000);
        }
        if minus {
            exponent = -exponent;
        }
    }
    let coefficient: Vec<_> = parts[0].split('.').collect();
    if coefficient.len() > 2 {
        return Err(());
    }
    let fraction = coefficient.get(1).map_or(0, |s| s.len()) as i64;
    let joined = coefficient.join("");
    let mut digits = joined.trim_start_matches('0').to_owned();
    if digits.is_empty() {
        return Ok(0);
    }
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(());
    }
    let shift = exponent - fraction;
    if shift < 0 {
        let cut = (-shift) as usize;
        if cut >= digits.len() || !digits[digits.len() - cut..].bytes().all(|b| b == b'0') {
            return Err(());
        }
        digits.truncate(digits.len() - cut);
    } else {
        if digits.len() as i64 + shift > 16 {
            return Err(());
        }
        digits.push_str(&"0".repeat(shift as usize));
    }
    if digits.len() > 16 || digits.len() == 16 && digits.as_str() > "9007199254740991" {
        return Err(());
    }
    let n = digits.parse::<i64>().map_err(|_| ())?;
    Ok(if negative { -n } else { n })
}
struct Entries(Vec<(String, Box<RawValue>)>);
impl<'de> Deserialize<'de> for Entries {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Entries;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                write!(f, "object")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Entries, M::Error> {
                let mut out = vec![];
                while let Some(entry) = map.next_entry()? {
                    out.push(entry);
                }
                Ok(Entries(out))
            }
        }
        d.deserialize_map(V)
    }
}
fn scalar_json(raw: &[u8]) -> bool {
    if std::str::from_utf8(raw).is_err() || serde_json::from_slice::<Box<RawValue>>(raw).is_err() {
        return false;
    }
    let mut i = 0;
    let mut quoted = false;
    let mut depth = 0;
    let code = |start: usize| {
        raw.get(start..start + 4)
            .and_then(|x| std::str::from_utf8(x).ok())
            .and_then(|x| u16::from_str_radix(x, 16).ok())
    };
    while i < raw.len() {
        let b = raw[i];
        if !quoted {
            if b == b'"' {
                quoted = true;
            } else if b == b'{' || b == b'[' {
                depth += 1;
                if depth > 128 {
                    return false;
                }
            } else if b == b'}' || b == b']' {
                depth -= 1;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            quoted = false;
            i += 1;
            continue;
        }
        if b != b'\\' {
            i += 1;
            continue;
        }
        i += 1;
        if raw.get(i) != Some(&b'u') {
            i += 1;
            continue;
        }
        let Some(n) = code(i + 1) else {
            return false;
        };
        i += 5;
        if (0xd800..=0xdbff).contains(&n) {
            if raw.get(i) != Some(&b'\\') || raw.get(i + 1) != Some(&b'u') {
                return false;
            }
            let Some(low) = code(i + 2) else {
                return false;
            };
            if !(0xdc00..=0xdfff).contains(&low) {
                return false;
            }
            i += 6;
        } else if (0xdc00..=0xdfff).contains(&n) {
            return false;
        }
    }
    true
}
fn project(raw: &str, shape: &Value, schema: &Value) -> Result<Value, ()> {
    let shape = if let Some(r) = shape["$ref"].as_str() {
        &schema["$defs"][r.rsplit('/').next().ok_or(())?]
    } else {
        shape
    };
    if let Some(union) = shape["anyOf"].as_array() {
        for candidate in union {
            if let Ok(v) = project(raw, candidate, schema) {
                return Ok(v);
            }
        }
        return Err(());
    }
    let has = |t: &str| {
        shape["type"] == t
            || shape["type"]
                .as_array()
                .is_some_and(|x| x.iter().any(|x| x == t))
    };
    let raw = raw.trim();
    if raw == "null" {
        return if has("null") {
            Ok(Value::Null)
        } else {
            Err(())
        };
    }
    match raw.as_bytes().first().ok_or(())? {
        b'{' => {
            if !has("object") {
                return Err(());
            }
            let entries: Entries = serde_json::from_str(raw).map_err(|_| ())?;
            let mut out = Map::new();
            for (key, value) in entries.0 {
                if let Some(child) = shape["properties"].get(&key) {
                    if out.contains_key(&key) {
                        return Err(());
                    }
                    out.insert(key, project(value.get(), child, schema)?);
                }
            }
            Ok(Value::Object(out))
        }
        b'[' => {
            if !has("array") {
                return Err(());
            }
            let items: Vec<Box<RawValue>> = serde_json::from_str(raw).map_err(|_| ())?;
            items
                .iter()
                .map(|x| project(x.get(), &shape["items"], schema))
                .collect::<Result<Vec<_>, _>>()
                .map(Value::Array)
        }
        b'"' => {
            if !has("string") {
                return Err(());
            }
            serde_json::from_str(raw).map_err(|_| ())
        }
        b't' | b'f' => {
            if !has("boolean") {
                return Err(());
            }
            Ok(Value::Bool(raw == "true"))
        }
        _ => {
            if !has("integer") {
                return Err(());
            }
            Ok(Value::from(integer(raw)?))
        }
    }
}
pub fn projection(raw: &[u8], schema: &Value) -> Result<Value, ()> {
    if !scalar_json(raw) {
        return Err(());
    }
    let entries: Entries = serde_json::from_slice(raw).map_err(|_| ())?;
    let mut version = None;
    for (key, value) in &entries.0 {
        if key == "schema_version" {
            if version.is_some() {
                return Err(());
            }
            version = Some(integer(value.get())?);
        }
    }
    if version.is_some_and(|v| v > 1) {
        return Ok(serde_json::json!({"schema_version":version.unwrap()}));
    }
    project(std::str::from_utf8(raw).map_err(|_| ())?, schema, schema)
}
