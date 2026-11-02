//! Writer-only row classification. Original bytes/labels precede filtering;
//! no parser or chart GET acquires an operational side effect.
use super::*;
use crate::{candle::Candle, candle_ingestion::ProviderProof};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Label {
    pub timestamp: i64,
    pub raw_timestamp: i64,
    pub raw_row_sha256: String,
    pub response_sha256: String,
    pub provider_document_id: String,
    pub bad_item_id: Option<String>,
}
#[derive(Default)]
pub(crate) struct Page {
    pub rows: Vec<Candle>,
    pub labels: Vec<Label>,
    pub unknown_date: bool,
    pub raw_labels: Vec<i64>,
    pub held_labels: Vec<i64>,
}
impl Page {
    pub fn oldest(&self) -> Option<i64> {
        self.raw_labels.iter().copied().min()
    }
}

pub(crate) struct Coordinate<'a> {
    pub market: &'a str,
    pub venue: &'a str,
    pub session: &'a str,
    pub symbol: &'a str,
    pub period: &'a str,
}

fn number(row: &Value, key: &str) -> Option<f64> {
    row[key].as_f64().or_else(|| row[key].as_str()?.trim().parse().ok())
        .filter(|v: &f64| v.is_finite())
}

/// The KIS caller supplies its existing raw -> storage label normalization.
/// None is an unverified label, never permission to invent a minute bucket.
pub(crate) fn classify(
    root: &str,
    request_id: &str,
    coordinate: &Coordinate<'_>,
    proof: &mut ProviderProof,
    bounds: Option<(i64, i64)>,
    normalize: impl Fn(i64) -> Result<Option<i64>>,
    now: DateTime<Utc>,
) -> Result<Page> {
    let c = coordinate;
    ensure!(matches!((c.market, proof.provider.as_str()), ("kr", "kis") | ("us", "ls")), "invalid_provider_coordinate");
    let document = crate::candle_ingestion::persist_provider_proof(root, request_id, proof)?;
    let payload: Value = serde_json::from_str(&proof.raw_response)?;
    let minute = c.period == "1m";
    let kis = c.market == "kr";
    let field = if kis { "output2" } else if minute { "g3203OutBlock1" } else { "g3204OutBlock1" };
    let raw = payload[field].as_array().context("badrow_raw_rows_missing")?;
    let keys = if kis {
        ["stck_oprc", "stck_hgpr", "stck_lwpr", if minute { "stck_prpr" } else { "stck_clpr" }, if minute { "cntg_vol" } else { "acml_vol" }]
    } else { ["open", "high", "low", "close", if minute { "exevol" } else { "volume" }] };
    let hash_version = if kis && raw.iter().all(|r| r.as_object().is_some_and(|m| m.values().all(Value::is_string))) { KIS_HASH } else { JSON_HASH };
    let mut parsed = Vec::new();
    for (index, row) in raw.iter().enumerate() {
        let date = row[if kis { "stck_bsop_date" } else { "date" }].as_str()
            .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y%m%d").ok());
        let raw_ts = date.and_then(|d| {
            if !minute { return Some(d.and_hms_opt(0,0,0)?.and_utc().timestamp()); }
            let clock = row[if kis { "stck_cntg_hour" } else { "loctime" }].as_str()?;
            if kis {
                let t = chrono::NaiveTime::parse_from_str(clock, "%H%M%S").ok()?;
                Some(d.and_time(t).and_utc().timestamp() - 9 * 3600)
            } else {
                let ts = crate::us_session::local_yyyymmdd_hhmmss_to_epoch(&d.format("%Y%m%d").to_string(), clock);
                (ts > 0).then_some(ts)
            }
        });
        if raw_ts.is_some_and(|ts| bounds.is_some_and(|(start,end)| ts < start || ts > end)) { continue; }
        let timestamp = raw_ts.map(&normalize).transpose()?.flatten();
        let values = keys.map(|k| number(row, k));
        let candle = timestamp.zip(values.into_iter().collect::<Option<Vec<_>>>()).map(|(ts,v)| Candle::new(ts,v[0],v[1],v[2],v[3],v[4]));
        let kind = if raw_ts.is_none() { Some("date_parse_error".to_string()) }
            else if values.iter().any(Option::is_none) { Some("numeric_parse_error".into()) }
            else { candle.as_ref().and_then(|r| crate::candle_integrity::violations(&[*r]).first().map(|v| serde_json::to_value(v.kind).unwrap().as_str().unwrap().to_string())) };
        parsed.push((index, row, date, raw_ts, timestamp, values, candle, kind, row_hash(row,hash_version)?));
    }
    // Distinct same-label variants are all excluded, including a numerically
    // valid member. Exact duplicates retain all immutable page evidence.
    let mut variants = BTreeMap::<i64,BTreeSet<String>>::new();
    for (_,_,_,raw_ts,_,_,_,_,hash) in &parsed {
        if let Some(ts) = raw_ts { variants.entry(*ts).or_default().insert(hash.clone()); }
    }
    let mut page = Page::default();
    for (index,row,date,raw_ts,timestamp,values,candle,kind,hash) in parsed {
        if let Some(ts) = raw_ts { page.raw_labels.push(ts); if timestamp.is_none() { page.held_labels.push(ts); } }
        let conflict = raw_ts.is_some_and(|ts| variants[&ts].len() > 1);
        let kind = if conflict { Some("conflicting_raw_rows".into()) } else { kind };
        let bad_item_id = if let Some(kind) = kind {
            let fields = keys.iter().zip(values).filter(|(_,v)| v.is_none()).map(|(k,_)| k.to_string()).collect::<Vec<_>>();
            let o = Observation {
                market:c.market.into(), venue:c.venue.into(), session:c.session.into(),symbol:c.symbol.into(),period:c.period.into(),provider:proof.provider.clone(),tr_id:proof.endpoint_tr.clone(),price_basis:if minute { "provider_intraday" } else { "adjusted" }.into(),
                date:if minute { date.map(|d|d.to_string()) } else { timestamp.and(date).map(|d|d.to_string()) }, timestamp,
                raw_row:row.clone(),row_hash_version:hash_version.into(),raw_row_sha256:hash.clone(),response_sha256:proof.response_hash.clone(),raw_response_ref:proof.raw_response_ref.clone(),provider_document_id:document.clone(),row_index:Some(index),
                source_evidence:SourceEvidence {run_id:None,request_id:Some(request_id.into()),coordinate_index:None,page_index:0,raw_response_ref:proof.raw_response_ref.clone(),response_sha256:proof.response_hash.clone(),provider_document_id:document.clone()},
                violation_kinds:vec![kind], problem_fields:fields,
                parsed_ohlcv:ParsedOhlcv{open:values[0],high:values[1],low:values[2],close:values[3],volume:values[4]},
            };
            Some(if conflict { record_conflict(root,o,now)? } else { record(root,o,now)? }.id)
        } else {
            if let Some(candle) = candle { page.rows.push(candle); }
            None
        };
        if let (Some(raw_timestamp),Some(timestamp)) = (raw_ts,timestamp) {
            page.labels.push(Label {timestamp,raw_timestamp,raw_row_sha256:hash,response_sha256:proof.response_hash.clone(),provider_document_id:document.clone(),bad_item_id});
        }
        page.unknown_date |= raw_ts.is_none();
    }
    page.rows.sort_by_key(|r|r.ts);
    page.rows.dedup_by_key(|r|r.ts);
    Ok(page)
}

