//! One physical2 DTO/encoding owner. Logical field order comes from N1 types.
//! File digests cover read bytes; projection digest covers typed logical bytes.
//! Value-first parsing without duplicate/presence checks was rejected: it loses
//! keys and silently accepts missing Option fields before a validator sees them.

use super::{Caps, ErrorKind, Result, StoreError};
use crate::data_integrity_ledger::{
    EligibilityEvidence, SeriesDateEntry, SeriesDateLedger, SeriesDateState, SeriesLedgerSeries,
    SeriesScanStats,
};
use serde::{
    de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor},
    Deserialize, Serialize,
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::{BTreeSet, HashSet},
    fmt,
};
const B0: u16 = 1u16 << 0;
const B1: u16 = 1u16 << 1;
const B2: u16 = 1u16 << 2;
const B3: u16 = 1u16 << 3;
const B4: u16 = 1u16 << 4;
const B5: u16 = 1u16 << 5;
const B6: u16 = 1u16 << 6;
const B7: u16 = 1u16 << 7;
const B8: u16 = 1u16 << 8;
const B9: u16 = 1u16 << 9;
const B10: u16 = 1u16 << 10;

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_DECODE_PAGE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
pub fn invalid(detail: impl Into<String>) -> StoreError {
    StoreError::new(ErrorKind::InvalidFormat, detail)
}
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|e| invalid(e.to_string()))
}
pub fn is_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActiveV2 {
    pub physical_format_version: u32,
    pub ledger_epoch: String,
    pub metadata_generation: u64,
    pub metadata_root_ref: String,
    pub metadata_root_sha256: String,
    pub migration_id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MetadataRootV2 {
    pub physical_format_version: u32,
    pub ledger_epoch: String,
    pub metadata_generation: u64,
    pub logical_schema_version: u32,
    pub reconciled_at: String,
    pub window_start: String,
    pub window_end: String,
    pub scan_complete: bool,
    pub stats: SeriesScanStats,
    pub pages: Vec<PageRefV2>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PageRefV2 {
    pub bucket: String,
    pub path: String,
    pub sha256: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MetadataPageV2 {
    pub physical_format_version: u32,
    pub ledger_epoch: String,
    pub bucket: String,
    pub entries: Vec<MetadataEntryV2>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MetadataEntryV2 {
    pub asset: String,
    pub market: String,
    pub venue: String,
    pub symbol: String,
    pub timeframe: String,
    pub eligibility: EligibilityEvidence,
    pub store_ref: String,
    pub payload_ref: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CoordinateEnvelopeV2 {
    pub physical_format_version: u32,
    pub ledger_epoch: String,
    pub logical: SeriesLedgerSeries,
    pub projection_receipt: Option<ProjectionReceiptV2>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProjectionReceiptV2 {
    pub tx_id: String,
    pub new_sha: String,
    pub projection_digest: String,
    pub ledger_epoch: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct OwnerManifestV2 {
    pub physical_format_version: u32,
    pub installation_id: String,
    pub created_at: String,
}

/// Callback result from the existing N1 series_key_from_path, not a new policy.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Identity {
    pub asset: String,
    pub market: String,
    pub venue: String,
    pub symbol: String,
    pub timeframe: String,
}
impl MetadataEntryV2 {
    pub fn identity(&self) -> Identity {
        Identity {
            asset: self.asset.clone(),
            market: self.market.clone(),
            venue: self.venue.clone(),
            symbol: self.symbol.clone(),
            timeframe: self.timeframe.clone(),
        }
    }
    pub fn from_logical(s: &SeriesLedgerSeries, payload_ref: String) -> Self {
        Self {
            asset: s.asset.clone(),
            market: s.market.clone(),
            venue: s.venue.clone(),
            symbol: s.symbol.clone(),
            timeframe: s.timeframe.clone(),
            eligibility: s.eligibility.clone(),
            store_ref: s.store_ref.clone(),
            payload_ref,
        }
    }
}
pub fn logical_identity(s: &SeriesLedgerSeries) -> Identity {
    Identity {
        asset: s.asset.clone(),
        market: s.market.clone(),
        venue: s.venue.clone(),
        symbol: s.symbol.clone(),
        timeframe: s.timeframe.clone(),
    }
}
pub fn projection_digest(logical: &SeriesLedgerSeries) -> Result<String> {
    Ok(sha(&encode(logical)?))
}

/// Charge transient syntax nodes before inserting them. This deliberately
/// overcounts map/node bookkeeping, in addition to input bytes. It bounds even
/// invalid nested/short-key input, not just the final typed success shape.
pub(crate) struct ParseBudget {
    used: usize,
    limit: usize,
}
impl ParseBudget {
    fn charge<E: de::Error>(&mut self, n: usize) -> std::result::Result<(), E> {
        crate::candle_audit::parse_charge(n).map_err(E::custom)?;
        self.used = self
            .used
            .checked_add(n)
            .ok_or_else(|| E::custom("parse memory cap"))?;
        if self.used > self.limit {
            return Err(E::custom("parse memory cap"));
        }
        Ok(())
    }
}
pub(crate) struct StrictSeed<'a>(pub &'a mut ParseBudget);
impl<'de> DeserializeSeed<'de> for StrictSeed<'_> {
    type Value = Value;
    fn deserialize<D: de::Deserializer<'de>>(self, d: D) -> std::result::Result<Value, D::Error> {
        self.0
            .charge::<D::Error>(std::mem::size_of::<Value>() * 2)?;
        d.deserialize_any(self)
    }
}
impl<'de> Visitor<'de> for StrictSeed<'_> {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("strict JSON value")
    }
    fn visit_bool<E: de::Error>(self, v: bool) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    fn visit_i64<E: de::Error>(self, v: i64) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E: de::Error>(self, v: u64) -> std::result::Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E: de::Error>(self, v: f64) -> std::result::Result<Value, E> {
        serde_json::Number::from_f64(v)
            .map(Value::Number)
            .ok_or_else(|| E::custom("nonfinite number"))
    }
    fn visit_unit<E: de::Error>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<Value, E> {
        self.0.charge::<E>(v.len())?;
        Ok(v.into())
    }
    fn visit_string<E: de::Error>(self, v: String) -> std::result::Result<Value, E> {
        self.0.charge::<E>(v.capacity())?;
        Ok(v.into())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Value, A::Error> {
        let mut out = Vec::new();
        while let Some(v) = seq.next_element_seed(StrictSeed(self.0))? {
            out.push(v);
        }
        Ok(Value::Array(out))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Value, A::Error> {
        let mut out = Map::new();
        while let Some(k) = map.next_key::<String>()? {
            self.0.charge::<A::Error>(256 + k.capacity())?;
            if out.contains_key(&k) {
                return Err(de::Error::custom(format!("duplicate key: {k}")));
            }
            out.insert(k, map.next_value_seed(StrictSeed(self.0))?);
        }
        Ok(Value::Object(out))
    }
}
pub fn strict_value(bytes: &[u8], memory_cap: usize) -> Result<(Value, usize)> {
    if bytes.len() > memory_cap {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "parse input cap",
        ));
    }
    let mut budget = ParseBudget {
        used: bytes.len(),
        limit: memory_cap,
    };
    let mut d = serde_json::Deserializer::from_slice(bytes);
    let v = StrictSeed(&mut budget).deserialize(&mut d).map_err(|e| {
        if e.to_string().contains("parse memory cap") {
            StoreError::new(ErrorKind::CapacityExceeded, e.to_string())
        } else {
            invalid(e.to_string())
        }
    })?;
    d.end().map_err(|e| invalid(e.to_string()))?;
    Ok((v, budget.used))
}

/// Nested streaming seed used by the importer. Unlike `RawValue`, it charges
/// allocations while the coordinate is being parsed, before retaining it.
pub(crate) struct StrictValueSeed {
    pub limit: usize,
}
impl<'de> DeserializeSeed<'de> for StrictValueSeed {
    type Value = Value;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Value, D::Error> {
        let mut budget = ParseBudget {
            used: 0,
            limit: self.limit,
        };
        StrictSeed(&mut budget).deserialize(deserializer)
    }
}

fn fields<'a>(v: &'a Value, names: &[&str]) -> Result<&'a Map<String, Value>> {
    let obj = v.as_object().ok_or_else(|| invalid("expected object"))?;
    if obj.len() != names.len() || names.iter().any(|n| !obj.contains_key(*n)) {
        return Err(invalid(format!("required exact fields {names:?}")));
    }
    Ok(obj)
}
const ELIG: &[&str] = &[
    "listing_start_date",
    "listing_start_proof",
    "listing_end_date",
    "listing_end_proof",
    "eligibility_start_date",
    "eligibility_start_proof",
    "eligibility_end_date",
    "eligibility_end_proof",
];
const DATE: &[&str] = &[
    "trading_date",
    "state",
    "expected",
    "attempt_count",
    "next_retry_at",
    "last_error_class",
    "proof_id",
    "request_hash",
    "calendar_proof_id",
    "observed_rows",
    "observed_rows_hash",
    "proof_kind",
];
pub(crate) fn logical_fields(v: &Value, caps: &Caps) -> Result<()> {
    let o = fields(
        v,
        &[
            "asset",
            "market",
            "venue",
            "symbol",
            "timeframe",
            "eligibility",
            "store_ref",
            "dates",
        ],
    )?;
    fields(&o["eligibility"], ELIG)?;
    let dates = o["dates"]
        .as_array()
        .ok_or_else(|| invalid("dates must be array"))?;
    if dates.len() > caps.max_coordinate_dates {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "coordinate dates cap",
        ));
    }
    let mut seen = BTreeSet::new();
    for date in dates {
        fields(date, DATE)?;
        let key = date["trading_date"]
            .as_str()
            .ok_or_else(|| invalid("trading_date string"))?;
        if !seen.insert(key) {
            return Err(invalid("duplicate trading_date"));
        }
    }
    Ok(())
}
pub(crate) fn stats_fields(v: &Value) -> Result<()> {
    let o = fields(
        v,
        &[
            "files_discovered",
            "series_scanned",
            "bytes_read",
            "entries_written",
            "limits",
        ],
    )?;
    fields(
        &o["limits"],
        &["max_series", "max_bytes", "max_entries", "max_wall_seconds"],
    )?;
    Ok(())
}
fn typed<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| invalid(e.to_string()))
}
pub(crate) fn decode_logical_value(v: Value, caps: &Caps) -> Result<SeriesLedgerSeries> {
    logical_fields(&v, caps)?;
    typed(v)
}
fn version_epoch(version: u32, epoch: &str) -> Result<()> {
    if version != 2 || !is_hex(epoch, 64) {
        return Err(invalid("physical version/epoch"));
    }
    Ok(())
}
pub fn decode_active(bytes: &[u8], caps: &Caps) -> Result<(ActiveV2, usize)> {
    let (v, n) = strict_value(bytes, caps.max_hot_transient_bytes)?;
    let a: ActiveV2 = typed(v)?;
    version_epoch(a.physical_format_version, &a.ledger_epoch)?;
    if !is_hex(&a.metadata_root_sha256, 64) || a.migration_id.is_empty() {
        return Err(invalid("active digest/migration_id"));
    }
    Ok((a, n))
}
pub fn decode_root(bytes: &[u8], caps: &Caps) -> Result<(MetadataRootV2, usize)> {
    let (v, n) = strict_value(bytes, caps.max_hot_transient_bytes)?;
    stats_fields(&v["stats"])?;
    let r: MetadataRootV2 = typed(v)?;
    version_epoch(r.physical_format_version, &r.ledger_epoch)?;
    if r.logical_schema_version != 1 || r.pages.len() != 256 {
        return Err(invalid("logical schema/pages"));
    }
    for (i, p) in r.pages.iter().enumerate() {
        if p.bucket != format!("{i:02x}") || !is_hex(&p.sha256, 64) {
            return Err(invalid("page bucket order/digest"));
        }
    }
    Ok((r, n))
}
fn map_parse_error(e: serde_json::Error) -> StoreError {
    let message = e.to_string();
    if message.contains("parse memory cap") {
        StoreError::new(ErrorKind::CapacityExceeded, message)
    } else if message.contains("coordinate dates cap") {
        StoreError::new(ErrorKind::CapacityExceeded, "coordinate dates cap")
    } else if message.contains("CapacityExceeded") || message.contains("retained memory budget") {
        StoreError::new(ErrorKind::CapacityExceeded, message)
    } else if message.contains("page bucket/series cap") {
        invalid("page bucket/series cap")
    } else if message.contains("duplicate trading_date") {
        invalid("duplicate trading_date")
    } else if message.contains("parse input cap") {
        StoreError::new(ErrorKind::CapacityExceeded, "parse input cap")
    } else {
        invalid(message)
    }
}

