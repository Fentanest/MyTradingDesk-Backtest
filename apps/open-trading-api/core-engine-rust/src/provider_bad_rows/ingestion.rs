//! Writer-only row classification. Original bytes/labels precede filtering;
//! no parser or chart GET acquires an operational side effect.
use super::*;
use crate::{candle::Candle, candle_ingestion::ProviderProof};
tokio::task_local! {static REPLAY_RESPONSE:bool;}
#[cfg(test)]
thread_local! { static CLASSIFY_PROOF_PERSIST_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
pub(crate) fn reset_classify_proof_persist_calls() {
    CLASSIFY_PROOF_PERSIST_CALLS.with(|count| count.set(0));
}
#[cfg(test)]
pub(crate) fn classify_proof_persist_calls() -> usize {
    CLASSIFY_PROOF_PERSIST_CALLS.with(|count| count.get())
}
pub(crate) async fn replay_scope<F: std::future::Future>(replay: bool, future: F) -> F::Output {
    REPLAY_RESPONSE.scope(replay, future).await
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Label {
    pub timestamp: i64,
    pub raw_timestamp: i64,
    pub raw_row_sha256: String,
    pub response_sha256: String,
    pub provider_document_id: String,
    pub bad_item_id: Option<String>,
    pub source: Observation,
    pub target_revision: Option<u64>,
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
    row[key]
        .as_f64()
        .or_else(|| row[key].as_str()?.trim().parse().ok())
        .filter(|v: &f64| v.is_finite())
}
fn received_at(root: &str, o: &Observation) -> Result<Option<DateTime<Utc>>> {
    let Some(request) = &o.source_evidence.request_id else {
        return Ok(None);
    };
    for stage in ["pre", "post"] {
        let path = Path::new(root)
            .join("candle-ingestion/provider-proofs")
            .join(format!(
                "{request}-{}-{stage}-{}.json",
                o.response_sha256, o.provider_document_id
            ));
        if !path.try_exists()? {
            continue;
        }
        let bytes = std::fs::read(path)?;
        ensure!(
            crate::candle_csv::sha(&bytes) == o.provider_document_id,
            "observation proof changed"
        );
        let proof: crate::candle_ingestion::ProviderProof = serde_json::from_slice(&bytes)?;
        ensure!(
            proof.response_hash == o.response_sha256,
            "observation response changed"
        );
        return Ok(Some(instant(&proof.response_at)?));
    }
    Err(anyhow!("observation proof unavailable"))
}

/// Page-scoped handle over the content-addressed validated snapshot cache.
/// Every state.json mutation inside a page must be followed by `invalidate`
/// so later rows re-read (and re-verify via the content hash) the new bytes.
enum PageSnapshot {
    Unloaded,
    Loaded(Arc<Snapshot>),
    OptionalUnavailable,
}

impl PageSnapshot {
    fn optional(&mut self, root: &str) -> Option<&Arc<Snapshot>> {
        if matches!(self, Self::Unloaded) {
            *self = match load_cached_witnessed(root) {
                Ok(doc) => Self::Loaded(doc),
                Err(_) => Self::OptionalUnavailable,
            };
        }
        match self {
            Self::Loaded(doc) => Some(doc),
            _ => None,
        }
    }
    fn required(&mut self, root: &str) -> Result<&Arc<Snapshot>> {
        if !matches!(self, Self::Loaded(_)) {
            *self = Self::Loaded(load_cached_witnessed(root)?);
        }
        match self {
            Self::Loaded(doc) => Ok(doc),
            _ => unreachable!(),
        }
    }
    fn invalidate(&mut self) {
        *self = Self::Unloaded;
    }
}

fn replayed_or_older(
    root: &str,
    o: &Observation,
    now: DateTime<Utc>,
    replay_page: bool,
) -> Result<bool> {
    let doc = load_cached_witnessed(root)?;
    replayed_or_older_in(&doc, root, o, now, replay_page)
}

fn replayed_or_older_in(
    doc: &Snapshot,
    root: &str,
    o: &Observation,
    now: DateTime<Utc>,
    replay_page: bool,
) -> Result<bool> {
    let id = identity(o)?;
    let previous = doc.items.get(&id);
    let mut replay = previous.is_some_and(|item| {
        std::iter::once(&item.observation)
            .chain(item.conflicting_observations.iter())
            .any(|old| {
                old.raw_row_sha256 == o.raw_row_sha256
                    && old.provider_document_id == o.provider_document_id
            })
    });
    if let Some(item) = previous {
        if let Some(at) = received_at(root, &item.observation)? {
            replay |= now < at
                || (replay_page
                    && now == at
                    && item.observation.raw_row_sha256 == o.raw_row_sha256);
        }
        if let Some(correction) = &item.correction {
            let bytes = std::fs::read(
                Path::new(root)
                    .join("shared/provider-bad-rows/selections")
                    .join(format!("{}.json", correction.selection_proof_id)),
            )?;
            ensure!(
                crate::candle_csv::sha(&bytes) == correction.selection_proof_id,
                "selection proof changed"
            );
            let evidence: Value = serde_json::from_slice(&bytes)?;
            let normal: Observation = serde_json::from_value(evidence["label"]["source"].clone())?;
            if let Some(at) = received_at(root, &normal)? {
                replay |= now < at || (replay_page && now == at);
            }
        }
    }
    Ok(replay)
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
    replay_page: bool,
) -> Result<Page> {
    classify_with_key(
        root,
        request_id,
        coordinate,
        None,
        proof,
        bounds,
        normalize,
        now,
        replay_page,
    )
}

/// [`classify`] with the resolved `by-id` security key. A `by-id` store refuses
/// observations without a key (`canonical_path`), so a writer that already
/// resolved the life records it here instead of dropping it to `None`.
pub(crate) fn classify_with_key(
    root: &str,
    request_id: &str,
    coordinate: &Coordinate<'_>,
    security_key: Option<&str>,
    proof: &mut ProviderProof,
    bounds: Option<(i64, i64)>,
    normalize: impl Fn(i64) -> Result<Option<i64>>,
    now: DateTime<Utc>,
    replay_page: bool,
) -> Result<Page> {
    classify_with_key_persisted(
        root,
        request_id,
        coordinate,
        security_key,
        proof,
        bounds,
        normalize,
        now,
        replay_page,
        None,
    )
}

/// [`classify_with_key`] with an already persisted pre-stage proof document.
/// The caller must have just persisted `proof` for the same root and the
/// content-addressed raw reference; otherwise the proof is persisted here.
#[allow(clippy::too_many_arguments)]
pub(crate) fn classify_with_key_persisted(
    root: &str,
    request_id: &str,
    coordinate: &Coordinate<'_>,
    security_key: Option<&str>,
    proof: &mut ProviderProof,
    bounds: Option<(i64, i64)>,
    normalize: impl Fn(i64) -> Result<Option<i64>>,
    now: DateTime<Utc>,
    replay_page: bool,
    pre_persisted_document_id: Option<&str>,
) -> Result<Page> {
    let c = coordinate;
    // A `by-id` store refuses bad-row observations without a life key
    // (`canonical_path`). Refuse at record time too, so the error is reported
    // where the unkeyed capture is classified instead of at a later consumer.
    let refuse_unkeyed_by_id_observation = security_key.is_none()
        && c.market == "us"
        && matches!(
            crate::us_ticker_identity::coords::detect_layout(root)?,
            crate::us_ticker_identity::coords::UsStoreLayout::ByIdV1 { .. }
        );
    let observed_at = DateTime::parse_from_rfc3339(&proof.response_at)
        .ok()
        .map(|at| at.with_timezone(&Utc));
    let now = observed_at.unwrap_or(now);
    ensure!(
        matches!(
            (c.market, proof.provider.as_str()),
            ("kr", "kis") | ("us", "ls")
        ),
        "invalid_provider_coordinate"
    );
    let document = match pre_persisted_document_id {
        Some(document_id)
            if !document_id.is_empty()
                && proof.raw_response_ref
                    == format!(
                        "candle-ingestion/provider-raw/{}.json",
                        proof.response_hash
                    ) =>
        {
            document_id.to_owned()
        }
        _ => {
            #[cfg(test)]
            CLASSIFY_PROOF_PERSIST_CALLS.with(|count| count.set(count.get() + 1));
            crate::candle_ingestion::persist_provider_proof(root, request_id, proof)?
        }
    };
    let payload: Value = serde_json::from_str(&proof.raw_response)?;
    if let Some(code) = payload[if c.market == "kr" { "rt_cd" } else { "rsp_cd" }].as_str() {
        ensure!(
            if c.market == "kr" {
                code == "0"
            } else {
                crate::ls_rest::chart_response_success(code)
            },
            "provider response is not successful"
        );
    }
    ensure!(super::valid_period(Some(c.market), c.period), "invalid_period");
    let minute = crate::candle_store::minute_ncnt(c.period).is_some();
    let kis = c.market == "kr";
    let field = if kis {
        "output2"
    } else if minute {
        "g3203OutBlock1"
    } else {
        "g3204OutBlock1"
    };
    let raw = payload[field]
        .as_array()
        .context("badrow_raw_rows_missing")?;
    let keys = if kis {
        [
            "stck_oprc",
            "stck_hgpr",
            "stck_lwpr",
            if minute { "stck_prpr" } else { "stck_clpr" },
            if minute { "cntg_vol" } else { "acml_vol" },
        ]
    } else {
        [
            "open",
            "high",
            "low",
            "close",
            if minute { "exevol" } else { "volume" },
        ]
    };
    let mut parsed = Vec::new();
    for (index, row) in raw.iter().enumerate() {
        let hash_version = if kis
            && row
                .as_object()
                .is_some_and(|m| m.values().all(Value::is_string))
        {
            KIS_HASH
        } else {
            JSON_HASH
        };
        let date = row[if kis { "stck_bsop_date" } else { "date" }]
            .as_str()
            .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y%m%d").ok());
        let raw_ts = date.and_then(|d| {
            if !minute {
                return Some(d.and_hms_opt(0, 0, 0)?.and_utc().timestamp());
            }
            let clock = row[if kis { "stck_cntg_hour" } else { "loctime" }].as_str()?;
            if kis {
                let t = chrono::NaiveTime::parse_from_str(clock, "%H%M%S").ok()?;
                Some(d.and_time(t).and_utc().timestamp() - crate::util::KST_OFFSET_SECS)
            } else {
                let ts = crate::us_session::local_yyyymmdd_hhmmss_to_epoch(
                    &d.format("%Y%m%d").to_string(),
                    clock,
                );
                (ts > 0).then_some(ts)
            }
        });
        if raw_ts.is_some_and(|ts| bounds.is_some_and(|(start, end)| ts < start || ts > end)) {
            continue;
        }
        let timestamp = raw_ts.map(&normalize).transpose()?.flatten();
        let values = keys.map(|k| number(row, k));
        let candle = timestamp
            .zip(values.into_iter().collect::<Option<Vec<_>>>())
            .map(|(ts, v)| Candle::new(ts, v[0], v[1], v[2], v[3], v[4]));
        let kind = if raw_ts.is_none() {
            Some("date_parse_error".to_string())
        } else if values.iter().any(Option::is_none) {
            Some("numeric_parse_error".into())
        } else {
            candle.as_ref().and_then(|r| {
                crate::candle_integrity::violations(&[*r]).first().map(|v| {
                    serde_json::to_value(v.kind)
                        .unwrap()
                        .as_str()
                        .unwrap()
                        .to_string()
                })
            })
        };
        parsed.push((
            index,
            row,
            date,
            raw_ts,
            timestamp,
            values,
            candle,
            kind,
            row_hash(row, hash_version)?,
            hash_version,
        ));
    }
    // Distinct same-label variants are all excluded, including a numerically
    // valid member. Exact duplicates retain all immutable page evidence.
    let mut variants = BTreeMap::<i64, BTreeSet<String>>::new();
    for (_, _, _, raw_ts, _, _, _, _, hash, _) in &parsed {
        if let Some(ts) = raw_ts {
            variants.entry(*ts).or_default().insert(hash.clone());
        }
    }
    let mut page = Page::default();
    let mut page_snap = PageSnapshot::Unloaded;
    for (index, row, date, raw_ts, timestamp, values, candle, kind, hash, hash_version) in parsed {
        if let Some(ts) = raw_ts {
            page.raw_labels.push(ts);
            if timestamp.is_none() {
                page.held_labels.push(ts);
            }
        }
        let conflict = raw_ts.is_some_and(|ts| variants[&ts].len() > 1);
        let kind = if conflict {
            Some("conflicting_raw_rows".into())
        } else {
            kind
        };
        let fields = if raw_ts.is_none() {
            vec![if date.is_none() {
                if kis {
                    "stck_bsop_date"
                } else {
                    "date"
                }
            } else if kis {
                "stck_cntg_hour"
            } else {
                "loctime"
            }
            .into()]
        } else if values.iter().any(Option::is_none) {
            keys.iter()
                .zip(values)
                .filter(|(_, v)| v.is_none())
                .map(|(k, _)| k.to_string())
                .collect::<Vec<_>>()
        } else if kind.as_deref().is_some_and(|k| k.contains("volume")) {
            vec![keys[4].into()]
        } else {
            keys[..4].iter().map(|s| s.to_string()).collect()
        };
        let o = Observation {
            market: c.market.into(),
            venue: c.venue.into(),
            session: if c.market == "us" && minute {
                timestamp
                    .map(|ts| crate::us_session::at(ts).code.to_string())
                    .unwrap_or_else(|| c.session.into())
            } else {
                c.session.into()
            },
            symbol: c.symbol.into(),
            period: c.period.into(),
            provider: proof.provider.clone(),
            tr_id: proof.endpoint_tr.clone(),
            price_basis: if minute {
                "provider_intraday"
            } else {
                "adjusted"
            }
            .into(),
            date: if minute {
                date.map(|d| d.to_string())
            } else {
                timestamp.and(date).map(|d| d.to_string())
            },
            timestamp,
            raw_row: row.clone(),
            row_hash_version: hash_version.into(),
            raw_row_sha256: hash.clone(),
            response_sha256: proof.response_hash.clone(),
            raw_response_ref: proof.raw_response_ref.clone(),
            provider_document_id: document.clone(),
            row_index: Some(index),
            source_evidence: SourceEvidence {
                run_id: None,
                request_id: Some(request_id.into()),
                coordinate_index: None,
                page_index: 0,
                raw_response_ref: proof.raw_response_ref.clone(),
                response_sha256: proof.response_hash.clone(),
                provider_document_id: document.clone(),
            },
            violation_kinds: vec![kind.clone().unwrap_or_else(|| "normal_observation".into())],
            problem_fields: fields,
            parsed_ohlcv: ParsedOhlcv {
                open: values[0],
                high: values[1],
                low: values[2],
                close: values[3],
                volume: values[4],
            },
            security_key: security_key.map(str::to_owned),
        };
        let bad_item_id = if kind.is_some() {
            ensure!(
                !refuse_unkeyed_by_id_observation,
                "{}: US observation lacks security_key",
                crate::us_ticker_identity::coords::MIGRATION_REQUIRED
            );
            ensure!(observed_at.is_some(), "provider observation time missing");
            let id = identity(&o)?;
            let replay =
                replayed_or_older_in(page_snap.required(root)?, root, &o, now, replay_page)?;
            Some(if replay {
                id
            } else if conflict {
                let item = record_conflict(root, o.clone(), now);
                page_snap.invalidate();
                item?.id
            } else {
                let item = record(root, o.clone(), now);
                page_snap.invalidate();
                item?.id
            })
        } else {
            if let Some(candle) = candle {
                page.rows.push(candle);
            }
            None
        };
        if let (Some(raw_timestamp), Some(timestamp)) = (raw_ts, timestamp) {
            let id = identity(&o)?;
            let target_revision = page_snap.optional(root).and_then(|s| {
                s.items.get(&id).map(|i| {
                    i.refetch
                        .as_ref()
                        .filter(|r| matches!(r.state, RefetchState::Queued | RefetchState::Running))
                        .map_or(i.observation_revision, |r| r.observation_revision)
                })
            });
            let mut label = Label {
                timestamp,
                raw_timestamp,
                raw_row_sha256: hash,
                response_sha256: proof.response_hash.clone(),
                provider_document_id: document.clone(),
                bad_item_id,
                source: o,
                target_revision,
            };
            let binding = Path::new(root)
                .join("shared/provider-bad-rows/observations")
                .join(format!("{}-{}-{}.json", id, document, label.raw_row_sha256));
            if label.target_revision.is_some() || label.bad_item_id.is_some() {
                if binding.try_exists()? {
                    label = serde_json::from_slice(&std::fs::read(binding)?)?;
                } else {
                    crate::candle_provenance::immutable(&binding, &serde_json::to_string(&label)?)?;
                }
            }
            if label.bad_item_id.is_none()
                && label.target_revision.is_some()
                && observed_at.is_some()
            {
                let _lock = LOCK
                    .lock()
                    .map_err(|_| anyhow!("badrow_lock_unavailable"))?;
                let mut doc = load(root)?;
                if let Some(item) = doc
                    .items
                    .get_mut(&id)
                    .filter(|i| Some(i.observation_revision) == label.target_revision)
                {
                    if item
                        .last_checked_at
                        .as_deref()
                        .and_then(|at| instant(at).ok())
                        .is_none_or(|at| at <= now)
                    {
                        item.last_checked_at = Some(time(now));
                        item.next_check_at = Some(time(now + Duration::days(7)));
                        doc.revision += 1;
                        let saved = save_owned(root, doc);
                        page_snap.invalidate();
                        saved?;
                    }
                }
            }
            page.labels.push(label);
        }
        page.unknown_date |= raw_ts.is_none();
    }
    page.rows.sort_by_key(|r| r.ts);
    page.rows.dedup_by_key(|r| r.ts);
    Ok(page)
}

pub(crate) fn ls_store_start_from_raw_end(raw_ts: i64, ncnt: Option<u32>) -> i64 {
    raw_ts - i64::from(ncnt.unwrap_or(0)) * 60
}

pub(crate) fn captured_ls(root: &str, symbol: &str, period: &str) -> Result<Page> {
    captured_ls_with_key(root, symbol, period, None)
}

/// [`captured_ls`] with the writer's resolved `by-id` security key. Without it
/// a `by-id` store cannot map the observation back to its life and refuses it.
pub(crate) fn captured_ls_with_key(
    root: &str,
    symbol: &str,
    period: &str,
    security_key: Option<&str>,
) -> Result<Page> {
    let mut result = Page::default();
    if !super::valid_period(Some("us"), period) {
        return Ok(result);
    }
    let ncnt = crate::candle_store::minute_ncnt(period);
    for (index, mut proof) in crate::candle_provenance::captured().into_iter().enumerate() {
        if proof.provider != "ls"
            || proof.endpoint_tr != if ncnt.is_some() { "g3203" } else { "g3204" }
        {
            continue;
        }
        let payload: Option<Value> = serde_json::from_str(&proof.raw_response).ok();
        if proof.http_status >= 400
            || proof.raw_response.contains("IGW40011")
            || payload
                .as_ref()
                .and_then(|p| p["rsp_cd"].as_str())
                .is_some_and(|code| !crate::ls_rest::chart_response_success(code))
        {
            crate::candle_ingestion::persist_provider_proof(
                root,
                "ls-non-observation",
                &mut proof,
            )?;
            continue;
        }
        let request = format!("ls-row-{index}");
        let page = classify_with_key(
            root,
            &request,
            &Coordinate {
                market: "us",
                venue: "us",
                session: "regular",
                symbol,
                period,
            },
            security_key,
            &mut proof,
            None,
            |ts| Ok(Some(ls_store_start_from_raw_end(ts, ncnt))),
            Utc::now(),
            REPLAY_RESPONSE.try_with(|r| *r).unwrap_or(false),
        )?;
        result.rows.extend(page.rows);
        result.labels.extend(page.labels);
        result.unknown_date |= page.unknown_date;
        result.raw_labels.extend(page.raw_labels);
    }
    let mut hashes = BTreeMap::<i64, BTreeSet<String>>::new();
    for label in &result.labels {
        hashes
            .entry(label.timestamp)
            .or_default()
            .insert(label.raw_row_sha256.clone());
    }
    for label in &mut result.labels {
        if hashes[&label.timestamp].len() > 1 {
            let mut o = label.source.clone();
            o.violation_kinds = vec!["conflicting_raw_rows".into()];
            let at = received_at(root, &o)?.context("observation time missing")?;
            label.bad_item_id = Some(if replayed_or_older(root, &o, at, true)? {
                identity(&o)?
            } else {
                record_conflict(root, o, at)?.id
            });
        }
    }
    ensure!(
        !result.unknown_date,
        "provider_row_date_unknown: LS range unverified"
    );
    Ok(result)
}

pub(crate) fn retain_normal(rows: &[Candle], page: &Page) -> Vec<Candle> {
    let bad = page
        .labels
        .iter()
        .filter(|l| l.bad_item_id.is_some())
        .map(|l| l.timestamp)
        .collect::<BTreeSet<_>>();
    rows.iter()
        .filter(|row| !bad.contains(&row.ts))
        .copied()
        .collect()
}

pub(crate) fn explained_ls_parse_errors(page: &Page) -> usize {
    let mut grouped = BTreeMap::<String, Vec<Value>>::new();
    for l in page.labels.iter().filter(|l| l.bad_item_id.is_some()) {
        grouped
            .entry(l.response_sha256.clone())
            .or_default()
            .push(l.source.raw_row.clone());
    }
    grouped
        .into_values()
        .map(|rows| {
            let payload = json!({"g3203OutBlock1":rows});
            crate::ls_rest::g3203_parse_errors(
                &payload,
                &crate::ls_rest::parse_g3203_candles(&payload),
            )
        })
        .sum()
}

pub(crate) fn labels_path(root: &str, request: &str) -> Result<PathBuf> {
    ensure!(safe(request), "invalid_selection_request");
    Ok(Path::new(root)
        .join("candle-ingestion/staging")
        .join(format!("{request}.labels.json")))
}
pub(crate) fn staged_labels(root: &str, request: &str) -> Result<Vec<Label>> {
    Ok(serde_json::from_slice(&std::fs::read(labels_path(
        root, request,
    )?)?)?)
}
/// Durable request-scoped original label authority, independent of normal Rows.
pub(crate) fn stage_labels(root: &str, request: &str, labels: &[Label]) -> Result<()> {
    let path = labels_path(root, request)?;
    let mut all: Vec<Label> = if path.try_exists()? {
        serde_json::from_slice(&std::fs::read(&path)?)?
    } else {
        vec![]
    };
    for label in labels {
        if !all.iter().any(|old| {
            old.timestamp == label.timestamp
                && old.raw_row_sha256 == label.raw_row_sha256
                && old.provider_document_id == label.provider_document_id
        }) {
            all.push(label.clone());
        }
    }
    let mut variants = BTreeMap::<i64, BTreeSet<String>>::new();
    for l in &all {
        variants
            .entry(l.timestamp)
            .or_default()
            .insert(l.raw_row_sha256.clone());
    }
    for l in &mut all {
        if variants[&l.timestamp].len() > 1 {
            let mut o = l.source.clone();
            o.violation_kinds = vec!["conflicting_raw_rows".into()];
            let at = received_at(root, &o)?.context("observation time missing")?;
            l.bad_item_id = Some(if replayed_or_older(root, &o, at, true)? {
                identity(&o)?
            } else {
                record_conflict(root, o, at)?.id
            });
        }
    }
    crate::backfill_util::write_atomic(&path, &serde_json::to_string(&all)?)
}
pub(crate) fn selected_labels(
    root: &str,
    request: &str,
    period: &str,
) -> Result<BTreeMap<String, (i64, bool)>> {
    let path = labels_path(root, request)?;
    let all: Vec<Label> = serde_json::from_slice(&std::fs::read(path)?)?;
    let tf = crate::candle_expectations::Timeframe::parse(period)?;
    let mut selected = BTreeMap::<String, (i64, bool)>::new();
    for l in all {
        let bucket = tf.label(
            DateTime::from_timestamp(l.timestamp, 0)
                .context("invalid label")?
                .date_naive(),
        );
        let e = selected
            .entry(bucket)
            .or_insert((l.timestamp, l.bad_item_id.is_some()));
        if l.timestamp > e.0 {
            *e = (l.timestamp, l.bad_item_id.is_some());
        } else if l.timestamp == e.0 {
            e.1 |= l.bad_item_id.is_some();
        }
    }
    Ok(selected)
}

#[derive(Default, Debug, Clone)]
pub(crate) struct Gaps {
    pub unhandled: usize,
    pub excluded: usize,
    pub item_ids: Vec<String>,
}
pub(crate) fn buckets_for_items(root: &str, ids: &[String]) -> Result<BTreeSet<String>> {
    if ids.is_empty() {
        return Ok(BTreeSet::new());
    }
    let doc = load_cached_witnessed(root)?;
    ids.iter()
        .filter_map(|id| doc.items.get(id))
        .filter(|i| i.status != Status::ResolvedByProvider)
        .filter_map(|i| bucket(&i.observation).transpose())
        .collect()
}
pub(crate) fn gaps(
    root: &str,
    market: &str,
    venue: &str,
    symbol: &str,
    period: &str,
    bounds: Option<(i64, i64)>,
) -> Result<Gaps> {
    gaps_with_key(root, market, venue, symbol, period, bounds, None)
}
pub(crate) fn gaps_with_key(
    root: &str,
    market: &str,
    venue: &str,
    symbol: &str,
    period: &str,
    bounds: Option<(i64, i64)>,
    security_key: Option<&str>,
) -> Result<Gaps> {
    let doc = load_cached_witnessed(root)?;
    let mut buckets = BTreeMap::<String, bool>::new();
    let mut out = Gaps::default();
    for item in doc
        .items
        .values()
        .filter(|i| i.status != Status::ResolvedByProvider)
    {
        let o = &item.observation;
        if o.market != market || o.venue != venue || o.symbol != symbol || o.period != period {
            continue;
        }
        if security_key.is_some_and(|key| o.security_key.as_deref() != Some(key)) {
            continue;
        }
        let Some(ts) = o.timestamp else { continue };
        if bounds.is_some_and(|(start, end)| ts < start || ts > end) {
            continue;
        }
        if represented(o, &canonical_rows(root, o)?)? != Some(false) {
            continue;
        }
        let b = bucket(o)?.context("gap bucket unknown")?;
        *buckets.entry(b).or_default() |= item.status == Status::DetectedUnhandled;
        out.item_ids.push(item.id.clone());
    }
    for unhandled in buckets.into_values() {
        if unhandled {
            out.unhandled += 1;
        } else {
            out.excluded += 1;
        }
    }
    Ok(out)
}