fn labels_path(root: &str, request: &str) -> Result<PathBuf> {
    ensure!(safe(request), "invalid_selection_request");
    Ok(Path::new(root).join("candle-ingestion/staging").join(format!("{request}.labels.json")))
}
/// Durable request-scoped original label authority, independent of normal Rows.
pub(crate) fn stage_labels(root: &str, request: &str, labels: &[Label]) -> Result<()> {
    let path = labels_path(root,request)?;
    let mut all: Vec<Label> = if path.try_exists()? { serde_json::from_slice(&std::fs::read(&path)?)? } else { vec![] };
    for label in labels {
        if !all.iter().any(|old|old.timestamp==label.timestamp && old.raw_row_sha256==label.raw_row_sha256 && old.provider_document_id==label.provider_document_id) { all.push(label.clone()); }
    }
    crate::backfill_util::write_atomic(&path,&serde_json::to_string(&all)?)
}
pub(crate) fn selected_labels(root: &str, request: &str, period: &str) -> Result<BTreeMap<String,(i64,bool)>> {
    let path = labels_path(root,request)?;
    let all: Vec<Label> = serde_json::from_slice(&std::fs::read(path)?)?;
    let tf = crate::candle_expectations::Timeframe::parse(period)?;
    let mut selected = BTreeMap::<String,(i64,bool)>::new();
    for l in all {
        let bucket = tf.label(DateTime::from_timestamp(l.timestamp,0).context("invalid label")?.date_naive());
        let e = selected.entry(bucket).or_insert((l.timestamp,l.bad_item_id.is_some()));
        if l.timestamp > e.0 { *e=(l.timestamp,l.bad_item_id.is_some()); }
        else if l.timestamp == e.0 { e.1 |= l.bad_item_id.is_some(); }
    }
    Ok(selected)
}