/// Zero-copy JSON object key for field dispatch. Unescaped keys borrow the
/// input slice; escaped keys fall back to an owned decoded allocation that is
/// charged before it is retained.
struct FieldKeySeed<'a>(&'a mut ParseBudget);
impl<'de, 'a> DeserializeSeed<'de> for FieldKeySeed<'a> {
    type Value = Cow<'de, str>;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        d.deserialize_str(self)
    }
}
impl<'de, 'a> Visitor<'de> for FieldKeySeed<'a> {
    type Value = Cow<'de, str>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON field name")
    }
    fn visit_borrowed_str<E: de::Error>(
        self,
        v: &'de str,
    ) -> std::result::Result<Self::Value, E> {
        Ok(Cow::Borrowed(v))
    }
    fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<Self::Value, E> {
        self.0.charge::<E>(v.len())?;
        Ok(Cow::Owned(v.to_owned()))
    }
    fn visit_string<E: de::Error>(self, v: String) -> std::result::Result<Self::Value, E> {
        self.0.charge::<E>(v.capacity())?;
        Ok(Cow::Owned(v))
    }
}

struct StringSeed<'a>(&'a mut ParseBudget);
impl<'de, 'a> DeserializeSeed<'de> for StringSeed<'a> {
    type Value = String;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<String, D::Error> {
        d.deserialize_string(self)
    }
}
impl<'de, 'a> Visitor<'de> for StringSeed<'a> {
    type Value = String;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("string")
    }
    fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<String, E> {
        self.0.charge::<E>(v.len())?;
        Ok(v.to_owned())
    }
    fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> std::result::Result<String, E> {
        self.0.charge::<E>(v.len())?;
        Ok(v.to_owned())
    }
    fn visit_string<E: de::Error>(self, v: String) -> std::result::Result<String, E> {
        self.0.charge::<E>(v.capacity())?;
        Ok(v)
    }
}

struct OptStringSeed<'a>(&'a mut ParseBudget);
impl<'de, 'a> DeserializeSeed<'de> for OptStringSeed<'a> {
    type Value = Option<String>;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Option<String>, D::Error> {
        d.deserialize_option(self)
    }
}
impl<'de, 'a> Visitor<'de> for OptStringSeed<'a> {
    type Value = Option<String>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("nullable string")
    }
    fn visit_none<E: de::Error>(self) -> std::result::Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_unit<E: de::Error>(self) -> std::result::Result<Option<String>, E> {
        Ok(None)
    }
    fn visit_some<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Option<String>, D::Error> {
        Ok(Some(StringSeed(self.0).deserialize(d)?))
    }
}

struct StateSeed<'a>(&'a mut ParseBudget);
impl<'de, 'a> DeserializeSeed<'de> for StateSeed<'a> {
    type Value = SeriesDateState;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<SeriesDateState, D::Error> {
        d.deserialize_str(self)
    }
}
impl<'de, 'a> Visitor<'de> for StateSeed<'a> {
    type Value = SeriesDateState;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("series date state")
    }
    fn visit_str<E: de::Error>(self, v: &str) -> std::result::Result<SeriesDateState, E> {
        self.0.charge::<E>(v.len())?;
        match v {
            "complete" => Ok(SeriesDateState::Complete),
            "no_trade" => Ok(SeriesDateState::NoTrade),
            "partial" => Ok(SeriesDateState::Partial),
            "retry" => Ok(SeriesDateState::Retry),
            "terminal" => Ok(SeriesDateState::Terminal),
            other => Err(E::custom(format!("unknown variant: {other}"))),
        }
    }
    fn visit_borrowed_str<E: de::Error>(
        self,
        v: &'de str,
    ) -> std::result::Result<SeriesDateState, E> {
        self.visit_str(v)
    }
}

