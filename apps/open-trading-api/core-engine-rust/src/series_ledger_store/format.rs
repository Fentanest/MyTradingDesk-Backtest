//! One physical2 DTO/encoding owner. Logical field order comes from N1 types.
//! File digests cover read bytes; projection digest covers typed logical bytes.
//! Value-first parsing without duplicate/presence checks was rejected: it loses
//! keys and silently accepts missing Option fields before a validator sees them.

use super::{Caps, ErrorKind, Result, StoreError};
use crate::data_integrity_ledger::{
    EligibilityEvidence, SeriesDateLedger, SeriesLedgerSeries, SeriesScanStats,
};
use serde::{
    de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor},
    Deserialize, Serialize,
};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fmt};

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
    MetadataEntryV2::from_logical(s, String::new()).identity()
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
pub fn decode_page(bytes: &[u8], caps: &Caps) -> Result<(MetadataPageV2, usize)> {
    let (v, n) = strict_value(bytes, caps.max_hot_transient_bytes)?;
    for e in v["entries"]
        .as_array()
        .ok_or_else(|| invalid("entries array"))?
    {
        fields(&e["eligibility"], ELIG)?;
    }
    let p: MetadataPageV2 = typed(v)?;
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
    let mut ids = BTreeSet::new();
    for e in &p.entries {
        if !ids.insert(e.identity()) {
            return Err(invalid("duplicate identity"));
        }
    }
    Ok((p, n))
}
pub fn decode_coordinate(bytes: &[u8], caps: &Caps) -> Result<(CoordinateEnvelopeV2, usize)> {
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
