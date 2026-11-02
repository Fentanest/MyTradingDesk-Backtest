//! Reviewed KIS KRX D reimport exclusions. Never repairs values or affects writers.
use super::*;
use crate::{candle::Candle, candle_integrity::{violations, ViolationKind}};
use serde::de::{MapAccess, Visitor};
use std::{collections::BTreeSet, fmt};

const EMBEDDED: &[u8] = include_bytes!("../../../../contracts/provider-row-exceptions.json");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ApprovalSnapshot {
    pub approval_file_sha256: String,
    pub approval_file_json: String,
}

// serde's ordinary map decoder overwrites duplicate keys. Reject them before
// canonicalizing either the approved string object or an observed raw object.
fn unique_map<'de, D, T>(d: D) -> std::result::Result<BTreeMap<String, T>, D::Error>
where D: serde::Deserializer<'de>, T: Deserialize<'de> {
    struct Unique<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> Visitor<'de> for Unique<T> {
        type Value = BTreeMap<String, T>;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result { f.write_str("object with unique keys") }
        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<Self::Value, M::Error> {
            let mut out = BTreeMap::new();
            while let Some((k, v)) = map.next_entry::<String, T>()? {
                if out.insert(k, v).is_some() { return Err(serde::de::Error::custom("duplicate raw row key")); }
            }
            Ok(out)
        }
    }
    d.deserialize_map(Unique(std::marker::PhantomData))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ApprovalFile {
    schema_version: u32,
    row_hash_version: String,
    pub entries: Vec<ApprovalEntry>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ApprovalEntry {
    provider: String, tr_id: String, venue: String, market: String, period: String,
    code: String, fid_org_adj_prc: String,
    date: String, violation_kind: String,
    #[serde(deserialize_with = "unique_map")]
    raw_row: BTreeMap<String, String>,
    raw_row_sha256: String, reason_note: String, approval_ref: String,
    source_evidence: SourceEvidence,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceEvidence {
    run_id: String, coordinate_index: usize, page_index: usize,
    raw_response_ref: String, response_sha256: String, provider_document_id: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PageEvidence {
    page_index: usize, raw_response_ref: String, response_sha256: String, provider_document_id: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Applied {
    pub date: String, pub violation_kind: String, pub raw_row_sha256: String,
    pub approval_ref: String, pub page_evidence: Vec<PageEvidence>,
}

fn hash_valid(s: &str) -> bool { s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) }
fn kind(v: ViolationKind) -> Option<&'static str> {
    match v { ViolationKind::OhlcOutsideRange => Some("ohlc_outside_range"),
        ViolationKind::NonpositivePrice => Some("nonpositive_price"), _ => None }
}
fn date(ts: i64) -> Result<String> {
    Ok(chrono::DateTime::from_timestamp(ts, 0).context("invalid row date")?.format("%Y%m%d").to_string())
}
fn parse_file(bytes: &[u8]) -> Result<ApprovalFile> {
    let file: ApprovalFile = serde_json::from_slice(bytes).context("invalid row exception approval format")?;
    ensure!(file.schema_version == 1 && file.row_hash_version == "kis-raw-row-strings-v1", "unsupported approval version");
    let mut seen = BTreeSet::new();
    for e in &file.entries {
        ensure!(e.provider == "kis" && e.tr_id == "FHKST03010100" && e.venue == "krx" && e.market == "J"
            && e.period == "D" && e.fid_org_adj_prc == "0" && e.code.len() == 6
            && e.code.bytes().all(|b| b.is_ascii_alphanumeric()), "invalid approval context");
        ensure!(e.date.len() == 8 && e.date.bytes().all(|b| b.is_ascii_digit())
            && NaiveDate::parse_from_str(&e.date, "%Y%m%d").is_ok(), "invalid approval date");
        ensure!(seen.insert((&e.code, &e.date)), "duplicate approval coordinate date");
        ensure!(!e.approval_ref.trim().is_empty() && !e.reason_note.trim().is_empty(), "missing approval reference/reason");
        ensure!(e.raw_row.get("stck_bsop_date") == Some(&e.date)
            && sha(&serde_json::to_vec(&e.raw_row)?) == e.raw_row_sha256, "approval row/hash mismatch");
        let rows = super::super::parse_kis_daily_rows(&json!({"output2":[e.raw_row]}))
            .context("invalid approved row")?;
        let bad = violations(&rows);
        ensure!(bad.len() == 1 && kind(bad[0].kind) == Some(e.violation_kind.as_str()), "approval violation mismatch");
        let src = &e.source_evidence;
        ensure!(operator::valid_id(&src.run_id) && hash_valid(&src.response_sha256)
            && hash_valid(&src.provider_document_id)
            && src.raw_response_ref == format!("candle-ingestion/provider-raw/{}.json", src.response_sha256),
            "invalid approval source evidence");
    }
    Ok(file)
}
pub(super) fn embedded() -> Result<(String, ApprovalFile)> { Ok((sha(EMBEDDED), parse_file(EMBEDDED)?)) }
#[cfg(test)]
pub(super) fn current_snapshot() -> Result<Option<ApprovalSnapshot>> {
    let (hash, file) = embedded()?;
    Ok(if file.entries.is_empty() { None } else { Some(ApprovalSnapshot {
        approval_file_sha256: hash, approval_file_json: std::str::from_utf8(EMBEDDED)?.into(),
    }) })
}
pub(super) fn pinned(spec: &RunSpec) -> Result<Option<ApprovalFile>> {
    spec.row_exception_approval.as_ref().map(|s| {
        ensure!(sha(s.approval_file_json.as_bytes()) == s.approval_file_sha256, "approval snapshot hash mismatch");
        let file = parse_file(s.approval_file_json.as_bytes())?;
        ensure!(!file.entries.is_empty(), "empty approval snapshot must be absent");
        Ok(file)
    }).transpose()
}
pub(super) fn approval_hash(spec: &RunSpec) -> Result<Option<String>> {
    if let Some(policy)=&spec.badrow_policy { policy.count()?;return Ok(Some(policy.approval_snapshot_sha256.clone())); }
    pinned(spec)?;
    Ok(spec.row_exception_approval.as_ref().map(|s| s.approval_file_sha256.clone()))
}

pub(super) struct Replay {
    entries: Vec<ApprovalEntry>,
    applied: BTreeMap<String, Applied>,
    seen: BTreeMap<String, Value>,
}
impl Replay {
    pub fn new(file: Option<ApprovalFile>, c: &Coordinate) -> Self {
        Self { entries: file.into_iter().flat_map(|f| f.entries).filter(|e|
            c.venue == e.venue && c.period == e.period && c.code == e.code && c.start <= e.date && e.date <= c.target).collect(),
            applied: BTreeMap::new(), seen: BTreeMap::new() }
    }
    pub fn active(&self) -> bool { !self.entries.is_empty() }
    pub fn filter(&mut self, raw: &[u8], rows: Vec<Candle>, page: &Pending, page_index: usize) -> Result<Vec<Candle>> {
        let bad = violations(&rows);
        if self.entries.is_empty() {
            ensure!(bad.is_empty(), "unapproved candidate integrity violation");
            return Ok(rows);
        }
        #[derive(Deserialize)]
        struct RawRow(#[serde(deserialize_with = "unique_map")] BTreeMap<String, Value>);
        #[derive(Deserialize)]
        struct Payload { output2: Vec<RawRow> }
        let payload: Payload = serde_json::from_slice(raw).context("invalid exception raw row format")?;
        let mut raw_by_date = BTreeMap::new();
        for RawRow(obj) in payload.output2 {
            let value = serde_json::to_value(obj)?;
            let d = value["stck_bsop_date"].as_str().context("missing raw row date")?.trim().to_string();
            let ts = NaiveDate::parse_from_str(&d, "%Y%m%d")?.and_hms_opt(0,0,0).unwrap().and_utc().timestamp();
            if ts < page.page.cursor_before.window_start || ts > page.page.cursor_before.inner_end { continue; }
            if let Some(old) = self.seen.insert(d.clone(), value.clone()) {
                ensure!(old == value, "ambiguous raw rows at same date");
            }
            raw_by_date.insert(d, value);
        }
        let mut remove = BTreeSet::new();
        for v in bad {
            let d = date(v.row.ts)?;
            let e = self.entries.iter().find(|e| e.date == d).context("unapproved candidate integrity violation")?;
            ensure!(kind(v.kind) == Some(e.violation_kind.as_str()), "unapproved violation kind");
            let raw_row = raw_by_date.get(&d).context("missing raw to candle correspondence")?;
            let strings: BTreeMap<String, String> = serde_json::from_value(raw_row.clone())
                .context("exception raw values must be strings")?;
            ensure!(sha(&serde_json::to_vec(&strings)?) == e.raw_row_sha256 && strings == e.raw_row,
                "approved raw row changed");
            let parsed = super::super::parse_kis_daily_rows(&json!({"output2":[raw_row]}))?;
            ensure!(parsed.as_slice() == [v.row], "ambiguous raw to candle correspondence");
            let applied = self.applied.entry(d.clone()).or_insert_with(|| Applied {
                date: d, violation_kind: e.violation_kind.clone(), raw_row_sha256: e.raw_row_sha256.clone(),
                approval_ref: e.approval_ref.clone(), page_evidence: vec![],
            });
            applied.page_evidence.push(PageEvidence { page_index,
                raw_response_ref: page.provider.raw_response_ref.clone(), response_sha256: page.page.response_hash.clone(),
                provider_document_id: page.page.provider_document_id.clone() });
            remove.insert(v.index);
        }
        Ok(rows.into_iter().enumerate().filter_map(|(i,r)| (!remove.contains(&i)).then_some(r)).collect())
    }
    pub fn finish(self, complete: bool) -> Result<Vec<Applied>> {
        ensure!(!complete || self.entries.len() == self.applied.len(), "unused approval in complete coordinate");
        Ok(self.applied.into_values().collect())
    }
}