struct EligibilitySeed<'a>(&'a mut ParseBudget);
impl<'de, 'a> DeserializeSeed<'de> for EligibilitySeed<'a> {
    type Value = EligibilityEvidence;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<EligibilityEvidence, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de, 'a> Visitor<'de> for EligibilitySeed<'a> {
    type Value = EligibilityEvidence;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("eligibility evidence object")
    }
    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<EligibilityEvidence, M::Error> {
        let budget = self.0;
        budget.charge::<M::Error>(std::mem::size_of::<EligibilityEvidence>() * 2)?;
        let mut seen = 0u16;
        let mut listing_start_date: Option<Option<String>> = None;
        let mut listing_start_proof: Option<String> = None;
        let mut listing_end_date: Option<Option<String>> = None;
        let mut listing_end_proof: Option<String> = None;
        let mut eligibility_start_date: Option<String> = None;
        let mut eligibility_start_proof: Option<String> = None;
        let mut eligibility_end_date: Option<Option<String>> = None;
        let mut eligibility_end_proof: Option<String> = None;
        while let Some(key) = map.next_key_seed(FieldKeySeed(&mut *budget))? {
            let bit = match &*key {
                "listing_start_date" => 1u16 << 0,
                "listing_start_proof" => 1u16 << 1,
                "listing_end_date" => 1u16 << 2,
                "listing_end_proof" => 1u16 << 3,
                "eligibility_start_date" => 1u16 << 4,
                "eligibility_start_proof" => 1u16 << 5,
                "eligibility_end_date" => 1u16 << 6,
                "eligibility_end_proof" => 1u16 << 7,
                other => return Err(de::Error::custom(format!("unknown field: {other}"))),
            };
            if seen & bit != 0 {
                return Err(de::Error::custom(format!("duplicate key: {key}")));
            }
            seen |= bit;
            match bit {
                B0 => {
                    listing_start_date = Some(map.next_value_seed(OptStringSeed(&mut *budget))?)
                }
                B1 => {
                    listing_start_proof = Some(map.next_value_seed(StringSeed(&mut *budget))?)
                }
                B2 => {
                    listing_end_date = Some(map.next_value_seed(OptStringSeed(&mut *budget))?)
                }
                B3 => {
                    listing_end_proof = Some(map.next_value_seed(StringSeed(&mut *budget))?)
                }
                B4 => {
                    eligibility_start_date =
                        Some(map.next_value_seed(StringSeed(&mut *budget))?)
                }
                B5 => {
                    eligibility_start_proof =
                        Some(map.next_value_seed(StringSeed(&mut *budget))?)
                }
                B6 => {
                    eligibility_end_date =
                        Some(map.next_value_seed(OptStringSeed(&mut *budget))?)
                }
                _ => {
                    eligibility_end_proof = Some(map.next_value_seed(StringSeed(&mut *budget))?)
                }
            }
        }
        if seen != (1u16 << 8) - 1 {
            return Err(de::Error::custom("required exact fields eligibility"));
        }
        Ok(EligibilityEvidence {
            listing_start_date: listing_start_date.unwrap(),
            listing_start_proof: listing_start_proof.unwrap(),
            listing_end_date: listing_end_date.unwrap(),
            listing_end_proof: listing_end_proof.unwrap(),
            eligibility_start_date: eligibility_start_date.unwrap(),
            eligibility_start_proof: eligibility_start_proof.unwrap(),
            eligibility_end_date: eligibility_end_date.unwrap(),
            eligibility_end_proof: eligibility_end_proof.unwrap(),
        })
    }
}

struct SeriesDateEntrySeed<'a>(&'a mut ParseBudget);
impl<'de, 'a> DeserializeSeed<'de> for SeriesDateEntrySeed<'a> {
    type Value = SeriesDateEntry;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<SeriesDateEntry, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de, 'a> Visitor<'de> for SeriesDateEntrySeed<'a> {
    type Value = SeriesDateEntry;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("series date entry object")
    }
    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<SeriesDateEntry, M::Error> {
        let budget = self.0;
        budget.charge::<M::Error>(std::mem::size_of::<SeriesDateEntry>() * 2)?;
        let mut seen = 0u16;
        let mut trading_date: Option<String> = None;
        let mut state: Option<SeriesDateState> = None;
        let mut expected: Option<bool> = None;
        let mut attempt_count: Option<u32> = None;
        let mut next_retry_at: Option<Option<String>> = None;
        let mut last_error_class: Option<Option<String>> = None;
        let mut proof_id: Option<String> = None;
        let mut request_hash: Option<String> = None;
        let mut calendar_proof_id: Option<String> = None;
        let mut observed_rows: Option<usize> = None;
        let mut observed_rows_hash: Option<String> = None;
        let mut proof_kind: Option<String> = None;
        while let Some(key) = map.next_key_seed(FieldKeySeed(&mut *budget))? {
            let bit = match &*key {
                "trading_date" => 1u16 << 0,
                "state" => 1u16 << 1,
                "expected" => 1u16 << 2,
                "attempt_count" => 1u16 << 3,
                "next_retry_at" => 1u16 << 4,
                "last_error_class" => 1u16 << 5,
                "proof_id" => 1u16 << 6,
                "request_hash" => 1u16 << 7,
                "calendar_proof_id" => 1u16 << 8,
                "observed_rows" => 1u16 << 9,
                "observed_rows_hash" => 1u16 << 10,
                "proof_kind" => 1u16 << 11,
                other => return Err(de::Error::custom(format!("unknown field: {other}"))),
            };
            if seen & bit != 0 {
                return Err(de::Error::custom(format!("duplicate key: {key}")));
            }
            seen |= bit;
            match bit {
                B0 => trading_date = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B1 => state = Some(map.next_value_seed(StateSeed(&mut *budget))?),
                B2 => expected = Some(map.next_value::<bool>()?),
                B3 => attempt_count = Some(map.next_value::<u32>()?),
                B4 => {
                    next_retry_at = Some(map.next_value_seed(OptStringSeed(&mut *budget))?)
                }
                B5 => {
                    last_error_class = Some(map.next_value_seed(OptStringSeed(&mut *budget))?)
                }
                B6 => proof_id = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B7 => request_hash = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B8 => {
                    calendar_proof_id = Some(map.next_value_seed(StringSeed(&mut *budget))?)
                }
                B9 => observed_rows = Some(map.next_value::<usize>()?),
                B10 => {
                    observed_rows_hash = Some(map.next_value_seed(StringSeed(&mut *budget))?)
                }
                _ => proof_kind = Some(map.next_value_seed(StringSeed(&mut *budget))?),
            }
        }
        if seen != (1u16 << 12) - 1 {
            return Err(de::Error::custom("required exact fields date entry"));
        }
        Ok(SeriesDateEntry {
            provider_bad_rows: Vec::new(),
            trading_date: trading_date.unwrap(),
            state: state.unwrap(),
            expected: expected.unwrap(),
            attempt_count: attempt_count.unwrap(),
            next_retry_at: next_retry_at.unwrap(),
            last_error_class: last_error_class.unwrap(),
            proof_id: proof_id.unwrap(),
            request_hash: request_hash.unwrap(),
            calendar_proof_id: calendar_proof_id.unwrap(),
            observed_rows: observed_rows.unwrap(),
            observed_rows_hash: observed_rows_hash.unwrap(),
            proof_kind: proof_kind.unwrap(),
        })
    }
}

struct DatesElementSeed<'a, 'b> {
    budget: &'a mut ParseBudget,
    count: &'b mut usize,
    max: usize,
}
impl<'de, 'a, 'b> DeserializeSeed<'de> for DatesElementSeed<'a, 'b> {
    type Value = SeriesDateEntry;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<SeriesDateEntry, D::Error> {
        if *self.count >= self.max {
            return Err(de::Error::custom("coordinate dates cap"));
        }
        *self.count += 1;
        SeriesDateEntrySeed(self.budget).deserialize(d)
    }
}

struct DatesSeed<'a> {
    budget: &'a mut ParseBudget,
    max: usize,
}
impl<'de, 'a> DeserializeSeed<'de> for DatesSeed<'a> {
    type Value = Vec<SeriesDateEntry>;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Vec<SeriesDateEntry>, D::Error> {
        d.deserialize_seq(self)
    }
}
impl<'de, 'a> Visitor<'de> for DatesSeed<'a> {
    type Value = Vec<SeriesDateEntry>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("series dates array")
    }
    fn visit_seq<S: SeqAccess<'de>>(
        self,
        mut seq: S,
    ) -> std::result::Result<Vec<SeriesDateEntry>, S::Error> {
        let DatesSeed { budget, max } = self;
        let mut count = 0usize;
        let mut out = Vec::new();
        loop {
            let next = seq.next_element_seed(DatesElementSeed {
                budget: &mut *budget,
                count: &mut count,
                max,
            })?;
            let Some(entry) = next else { break };
            budget.charge::<S::Error>(std::mem::size_of::<SeriesDateEntry>())?;
            out.push(entry);
        }
        Ok(out)
    }
}

struct SeriesLedgerSeriesSeed<'a> {
    budget: &'a mut ParseBudget,
    max_dates: usize,
}
impl<'de, 'a> DeserializeSeed<'de> for SeriesLedgerSeriesSeed<'a> {
    type Value = SeriesLedgerSeries;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<SeriesLedgerSeries, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de, 'a> Visitor<'de> for SeriesLedgerSeriesSeed<'a> {
    type Value = SeriesLedgerSeries;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("series ledger series object")
    }
    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<SeriesLedgerSeries, M::Error> {
        let SeriesLedgerSeriesSeed { budget, max_dates } = self;
        budget.charge::<M::Error>(std::mem::size_of::<SeriesLedgerSeries>() * 2)?;
        let mut seen = 0u16;
        let mut asset: Option<String> = None;
        let mut market: Option<String> = None;
        let mut venue: Option<String> = None;
        let mut symbol: Option<String> = None;
        let mut timeframe: Option<String> = None;
        let mut eligibility: Option<EligibilityEvidence> = None;
        let mut store_ref: Option<String> = None;
        let mut dates: Option<Vec<SeriesDateEntry>> = None;
        while let Some(key) = map.next_key_seed(FieldKeySeed(&mut *budget))? {
            let bit = match &*key {
                "asset" => 1u16 << 0,
                "market" => 1u16 << 1,
                "venue" => 1u16 << 2,
                "symbol" => 1u16 << 3,
                "timeframe" => 1u16 << 4,
                "eligibility" => 1u16 << 5,
                "store_ref" => 1u16 << 6,
                "dates" => 1u16 << 7,
                other => return Err(de::Error::custom(format!("unknown field: {other}"))),
            };
            if seen & bit != 0 {
                return Err(de::Error::custom(format!("duplicate key: {key}")));
            }
            seen |= bit;
            match bit {
                B0 => asset = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B1 => market = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B2 => venue = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B3 => symbol = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B4 => timeframe = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B5 => {
                    eligibility = Some(map.next_value_seed(EligibilitySeed(&mut *budget))?)
                }
                B6 => store_ref = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                _ => {
                    dates = Some(map.next_value_seed(DatesSeed {
                        budget: &mut *budget,
                        max: max_dates,
                    })?)
                }
            }
        }
        if seen != (1u16 << 8) - 1 {
            return Err(de::Error::custom("required exact fields logical"));
        }
        let dates = dates.unwrap();
        budget.charge::<M::Error>(
            dates
                .len()
                .saturating_mul(std::mem::size_of::<&str>() * 2),
        )?;
        let mut seen_dates = HashSet::with_capacity(dates.len());
        for date in &dates {
            if !seen_dates.insert(date.trading_date.as_str()) {
                return Err(de::Error::custom("duplicate trading_date"));
            }
        }
        Ok(SeriesLedgerSeries {
            asset: asset.unwrap(),
            market: market.unwrap(),
            venue: venue.unwrap(),
            symbol: symbol.unwrap(),
            timeframe: timeframe.unwrap(),
            eligibility: eligibility.unwrap(),
            store_ref: store_ref.unwrap(),
            dates,
        })
    }
}

struct ProjectionReceiptSeed<'a>(&'a mut ParseBudget);
impl<'de, 'a> DeserializeSeed<'de> for ProjectionReceiptSeed<'a> {
    type Value = ProjectionReceiptV2;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<ProjectionReceiptV2, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de, 'a> Visitor<'de> for ProjectionReceiptSeed<'a> {
    type Value = ProjectionReceiptV2;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("projection receipt object")
    }
    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<ProjectionReceiptV2, M::Error> {
        let budget = self.0;
        budget.charge::<M::Error>(std::mem::size_of::<ProjectionReceiptV2>() * 2)?;
        let mut seen = 0u16;
        let mut tx_id: Option<String> = None;
        let mut new_sha: Option<String> = None;
        let mut projection_digest: Option<String> = None;
        let mut ledger_epoch: Option<String> = None;
        while let Some(key) = map.next_key_seed(FieldKeySeed(&mut *budget))? {
            let bit = match &*key {
                "tx_id" => 1u16 << 0,
                "new_sha" => 1u16 << 1,
                "projection_digest" => 1u16 << 2,
                "ledger_epoch" => 1u16 << 3,
                other => return Err(de::Error::custom(format!("unknown field: {other}"))),
            };
            if seen & bit != 0 {
                return Err(de::Error::custom(format!("duplicate key: {key}")));
            }
            seen |= bit;
            match bit {
                B0 => tx_id = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B1 => new_sha = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B2 => {
                    projection_digest = Some(map.next_value_seed(StringSeed(&mut *budget))?)
                }
                _ => ledger_epoch = Some(map.next_value_seed(StringSeed(&mut *budget))?),
            }
        }
        if seen != (1u16 << 4) - 1 {
            return Err(de::Error::custom("required exact fields receipt"));
        }
        Ok(ProjectionReceiptV2 {
            tx_id: tx_id.unwrap(),
            new_sha: new_sha.unwrap(),
            projection_digest: projection_digest.unwrap(),
            ledger_epoch: ledger_epoch.unwrap(),
        })
    }
}

struct OptReceiptSeed<'a>(&'a mut ParseBudget);
impl<'de, 'a> DeserializeSeed<'de> for OptReceiptSeed<'a> {
    type Value = Option<ProjectionReceiptV2>;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Option<ProjectionReceiptV2>, D::Error> {
        d.deserialize_option(self)
    }
}
impl<'de, 'a> Visitor<'de> for OptReceiptSeed<'a> {
    type Value = Option<ProjectionReceiptV2>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("nullable projection receipt")
    }
    fn visit_none<E: de::Error>(self) -> std::result::Result<Option<ProjectionReceiptV2>, E> {
        Ok(None)
    }
    fn visit_unit<E: de::Error>(self) -> std::result::Result<Option<ProjectionReceiptV2>, E> {
        Ok(None)
    }
    fn visit_some<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Option<ProjectionReceiptV2>, D::Error> {
        Ok(Some(ProjectionReceiptSeed(self.0).deserialize(d)?))
    }
}

struct CoordinateEnvelopeSeed<'a> {
    budget: &'a mut ParseBudget,
    max_dates: usize,
}
impl<'de, 'a> DeserializeSeed<'de> for CoordinateEnvelopeSeed<'a> {
    type Value = CoordinateEnvelopeV2;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<CoordinateEnvelopeV2, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de, 'a> Visitor<'de> for CoordinateEnvelopeSeed<'a> {
    type Value = CoordinateEnvelopeV2;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("coordinate envelope object")
    }
    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<CoordinateEnvelopeV2, M::Error> {
        let CoordinateEnvelopeSeed { budget, max_dates } = self;
        budget.charge::<M::Error>(std::mem::size_of::<CoordinateEnvelopeV2>() * 2)?;
        let mut seen = 0u16;
        let mut physical_format_version: Option<u32> = None;
        let mut ledger_epoch: Option<String> = None;
        let mut logical: Option<SeriesLedgerSeries> = None;
        let mut projection_receipt: Option<Option<ProjectionReceiptV2>> = None;
        while let Some(key) = map.next_key_seed(FieldKeySeed(&mut *budget))? {
            let bit = match &*key {
                "physical_format_version" => 1u16 << 0,
                "ledger_epoch" => 1u16 << 1,
                "logical" => 1u16 << 2,
                "projection_receipt" => 1u16 << 3,
                other => return Err(de::Error::custom(format!("unknown field: {other}"))),
            };
            if seen & bit != 0 {
                return Err(de::Error::custom(format!("duplicate key: {key}")));
            }
            seen |= bit;
            match bit {
                B0 => physical_format_version = Some(map.next_value::<u32>()?),
                B1 => ledger_epoch = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B2 => {
                    logical = Some(map.next_value_seed(SeriesLedgerSeriesSeed {
                        budget: &mut *budget,
                        max_dates,
                    })?)
                }
                _ => {
                    projection_receipt =
                        Some(map.next_value_seed(OptReceiptSeed(&mut *budget))?)
                }
            }
        }
        if seen != (1u16 << 4) - 1 {
            return Err(de::Error::custom("required exact fields coordinate"));
        }
        Ok(CoordinateEnvelopeV2 {
            physical_format_version: physical_format_version.unwrap(),
            ledger_epoch: ledger_epoch.unwrap(),
            logical: logical.unwrap(),
            projection_receipt: projection_receipt.unwrap(),
        })
    }
}

struct MetadataEntrySeed<'a>(&'a mut ParseBudget);
impl<'de, 'a> DeserializeSeed<'de> for MetadataEntrySeed<'a> {
    type Value = MetadataEntryV2;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<MetadataEntryV2, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de, 'a> Visitor<'de> for MetadataEntrySeed<'a> {
    type Value = MetadataEntryV2;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("metadata entry object")
    }
    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<MetadataEntryV2, M::Error> {
        let budget = self.0;
        budget.charge::<M::Error>(std::mem::size_of::<MetadataEntryV2>() * 2)?;
        let mut seen = 0u16;
        let mut asset: Option<String> = None;
        let mut market: Option<String> = None;
        let mut venue: Option<String> = None;
        let mut symbol: Option<String> = None;
        let mut timeframe: Option<String> = None;
        let mut eligibility: Option<EligibilityEvidence> = None;
        let mut store_ref: Option<String> = None;
        let mut payload_ref: Option<String> = None;
        while let Some(key) = map.next_key_seed(FieldKeySeed(&mut *budget))? {
            let bit = match &*key {
                "asset" => 1u16 << 0,
                "market" => 1u16 << 1,
                "venue" => 1u16 << 2,
                "symbol" => 1u16 << 3,
                "timeframe" => 1u16 << 4,
                "eligibility" => 1u16 << 5,
                "store_ref" => 1u16 << 6,
                "payload_ref" => 1u16 << 7,
                other => return Err(de::Error::custom(format!("unknown field: {other}"))),
            };
            if seen & bit != 0 {
                return Err(de::Error::custom(format!("duplicate key: {key}")));
            }
            seen |= bit;
            match bit {
                B0 => asset = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B1 => market = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B2 => venue = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B3 => symbol = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B4 => timeframe = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B5 => {
                    eligibility = Some(map.next_value_seed(EligibilitySeed(&mut *budget))?)
                }
                B6 => store_ref = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                _ => payload_ref = Some(map.next_value_seed(StringSeed(&mut *budget))?),
            }
        }
        if seen != (1u16 << 8) - 1 {
            return Err(de::Error::custom("required exact fields metadata entry"));
        }
        Ok(MetadataEntryV2 {
            asset: asset.unwrap(),
            market: market.unwrap(),
            venue: venue.unwrap(),
            symbol: symbol.unwrap(),
            timeframe: timeframe.unwrap(),
            eligibility: eligibility.unwrap(),
            store_ref: store_ref.unwrap(),
            payload_ref: payload_ref.unwrap(),
        })
    }
}

struct PageEntriesElementSeed<'a, 'b> {
    budget: &'a mut ParseBudget,
    count: &'b mut usize,
    max: usize,
}
impl<'de, 'a, 'b> DeserializeSeed<'de> for PageEntriesElementSeed<'a, 'b> {
    type Value = MetadataEntryV2;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<MetadataEntryV2, D::Error> {
        if *self.count >= self.max {
            return Err(de::Error::custom("page bucket/series cap"));
        }
        *self.count += 1;
        MetadataEntrySeed(self.budget).deserialize(d)
    }
}

struct PageEntriesSeed<'a> {
    budget: &'a mut ParseBudget,
    max: usize,
}
impl<'de, 'a> DeserializeSeed<'de> for PageEntriesSeed<'a> {
    type Value = Vec<MetadataEntryV2>;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<Vec<MetadataEntryV2>, D::Error> {
        d.deserialize_seq(self)
    }
}
impl<'de, 'a> Visitor<'de> for PageEntriesSeed<'a> {
    type Value = Vec<MetadataEntryV2>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("metadata entries array")
    }
    fn visit_seq<S: SeqAccess<'de>>(
        self,
        mut seq: S,
    ) -> std::result::Result<Vec<MetadataEntryV2>, S::Error> {
        let PageEntriesSeed { budget, max } = self;
        let mut count = 0usize;
        let mut out = Vec::new();
        loop {
            let next = seq.next_element_seed(PageEntriesElementSeed {
                budget: &mut *budget,
                count: &mut count,
                max,
            })?;
            let Some(entry) = next else { break };
            budget.charge::<S::Error>(std::mem::size_of::<MetadataEntryV2>())?;
            out.push(entry);
        }
        Ok(out)
    }
}

struct MetadataPageSeed<'a> {
    budget: &'a mut ParseBudget,
    max_series: usize,
}
impl<'de, 'a> DeserializeSeed<'de> for MetadataPageSeed<'a> {
    type Value = MetadataPageV2;
    fn deserialize<D: de::Deserializer<'de>>(
        self,
        d: D,
    ) -> std::result::Result<MetadataPageV2, D::Error> {
        d.deserialize_map(self)
    }
}
impl<'de, 'a> Visitor<'de> for MetadataPageSeed<'a> {
    type Value = MetadataPageV2;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("metadata page object")
    }
    fn visit_map<M: MapAccess<'de>>(
        self,
        mut map: M,
    ) -> std::result::Result<MetadataPageV2, M::Error> {
        let MetadataPageSeed { budget, max_series } = self;
        budget.charge::<M::Error>(std::mem::size_of::<MetadataPageV2>() * 2)?;
        let mut seen = 0u16;
        let mut physical_format_version: Option<u32> = None;
        let mut ledger_epoch: Option<String> = None;
        let mut bucket: Option<String> = None;
        let mut entries: Option<Vec<MetadataEntryV2>> = None;
        while let Some(key) = map.next_key_seed(FieldKeySeed(&mut *budget))? {
            let bit = match &*key {
                "physical_format_version" => 1u16 << 0,
                "ledger_epoch" => 1u16 << 1,
                "bucket" => 1u16 << 2,
                "entries" => 1u16 << 3,
                other => return Err(de::Error::custom(format!("unknown field: {other}"))),
            };
            if seen & bit != 0 {
                return Err(de::Error::custom(format!("duplicate key: {key}")));
            }
            seen |= bit;
            match bit {
                B0 => physical_format_version = Some(map.next_value::<u32>()?),
                B1 => ledger_epoch = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                B2 => bucket = Some(map.next_value_seed(StringSeed(&mut *budget))?),
                _ => {
                    entries = Some(map.next_value_seed(PageEntriesSeed {
                        budget: &mut *budget,
                        max: max_series,
                    })?)
                }
            }
        }
        if seen != (1u16 << 4) - 1 {
            return Err(de::Error::custom("required exact fields metadata page"));
        }
        Ok(MetadataPageV2 {
            physical_format_version: physical_format_version.unwrap(),
            ledger_epoch: ledger_epoch.unwrap(),
            bucket: bucket.unwrap(),
            entries: entries.unwrap(),
        })
    }
}

pub fn decode_page(bytes: &[u8], caps: &Caps) -> Result<(MetadataPageV2, usize)> {
    #[cfg(test)]
    TEST_DECODE_PAGE_CALLS.with(|c| c.set(c.get() + 1));
    if bytes.len() > caps.max_hot_transient_bytes {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "parse input cap",
        ));
    }
    let mut budget = ParseBudget {
        used: bytes.len(),
        limit: caps.max_hot_transient_bytes,
    };
    let mut d = serde_json::Deserializer::from_slice(bytes);
    let p = MetadataPageSeed {
        budget: &mut budget,
        max_series: caps.max_series,
    }
    .deserialize(&mut d)
    .map_err(map_parse_error)?;
    d.end().map_err(|e| invalid(e.to_string()))?;
    version_epoch(p.physical_format_version, &p.ledger_epoch)?;
    if !is_hex(&p.bucket, 2) || p.entries.len() > caps.max_series {
        return Err(invalid("page bucket/series cap"));
    }
    if p.entries
        .windows(2)
        .any(|p| p[0].store_ref >= p[1].store_ref)
    {
        return Err(invalid("duplicate or unsorted store_ref"));
    }
    let mut ids = HashSet::with_capacity(p.entries.len());
    for e in &p.entries {
        if !ids.insert((
            e.asset.as_str(),
            e.market.as_str(),
            e.venue.as_str(),
            e.symbol.as_str(),
            e.timeframe.as_str(),
        )) {
            return Err(invalid("duplicate identity"));
        }
    }
    Ok((p, budget.used))
}
pub fn decode_coordinate(bytes: &[u8], caps: &Caps) -> Result<(CoordinateEnvelopeV2, usize)> {
    if bytes.len() > caps.max_hot_transient_bytes {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "parse input cap",
        ));
    }
    let mut budget = ParseBudget {
        used: bytes.len(),
        limit: caps.max_hot_transient_bytes,
    };
    let mut d = serde_json::Deserializer::from_slice(bytes);
    let e = CoordinateEnvelopeSeed {
        budget: &mut budget,
        max_dates: caps.max_coordinate_dates,
    }
    .deserialize(&mut d)
    .map_err(map_parse_error)?;
    d.end().map_err(|e| invalid(e.to_string()))?;
    version_epoch(e.physical_format_version, &e.ledger_epoch)?;
    if let Some(r) = &e.projection_receipt {
        if r.tx_id.is_empty()
            || !is_hex(&r.new_sha, 64)
            || !is_hex(&r.projection_digest, 64)
            || !is_hex(&r.ledger_epoch, 64)
        {
            return Err(invalid("receipt shape"));
        }
    }
    Ok((e, budget.used))
}
pub fn decode_owner(bytes: &[u8], caps: &Caps) -> Result<OwnerManifestV2> {
    let (v, _) = strict_value(bytes, caps.max_hot_transient_bytes)?;
    let o: OwnerManifestV2 = typed(v)?;
    if o.physical_format_version != 2 || !is_hex(&o.installation_id, 64) {
        return Err(invalid("owner version/installation"));
    }
    let at = chrono::DateTime::parse_from_rfc3339(&o.created_at)
        .map_err(|_| invalid("owner timestamp"))?;
    if at.offset().local_minus_utc() != 0 {
        return Err(invalid("owner timestamp must be UTC"));
    }
    Ok(o)
}
#[allow(dead_code)] // Strict full-tool boundary retained, never used for startup listing.
pub fn decode_legacy_full(bytes: &[u8], caps: &Caps) -> Result<SeriesDateLedger> {
    let (v, _) = strict_value(bytes, caps.max_hot_transient_bytes)?;
    fields(
        &v,
        &[
            "schema_version",
            "reconciled_at",
            "window_start",
            "window_end",
            "scan_complete",
            "stats",
            "series",
        ],
    )?;
    stats_fields(&v["stats"])?;
    let rows = v["series"]
        .as_array()
        .ok_or_else(|| invalid("series array"))?;
    if rows.len() > caps.max_series {
        return Err(StoreError::new(ErrorKind::CapacityExceeded, "series cap"));
    }
    let mut refs = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let mut count = 0;
    let mut legacy_caps = caps.clone();
    legacy_caps.max_coordinate_dates = caps.max_date_entries;
    for row in rows {
        // The old full representation does not inherit a physical2 per-file cap.
        logical_fields(row, &legacy_caps)?;
        if !refs.insert(
            row["store_ref"]
                .as_str()
                .ok_or_else(|| invalid("store_ref string"))?,
        ) {
            return Err(invalid("duplicate store_ref"));
        }
        count += row["dates"].as_array().unwrap().len();
    }
    if count > caps.max_date_entries {
        return Err(StoreError::new(
            ErrorKind::CapacityExceeded,
            "date entries cap",
        ));
    }
    let l: SeriesDateLedger = typed(v)?;
    if l.schema_version != 1 {
        return Err(invalid("logical schema"));
    }
    for s in &l.series {
        if !ids.insert(logical_identity(s)) {
            return Err(invalid("duplicate identity"));
        }
    }
    Ok(l)
}

#[cfg(test)]
mod bt162_stage2_format_tests {
    use super::*;
    use crate::data_integrity_ledger::{
        EligibilityEvidence, SeriesDateEntry, SeriesDateState, SeriesLedgerSeries,
    };
    use serde_json::Value;
    use std::time::Instant;

    fn epoch_value() -> String {
        "a".repeat(64)
    }

    fn sample_eligibility() -> EligibilityEvidence {
        EligibilityEvidence {
            listing_start_date: Some("2020-01-02".into()),
            listing_start_proof: "listing-start-proof".into(),
            listing_end_date: None,
            listing_end_proof: String::new(),
            eligibility_start_date: "2020-01-02".into(),
            eligibility_start_proof: "elig-start-proof".into(),
            eligibility_end_date: None,
            eligibility_end_proof: String::new(),
        }
    }

    fn sample_date(index: usize) -> SeriesDateEntry {
        SeriesDateEntry {
            provider_bad_rows: Vec::new(),
            trading_date: format!("d{index:06}"),
            state: SeriesDateState::Complete,
            expected: true,
            attempt_count: 1,
            next_retry_at: None,
            last_error_class: None,
            proof_id: format!("proof-{index:06}-{}", "p".repeat(24)),
            request_hash: "b".repeat(64),
            calendar_proof_id: format!("cal:us:regular:2026{index:04}"),
            observed_rows: 1,
            observed_rows_hash: "c".repeat(64),
            proof_kind: "canonical_rows".into(),
        }
    }

    fn sample_envelope() -> CoordinateEnvelopeV2 {
        CoordinateEnvelopeV2 {
            physical_format_version: 2,
            ledger_epoch: epoch_value(),
            logical: SeriesLedgerSeries {
                asset: "equity_us".into(),
                market: "us".into(),
                venue: "regular".into(),
                symbol: "AAPL".into(),
                timeframe: "D".into(),
                eligibility: sample_eligibility(),
                store_ref: "candle-store/us/D/AAPL.csv".into(),
                dates: vec![sample_date(0), sample_date(1)],
            },
            projection_receipt: Some(ProjectionReceiptV2 {
                tx_id: "tx-1".into(),
                new_sha: "d".repeat(64),
                projection_digest: "e".repeat(64),
                ledger_epoch: epoch_value(),
            }),
        }
    }

    fn sample_entry() -> MetadataEntryV2 {
        MetadataEntryV2 {
            asset: "equity_us".into(),
            market: "us".into(),
            venue: "regular".into(),
            symbol: "AAPL".into(),
            timeframe: "D".into(),
            eligibility: sample_eligibility(),
            store_ref: "candle-store/us/D/AAPL.csv".into(),
            payload_ref: "series/00/AAPL.json".into(),
        }
    }

    fn sample_page() -> MetadataPageV2 {
        MetadataPageV2 {
            physical_format_version: 2,
            ledger_epoch: epoch_value(),
            bucket: "00".into(),
            entries: vec![sample_entry()],
        }
    }

    fn coord_raw(env: &CoordinateEnvelopeV2) -> String {
        String::from_utf8(encode(env).unwrap()).unwrap()
    }
    fn page_raw(page: &MetadataPageV2) -> String {
        String::from_utf8(encode(page).unwrap()).unwrap()
    }
    fn repl(text: &str, from: &str, to: &str) -> String {
        let out = text.replacen(from, to, 1);
        assert_ne!(out, text, "missing pattern {from}");
        out
    }
    fn assert_invalid<T: std::fmt::Debug>(r: Result<T>, label: &str) {
        match r {
            Ok(v) => panic!("{label}: unexpectedly accepted {v:?}"),
            Err(e) => assert_eq!(e.kind, ErrorKind::InvalidFormat, "{label}: {e:?}"),
        }
    }
    fn assert_capacity<T: std::fmt::Debug>(r: Result<T>, label: &str) -> StoreError {
        match r {
            Ok(v) => panic!("{label}: unexpectedly accepted {v:?}"),
            Err(e) => {
                assert_eq!(e.kind, ErrorKind::CapacityExceeded, "{label}: {e:?}");
                e
            }
        }
    }

    fn decode_coordinate_dom(
        bytes: &[u8],
        caps: &Caps,
    ) -> Result<(CoordinateEnvelopeV2, usize)> {
        let (v, n) = strict_value(bytes, caps.max_hot_transient_bytes)?;
        fields(
            &v,
            &[
                "physical_format_version",
                "ledger_epoch",
                "logical",
                "projection_receipt",
            ],
        )?;
        logical_fields(&v["logical"], caps)?;
        let e: CoordinateEnvelopeV2 = typed(v)?;
        version_epoch(e.physical_format_version, &e.ledger_epoch)?;
        if let Some(r) = &e.projection_receipt {
            if r.tx_id.is_empty()
                || !is_hex(&r.new_sha, 64)
                || !is_hex(&r.projection_digest, 64)
                || !is_hex(&r.ledger_epoch, 64)
            {
                return Err(invalid("receipt shape"));
            }
        }
        Ok((e, n))
    }

    #[test]
    fn bt162_stage2_single_pass_strictness_parity() {
        let caps = Caps::default();
        let env = sample_envelope();
        let raw = coord_raw(&env);
        let (coord, coord_bytes) = decode_coordinate(raw.as_bytes(), &caps).unwrap();
        assert_eq!(coord, env);
        assert_eq!(coord, serde_json::from_str::<CoordinateEnvelopeV2>(&raw).unwrap());
        assert!(coord_bytes >= raw.len());
        let page = sample_page();
        let praw = page_raw(&page);
        let (p, page_bytes) = decode_page(praw.as_bytes(), &caps).unwrap();
        assert_eq!(p, page);
        assert_eq!(p, serde_json::from_str::<MetadataPageV2>(&praw).unwrap());
        assert!(page_bytes >= praw.len());

        // (b) duplicate keys at every nested level.
        for (label, bad) in [
            (
                "coordinate envelope duplicate",
                repl(
                    &raw,
                    "\"physical_format_version\":2",
                    "\"physical_format_version\":2,\"physical_format_version\":2",
                ),
            ),
            (
                "logical duplicate",
                repl(
                    &raw,
                    "\"asset\":\"equity_us\"",
                    "\"asset\":\"equity_us\",\"asset\":\"equity_us\"",
                ),
            ),
            (
                "eligibility duplicate",
                repl(
                    &raw,
                    "\"listing_start_proof\":\"listing-start-proof\"",
                    "\"listing_start_proof\":\"listing-start-proof\",\"listing_start_proof\":\"listing-start-proof\"",
                ),
            ),
            (
                "date duplicate",
                repl(
                    &raw,
                    "\"attempt_count\":1",
                    "\"attempt_count\":1,\"attempt_count\":1",
                ),
            ),
            (
                "receipt duplicate",
                repl(
                    &raw,
                    "\"tx_id\":\"tx-1\"",
                    "\"tx_id\":\"tx-1\",\"tx_id\":\"tx-1\"",
                ),
            ),
        ] {
            let err = decode_coordinate(bad.as_bytes(), &caps).unwrap_err();
            assert_eq!(err.kind, ErrorKind::InvalidFormat, "{label}: {err:?}");
            assert!(err.detail.contains("duplicate key"), "{label}: {err:?}");
        }
        for (label, bad) in [
            (
                "page duplicate",
                repl(
                    &praw,
                    "\"bucket\":\"00\"",
                    "\"bucket\":\"00\",\"bucket\":\"00\"",
                ),
            ),
            (
                "entry duplicate",
                repl(
                    &praw,
                    "\"payload_ref\":\"series/00/AAPL.json\"",
                    "\"payload_ref\":\"series/00/AAPL.json\",\"payload_ref\":\"series/00/AAPL.json\"",
                ),
            ),
            (
                "entry eligibility duplicate",
                repl(
                    &praw,
                    "\"listing_start_proof\":\"listing-start-proof\"",
                    "\"listing_start_proof\":\"listing-start-proof\",\"listing_start_proof\":\"listing-start-proof\"",
                ),
            ),
        ] {
            let err = decode_page(bad.as_bytes(), &caps).unwrap_err();
            assert_eq!(err.kind, ErrorKind::InvalidFormat, "{label}: {err:?}");
            assert!(err.detail.contains("duplicate key"), "{label}: {err:?}");
        }

        // (c) unknown fields, including provider_bad_rows on a date entry.
        for (label, bad) in [
            (
                "envelope unknown",
                repl(
                    &raw,
                    "\"physical_format_version\":2",
                    "\"physical_format_version\":2,\"extra\":1",
                ),
            ),
            (
                "logical unknown",
                repl(
                    &raw,
                    "\"asset\":\"equity_us\"",
                    "\"asset\":\"equity_us\",\"extra\":1",
                ),
            ),
            (
                "eligibility unknown",
                repl(
                    &raw,
                    "\"listing_start_proof\":\"listing-start-proof\"",
                    "\"listing_start_proof\":\"listing-start-proof\",\"extra\":1",
                ),
            ),
            (
                "date provider_bad_rows",
                repl(
                    &raw,
                    "\"trading_date\":\"d000000\"",
                    "\"trading_date\":\"d000000\",\"provider_bad_rows\":[]",
                ),
            ),
            (
                "date unknown",
                repl(
                    &raw,
                    "\"trading_date\":\"d000000\"",
                    "\"trading_date\":\"d000000\",\"extra\":1",
                ),
            ),
            (
                "receipt unknown",
                repl(
                    &raw,
                    "\"tx_id\":\"tx-1\"",
                    "\"tx_id\":\"tx-1\",\"extra\":1",
                ),
            ),
        ] {
            assert_invalid(decode_coordinate(bad.as_bytes(), &caps), label);
        }
        for (label, bad) in [
            (
                "page unknown",
                repl(
                    &praw,
                    "\"bucket\":\"00\"",
                    "\"bucket\":\"00\",\"extra\":1",
                ),
            ),
            (
                "entry unknown",
                repl(
                    &praw,
                    "\"payload_ref\":\"series/00/AAPL.json\"",
                    "\"payload_ref\":\"series/00/AAPL.json\",\"extra\":1",
                ),
            ),
            (
                "entry eligibility unknown",
                repl(
                    &praw,
                    "\"listing_start_proof\":\"listing-start-proof\"",
                    "\"listing_start_proof\":\"listing-start-proof\",\"extra\":1",
                ),
            ),
        ] {
            assert_invalid(decode_page(bad.as_bytes(), &caps), label);
        }

        // (d) Option fields must be present as keys; explicit null is accepted.
        let mut value: Value = serde_json::from_str(&raw).unwrap();
        value["projection_receipt"] = Value::Null;
        let none_receipt = serde_json::to_vec(&value).unwrap();
        assert_eq!(
            decode_coordinate(&none_receipt, &caps).unwrap().0.projection_receipt,
            None
        );
        for (label, bad) in [
            (
                "missing projection_receipt",
                repl(&raw, ",\"projection_receipt\":{", ",\"removed\":{"),
            ),
            (
                "missing next_retry_at",
                repl(&raw, ",\"next_retry_at\":null", ""),
            ),
            (
                "missing last_error_class",
                repl(&raw, ",\"last_error_class\":null", ""),
            ),
        ] {
            if label == "missing projection_receipt" {
                // Removing the whole object is simpler through Value below.
                continue;
            }
            assert_invalid(decode_coordinate(bad.as_bytes(), &caps), label);
        }
        let mut value: Value = serde_json::from_str(&raw).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("projection_receipt")
            .unwrap();
        assert_invalid(
            decode_coordinate(&serde_json::to_vec(&value).unwrap(), &caps),
            "missing projection_receipt",
        );
        for key in ["next_retry_at", "last_error_class"] {
            let mut value: Value = serde_json::from_str(&raw).unwrap();
            value["logical"]["dates"][0]
                .as_object_mut()
                .unwrap()
                .remove(key);
            assert_invalid(
                decode_coordinate(&serde_json::to_vec(&value).unwrap(), &caps),
                key,
            );
        }
        for key in [
            "listing_start_date",
            "listing_end_date",
            "eligibility_end_date",
        ] {
            let mut value: Value = serde_json::from_str(&raw).unwrap();
            value["logical"]["eligibility"]
                .as_object_mut()
                .unwrap()
                .remove(key);
            assert_invalid(
                decode_coordinate(&serde_json::to_vec(&value).unwrap(), &caps),
                key,
            );
            let mut value: Value = serde_json::from_str(&praw).unwrap();
            value["entries"][0]["eligibility"]
                .as_object_mut()
                .unwrap()
                .remove(key);
            assert_invalid(
                decode_page(&serde_json::to_vec(&value).unwrap(), &caps),
                key,
            );
        }

        // (e) trailing bytes are rejected; trailing whitespace is tolerated.
        for suffix in [b" x".as_slice(), b"{}"] {
            let mut bad = raw.as_bytes().to_vec();
            bad.extend_from_slice(suffix);
            assert_invalid(decode_coordinate(&bad, &caps), "coordinate trailing");
            let mut bad = praw.as_bytes().to_vec();
            bad.extend_from_slice(suffix);
            assert_invalid(decode_page(&bad, &caps), "page trailing");
        }
        let mut spaced = raw.as_bytes().to_vec();
        spaced.extend_from_slice(b" \n");
        assert_eq!(decode_coordinate(&spaced, &caps).unwrap().0, env);
        let mut spaced = praw.as_bytes().to_vec();
        spaced.extend_from_slice(b" \n");
        assert_eq!(decode_page(&spaced, &caps).unwrap().0, page);

        // (f) duplicate trading_date.
        let mut dup_date = env.clone();
        dup_date.logical.dates[1].trading_date = dup_date.logical.dates[0].trading_date.clone();
        let err = decode_coordinate(&encode(&dup_date).unwrap(), &caps).unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidFormat);
        assert!(err.detail.contains("duplicate trading_date"), "{err:?}");

        // (g) capacity caps.
        let tight_dates = Caps { max_coordinate_dates: 1, ..Caps::default() };
        let err = assert_capacity(decode_coordinate(raw.as_bytes(), &tight_dates), "date cap");
        assert_eq!(err.detail, "coordinate dates cap");
        let tight_input = Caps { max_hot_transient_bytes: raw.len(), ..Caps::default() };
        let err = assert_capacity(
            decode_coordinate(raw.as_bytes(), &tight_input),
            "coordinate parse memory cap",
        );
        assert!(err.detail.contains("parse memory cap"), "{err:?}");
        let tight_input = Caps { max_hot_transient_bytes: raw.len() - 1, ..Caps::default() };
        let err = assert_capacity(
            decode_coordinate(raw.as_bytes(), &tight_input),
            "coordinate parse input cap",
        );
        assert!(err.detail.contains("parse input cap"), "{err:?}");
        let tight_page = Caps { max_hot_transient_bytes: praw.len(), ..Caps::default() };
        let err = assert_capacity(
            decode_page(praw.as_bytes(), &tight_page),
            "page parse memory cap",
        );
        assert!(err.detail.contains("parse memory cap"), "{err:?}");
        let tight_page = Caps { max_hot_transient_bytes: praw.len() - 1, ..Caps::default() };
        let err = assert_capacity(
            decode_page(praw.as_bytes(), &tight_page),
            "page parse input cap",
        );
        assert!(err.detail.contains("parse input cap"), "{err:?}");
        let no_series = Caps { max_series: 0, ..Caps::default() };
        let err = decode_page(praw.as_bytes(), &no_series).unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidFormat);
        assert_eq!(err.detail, "page bucket/series cap");
        // decode_page keeps its existing domain checks.
        let mut unsorted = page.clone();
        let mut second = sample_entry();
        second.symbol = "MSFT".into();
        second.store_ref = "candle-store/us/D/AAA.csv".into();
        unsorted.entries.push(second);
        let err = decode_page(&encode(&unsorted).unwrap(), &caps).unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidFormat);
        assert_eq!(err.detail, "duplicate or unsorted store_ref");
        let mut bad_identity = page.clone();
        let mut second = sample_entry();
        second.store_ref = "candle-store/us/D/ZZZ.csv".into();
        bad_identity.entries.push(second);
        let err = decode_page(&encode(&bad_identity).unwrap(), &caps).unwrap_err();
        assert_eq!(err.kind, ErrorKind::InvalidFormat);
        assert_eq!(err.detail, "duplicate identity");

        // (h) escaped keys decode to the same field and still detect duplicates.
        let escaped = repl(
            &raw,
            "\"asset\":\"equity_us\"",
            "\"\\u0061sset\":\"equity_us\"",
        );
        assert_eq!(decode_coordinate(escaped.as_bytes(), &caps).unwrap().0, env);
        let escaped = repl(
            &raw,
            "\"ledger_epoch\":\"",
            "\"ledger\\u005fepoch\":\"",
        );
        assert_eq!(decode_coordinate(escaped.as_bytes(), &caps).unwrap().0, env);
        let escaped_dup = repl(
            &raw,
            "\"physical_format_version\":2",
            "\"physical_format_version\":2,\"physical\\u005fformat_version\":2",
        );
        assert_invalid(decode_coordinate(escaped_dup.as_bytes(), &caps), "escaped duplicate");
        let escaped_page = repl(
            &praw,
            "\"bucket\":\"00\"",
            "\"\\u0062ucket\":\"00\"",
        );
        assert_eq!(decode_page(escaped_page.as_bytes(), &caps).unwrap().0, page);
    }

    #[test]
    fn bt162_stage2_large_coordinate_single_pass_faster_than_dom() {
        let mut env = sample_envelope();
        env.logical.dates = (0..6_000).map(sample_date).collect();
        let bytes = encode(&env).unwrap();
        assert!(
            bytes.len() > 1_500_000,
            "expected 1.5MB+ synthetic coordinate, got {} bytes",
            bytes.len()
        );
        assert!(bytes.len() <= Caps::default().max_coordinate_bytes);
        let caps = Caps::default();
        let (fast, fast_charge) = decode_coordinate(&bytes, &caps).unwrap();
        assert_eq!(fast, env);
        let (dom, dom_charge) = decode_coordinate_dom(&bytes, &caps).unwrap();
        assert_eq!(fast, dom);

        let mut fast_best = u128::MAX;
        for _ in 0..3 {
            let start = Instant::now();
            let (decoded, charge) = decode_coordinate(&bytes, &caps).unwrap();
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(decoded, env);
            assert_eq!(charge, fast_charge);
            fast_best = fast_best.min(elapsed);
        }
        let mut dom_best = u128::MAX;
        for _ in 0..3 {
            let start = Instant::now();
            let (decoded, charge) = decode_coordinate_dom(&bytes, &caps).unwrap();
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(decoded, env);
            assert_eq!(charge, dom_charge);
            dom_best = dom_best.min(elapsed);
        }
        assert!(
            fast_charge < dom_charge,
            "single-pass charge {fast_charge} must be below DOM charge {dom_charge}"
        );
        assert!(
            fast_best < dom_best,
            "single-pass {fast_best}ns must be faster than DOM {dom_best}ns"
        );
        println!(
            "bt162_stage2_large_coordinate bytes={} entries={} fast_ms={:.3} dom_ms={:.3} speedup={:.2}x fast_charge={} dom_charge={}",
            bytes.len(),
            env.logical.dates.len(),
            fast_best as f64 / 1_000_000.0,
            dom_best as f64 / 1_000_000.0,
            dom_best as f64 / fast_best as f64,
            fast_charge,
            dom_charge,
        );
    }
}
