//! SEC listings synchronization using WTS's persistent egress rate protocol.
//! One replacement publishes both validated listings as a single snapshot.

use super::coords::{self, UsStoreLayout};
use super::identity_map::{
    ConflictState, FilingForm, HistoricalDelistingEvidence, IdentityMapStore,
    SecFilingApplySummary, SecFilingLifecycleEvidence, SecObservation, SecReconcileSummary,
};
use super::sec_filings::{
    self, FirstTradingDateSkip, Form25EvaluationReject, SubmissionFilingCandidate,
};
use super::storage;
use anyhow::{bail, ensure, Context, Result};
use chrono::{DateTime, NaiveDate, NaiveDateTime, SecondsFormat, TimeDelta, Utc};
use reqwest::{header, Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    env, fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use tokio::io::AsyncWriteExt as _;

const STATE_NAME: &str = "sec-egress-rate-state.json";
const LOCK_NAME: &str = ".sec-egress-rate.lock";
const RECOVERY_NAME: &str = "sec-outbound-state.json";
const SNAPSHOT_NAME: &str = "sec-ticker-snapshot.json";
const EXCHANGE_NAME: &str = "company_tickers_exchange.json";
const FUNDS_NAME: &str = "company_tickers_mf.json";
const SEC_FILES: &str = "https://www.sec.gov/files/";
const SEC_BULK_SUBMISSIONS: &str =
    "https://www.sec.gov/Archives/edgar/daily-index/bulkdata/submissions.zip";
const SEC_SUBMISSIONS_BASE: &str = "https://data.sec.gov/submissions/";
const SEC_ARCHIVES_DATA_BASE: &str = "https://www.sec.gov/Archives/edgar/data/";
const SUBMISSIONS_BULK_CACHE_NAME: &str = "sec-submissions-bulk.zip";
const SUBMISSIONS_STATE_NAME: &str = "sec-submissions-state.json";
const SUBMISSIONS_DIAGNOSTICS_NAME: &str = "sec-submissions-diagnostics.json";
const BULK_REFRESH_INTERVAL_SECS: f64 = 30.0 * 86_400.0;
const DEFAULT_SUBMISSIONS_INCREMENTAL_CIK_BUDGET: usize = 15;
const DEFAULT_SUBMISSIONS_DOC_BUDGET: usize = 100;
const DEFAULT_HISTORICAL_SUBMISSIONS_DOC_BUDGET: usize = 60;
const REQUEST_TIMEOUT: f64 = 25.0;
const BULK_DOWNLOAD_TIMEOUT: f64 = 300.0;
/// Hard cap for a single historical Inline XBRL cover-page document fetch.
const MAX_IXBRL_COVER_BYTES: usize = 16 * 1024 * 1024;
/// WTS refreshes the SEC ticker map once a day (`us_sec.py:876-883, 1306`).
pub(crate) const SEC_SYNC_INTERVAL_SECS: f64 = 86_400.0;
const ERROR_RETRY_SECS: f64 = 3_600.0;
const MIN_BACKOFF_SECS: f64 = 60.0;
const MAX_BACKOFF_SECS: f64 = 86_400.0;
/// WTS refuses to cache a partial ticker map below this complete row count
/// (`us_sec.py:45, 886-894, 916-920, 1316-1328`).
const MIN_EXCHANGE_ROWS: usize = 5_000;
const DIAGNOSTICS_NAME: &str = "sec-sync-diagnostics.json";
const MAX_QUARANTINE_SAMPLES: usize = 20;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SecSyncOutcome {
    #[default]
    DisabledNoUserAgent,
    FreshSnapshot,
    Updated,
}

impl SecSyncOutcome {
    pub fn diagnostic(self) -> &'static str {
        match self {
            Self::DisabledNoUserAgent => "sec_cik_sync: disabled_no_user_agent",
            Self::FreshSnapshot => "sec_cik_sync: fresh_snapshot",
            Self::Updated => "sec_cik_sync: updated",
        }
    }
}

/// Per-row quarantine summary for one SEC listing. Invalid rows are isolated
/// instead of aborting the whole snapshot, but they are counted and sampled so
/// the drop is never silent.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SecListingQuarantine {
    pub total_rows: usize,
    pub valid_rows: usize,
    pub quarantined_rows: usize,
    pub reasons: BTreeMap<String, usize>,
    pub samples: Vec<SecQuarantinedRowSample>,
}

impl SecListingQuarantine {
    fn new(total_rows: usize) -> Self {
        Self {
            total_rows,
            ..Self::default()
        }
    }

    fn accept(&mut self) {
        self.valid_rows += 1;
    }

    fn quarantine(
        &mut self,
        row_index: usize,
        reason: &'static str,
        cik: Option<String>,
        series_id: Option<String>,
        class_id: Option<String>,
        symbol: Option<String>,
    ) {
        *self.reasons.entry(reason.to_owned()).or_insert(0) += 1;
        self.quarantined_rows += 1;
        if self.samples.len() < MAX_QUARANTINE_SAMPLES {
            self.samples.push(SecQuarantinedRowSample {
                row_index,
                reason: reason.to_owned(),
                cik,
                series_id,
                class_id,
                symbol,
            });
        }
    }
}

/// Bounded representative sample of a quarantined row (no secrets: only the
/// public SEC listing columns).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SecQuarantinedRowSample {
    pub row_index: usize,
    pub reason: String,
    pub cik: Option<String>,
    pub series_id: Option<String>,
    pub class_id: Option<String>,
    pub symbol: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct SecSnapshotValidation {
    pub exchange: SecListingQuarantine,
    pub funds: SecListingQuarantine,
}

#[derive(Debug, Default)]
pub(crate) struct SecSyncRunReport {
    pub outcome: SecSyncOutcome,
    pub reconcile: Option<SecReconcileSummary>,
    pub exchange_quarantine: SecListingQuarantine,
    pub funds_quarantine: SecListingQuarantine,
}

#[derive(Debug)]
pub(crate) struct SecRateBackoff {
    pub retry_after_seconds: f64,
}

impl std::fmt::Display for SecRateBackoff {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "SEC persistent egress backoff is active ({}s)",
            self.retry_after_seconds
        )
    }
}

impl std::error::Error for SecRateBackoff {}

#[derive(Debug)]
struct SecHttpError(StatusCode);

impl std::fmt::Display for SecHttpError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "SEC HTTP {}", self.0)
    }
}

impl std::error::Error for SecHttpError {}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SecTickerSnapshot {
    #[serde(rename = "company_tickers_exchange.json")]
    pub exchange: Value,
    #[serde(rename = "company_tickers_mf.json")]
    pub funds: Value,
}

impl SecTickerSnapshot {
    pub fn load(directory: &Path) -> Result<Self> {
        let snapshot: Self = serde_json::from_slice(&fs::read(directory.join(SNAPSHOT_NAME))?)?;
        snapshot.validate()?;
        Ok(snapshot)
    }

    fn validate(&self) -> Result<SecSnapshotValidation> {
        Ok(SecSnapshotValidation {
            exchange: validate_exchange_listing(&self.exchange)?,
            funds: validate_funds_listing(&self.funds)?,
        })
    }
}

fn listing<'a>(
    payload: &'a Value,
    required: &[&str],
) -> Result<(&'a Vec<Value>, &'a Vec<Value>)> {
    let fields = payload["fields"]
        .as_array()
        .context("SEC listing fields missing")?;
    let rows = payload["data"]
        .as_array()
        .context("SEC listing data missing")?;
    ensure!(
        required
            .iter()
            .all(|field| fields.iter().any(|value| value.as_str() == Some(field)))
            && !rows.is_empty()
            && rows
                .iter()
                .all(|row| row.as_array().is_some_and(|row| row.len() == fields.len())),
        "invalid SEC listing schema"
    );
    Ok((fields, rows))
}

fn column(fields: &[Value], name: &str) -> usize {
    fields
        .iter()
        .position(|value| value.as_str() == Some(name))
        .expect("required SEC listing field")
}

/// Python `str.strip()` also removes the ASCII information separators
/// `\x1c`-`\x1f`, which Rust's Unicode `str::trim` keeps. WTS uses
/// `str(row[t] or "").strip().upper()` (`us_sec.py:1233`), so match its set.
fn python_whitespace(character: char) -> bool {
    character.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&character)
}

/// WTS keeps a normalized ticker key (`str(t or "").strip().upper()`), so only
/// a non-empty string is accepted here; non-strings fail closed.
fn ticker_text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(|text| text.trim_matches(python_whitespace))
        .filter(|text| !text.is_empty())
        .map(str::to_uppercase)
}

/// WTS completeness rule: rows with a positive numeric cik and non-blank
/// string ticker are collected into a map keyed by the uppercased ticker, and
/// a refresh below 5,000 distinct keys is rejected as partial (`us_sec.py:886-894,
/// 1216-1247, 1316-1328`). Invalid individual rows are quarantined and counted
/// rather than silently dropped.
fn validate_exchange_listing(payload: &Value) -> Result<SecListingQuarantine> {
    let (fields, rows) = listing(payload, &["cik", "ticker", "exchange"])?;
    let (cik, ticker) = (column(fields, "cik"), column(fields, "ticker"));
    let mut quarantine = SecListingQuarantine::new(rows.len());
    let mut tickers: HashSet<String> = HashSet::new();
    for (row_index, row) in rows.iter().enumerate() {
        let Some(row) = row.as_array() else {
            continue;
        };
        if numeric_cik(&row[cik]).is_none() {
            quarantine.quarantine(
                row_index,
                "invalid_cik",
                sample_text(&row[cik]),
                None,
                None,
                sample_text(&row[ticker]),
            );
            continue;
        }
        match &row[ticker] {
            Value::Null => {
                quarantine.quarantine(
                    row_index,
                    "blank_ticker",
                    sample_text(&row[cik]),
                    None,
                    None,
                    None,
                );
                continue;
            }
            Value::String(text) if text.trim_matches(python_whitespace).is_empty() => {
                quarantine.quarantine(
                    row_index,
                    "blank_ticker",
                    sample_text(&row[cik]),
                    None,
                    None,
                    sample_text(&row[ticker]),
                );
                continue;
            }
            Value::String(_) => {}
            _ => {
                quarantine.quarantine(
                    row_index,
                    "invalid_ticker_type",
                    sample_text(&row[cik]),
                    None,
                    None,
                    sample_text(&row[ticker]),
                );
                continue;
            }
        }
        let Some(symbol) = ticker_text(&row[ticker])
            .and_then(|text| crate::us_ticker_identity::normalize_symbol(&text))
        else {
            quarantine.quarantine(
                row_index,
                "invalid_ticker_format",
                sample_text(&row[cik]),
                None,
                None,
                sample_text(&row[ticker]),
            );
            continue;
        };
        quarantine.accept();
        tickers.insert(symbol);
    }
    ensure!(
        tickers.len() >= MIN_EXCHANGE_ROWS,
        "SEC exchange listing is incomplete: {} valid tickers (< {MIN_EXCHANGE_ROWS})",
        tickers.len()
    );
    Ok(quarantine)
}

/// The fund listing has no WTS completeness rule, so only row validity is
/// enforced (cik numeric, seriesId/classId S/C + 9 digits, non-blank symbol).
/// Invalid rows are quarantined per row; a file with zero valid rows is still
/// rejected as corrupt.
fn validate_funds_listing(payload: &Value) -> Result<SecListingQuarantine> {
    let (fields, rows) = listing(payload, &["cik", "seriesId", "classId", "symbol"])?;
    let (cik, series, class, symbol) = (
        column(fields, "cik"),
        column(fields, "seriesId"),
        column(fields, "classId"),
        column(fields, "symbol"),
    );
    let mut quarantine = SecListingQuarantine::new(rows.len());
    for (row_index, row) in rows.iter().enumerate() {
        let Some(row) = row.as_array() else {
            continue;
        };
        match classify_fund_row(row, cik, series, class, symbol) {
            Ok(_) => quarantine.accept(),
            Err(reason) => quarantine.quarantine(
                row_index,
                reason,
                sample_text(&row[cik]),
                sample_text(&row[series]),
                sample_text(&row[class]),
                sample_text(&row[symbol]),
            ),
        }
    }
    ensure!(
        quarantine.valid_rows > 0,
        "SEC fund listing has no valid rows"
    );
    Ok(quarantine)
}

/// Single-row fund classifier shared by snapshot validation and
/// `sec_observations`, so the validation and observation rules cannot drift.
fn classify_fund_row(
    row: &[Value],
    cik_col: usize,
    series_col: usize,
    class_col: usize,
    symbol_col: usize,
) -> std::result::Result<(String, String, String, String), &'static str> {
    let Some(cik) = numeric_cik(&row[cik_col]) else {
        return Err("invalid_cik");
    };
    if !coded(&row[series_col], 'S') {
        return Err("invalid_series_id");
    }
    if !coded(&row[class_col], 'C') {
        return Err("invalid_class_id");
    }
    match &row[symbol_col] {
        Value::Null => return Err("blank_symbol"),
        Value::String(text) if text.trim_matches(python_whitespace).is_empty() => {
            return Err("blank_symbol")
        }
        Value::String(_) => {}
        _ => return Err("invalid_symbol_type"),
    }
    let Some(symbol) = ticker_text(&row[symbol_col])
        .and_then(|text| crate::us_ticker_identity::normalize_symbol(&text))
    else {
        return Err("invalid_symbol_format");
    };
    Ok((
        cik,
        row[series_col].as_str().unwrap_or_default().to_owned(),
        row[class_col].as_str().unwrap_or_default().to_owned(),
        symbol,
    ))
}

/// Original column value for a diagnostic sample: strings verbatim, other
/// scalars as their JSON text, null as `None`.
fn sample_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

fn coded(value: &Value, prefix: char) -> bool {
    value.as_str().is_some_and(|text| {
        text.len() == 10
            && text.starts_with(prefix)
            && text[1..].bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// §2-1 no-guess row normalization: padded positive CIK, normalized ticker,
/// mapped SEC exchange (or the universe manifest), and fund series/class
/// aggregation. Ambiguous fund series stay separate observations so the
/// identity map flags them instead of picking one.
pub(crate) fn sec_observations(
    data_root: &str,
    snapshot: &SecTickerSnapshot,
) -> Result<Vec<SecObservation>> {
    snapshot.validate()?;
    let universe: HashMap<String, String> = crate::us_candle_store::load_universe(data_root)
        .into_iter()
        .filter(|entry| matches!(entry.exchange.as_str(), "NAS" | "NYS" | "AMS"))
        .map(|entry| (entry.symbol, entry.exchange))
        .collect();
    let exchange_for = |symbol: &str, raw: Option<&str>| -> Option<(String, bool)> {
        // An explicit SEC OTC-family label is a delisting/transfer signal, never
        // permission to fall back to the stale local universe manifest.
        let explicit_otc = raw
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .is_some_and(sec_filings::is_otc_exchange_label);
        if explicit_otc {
            return None;
        }
        if let Some(exchange) = mapped_exchange(raw) {
            return Some((exchange.to_owned(), true));
        }
        universe.get(symbol).map(|exchange| {
            (
                exchange.clone(),
                active_national_exchange_label(raw).is_some(),
            )
        })
    };
    // Aggregate the fund file first. A fund row and an exchange row for the
    // same (cik, symbol) describe one security; emitting a `series_id: None`
    // row for it would flag the fund against itself (`SameCikSecurityAmbiguous`).
    let (fields, rows) = listing(
        &snapshot.funds,
        &["cik", "seriesId", "classId", "symbol"],
    )?;
    let (cik_column, series_column, class_column, symbol_column) = (
        column(fields, "cik"),
        column(fields, "seriesId"),
        column(fields, "classId"),
        column(fields, "symbol"),
    );
    let mut funds: BTreeMap<(String, String), BTreeMap<String, BTreeSet<String>>> = BTreeMap::new();
    for row in rows.iter().filter_map(Value::as_array) {
        let Ok((cik, series, class, symbol)) =
            classify_fund_row(row, cik_column, series_column, class_column, symbol_column)
        else {
            continue;
        };
        funds
            .entry((cik, symbol))
            .or_default()
            .entry(series)
            .or_default()
            .insert(class);
    }
    let fund_keys: BTreeSet<(String, String)> = funds.keys().cloned().collect();
    let mut observations = Vec::new();
    let mut seen = BTreeSet::new();
    let mut exchange_claimed_symbols: HashSet<String> = HashSet::new();
    let (fields, rows) = listing(&snapshot.exchange, &["cik", "ticker", "exchange"])?;
    let (cik_column, ticker_column, exchange_column) = (
        column(fields, "cik"),
        column(fields, "ticker"),
        column(fields, "exchange"),
    );
    for row in rows.iter().filter_map(Value::as_array) {
        let Some(cik) = numeric_cik(&row[cik_column]) else {
            continue;
        };
        let Some(ticker) = ticker_text(&row[ticker_column]) else {
            continue;
        };
        let Some(symbol) = crate::us_ticker_identity::normalize_symbol(&ticker) else {
            continue;
        };
        let fund_key = (cik.clone(), symbol.clone());
        if let Some(series) = funds.remove(&fund_key) {
            if let Some((exchange, exchange_from_sec)) =
                exchange_for(&symbol, row[exchange_column].as_str())
            {
                exchange_claimed_symbols.insert(symbol.clone());
                push_fund_observations(
                    &mut observations,
                    &symbol,
                    &exchange,
                    &cik,
                    series,
                    exchange_from_sec,
                );
            }
            continue;
        }
        // A duplicated exchange row for a fund already emitted above must not
        // become a second, `series_id: None` view of the same security.
        if fund_keys.contains(&fund_key) {
            continue;
        }
        let Some((exchange, exchange_from_sec)) =
            exchange_for(&symbol, row[exchange_column].as_str())
        else {
            continue;
        };
        exchange_claimed_symbols.insert(symbol.clone());
        if seen.insert((symbol.clone(), exchange.clone(), cik.clone())) {
            observations.push(SecObservation {
                symbol,
                exchange,
                cik,
                series_id: None,
                class_id: None,
                exchange_from_sec,
            });
        }
    }
    // Funds without an exchange row still need a manifest exchange; never
    // guess one, and never borrow the exchange of an operating company already
    // claiming the same symbol in `company_tickers_exchange.json` (e.g. stale
    // pre-ticker-change or unlaunched fund rows like `IA` / `SPCX`).
    for ((cik, symbol), series) in funds {
        if exchange_claimed_symbols.contains(&symbol) {
            continue;
        }
        let Some(exchange) = universe.get(&symbol).cloned() else {
            continue;
        };
        push_fund_observations(&mut observations, &symbol, &exchange, &cik, series, false);
    }
    observations.sort_by(|left, right| {
        left.symbol
            .cmp(&right.symbol)
            .then_with(|| left.exchange.cmp(&right.exchange))
            .then_with(|| left.cik.cmp(&right.cik))
            .then_with(|| left.series_id.cmp(&right.series_id))
            .then_with(|| left.class_id.cmp(&right.class_id))
    });
    Ok(observations)
}

fn push_fund_observations(
    observations: &mut Vec<SecObservation>,
    symbol: &str,
    exchange: &str,
    cik: &str,
    series: BTreeMap<String, BTreeSet<String>>,
    exchange_from_sec: bool,
) {
    for (series_id, classes) in series {
        // §2-3: an unverified class stays `None`; only an exactly-one class is
        // attached to the issued key.
        let class_id = if classes.len() == 1 {
            classes.into_iter().next()
        } else {
            None
        };
        observations.push(SecObservation {
            symbol: symbol.to_owned(),
            exchange: exchange.to_owned(),
            cik: cik.to_owned(),
            series_id: Some(series_id),
            class_id,
            exchange_from_sec,
        });
    }
}

fn mapped_exchange(raw: Option<&str>) -> Option<&'static str> {
    match raw?.trim().to_ascii_lowercase().as_str() {
        "nasdaq" => Some("NAS"),
        "nyse" => Some("NYS"),
        "nyse american" | "amex" | "nyse mkt" => Some("AMS"),
        _ => None,
    }
}

/// Active national-exchange label for the current SEC ticker snapshot.
/// Unlike `mapped_exchange` (identity-map storage codes `NAS`/`NYS`/`AMS`),
/// this recognizes every current US national exchange so `CBOE`/`TXSE`/`IEX`/
/// `MEMX`/`NYSE Arca` listings are never mistaken for delisted (`OTC` only).
/// Blank and OTC-family labels are `None`; any unrecognized non-OTC label fails
/// closed to `Some("OTHER_ACTIVE")` so a newly introduced exchange name never
/// silently disables current-listing protection.
fn active_national_exchange_label(raw: Option<&str>) -> Option<&'static str> {
    let label = raw?.trim().to_ascii_lowercase();
    if label.is_empty() {
        return None;
    }
    match label.as_str() {
        "nasdaq" | "nasdaqcm" | "nasdaqgm" | "nasdaqgs" => Some("NAS"),
        "nyse" => Some("NYS"),
        "nyse american" | "amex" | "nyse mkt" | "nyse arca" | "arca" => Some("AMS"),
        "cboe" | "cboe bzx" | "bats" | "bats bzx" => Some("CBOE"),
        "txse" => Some("TXSE"),
        "iex" | "iexg" => Some("IEX"),
        "memx" => Some("MEMX"),
        "otc" | "otcqb" | "otcqx" | "otcmk" | "pink" | "otc pink" | "grey" | "gray" => None,
        _ if label.contains("otc")
            || label.contains("pink")
            || label.contains("grey")
            || label.contains("gray") =>
        {
            None
        }
        _ => Some("OTHER_ACTIVE"),
    }
}

fn numeric_cik(value: &Value) -> Option<String> {
    let text = match value {
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.trim().to_owned(),
        _ => return None,
    };
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let cik: u64 = text.parse().ok()?;
    (1..=9_999_999_999)
        .contains(&cik)
        .then(|| format!("{cik:010}"))
}

/// Daily SEC ticker sync plus `identity-map.json` reconciliation. A disabled
/// client (no `SEC_API_USER_AGENT`) returns before any HTTP or disk write.
pub(crate) async fn sync_and_reconcile(data_root: &Path) -> Result<SecSyncRunReport> {
    sync_and_reconcile_from(data_root, &Url::parse(SEC_FILES)?).await
}

/// Loopback-injectable variant of [`sync_and_reconcile`].
pub(crate) async fn sync_and_reconcile_from(
    data_root: &Path,
    files: &Url,
) -> Result<SecSyncRunReport> {
    if configured_user_agent()?.is_none() {
        return Ok(SecSyncRunReport::default());
    }
    let root = data_root
        .to_str()
        .context("SEC sync data root must be UTF-8")?;
    let directory = coords::identity_dir(root);
    let (outcome, snapshot) = match fresh_snapshot(&directory) {
        Some(snapshot) => (SecSyncOutcome::FreshSnapshot, snapshot),
        None => {
            let outcome = sync_from(data_root, &directory, files).await?;
            (outcome, SecTickerSnapshot::load(&directory)?)
        }
    };
    let validation = snapshot.validate()?;
    let reconcile = match coords::detect_layout(root)? {
        // Never initialize `by-id` over unmigrated legacy CSVs; keep the
        // validated snapshot for the explicit migration command.
        UsStoreLayout::LegacyV0 => {
            tracing::warn!(
                "SEC ticker snapshot stored; legacy US store is not migrated (us_identity_migration_required)"
            );
            None
        }
        UsStoreLayout::Empty => {
            coords::initialize_by_id_layout(root, "generation-1")?;
            Some(reconcile_sec_off_thread(root.to_owned(), snapshot).await?)
        }
        // Idempotent even on a fresh snapshot: a migration or an offline
        // single-symbol registration right before boot must not wait 24h.
        UsStoreLayout::ByIdV1 { .. } => {
            Some(reconcile_sec_off_thread(root.to_owned(), snapshot).await?)
        }
    };
    // The sibling diagnostics file records quarantined rows; the snapshot's own
    // JSON key set stays exactly the two SEC files.
    let diagnostics_path = directory.join(DIAGNOSTICS_NAME);
    if outcome == SecSyncOutcome::Updated || !diagnostics_path.exists() {
        let diagnostics = json!({
            "schema_version": 1,
            "recorded_at_utc": Utc::now().to_rfc3339(),
            "outcome": outcome.diagnostic(),
            "exchange_quarantine": &validation.exchange,
            "funds_quarantine": &validation.funds,
        });
        storage::publish(
            &diagnostics_path,
            &serde_json::to_vec(&diagnostics)?,
            None,
        )?;
    }
    Ok(SecSyncRunReport {
        outcome,
        reconcile,
        exchange_quarantine: validation.exchange,
        funds_quarantine: validation.funds,
    })
}

async fn reconcile_sec_off_thread(
    data_root: String,
    snapshot: SecTickerSnapshot,
) -> Result<SecReconcileSummary> {
    // The identity batch reads/writes the map and ledger on disk; keep it off
    // the Tokio worker thread for 7k+ symbol reconciles.
    tokio::task::spawn_blocking(move || {
        super::reconcile_sec_snapshot(&data_root, &snapshot, Utc::now())
    })
    .await
    .context("SEC identity reconcile worker panicked")?
}

fn fresh_snapshot(directory: &Path) -> Option<SecTickerSnapshot> {
    let modified = fs::metadata(directory.join(SNAPSHOT_NAME))
        .ok()?
        .modified()
        .ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    if age >= Duration::from_secs_f64(SEC_SYNC_INTERVAL_SECS) {
        return None;
    }
    SecTickerSnapshot::load(directory).ok()
}

/// Spawn the non-blocking SEC sync loop: one run at boot, then every 24h.
/// `collectors-paused` does not gate this path (it is identity evidence, not
/// broker candle collection) and a failure never blocks readiness.
pub(crate) fn spawn_sec_sync(state: std::sync::Arc<crate::state::EngineState>) {
    use crate::candle_store::collection_gate as shutdown_gate;
    tokio::spawn(async move {
        loop {
            let delay = match sync_and_reconcile(Path::new(&state.data_root)).await {
                Ok(report) => {
                    match &report.reconcile {
                        Some(summary) => tracing::info!(
                            outcome = report.outcome.diagnostic(),
                            added = summary.added,
                            updated = summary.updated,
                            conflicted = summary.conflicted,
                            skipped_conflicted = summary.skipped_conflicted,
                            retired_unexchanged_fund_conflicts = summary
                                .retired_unexchanged_fund_conflicts,
                            retired_same_cik_phantom_conflicts = summary
                                .retired_same_cik_phantom_conflicts,
                            conflicts_resolved = summary.conflicts_resolved,
                            demoted_dates = summary.demoted_dates,
                            revision = summary.revision,
                            changed = summary.changed,
                            funds_valid = report.funds_quarantine.valid_rows,
                            funds_quarantined = report.funds_quarantine.quarantined_rows,
                            exchange_quarantined = report.exchange_quarantine.quarantined_rows,
                            "US identity SEC reconcile"
                        ),
                        None => tracing::info!(
                            outcome = report.outcome.diagnostic(),
                            funds_valid = report.funds_quarantine.valid_rows,
                            funds_quarantined = report.funds_quarantine.quarantined_rows,
                            exchange_quarantined = report.exchange_quarantine.quarantined_rows,
                            "US identity SEC sync without identity-map reconcile"
                        ),
                    }
                    // Never log the user agent or request headers: only public
                    // SEC listing columns and counts.
                    if report.funds_quarantine.quarantined_rows > 0
                        || report.exchange_quarantine.quarantined_rows > 0
                    {
                        tracing::warn!(
                            funds_quarantined = report.funds_quarantine.quarantined_rows,
                            funds_reasons = ?report.funds_quarantine.reasons,
                            exchange_quarantined = report.exchange_quarantine.quarantined_rows,
                            exchange_reasons = ?report.exchange_quarantine.reasons,
                            "US identity SEC listings quarantined invalid rows"
                        );
                    }
                    if report.outcome != SecSyncOutcome::DisabledNoUserAgent
                        && report.reconcile.is_some()
                    {
                        match sync_submissions_and_apply(Path::new(&state.data_root)).await {
                            Ok(sub_report) => tracing::info!(
                                bulk_imported = sub_report.bulk_imported,
                                bulk_reused_local_cache = sub_report.bulk_reused_local_cache,
                                incremental_ciks = sub_report.incremental_ciks_fetched,
                                docs_inspected = sub_report.documents_inspected,
                                form25_verified = sub_report.form25_verified,
                                historical_form25_verified = sub_report.historical_form25_verified,
                                historical_ixbrl_cover_inspected =
                                    sub_report.historical_ixbrl_cover_inspected,
                                historical_ixbrl_verified = sub_report.historical_ixbrl_verified,
                                form25_pre_rejected_local = sub_report.form25_pre_rejected_local,
                                form25_pre_rejected_exchange_self_filing =
                                    sub_report.form25_pre_rejected_exchange_self_filing,
                                form25_pre_rejected_non_xml =
                                    sub_report.form25_pre_rejected_non_xml,
                                form25_deferred_recent_active =
                                    sub_report.form25_deferred_recent_active,
                                valid_from_verified = sub_report.valid_from_explicit_verified,
                                cert_pdf_skipped = sub_report.cert_pdf_skipped,
                                promoted = sub_report.apply.promoted,
                                conflicts_resolved = sub_report.apply.conflicts_resolved,
                                "US identity SEC submissions sync"
                            ),
                            Err(error) => {
                                tracing::warn!(
                                    "US identity SEC submissions sync deferred: {error:#}"
                                );
                            }
                        }
                    }
                    SEC_SYNC_INTERVAL_SECS
                }
                Err(error) => {
                    let backoff = error
                        .chain()
                        .find_map(|cause| cause.downcast_ref::<SecRateBackoff>());
                    match backoff {
                        Some(backoff) => backoff
                            .retry_after_seconds
                            .clamp(MIN_BACKOFF_SECS, MAX_BACKOFF_SECS),
                        None => {
                            // Never log the user agent or the request header.
                            tracing::warn!("US identity SEC sync failed: {error:#}");
                            ERROR_RETRY_SECS
                        }
                    }
                }
            };
            tokio::select! {
                _ = shutdown_gate::wait_for_shutdown(&state.data_root) => return,
                _ = tokio::time::sleep(Duration::from_secs_f64(delay)) => {}
            }
        }
    });
}

async fn sync_from(
    data_root: &Path,
    snapshot_directory: &Path,
    files: &Url,
) -> Result<SecSyncOutcome> {
    let Some(user_agent) = configured_user_agent()? else {
        return Ok(SecSyncOutcome::DisabledNoUserAgent);
    };
    let client = crate::net_egress::ipv4_client_builder()
        .user_agent(user_agent)
        .timeout(Duration::from_secs_f64(REQUEST_TIMEOUT))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()?;
    let gate = RateGate::configured(data_root)?;
    let lock = gate.state_path.with_file_name(LOCK_NAME);
    let gid = gate.gid;
    // flock may wait for WTS in another process. Avoid blocking Tokio workers.
    let _lock = tokio::task::spawn_blocking(move || storage::lock_exclusive(&lock, gid)).await??;
    let exchange = gate.get(&client, files.join(EXCHANGE_NAME)?).await?;
    let funds = gate.get(&client, files.join(FUNDS_NAME)?).await?;
    let snapshot = SecTickerSnapshot { exchange, funds };
    snapshot.validate()?;
    let path = snapshot_directory.join(SNAPSHOT_NAME);
    crate::backfill_util::create_parent(&path)?;
    storage::publish(&path, &serde_json::to_vec(&snapshot)?, gate.gid)?;
    Ok(SecSyncOutcome::Updated)
}

fn configured_user_agent() -> Result<Option<header::HeaderValue>> {
    let raw = match env::var("SEC_API_USER_AGENT") {
        Ok(value) => value,
        Err(env::VarError::NotPresent) => return Ok(None),
        Err(env::VarError::NotUnicode(_)) => bail!("invalid SEC_API_USER_AGENT encoding"),
    };
    let value = raw.trim();
    if value.is_empty() {
        return Ok(None);
    }
    static CONTACT: std::sync::LazyLock<regex_automata::meta::Regex> =
        std::sync::LazyLock::new(|| {
            regex_automata::meta::Regex::new(r"[^\s@]+@[^\s@]+\.[^\s@]+")
                .expect("fixed SEC contact pattern")
        });
    let lowered = value.to_lowercase();
    ensure!(
        !["mozilla/", "chrome/", "safari/", "firefox/"]
            .iter()
            .any(|marker| lowered.contains(marker))
            && CONTACT.is_match(value),
        "SEC_API_USER_AGENT must identify the automated client and include a contact email"
    );
    Ok(Some(header::HeaderValue::from_str(value).map_err(
        |_| anyhow::anyhow!("invalid SEC_API_USER_AGENT header"),
    )?))
}

struct RateGate {
    state_path: PathBuf,
    recovery_path: PathBuf,
    interval: f64,
    gid: Option<libc::gid_t>,
}

impl RateGate {
    fn configured(data_root: &Path) -> Result<Self> {
        let root = env::var_os("SEC_EGRESS_DIAGNOSTICS_ROOT")
            .filter(|path| !path.is_empty())
            .map_or_else(|| data_root.join("diagnostics"), PathBuf::from);
        let interval = env::var("SEC_REQUEST_MIN_INTERVAL_SECONDS")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map_or(Ok(1.1_f64), |value| value.trim().parse())
            .context("SEC_REQUEST_MIN_INTERVAL_SECONDS must be numeric")?;
        ensure!(
            interval.is_finite() && interval >= 1.0,
            "SEC_REQUEST_MIN_INTERVAL_SECONDS must be at least 1.0"
        );
        let gid = env::var("SEC_RECOVERY_FILE_GID")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(|value| value.trim().parse())
            .transpose()
            .context("SEC_RECOVERY_FILE_GID must be a non-negative gid")?;
        Ok(Self {
            state_path: root.join(STATE_NAME),
            recovery_path: root.join(RECOVERY_NAME),
            interval,
            gid,
        })
    }

    /// WTS `_sec_recovery_admission`/`sec_cooldown_anchor` (`us_sec.py:195-300`).
    /// A missing file permits sending; a damaged file, an unreadable/naive
    /// timestamp, or `recovery_probe_required` (absent defaults to true) keeps
    /// outbound closed until WTS' isolated recovery probe succeeds.
    fn ensure_recovery_clear(&self) -> Result<()> {
        let bytes = match fs::read(&self.recovery_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => {
                return Err(error)
                    .context("SEC outbound recovery state is unreadable; outbound remains closed")
            }
        };
        let Value::Object(state) = serde_json::from_slice(&bytes)
            .context("SEC outbound recovery state is invalid; outbound remains closed")?
        else {
            bail!("SEC outbound recovery state is invalid; outbound remains closed");
        };
        // An invalidated test anchor is not a real SEC contact (`us_sec.py:231-242`).
        if state.get("record_type").and_then(Value::as_str) == Some("invalidated_test_anchor")
            || state.get("eligible") == Some(&Value::Bool(false))
            || state.get("eligible_for_cooldown") == Some(&Value::Bool(false))
        {
            return Ok(());
        }
        ensure!(
            state
                .get("last_sent_at_utc")
                .and_then(Value::as_str)
                .is_some_and(|raw| parse_timestamp(raw.trim()).is_some()),
            "SEC outbound recovery state has an invalid sent timestamp; outbound remains closed"
        );
        ensure!(
            !recovery_required(&state),
            "SEC outbound requires the isolated recovery probe; outbound remains closed"
        );
        Ok(())
    }

    /// WTS `_record_sec_outbound` (`us_sec.py:339-408`) persists the anchor on a
    /// real 403/429 send. It reads `sec-outbound-state.json` for admission, not
    /// the audit jsonl, so no audit line is written. Unknown fields survive.
    fn record_recovery_required(
        &self,
        status: StatusCode,
        started_at: DateTime<Utc>,
        host: &str,
        endpoint_class: &str,
    ) -> Result<()> {
        let mut state = fs::read(&self.recovery_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Map<String, Value>>(&bytes).ok())
            .unwrap_or_default();
        state.extend([
            ("record_type".into(), json!("sec_outbound_anchor")),
            ("eligible_for_cooldown".into(), json!(true)),
            ("last_sent_at_utc".into(), utc_string(started_at)),
            (
                "last_sent_at_kst".into(),
                json!(started_at
                    .with_timezone(&chrono_tz::Asia::Seoul)
                    .to_rfc3339_opts(SecondsFormat::Micros, false)),
            ),
            // The closest WTS equivalent: a normal, non-probe direct send.
            ("origin".into(), json!("direct")),
            ("host".into(), json!(host)),
            ("endpoint_class".into(), json!(endpoint_class)),
            ("status_code".into(), json!(status.as_u16())),
            ("result".into(), json!("http_error")),
            ("recovery_probe_required".into(), json!(true)),
            ("active_probe_origin".into(), Value::Null),
        ]);
        storage::publish(
            &self.recovery_path,
            &serde_json::to_vec(&state)?,
            self.gid,
        )
    }

    fn load(&self) -> Result<Map<String, Value>> {
        let bytes = match fs::read(&self.state_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Map::from_iter([
                    ("schema_version".into(), json!(1)),
                    ("failure_streak".into(), json!(0)),
                ]));
            }
            Err(error) => {
                return Err(error)
                    .context("SEC persistent rate state is unreadable; outbound remains closed")
            }
        };
        let state: Map<String, Value> = serde_json::from_slice(&bytes)
            .context("SEC persistent rate state is unreadable; outbound remains closed")?;
        ensure!(
            state.get("schema_version").and_then(Value::as_f64) == Some(1.0),
            "SEC persistent rate state schema is invalid; outbound remains closed"
        );
        for field in [
            "last_reserved_at_utc",
            "next_allowed_at_utc",
            "inflight_until_utc",
            "last_completed_at_utc",
            "backoff_until_utc",
        ] {
            if let Some(value) = state
                .get(field)
                .filter(|v| !v.is_null() && v.as_str() != Some(""))
            {
                ensure!(
                    value.as_str().and_then(parse_timestamp).is_some(),
                    "SEC persistent rate state has an invalid {field}; outbound remains closed"
                );
            }
        }
        Ok(state)
    }

    fn publish(&self, state: &Map<String, Value>) -> Result<()> {
        storage::publish(&self.state_path, &serde_json::to_vec(state)?, self.gid)
    }

    async fn reserve(&self) -> Result<()> {
        self.reserve_with_timeout(REQUEST_TIMEOUT).await
    }

    async fn reserve_with_timeout(&self, timeout_secs: f64) -> Result<()> {
        let mut state = self.load()?;
        let mut now = Utc::now();
        let backoff = ["inflight_until_utc", "backoff_until_utc"]
            .into_iter()
            .filter_map(|field| timestamp(&state, field))
            .max();
        if let Some(deadline) = backoff.filter(|deadline| *deadline > now) {
            return Err(SecRateBackoff {
                retry_after_seconds: (deadline - now).to_std()?.as_secs_f64(),
            }
            .into());
        }
        if let Some(next) = timestamp(&state, "next_allowed_at_utc").filter(|next| *next > now) {
            tokio::time::sleep((next - now).to_std()?).await;
            now = Utc::now().max(next);
        }
        state.insert("schema_version".into(), json!(1));
        state.insert("last_reserved_at_utc".into(), utc_string(now));
        state.insert(
            "next_allowed_at_utc".into(),
            utc_string(after_seconds(now, self.interval)?),
        );
        state.insert(
            "inflight_until_utc".into(),
            utc_string(after_seconds(now, timeout_secs + self.interval)?),
        );
        state.insert(
            "configured_min_interval_seconds".into(),
            json!(self.interval),
        );
        self.publish(&state)
    }

    fn complete(
        &self,
        result: &str,
        status: Option<StatusCode>,
        retry_after: Option<&str>,
    ) -> Result<()> {
        let mut state = self.load()?;
        let now = Utc::now();
        let code = status.map(|status| status.as_u16());
        let class = match code {
            Some(403 | 429) => Some("throttle"),
            Some(500..) => Some("server"),
            None if result.starts_with("transport_error:") => Some("transport"),
            _ => None,
        };
        let streak = match class {
            Some(class)
                if state.get("last_failure_class").and_then(Value::as_str) == Some(class) =>
            {
                state.get("failure_streak").map_or(0, stored_streak) + 1
            }
            Some(_) => 1,
            None => 0,
        };
        let backoff_seconds = match class {
            Some("throttle") => 86_400.0_f64.max(retry_after_seconds(retry_after, now)),
            Some(_) => (5.0 * 2.0_f64.powi(streak - 1)).min(300.0),
            None => 0.0,
        };
        let backoff_until = if backoff_seconds > 0.0 {
            utc_string(after_seconds(now, backoff_seconds)?)
        } else {
            Value::Null
        };
        state.extend([
            ("schema_version".into(), json!(1)),
            ("last_completed_at_utc".into(), utc_string(now)),
            ("last_result".into(), json!(result)),
            ("last_status_code".into(), json!(code)),
            ("failure_streak".into(), json!(streak)),
            ("last_failure_class".into(), json!(class)),
            ("inflight_until_utc".into(), Value::Null),
            ("backoff_until_utc".into(), backoff_until),
        ]);
        self.publish(&state)
    }

    async fn get(&self, client: &Client, url: Url) -> Result<Value> {
        let endpoint_class = if url.path().ends_with(EXCHANGE_NAME) {
            "ticker_map"
        } else {
            "other"
        };
        let bytes = self.get_bytes(client, url, endpoint_class).await?;
        serde_json::from_slice(&bytes).context("invalid SEC listing JSON")
    }

    async fn get_bytes(
        &self,
        client: &Client,
        url: Url,
        endpoint_class: &str,
    ) -> Result<Vec<u8>> {
        // Re-read the WTS recovery gate under the caller-held rate lock before
        // reserving, so a 403/429 seen by either client stops queued senders.
        self.ensure_recovery_clear()?;
        self.reserve().await?;
        let started_at = Utc::now();
        let host = url.host_str().unwrap_or("unknown").to_lowercase();
        let response = async {
            let response = client.get(url).send().await?;
            let status = response.status();
            let retry_after = response.headers().get(header::RETRY_AFTER).cloned();
            Ok::<_, reqwest::Error>((status, retry_after, response.bytes().await?))
        }
        .await;
        match response {
            Ok((status, retry_after, bytes)) => {
                self.complete(
                    if status.is_success() {
                        "http_ok"
                    } else {
                        "http_error"
                    },
                    Some(status),
                    retry_after.as_ref().and_then(|value| value.to_str().ok()),
                )?;
                if matches!(status, StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS) {
                    self.record_recovery_required(status, started_at, &host, endpoint_class)?;
                }
                if !status.is_success() || status == StatusCode::PARTIAL_CONTENT {
                    return Err(SecHttpError(status).into());
                }
                Ok(bytes.to_vec())
            }
            Err(error) => {
                let result = if error.is_timeout() {
                    "transport_error:Timeout"
                } else if error.is_body() || error.is_decode() {
                    "transport_error:ChunkedEncodingError"
                } else {
                    "transport_error:ConnectionError"
                };
                self.complete(result, None, None)?;
                bail!("SEC {result}");
            }
        }
    }

    async fn get_bytes_capped(
        &self,
        client: &Client,
        url: Url,
        endpoint_class: &str,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>> {
        self.ensure_recovery_clear()?;
        self.reserve().await?;
        let started_at = Utc::now();
        let host = url.host_str().unwrap_or("unknown").to_lowercase();
        let response = client.get(url).send().await;
        match response {
            Ok(mut response) => {
                let status = response.status();
                let retry_after = response.headers().get(header::RETRY_AFTER).cloned();
                let retry_after_str =
                    retry_after.as_ref().and_then(|value| value.to_str().ok());
                if !status.is_success() || status == StatusCode::PARTIAL_CONTENT {
                    self.complete("http_error", Some(status), retry_after_str)?;
                    if matches!(status, StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS) {
                        self.record_recovery_required(status, started_at, &host, endpoint_class)?;
                    }
                    return Err(SecHttpError(status).into());
                }
                if response
                    .content_length()
                    .is_some_and(|len| len > max_bytes as u64)
                {
                    self.complete("http_ok", Some(status), retry_after_str)?;
                    return Ok(None);
                }
                let mut buf: Vec<u8> = Vec::new();
                loop {
                    match response.chunk().await {
                        Ok(Some(chunk)) => {
                            if buf.len().saturating_add(chunk.len()) > max_bytes {
                                self.complete("http_ok", Some(status), retry_after_str)?;
                                return Ok(None);
                            }
                            buf.extend_from_slice(&chunk);
                        }
                        Ok(None) => break,
                        Err(error) => {
                            let result = if error.is_timeout() {
                                "transport_error:Timeout"
                            } else if error.is_body() || error.is_decode() {
                                "transport_error:ChunkedEncodingError"
                            } else {
                                "transport_error:ConnectionError"
                            };
                            self.complete(result, None, None)?;
                            bail!("SEC {result}");
                        }
                    }
                }
                self.complete("http_ok", Some(status), retry_after_str)?;
                Ok(Some(buf))
            }
            Err(error) => {
                let result = if error.is_timeout() {
                    "transport_error:Timeout"
                } else if error.is_body() || error.is_decode() {
                    "transport_error:ChunkedEncodingError"
                } else {
                    "transport_error:ConnectionError"
                };
                self.complete(result, None, None)?;
                bail!("SEC {result}");
            }
        }
    }

    async fn download_to_file(
        &self,
        client: &Client,
        url: Url,
        endpoint_class: &str,
        dest: &Path,
    ) -> Result<u64> {
        self.ensure_recovery_clear()?;
        self.reserve_with_timeout(BULK_DOWNLOAD_TIMEOUT).await?;
        let started_at = Utc::now();
        let host = url.host_str().unwrap_or("unknown").to_lowercase();
        let response = client.get(url).send().await;
        match response {
            Ok(mut resp) => {
                let status = resp.status();
                let retry_after = resp.headers().get(header::RETRY_AFTER).cloned();
                if !status.is_success() || status == StatusCode::PARTIAL_CONTENT {
                    self.complete(
                        "http_error",
                        Some(status),
                        retry_after.as_ref().and_then(|v| v.to_str().ok()),
                    )?;
                    if matches!(status, StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS) {
                        self.record_recovery_required(status, started_at, &host, endpoint_class)?;
                    }
                    return Err(SecHttpError(status).into());
                }
                let mut file = match tokio::fs::File::create(dest).await {
                    Ok(file) => file,
                    Err(error) => {
                        let _ = self.complete("local_io_error", None, None);
                        return Err(error).context("create SEC bulk download temp file");
                    }
                };
                let mut written = 0u64;
                loop {
                    match resp.chunk().await {
                        Ok(Some(chunk)) => {
                            if let Err(error) = file.write_all(&chunk).await {
                                let _ = self.complete("local_io_error", None, None);
                                return Err(error).context("write SEC bulk download temp file");
                            }
                            written += chunk.len() as u64;
                        }
                        Ok(None) => break,
                        Err(error) => {
                            let result = if error.is_timeout() {
                                "transport_error:Timeout"
                            } else {
                                "transport_error:ChunkedEncodingError"
                            };
                            // Pass None for status so `complete()` classifies mid-stream
                            // failures under `transport` backoff rather than clearing streak.
                            self.complete(result, None, None)?;
                            bail!("SEC bulk download {result}");
                        }
                    }
                }
                if let Err(error) = file.sync_all().await {
                    let _ = self.complete("local_io_error", None, None);
                    return Err(error).context("sync SEC bulk download temp file");
                }
                self.complete(
                    "http_ok",
                    Some(status),
                    retry_after.as_ref().and_then(|v| v.to_str().ok()),
                )?;
                Ok(written)
            }
            Err(error) => {
                let result = if error.is_timeout() {
                    "transport_error:Timeout"
                } else {
                    "transport_error:ConnectionError"
                };
                self.complete(result, None, None)?;
                bail!("SEC bulk download {result}");
            }
        }
    }
}

/// RAII cleanup guard ensuring temporary bulk archive files are removed on
/// every exit path (normal return or error).
struct TempFileGuard(PathBuf);

impl TempFileGuard {
    /// Release ownership after the temporary file has been atomically renamed.
    fn disarm(&mut self) {
        self.0 = PathBuf::new();
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = fs::remove_file(&self.0);
        }
    }
}

/// A cached bulk archive is reusable only while its own mtime is within the
/// 30-day refresh interval. The returned timestamp is the cache mtime itself,
/// so reusing a 29-day-old cache never resets the 30-day clock to `now`.
fn fresh_bulk_cache_mtime(path: &Path) -> Option<DateTime<Utc>> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    if age >= Duration::from_secs_f64(BULK_REFRESH_INTERVAL_SECS) {
        return None;
    }
    let since_epoch = modified.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    DateTime::<Utc>::from_timestamp(since_epoch.as_secs() as i64, since_epoch.subsec_nanos())
}

/// Apply the shared 0640 mode and optional gid to a verified temporary bulk
/// archive before it is atomically renamed into the cache path.
fn finalize_bulk_cache_file(path: &Path, gid: Option<libc::gid_t>) -> Result<()> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};

    let file = fs::OpenOptions::new().read(true).open(path)?;
    let metadata = file.metadata()?;
    if let Some(gid) = gid.filter(|&gid| gid != metadata.gid()) {
        if unsafe { libc::fchown(file.as_raw_fd(), libc::uid_t::MAX, gid) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
    }
    if metadata.mode() & 0o777 != 0o640 {
        file.set_permissions(fs::Permissions::from_mode(0o640))?;
    }
    file.sync_all()?;
    Ok(())
}

fn accession_key(cik: &str, accession_number: &str) -> String {
    format!("{cik}:{accession_number}")
}

fn is_http_not_found(err: &anyhow::Error) -> bool {
    err.chain()
        .any(|cause| cause.downcast_ref::<SecHttpError>().is_some_and(|e| e.0 == StatusCode::NOT_FOUND))
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HistoricalCikMeta {
    #[serde(default)]
    pub tickers: Vec<String>,
    #[serde(default)]
    pub exchanges: Vec<Option<String>>,
    #[serde(default)]
    pub is_investment_company: bool,
    #[serde(default)]
    pub latest_listing_filing_date: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ixbrl_cover_filings: Vec<sec_filings::IxbrlCoverFiling>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct SecSubmissionsState {
    pub schema_version: u32,
    #[serde(default)]
    pub bulk_imported_at_utc: Option<DateTime<Utc>>,
    #[serde(default)]
    pub historical_bulk_scanned_at_utc: Option<DateTime<Utc>>,
    #[serde(default)]
    pub historical_ixbrl_scanned_at_utc: Option<DateTime<Utc>>,
    #[serde(default)]
    pub inspected_accessions: BTreeSet<String>,
    #[serde(default)]
    pub cik_synced_at: BTreeMap<String, DateTime<Utc>>,
    #[serde(default)]
    pub pending_candidates: Vec<SubmissionFilingCandidate>,
    #[serde(default)]
    pub latest_listing_filing_date: BTreeMap<String, NaiveDate>,
    #[serde(default)]
    pub investment_ciks: BTreeSet<String>,
    #[serde(default)]
    pub historical_cik_meta: BTreeMap<String, HistoricalCikMeta>,
}

impl SecSubmissionsState {
    fn load_or_default(directory: &Path) -> Self {
        let path = directory.join(SUBMISSIONS_STATE_NAME);
        fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_else(|| Self {
                schema_version: 1,
                ..Self::default()
            })
    }

    fn save(&self, directory: &Path, gid: Option<libc::gid_t>) -> Result<()> {
        let path = directory.join(SUBMISSIONS_STATE_NAME);
        crate::backfill_util::create_parent(&path)?;
        storage::publish(&path, &serde_json::to_vec(self)?, gid)
    }

    fn is_inspected(&self, cik: &str, accession_number: &str) -> bool {
        let key = accession_key(cik, accession_number);
        self.inspected_accessions.contains(&key)
            || self.inspected_accessions.contains(accession_number)
    }

    fn mark_inspected(&mut self, cik: &str, accession_number: &str) {
        self.inspected_accessions
            .insert(accession_key(cik, accession_number));
    }

    fn merge_historical_meta(&mut self, summary: &sec_filings::CikSubmissionsSummary) {
        let meta = self
            .historical_cik_meta
            .entry(summary.cik.clone())
            .or_default();
        let mut pairs: BTreeSet<(String, Option<String>)> = meta
            .tickers
            .iter()
            .enumerate()
            .map(|(index, ticker)| {
                (
                    ticker.clone(),
                    meta.exchanges.get(index).cloned().unwrap_or(None),
                )
            })
            .collect();
        for (index, ticker) in summary.tickers.iter().enumerate() {
            pairs.insert((
                ticker.clone(),
                summary.exchanges.get(index).cloned().unwrap_or(None),
            ));
        }
        meta.tickers = pairs.iter().map(|(ticker, _)| ticker.clone()).collect();
        meta.exchanges = pairs.iter().map(|(_, exchange)| exchange.clone()).collect();
        meta.is_investment_company |= summary.is_investment_company;
        if let Some(latest) = summary.latest_listing_filing_date {
            meta.latest_listing_filing_date = Some(
                meta.latest_listing_filing_date
                    .map_or(latest, |prev| prev.max(latest)),
            );
        }
        let mut ixbrl_by_accession: BTreeMap<String, sec_filings::IxbrlCoverFiling> = meta
            .ixbrl_cover_filings
            .iter()
            .map(|filing| (filing.accession_number.clone(), filing.clone()))
            .collect();
        for filing in &summary.ixbrl_cover_filings {
            ixbrl_by_accession.insert(filing.accession_number.clone(), filing.clone());
        }
        meta.ixbrl_cover_filings = ixbrl_by_accession.into_values().collect();
        meta.ixbrl_cover_filings.sort_by(|a, b| {
            b.filing_date
                .cmp(&a.filing_date)
                .then_with(|| b.accession_number.cmp(&a.accession_number))
        });
    }

    fn pending_accession_keys(&self) -> HashSet<String> {
        self.pending_candidates
            .iter()
            .map(|candidate| accession_key(&candidate.cik, &candidate.accession_number))
            .collect()
    }

    /// Batch merge with a single `known` set build so N summaries merge in
    /// O(N) instead of rebuilding the pending-candidate key set per CIK.
    fn merge_summaries(
        &mut self,
        summaries: impl IntoIterator<Item = sec_filings::CikSubmissionsSummary>,
    ) {
        let mut known = self.pending_accession_keys();
        self.merge_summaries_into(summaries, &mut known);
    }

    fn merge_summaries_into(
        &mut self,
        summaries: impl IntoIterator<Item = sec_filings::CikSubmissionsSummary>,
        known: &mut HashSet<String>,
    ) {
        for summary in summaries {
            if summary.is_investment_company {
                self.investment_ciks.insert(summary.cik.clone());
            }
            if let Some(latest) = summary.latest_listing_filing_date {
                self.latest_listing_filing_date
                    .entry(summary.cik.clone())
                    .and_modify(|prev| {
                        if latest > *prev {
                            *prev = latest;
                        }
                    })
                    .or_insert(latest);
            }
            for cand in summary.candidates {
                if self.is_inspected(&cand.cik, &cand.accession_number) {
                    continue;
                }
                let key = accession_key(&cand.cik, &cand.accession_number);
                if known.insert(key) {
                    self.pending_candidates.push(cand);
                }
            }
        }
    }

    fn merge_summary(&mut self, summary: sec_filings::CikSubmissionsSummary) {
        self.merge_summaries(std::iter::once(summary));
    }

    /// Drop historical metadata for CIKs that no longer have any pending
    /// candidates after Phase C so the state file cannot grow without bound.
    fn prune_historical_cik_meta(&mut self, current_target_ciks: &HashSet<String>) {
        let pending_ciks: HashSet<String> = self
            .pending_candidates
            .iter()
            .map(|candidate| candidate.cik.clone())
            .collect();
        let keep = |cik: &str| current_target_ciks.contains(cik) || pending_ciks.contains(cik);
        self.historical_cik_meta.retain(|cik, _| keep(cik));
        self.latest_listing_filing_date.retain(|cik, _| keep(cik));
        self.investment_ciks.retain(|cik| keep(cik));
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SecSubmissionsSyncOptions {
    pub enable_bulk: bool,
    pub incremental_cik_budget: usize,
    pub doc_budget: usize,
    pub historical_doc_budget: usize,
}

impl Default for SecSubmissionsSyncOptions {
    fn default() -> Self {
        Self {
            enable_bulk: true,
            incremental_cik_budget: DEFAULT_SUBMISSIONS_INCREMENTAL_CIK_BUDGET,
            doc_budget: DEFAULT_SUBMISSIONS_DOC_BUDGET,
            historical_doc_budget: DEFAULT_HISTORICAL_SUBMISSIONS_DOC_BUDGET,
        }
    }
}

/// Counter semantics and arithmetic invariants:
/// - Local pre-rejection (zero HTTP) is **document-level**:
///   `form25_pre_rejected_local` counts every pre-rejected Form 25 document.
///   Its reason sub-counters `form25_pre_rejected_active_listing`,
///   `form25_pre_rejected_exchange_transfer`, `form25_pre_rejected_unknown_cik`,
///   `form25_pre_rejected_exchange_self_filing`, and
///   `form25_pre_rejected_non_xml` are mutually exclusive but may not cover
///   every pre-rejection: when all target records already have `valid_to`,
///   `PreRejected(None)` increments only `form25_pre_rejected_local`. Thus
///   `form25_pre_rejected_local >=` the sum of those five sub-counters.
///   `form25_deferred_recent_active` counts recent active Form 25 documents
///   deferred without marking inspected.
/// - HTTP XML evaluation rejection is **record-evaluation-level** (one per
///   target identity record evaluated against a fetched Form 25 document, so a
///   SPAX-like multi-series document can yield 48 active-listing rejections).
///   `form25_rejected_non_equity` is counted separately; every other
///   `Form25EvaluationReject` variant increments both its own counter and
///   `form25_rejected_other`, so the exact invariant
///   `form25_rejected_other == form25_rejected_active_listing
///     + form25_rejected_exchange_transfer
///     + form25_rejected_multi_series_unmatched
///     + form25_rejected_multi_class_unmatched
///     + form25_rejected_unmapped_exchange
///     + form25_rejected_invalid_xml
///     + form25_rejected_cik_mismatch
///     + form25_rejected_historical_ticker_unavailable`
///   holds structurally via the exhaustive match in `record_form25_rejection`.
///   Non-target historical bulk ZIP entries whose inflate/parse fails are
///   counted in `bulk_historical_entries_skipped_error` without aborting the
///   archive scan.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SecSubmissionsSyncReport {
    pub disabled_no_user_agent: bool,
    pub bulk_imported: bool,
    pub bulk_ciks_indexed: usize,
    #[serde(default)]
    pub bulk_historical_ciks_indexed: usize,
    #[serde(default)]
    pub bulk_historical_entries_skipped_error: usize,
    #[serde(default)]
    pub historical_form25_verified: usize,
    #[serde(default)]
    pub historical_ixbrl_cover_inspected: usize,
    #[serde(default)]
    pub historical_ixbrl_verified: usize,
    #[serde(default)]
    pub historical_ixbrl_rejected_no_candidate: usize,
    #[serde(default)]
    pub historical_ixbrl_rejected_ambiguous: usize,
    #[serde(default)]
    pub historical_ixbrl_rejected_exchange_mismatch: usize,
    #[serde(default)]
    pub historical_ixbrl_rejected_non_equity: usize,
    #[serde(default)]
    pub historical_ixbrl_rejected_parse_or_cik: usize,
    #[serde(default)]
    pub historical_ixbrl_deferred_budget: usize,
    pub incremental_ciks_fetched: usize,
    pub incremental_ciks_not_found: usize,
    pub documents_inspected: usize,
    pub documents_not_found: usize,
    pub form25_verified: usize,
    pub form25_rejected_non_equity: usize,
    pub form25_rejected_other: usize,
    pub cert_pdf_skipped: usize,
    pub valid_from_explicit_verified: usize,
    pub valid_from_kept_provisional: usize,
    pub apply: SecFilingApplySummary,
    #[serde(default)]
    pub form25_pre_rejected_local: usize,
    #[serde(default)]
    pub form25_pre_rejected_active_listing: usize,
    #[serde(default)]
    pub form25_pre_rejected_exchange_transfer: usize,
    #[serde(default)]
    pub form25_pre_rejected_unknown_cik: usize,
    #[serde(default)]
    pub form25_pre_rejected_exchange_self_filing: usize,
    #[serde(default)]
    pub form25_pre_rejected_non_xml: usize,
    #[serde(default)]
    pub form25_deferred_recent_active: usize,
    #[serde(default)]
    pub form25_rejected_active_listing: usize,
    #[serde(default)]
    pub form25_rejected_exchange_transfer: usize,
    #[serde(default)]
    pub form25_rejected_multi_series_unmatched: usize,
    #[serde(default)]
    pub form25_rejected_multi_class_unmatched: usize,
    #[serde(default)]
    pub form25_rejected_unmapped_exchange: usize,
    #[serde(default)]
    pub form25_rejected_invalid_xml: usize,
    #[serde(default)]
    pub form25_rejected_cik_mismatch: usize,
    #[serde(default)]
    pub form25_rejected_historical_ticker_unavailable: usize,
    #[serde(default)]
    pub bulk_reused_local_cache: bool,
}

type CikRecordSummary = (
    String,
    String,
    Option<String>,
    ConflictState,
    super::identity_map::AttributionGrade,
    Option<NaiveDate>,
);

/// A CIK whose every record is a finalized, closed Form 25 delisting needs no
/// daily incremental submissions refresh (it is no longer a going-concern
/// issuer candidate and must not consume the 15-CIK incremental budget).
fn cik_is_final_delisted(rows: &[CikRecordSummary]) -> bool {
    !rows.is_empty()
        && rows.iter().all(|row| {
            row.3 == ConflictState::None
                && row.4 == super::identity_map::AttributionGrade::FinalProven
                && row.5.is_some()
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum PhaseCTier {
    /// Tier 2a: historical non-current CIK Form 25 with tickers present.
    EligibleHistoricalWithTicker,
    /// Tier 2b: historical non-current CIK Form 25 with an iXBRL cover
    /// candidate but no submissions tickers.
    EligibleHistoricalWithIxbrl,
    /// Tier 2c: historical non-current CIK Form 25 without tickers (explicit
    /// Form 25 XML label may still verify).
    EligibleHistoricalNoTicker,
}

enum Form25LocalDecision {
    Eligible,
    DeferredRecentActive,
    PreRejected(Option<Form25EvaluationReject>),
}

/// 10-day statutory effectiveness plus snapshot propagation lag: a recent
/// Form 25 against a currently-listed issuer is deferred (not inspected, no
/// HTTP) instead of immediately pre-rejected.
const FORM25_RECENT_ACTIVE_DEFERRAL_DAYS: u64 = 21;

fn form25_within_recent_active_window(
    cand: &SubmissionFilingCandidate,
    today_utc: NaiveDate,
) -> bool {
    cand.filing_date
        .checked_add_days(chrono::Days::new(FORM25_RECENT_ACTIVE_DEFERRAL_DAYS))
        .is_some_and(|deadline| deadline >= today_utc)
}

fn local_existing_form25_decision(
    cand: &SubmissionFilingCandidate,
    recs: &[CikRecordSummary],
    active_exchanges: &BTreeSet<String>,
    active_mf_series: &HashSet<(String, String)>,
    latest_listing: Option<NaiveDate>,
    today_utc: NaiveDate,
) -> Form25LocalDecision {
    let mut passable = false;
    let mut any_active_blocked = false;
    let mut blocked_exchange_transfer = false;
    for (_symbol, _exch, series_id, _conflict, _grade, valid_to) in recs {
        if valid_to.is_some() {
            continue;
        }
        if let Some(sid) = series_id {
            let fund_active =
                active_mf_series.contains(&(cand.cik.clone(), sid.clone()));
            if fund_active {
                any_active_blocked = true;
            } else {
                passable = true;
            }
        } else {
            let active = !active_exchanges.is_empty();
            let transfer =
                sec_filings::within_exchange_transfer_guard(cand.filing_date, latest_listing);
            if transfer {
                blocked_exchange_transfer = true;
            } else if active {
                any_active_blocked = true;
            } else {
                passable = true;
            }
        }
    }
    if passable {
        return Form25LocalDecision::Eligible;
    }
    // Mixed records under one CIK (e.g. an active series sibling plus a
    // non-series record blocked by the 30-day transfer guard): any recent
    // active block must defer so the active sibling's Form 25 is never
    // permanently marked inspected as a pre-rejection.
    if any_active_blocked && form25_within_recent_active_window(cand, today_utc) {
        return Form25LocalDecision::DeferredRecentActive;
    }
    let reason = if blocked_exchange_transfer {
        Some(Form25EvaluationReject::SupersededByExchangeTransfer)
    } else if any_active_blocked {
        Some(Form25EvaluationReject::CurrentlyListedOnExchange)
    } else {
        None
    };
    Form25LocalDecision::PreRejected(reason)
}

fn record_form25_rejection(report: &mut SecSubmissionsSyncReport, reject: Form25EvaluationReject) {
    match reject {
        Form25EvaluationReject::NonEquityClass => {
            report.form25_rejected_non_equity += 1;
            return;
        }
        Form25EvaluationReject::CurrentlyListedOnExchange => {
            report.form25_rejected_active_listing += 1;
        }
        Form25EvaluationReject::SupersededByExchangeTransfer => {
            report.form25_rejected_exchange_transfer += 1;
        }
        Form25EvaluationReject::MultiSeriesFundUnmatched => {
            report.form25_rejected_multi_series_unmatched += 1;
        }
        Form25EvaluationReject::MultiClassEquityUnmatched => {
            report.form25_rejected_multi_class_unmatched += 1;
        }
        Form25EvaluationReject::UnmappedExchange => {
            report.form25_rejected_unmapped_exchange += 1;
        }
        Form25EvaluationReject::InvalidXml => {
            report.form25_rejected_invalid_xml += 1;
        }
        Form25EvaluationReject::CikMismatch => {
            report.form25_rejected_cik_mismatch += 1;
        }
        Form25EvaluationReject::HistoricalTickerUnavailable => {
            report.form25_rejected_historical_ticker_unavailable += 1;
        }
    }
    report.form25_rejected_other += 1;
}

fn record_ixbrl_cover_rejection(
    report: &mut SecSubmissionsSyncReport,
    reject: sec_filings::IxbrlCoverReject,
) {
    match reject {
        sec_filings::IxbrlCoverReject::NoCandidate => {
            report.historical_ixbrl_rejected_no_candidate += 1;
        }
        sec_filings::IxbrlCoverReject::Ambiguous => {
            report.historical_ixbrl_rejected_ambiguous += 1;
        }
        sec_filings::IxbrlCoverReject::ExchangeMismatch => {
            report.historical_ixbrl_rejected_exchange_mismatch += 1;
        }
        sec_filings::IxbrlCoverReject::NonEquity => {
            report.historical_ixbrl_rejected_non_equity += 1;
        }
        sec_filings::IxbrlCoverReject::ParseOrCik => {
            report.historical_ixbrl_rejected_parse_or_cik += 1;
        }
    }
}

fn record_form25_pre_rejection(
    report: &mut SecSubmissionsSyncReport,
    reason: Option<Form25EvaluationReject>,
) {
    report.form25_pre_rejected_local += 1;
    match reason {
        Some(Form25EvaluationReject::CurrentlyListedOnExchange) => {
            report.form25_pre_rejected_active_listing += 1;
        }
        Some(Form25EvaluationReject::SupersededByExchangeTransfer) => {
            report.form25_pre_rejected_exchange_transfer += 1;
        }
        _ => {}
    }
}

fn record_form25_pre_rejection_unknown_cik(report: &mut SecSubmissionsSyncReport) {
    report.form25_pre_rejected_local += 1;
    report.form25_pre_rejected_unknown_cik += 1;
}

fn record_form25_pre_rejection_exchange_self_filing(report: &mut SecSubmissionsSyncReport) {
    report.form25_pre_rejected_local += 1;
    report.form25_pre_rejected_exchange_self_filing += 1;
}

fn record_form25_pre_rejection_non_xml(report: &mut SecSubmissionsSyncReport) {
    report.form25_pre_rejected_local += 1;
    report.form25_pre_rejected_non_xml += 1;
}

/// Production SEC EDGAR submissions sync (bulk `submissions.zip` bootstrap +
/// bounded daily incremental `CIK{010}.json` + Form `25`/`25-NSE` & explicit
/// `CERT`/`8-A12B` inspection → `IdentityMapStore::apply_sec_filings`).
pub(crate) async fn sync_submissions_and_apply(
    data_root: &Path,
) -> Result<SecSubmissionsSyncReport> {
    sync_submissions_and_apply_from(
        data_root,
        &Url::parse(SEC_BULK_SUBMISSIONS)?,
        &Url::parse(SEC_SUBMISSIONS_BASE)?,
        &Url::parse(SEC_ARCHIVES_DATA_BASE)?,
        SecSubmissionsSyncOptions::default(),
    )
    .await
}

/// Loopback-injectable variant of [`sync_submissions_and_apply`].
pub(crate) async fn sync_submissions_and_apply_from(
    data_root: &Path,
    bulk_url: &Url,
    submissions_base: &Url,
    archives_base: &Url,
    options: SecSubmissionsSyncOptions,
) -> Result<SecSubmissionsSyncReport> {
    let Some(user_agent) = configured_user_agent()? else {
        return Ok(SecSubmissionsSyncReport {
            disabled_no_user_agent: true,
            ..SecSubmissionsSyncReport::default()
        });
    };
    let root = data_root
        .to_str()
        .context("SEC submissions sync data root must be UTF-8")?;
    if !matches!(coords::detect_layout(root)?, UsStoreLayout::ByIdV1 { .. }) {
        return Ok(SecSubmissionsSyncReport::default());
    }

    let directory = coords::identity_dir(root);
    let store = IdentityMapStore::new(&directory);
    let map = store.load()?;
    let (active_exchanges_by_cik, active_mf_series) = active_snapshot_membership(&directory)?;
    let mut active_ciks: HashSet<String> =
        active_exchanges_by_cik.keys().cloned().collect();
    let active_mf_ciks: HashSet<String> = active_mf_series
        .iter()
        .map(|(cik, _series)| cik.clone())
        .collect();
    active_ciks.extend(active_mf_ciks.iter().cloned());

    let mut target_ciks: HashSet<String> = HashSet::new();
    let mut equity_records_count_by_cik: HashMap<String, usize> = HashMap::new();
    let mut records_by_cik: HashMap<String, Vec<CikRecordSummary>> = HashMap::new();
    for rec in map.records() {
        if let Some(cik) = rec.cik.as_ref() {
            target_ciks.insert(cik.clone());
            if rec.series_id.is_none() {
                *equity_records_count_by_cik.entry(cik.clone()).or_insert(0) += 1;
            }
            records_by_cik.entry(cik.clone()).or_default().push((
                rec.symbol.clone(),
                rec.exchange.clone(),
                rec.series_id.clone(),
                rec.conflict_state,
                rec.grade,
                rec.valid_to,
            ));
        }
    }
    if target_ciks.is_empty() {
        return Ok(SecSubmissionsSyncReport::default());
    }

    let client = crate::net_egress::ipv4_client_builder()
        .user_agent(user_agent.clone())
        .timeout(Duration::from_secs_f64(REQUEST_TIMEOUT))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()?;
    let bulk_client = crate::net_egress::ipv4_client_builder()
        .user_agent(user_agent)
        .timeout(Duration::from_secs_f64(BULK_DOWNLOAD_TIMEOUT))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()?;

    let gate = RateGate::configured(data_root)?;
    let lock_path = gate.state_path.with_file_name(LOCK_NAME);
    let mut state = SecSubmissionsState::load_or_default(&directory);
    state.schema_version = 2;
    let mut report = SecSubmissionsSyncReport::default();
    let now = Utc::now();

    // Phase A: one-time (or 30d refresh) bulk submissions.zip bootstrap.
    // Persist state immediately after bulk ingestion so any downstream Phase B/C
    // HTTP error or rate-limit never loses the 300s bulk download. A v1->v2
    // historical scan backfill reuses a fresh local cache without HTTP.
    let bulk_stale = state.bulk_imported_at_utc.is_none_or(|ts| {
        (now - ts).num_seconds() as f64 >= BULK_REFRESH_INTERVAL_SECS
    });
    let bulk_needed = options.enable_bulk
        && (bulk_stale
            || state.historical_bulk_scanned_at_utc.is_none()
            || state.historical_ixbrl_scanned_at_utc.is_none());
    if bulk_needed {
        let cache_path = directory.join(SUBMISSIONS_BULK_CACHE_NAME);
        let mut bulk_applied = false;

        // Reuse a fresh local cache without any HTTP request. The cache mtime
        // (not `now`) is recorded so a 29-day-old cache does not silently reset
        // the 30-day refresh clock to a 59-day effective staleness window.
        if let Some(cache_mtime) = fresh_bulk_cache_mtime(&cache_path) {
            let scan_path = cache_path.clone();
            let scan_ciks = target_ciks.clone();
            let scan_active = active_ciks.clone();
            let scan = tokio::task::spawn_blocking(move || {
                sec_filings::scan_submissions_zip_with_historical(
                    &scan_path,
                    &scan_ciks,
                    &scan_active,
                    None,
                )
            })
            .await
            .context("SEC bulk ZIP scanner panicked")?;
            match scan {
                Ok(scan) => {
                    report.bulk_reused_local_cache = true;
                    report.bulk_ciks_indexed = scan.targets.len();
                    report.bulk_historical_ciks_indexed = scan.historical.len();
                    report.bulk_historical_entries_skipped_error =
                        scan.historical_entries_skipped_error;
                    for cik in scan.targets.keys() {
                        state.cik_synced_at.insert(cik.clone(), cache_mtime);
                    }
                    for summary in scan.historical.values() {
                        state.merge_historical_meta(summary);
                    }
                    state.merge_summaries(
                        scan.targets
                            .into_values()
                            .chain(scan.historical.into_values()),
                    );
                    state.bulk_imported_at_utc = Some(cache_mtime);
                    state.historical_bulk_scanned_at_utc = Some(now);
                    state.historical_ixbrl_scanned_at_utc = Some(now);
                    bulk_applied = true;
                }
                Err(error) => {
                    // A corrupt cache must never stick for 30 days: remove it
                    // and fall back to a fresh download in this same run.
                    tracing::warn!("SEC bulk submissions cache unreadable; redownloading: {error:#}");
                    let _ = fs::remove_file(&cache_path);
                }
            }
        }

        if !bulk_applied {
            let tmp_zip = directory.join(format!(
                ".sec-submissions-bulk-{}.zip.tmp",
                std::process::id()
            ));
            crate::backfill_util::create_parent(&tmp_zip)?;
            let mut guard = TempFileGuard(tmp_zip.clone());
            let lock_for_bulk = lock_path.clone();
            let gid = gate.gid;
            let _flock =
                tokio::task::spawn_blocking(move || storage::lock_exclusive(&lock_for_bulk, gid))
                    .await??;
            gate.download_to_file(&bulk_client, bulk_url.clone(), "submissions_bulk", &tmp_zip)
                .await?;
            drop(_flock);

            let scan_path = tmp_zip.clone();
            let scan_ciks = target_ciks.clone();
            let scan_active = active_ciks.clone();
            let scan = tokio::task::spawn_blocking(move || {
                sec_filings::scan_submissions_zip_with_historical(
                    &scan_path,
                    &scan_ciks,
                    &scan_active,
                    None,
                )
            })
            .await
            .context("SEC bulk ZIP scanner panicked")??;
            // Only a verified archive may replace the cache (M1).
            finalize_bulk_cache_file(&tmp_zip, gate.gid)?;
            fs::rename(&tmp_zip, &cache_path)
                .context("replace SEC bulk submissions cache")?;
            crate::backfill_util::sync_parent(&cache_path)?;
            guard.disarm();
            report.bulk_imported = true;
            report.bulk_ciks_indexed = scan.targets.len();
            report.bulk_historical_ciks_indexed = scan.historical.len();
            report.bulk_historical_entries_skipped_error =
                scan.historical_entries_skipped_error;
            for cik in scan.targets.keys() {
                state.cik_synced_at.insert(cik.clone(), now);
            }
            for summary in scan.historical.values() {
                state.merge_historical_meta(summary);
            }
            state.merge_summaries(
                scan.targets
                    .into_values()
                    .chain(scan.historical.into_values()),
            );
            state.bulk_imported_at_utc = Some(now);
            state.historical_bulk_scanned_at_utc = Some(now);
            state.historical_ixbrl_scanned_at_utc = Some(now);
        }
        state.save(&directory, gate.gid)?;
    }

    // Phase B: bounded daily incremental CIK{010}.json refresh
    // (priority: conflicted first, then provisional_unverified, then stalest).
    // Filter out freshly synced and finalized historical delisted CIKs BEFORE
    // taking the incremental budget.
    let mut ciks_to_refresh: Vec<(bool, bool, Option<DateTime<Utc>>, String)> = target_ciks
        .iter()
        .filter(|cik| {
            if records_by_cik
                .get(*cik)
                .is_some_and(|rows| cik_is_final_delisted(rows))
            {
                return false;
            }
            state
                .cik_synced_at
                .get(*cik)
                .is_none_or(|ts| (now - *ts).num_seconds() as f64 > SEC_SYNC_INTERVAL_SECS)
        })
        .map(|cik| {
            let conflicted = records_by_cik
                .get(cik)
                .is_some_and(|rows| rows.iter().any(|r| r.3 != ConflictState::None));
            let provisional = records_by_cik.get(cik).is_some_and(|rows| {
                rows.iter()
                    .any(|r| r.4 != super::identity_map::AttributionGrade::FinalProven)
            });
            (
                conflicted,
                provisional,
                state.cik_synced_at.get(cik).copied(),
                cik.clone(),
            )
        })
        .collect();
    ciks_to_refresh.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
    });

    let mut deferred_error: Option<anyhow::Error> = None;
    for (_, _, _, cik) in ciks_to_refresh.into_iter().take(options.incremental_cik_budget) {
        let url = submissions_base.join(&format!("CIK{cik}.json"))?;
        let lp = lock_path.clone();
        let gid = gate.gid;
        let _flock =
            tokio::task::spawn_blocking(move || storage::lock_exclusive(&lp, gid)).await??;
        let bytes = match gate.get_bytes(&client, url, "submissions").await {
            Ok(bytes) => bytes,
            Err(err) => {
                drop(_flock);
                if is_http_not_found(&err) {
                    // Isolate 404 CIKs so one delisted/missing CIK never poisons the batch.
                    state.cik_synced_at.insert(cik, now);
                    report.incremental_ciks_not_found += 1;
                    continue;
                }
                deferred_error = Some(err);
                break;
            }
        };
        drop(_flock);
        let payload: Value =
            serde_json::from_slice(&bytes).context("invalid SEC CIK submissions JSON")?;
        let summary = sec_filings::extract_submission_candidates(&cik, &payload)?;
        state.merge_summary(summary);
        state.cik_synced_at.insert(cik, now);
        report.incremental_ciks_fetched += 1;
    }

    // Phase C: local pre-filter, priority ordering, then inspect pending
    // Form 25/25-NSE & non-PDF CERT/8-A12B documents.
    // Priority & reserved-budget contract (BT #155 Option B):
    // Phase C drains four queues in one `doc_budget` pass:
    // 1. `existing_form25`: Tier 0 existing identity-map Form 25/25-NSE
    //    (newest-first, accession asc). Always highest priority and uncapped
    //    within `doc_budget`.
    // 2. `conflicted_cert_or_8a`: Tier 0b conflicted-CIK CERT/8-A12B
    //    (oldest-first, accession asc). Runs ahead of Tier 2 only while
    //    remaining slots exceed the still-needed Tier 2 reservation.
    // 3. `historical`: Tier 2 historical non-current CIK Form 25 (WithTicker
    //    then NoTicker, newest-first, accession asc). Up to
    //    `historical_doc_budget` (default 10) slots of `doc_budget` are
    //    reserved so large conflicted or non-conflicted CERT/8-A12B backlogs
    //    never starve Tier 2.
    // 4. `provisional_cert_or_8a`: Tier 1 non-conflicted CERT/8-A12B and other
    //    provisional forms (oldest-first, accession asc). Takes leftover slots
    //    only after the other queues (including their rollover) are exhausted.
    // Bidirectional rollover: unused Tier 2 reservation rolls over to
    // `conflicted_cert_or_8a` first, then `provisional_cert_or_8a`; unused
    // Tier 0/0b/1 budget rolls over to `historical` when
    // `historical_doc_budget > 0`. When `historical_doc_budget == 0`, Tier 2
    // is disabled and `conflicted_cert_or_8a` is uncapped.
    // Archive HTTP attempts (both 200 and 404) consume `doc_budget` (and
    // `historical_doc_budget` for Tier 2) so consecutive missing archives
    // cannot cause unbounded HTTP traffic in a single cycle.
    // Pre-rejected (active, transfer, unknown CIK, exchange self-indexed
    // 25-NSE, non-XML Form 25) and deferred Form 25 documents never consume
    // `doc_budget`.
    let mut evidences: Vec<SecFilingLifecycleEvidence> = Vec::new();
    let mut historical_evidences: Vec<HistoricalDelistingEvidence> = Vec::new();
    let mut remaining_candidates: Vec<SubmissionFilingCandidate> = Vec::new();

    let pending = std::mem::take(&mut state.pending_candidates);
    if deferred_error.is_some() {
        remaining_candidates = pending;
    } else {
        let today_utc = Utc::now().date_naive();
        let is_conflicted_cik = |cik: &str| {
            records_by_cik
                .get(cik)
                .is_some_and(|rows| rows.iter().any(|row| row.3 != ConflictState::None))
        };
        let mut existing_form25_eligible: Vec<SubmissionFilingCandidate> = Vec::new();
        let mut conflicted_cert_eligible: Vec<SubmissionFilingCandidate> = Vec::new();
        let mut historical_eligible: Vec<(PhaseCTier, SubmissionFilingCandidate)> = Vec::new();
        let mut provisional_cert_eligible: Vec<SubmissionFilingCandidate> = Vec::new();
        for cand in pending {
            if state.is_inspected(&cand.cik, &cand.accession_number) {
                continue;
            }
            if matches!(cand.form.as_str(), "CERT" | "8-A12B") {
                if sec_filings::is_pdf_document(&cand.primary_document, &[]) {
                    state.mark_inspected(&cand.cik, &cand.accession_number);
                    report.cert_pdf_skipped += 1;
                    report.valid_from_kept_provisional += 1;
                    continue;
                }
                if is_conflicted_cik(&cand.cik) {
                    conflicted_cert_eligible.push(cand);
                } else {
                    provisional_cert_eligible.push(cand);
                }
                continue;
            }
            if !matches!(cand.form.as_str(), "25-NSE" | "25") {
                provisional_cert_eligible.push(cand);
                continue;
            }
            if sec_filings::is_exchange_self_indexed_25_nse(&cand) {
                state.mark_inspected(&cand.cik, &cand.accession_number);
                record_form25_pre_rejection_exchange_self_filing(&mut report);
                continue;
            }
            if !sec_filings::is_form25_xml_document(&cand.primary_document) {
                state.mark_inspected(&cand.cik, &cand.accession_number);
                record_form25_pre_rejection_non_xml(&mut report);
                continue;
            }
            if !records_by_cik.contains_key(&cand.cik) {
                if let Some(meta) = state.historical_cik_meta.get(&cand.cik).cloned() {
                    let active_listing = active_exchanges_by_cik.contains_key(&cand.cik)
                        || active_mf_ciks.contains(&cand.cik);
                    if active_listing {
                        if form25_within_recent_active_window(&cand, today_utc) {
                            report.form25_deferred_recent_active += 1;
                            remaining_candidates.push(cand);
                        } else {
                            state.mark_inspected(&cand.cik, &cand.accession_number);
                            record_form25_pre_rejection(
                                &mut report,
                                Some(Form25EvaluationReject::CurrentlyListedOnExchange),
                            );
                        }
                        continue;
                    }
                    let latest_listing =
                        state.latest_listing_filing_date.get(&cand.cik).copied();
                    if sec_filings::within_exchange_transfer_guard(cand.filing_date, latest_listing)
                    {
                        state.mark_inspected(&cand.cik, &cand.accession_number);
                        record_form25_pre_rejection(
                            &mut report,
                            Some(Form25EvaluationReject::SupersededByExchangeTransfer),
                        );
                        continue;
                    }
                    let tier = if !meta.tickers.is_empty() {
                        PhaseCTier::EligibleHistoricalWithTicker
                    } else if sec_filings::select_ixbrl_cover_for_form25(
                        &meta.ixbrl_cover_filings,
                        cand.filing_date,
                    )
                    .is_some()
                    {
                        PhaseCTier::EligibleHistoricalWithIxbrl
                    } else {
                        PhaseCTier::EligibleHistoricalNoTicker
                    };
                    historical_eligible.push((tier, cand));
                    continue;
                }
            }
            let Some(recs) = records_by_cik.get(&cand.cik) else {
                // Form 25 for a CIK absent from the identity map has no target
                // record to delist; reject locally instead of spending Tier 0
                // HTTP document budget on it.
                state.mark_inspected(&cand.cik, &cand.accession_number);
                record_form25_pre_rejection_unknown_cik(&mut report);
                continue;
            };
            let latest_listing = state.latest_listing_filing_date.get(&cand.cik).copied();
            let active_exchanges = active_exchanges_by_cik
                .get(&cand.cik)
                .cloned()
                .unwrap_or_default();
            match local_existing_form25_decision(
                &cand,
                recs,
                &active_exchanges,
                &active_mf_series,
                latest_listing,
                today_utc,
            ) {
                Form25LocalDecision::Eligible => {
                    existing_form25_eligible.push(cand);
                }
                Form25LocalDecision::DeferredRecentActive => {
                    report.form25_deferred_recent_active += 1;
                    remaining_candidates.push(cand);
                }
                Form25LocalDecision::PreRejected(reason) => {
                    state.mark_inspected(&cand.cik, &cand.accession_number);
                    record_form25_pre_rejection(&mut report, reason);
                }
            }
        }
        existing_form25_eligible.sort_by(|a, b| {
            b.filing_date
                .cmp(&a.filing_date)
                .then_with(|| a.accession_number.cmp(&b.accession_number))
        });
        conflicted_cert_eligible.sort_by(|a, b| {
            a.filing_date
                .cmp(&b.filing_date)
                .then_with(|| a.accession_number.cmp(&b.accession_number))
        });
        historical_eligible.sort_by(|(tier_a, a), (tier_b, b)| {
            tier_a
                .cmp(tier_b)
                .then_with(|| b.filing_date.cmp(&a.filing_date))
                .then_with(|| a.accession_number.cmp(&b.accession_number))
        });
        provisional_cert_eligible.sort_by(|a, b| {
            a.filing_date
                .cmp(&b.filing_date)
                .then_with(|| a.accession_number.cmp(&b.accession_number))
        });

        let mut existing_form25: VecDeque<SubmissionFilingCandidate> =
            existing_form25_eligible.into();
        let mut conflicted_cert_or_8a: VecDeque<SubmissionFilingCandidate> =
            conflicted_cert_eligible.into();
        let mut historical: VecDeque<SubmissionFilingCandidate> = historical_eligible
            .into_iter()
            .map(|(_, cand)| cand)
            .collect();
        let mut provisional_cert_or_8a: VecDeque<SubmissionFilingCandidate> =
            provisional_cert_eligible.into();

        let historical_reserved = options.historical_doc_budget.min(options.doc_budget);
        let mut docs_attempted = 0usize;
        let mut historical_docs_attempted = 0usize;
        while docs_attempted < options.doc_budget {
            let remaining_slots = options.doc_budget - docs_attempted;
            let historical_reserved_needed = if historical_reserved > 0 {
                historical_reserved
                    .saturating_sub(historical_docs_attempted)
                    .min(historical.len())
            } else {
                0
            };
            let next = if let Some(cand) = existing_form25.pop_front() {
                Some((false, cand))
            } else if remaining_slots > historical_reserved_needed
                && !conflicted_cert_or_8a.is_empty()
            {
                conflicted_cert_or_8a.pop_front().map(|cand| (false, cand))
            } else if historical_reserved > 0
                && historical_docs_attempted < historical_reserved
                && !historical.is_empty()
            {
                historical.pop_front().map(|cand| (true, cand))
            } else if let Some(cand) = conflicted_cert_or_8a.pop_front() {
                Some((false, cand))
            } else if let Some(cand) = provisional_cert_or_8a.pop_front() {
                Some((false, cand))
            } else if historical_reserved > 0 && !historical.is_empty() {
                historical.pop_front().map(|cand| (true, cand))
            } else {
                None
            };
            let Some((is_historical, cand)) = next else {
                break;
            };
            let Some(cik_num) = cand.cik.parse::<u64>().ok() else {
                state.mark_inspected(&cand.cik, &cand.accession_number);
                continue;
            };
            let acc_nodash = cand.accession_number.replace('-', "");
            let rel_path = format!("{cik_num}/{acc_nodash}/{}", cand.primary_document);
            let fetch_url = archives_base.join(&rel_path)?;
            let public_evidence_url = format!("{SEC_ARCHIVES_DATA_BASE}{rel_path}");

            docs_attempted += 1;
            if is_historical {
                historical_docs_attempted += 1;
            }
            let lp = lock_path.clone();
            let gid = gate.gid;
            let _flock =
                tokio::task::spawn_blocking(move || storage::lock_exclusive(&lp, gid)).await??;
            let doc_bytes = match gate.get_bytes(&client, fetch_url, "archives").await {
                Ok(bytes) => bytes,
                Err(err) => {
                    drop(_flock);
                    if is_http_not_found(&err) {
                        // Mark missing archive document inspected so it never loops forever.
                        state.mark_inspected(&cand.cik, &cand.accession_number);
                        report.documents_not_found += 1;
                        continue;
                    }
                    remaining_candidates.push(cand);
                    deferred_error = Some(err);
                    break;
                }
            };
            drop(_flock);
            report.documents_inspected += 1;

            if matches!(cand.form.as_str(), "25-NSE" | "25")
                && !records_by_cik.contains_key(&cand.cik)
            {
                if let Some(meta) = state.historical_cik_meta.get(&cand.cik).cloned() {
                    let latest_listing =
                        state.latest_listing_filing_date.get(&cand.cik).copied();
                    let xml = String::from_utf8_lossy(&doc_bytes);
                    match sec_filings::evaluate_historical_form25_delisting(
                        &cand,
                        &xml,
                        &meta.tickers,
                        &meta.exchanges,
                        latest_listing,
                        public_evidence_url.clone(),
                    ) {
                        Ok(found) => {
                            state.mark_inspected(&cand.cik, &cand.accession_number);
                            for ev in found {
                                report.historical_form25_verified += 1;
                                historical_evidences.push(ev);
                            }
                            continue;
                        }
                        Err(Form25EvaluationReject::HistoricalTickerUnavailable)
                            if cand.form == "25-NSE"
                                && !sec_filings::has_non_otc_submissions_ticker(
                                    &meta.tickers,
                                    &meta.exchanges,
                                ) =>
                        {
                            let Some(cover) = sec_filings::select_ixbrl_cover_for_form25(
                                &meta.ixbrl_cover_filings,
                                cand.filing_date,
                            )
                            .cloned()
                            else {
                                state.mark_inspected(&cand.cik, &cand.accession_number);
                                record_ixbrl_cover_rejection(
                                    &mut report,
                                    sec_filings::IxbrlCoverReject::NoCandidate,
                                );
                                record_form25_rejection(
                                    &mut report,
                                    Form25EvaluationReject::HistoricalTickerUnavailable,
                                );
                                continue;
                            };
                            if docs_attempted >= options.doc_budget {
                                report.historical_ixbrl_deferred_budget += 1;
                                if options.doc_budget >= 2 && historical_reserved >= 2 {
                                    remaining_candidates.push(cand);
                                } else {
                                    state.mark_inspected(&cand.cik, &cand.accession_number);
                                    record_form25_rejection(
                                        &mut report,
                                        Form25EvaluationReject::HistoricalTickerUnavailable,
                                    );
                                }
                                continue;
                            }
                            let ixbrl_acc_nodash = cover.accession_number.replace('-', "");
                            let ixbrl_rel_path = format!(
                                "{cik_num}/{ixbrl_acc_nodash}/{}",
                                cover.primary_document
                            );
                            let ixbrl_url = archives_base.join(&ixbrl_rel_path)?;
                            docs_attempted += 1;
                            historical_docs_attempted += 1;
                            let lp = lock_path.clone();
                            let gid = gate.gid;
                            let _flock = tokio::task::spawn_blocking(move || {
                                storage::lock_exclusive(&lp, gid)
                            })
                            .await??;
                            let ixbrl_result = gate
                                .get_bytes_capped(
                                    &client,
                                    ixbrl_url,
                                    "archives",
                                    MAX_IXBRL_COVER_BYTES,
                                )
                                .await;
                            drop(_flock);
                            match ixbrl_result {
                                Err(err) if is_http_not_found(&err) => {
                                    state.mark_inspected(&cand.cik, &cand.accession_number);
                                    report.documents_not_found += 1;
                                    report.historical_ixbrl_rejected_parse_or_cik += 1;
                                    record_form25_rejection(
                                        &mut report,
                                        Form25EvaluationReject::HistoricalTickerUnavailable,
                                    );
                                }
                                Err(err) => {
                                    remaining_candidates.push(cand);
                                    deferred_error = Some(err);
                                    break;
                                }
                                Ok(None) => {
                                    report.documents_inspected += 1;
                                    report.historical_ixbrl_cover_inspected += 1;
                                    state.mark_inspected(&cand.cik, &cand.accession_number);
                                    report.historical_ixbrl_rejected_parse_or_cik += 1;
                                    record_form25_rejection(
                                        &mut report,
                                        Form25EvaluationReject::HistoricalTickerUnavailable,
                                    );
                                }
                                Ok(Some(ixbrl_bytes)) => {
                                    report.documents_inspected += 1;
                                    report.historical_ixbrl_cover_inspected += 1;
                                    state.mark_inspected(&cand.cik, &cand.accession_number);
                                    let ixbrl_text = String::from_utf8_lossy(&ixbrl_bytes);
                                    match sec_filings::evaluate_historical_form25_with_ixbrl_cover(
                                        &cand,
                                        &xml,
                                        latest_listing,
                                        &ixbrl_text,
                                        public_evidence_url.clone(),
                                    ) {
                                        Ok(ev) => {
                                            report.historical_form25_verified += 1;
                                            report.historical_ixbrl_verified += 1;
                                            historical_evidences.push(ev);
                                        }
                                        Err(reject) => {
                                            record_ixbrl_cover_rejection(&mut report, reject);
                                            record_form25_rejection(
                                                &mut report,
                                                Form25EvaluationReject::HistoricalTickerUnavailable,
                                            );
                                        }
                                    }
                                }
                            }
                            continue;
                        }
                        Err(reject) => {
                            state.mark_inspected(&cand.cik, &cand.accession_number);
                            record_form25_rejection(&mut report, reject);
                            continue;
                        }
                    }
                }
            }
            state.mark_inspected(&cand.cik, &cand.accession_number);
            let Some(recs) = records_by_cik.get(&cand.cik) else {
                continue;
            };
            let latest_listing = state.latest_listing_filing_date.get(&cand.cik).copied();
            let active_exchanges = active_exchanges_by_cik
                .get(&cand.cik)
                .cloned()
                .unwrap_or_default();
            let is_investment = state.investment_ciks.contains(&cand.cik);
            let equity_count = equity_records_count_by_cik
                .get(&cand.cik)
                .copied()
                .unwrap_or(0);

            if matches!(cand.form.as_str(), "25-NSE" | "25") {
                let xml = String::from_utf8_lossy(&doc_bytes);
                for (symbol, _exch, series_id, _conflict, _grade, valid_to) in recs {
                    if valid_to.is_some() {
                        continue;
                    }
                    let fund_active = series_id.as_ref().is_some_and(|sid| {
                        active_mf_series.contains(&(cand.cik.clone(), sid.clone()))
                    });
                    match sec_filings::evaluate_form25_delisting(
                        &cand,
                        &xml,
                        symbol,
                        series_id.as_deref(),
                        is_investment,
                        equity_count,
                        latest_listing,
                        &active_exchanges,
                        fund_active,
                        public_evidence_url.clone(),
                    ) {
                        Ok(ev) => {
                            report.form25_verified += 1;
                            evidences.push(ev);
                        }
                        Err(reject) => record_form25_rejection(&mut report, reject),
                    }
                }
            } else if matches!(cand.form.as_str(), "CERT" | "8-A12B") {
                let form_enum = if cand.form == "CERT" {
                    FilingForm::Cert
                } else {
                    FilingForm::EightA12B
                };
                for (symbol, exch, series_id, _conflict, _grade, _valid_to) in recs {
                    match sec_filings::extract_explicit_first_trading_date(
                        &cand.primary_document,
                        &doc_bytes,
                        cand.filing_date,
                        Some(symbol),
                        Some(exch),
                        series_id.is_none(),
                    ) {
                        Ok(explicit) => {
                            report.valid_from_explicit_verified += 1;
                            evidences.push(SecFilingLifecycleEvidence {
                                cik: cand.cik.clone(),
                                symbol: Some(symbol.clone()),
                                series_id: series_id.clone(),
                                exchange: explicit
                                    .exchange
                                    .map(str::to_owned)
                                    .or_else(|| Some(exch.clone())),
                                valid_from: Some(explicit.date),
                                valid_to: None,
                                form: form_enum.clone(),
                                evidence_url: public_evidence_url.clone(),
                            });
                        }
                        Err(FirstTradingDateSkip::PdfNotParsed) => {
                            report.cert_pdf_skipped += 1;
                            report.valid_from_kept_provisional += 1;
                        }
                        Err(_) => {
                            report.valid_from_kept_provisional += 1;
                        }
                    }
                }
            }
        }
        remaining_candidates.extend(existing_form25);
        remaining_candidates.extend(conflicted_cert_or_8a);
        remaining_candidates.extend(historical);
        remaining_candidates.extend(provisional_cert_or_8a);
    }
    state.pending_candidates = remaining_candidates;
    state.prune_historical_cik_meta(&target_ciks);

    // Phase D: Always apply already-verified evidences and persist state even
    // when a later request triggered rate-limit / server / transport backoff.
    if !evidences.is_empty() || !historical_evidences.is_empty() {
        let dir_for_apply = directory.clone();
        report.apply = tokio::task::spawn_blocking(move || {
            IdentityMapStore::new(&dir_for_apply)
                .apply_sec_filings_and_historical(&evidences, &historical_evidences)
        })
        .await
        .context("SEC filings identity-map apply worker panicked")??;
    }

    state.save(&directory, gate.gid)?;
    let diag_path = directory.join(SUBMISSIONS_DIAGNOSTICS_NAME);
    let diag = json!({
        "schema_version": 1,
        "recorded_at_utc": Utc::now().to_rfc3339(),
        "report": &report,
        "deferred": deferred_error.is_some(),
    });
    storage::publish(&diag_path, &serde_json::to_vec(&diag)?, gate.gid)?;
    if let Some(err) = deferred_error {
        return Err(err);
    }
    Ok(report)
}

fn active_snapshot_membership(
    directory: &Path,
) -> Result<(HashMap<String, BTreeSet<String>>, HashSet<(String, String)>)> {
    let snapshot = SecTickerSnapshot::load(directory)
        .context("SEC ticker snapshot unavailable; refusing fail-open Form 25 evaluation")?;
    let mut exchanges: HashMap<String, BTreeSet<String>> = HashMap::new();
    let (fields, rows) = listing(&snapshot.exchange, &["cik", "ticker", "exchange"])?;
    let (cik_col, exch_col) = (column(fields, "cik"), column(fields, "exchange"));
    for row in rows.iter().filter_map(Value::as_array) {
        let Some(cik) = numeric_cik(&row[cik_col]) else {
            continue;
        };
        if let Some(exch) = active_national_exchange_label(row[exch_col].as_str()) {
            exchanges.entry(cik).or_default().insert(exch.to_owned());
        }
    }
    let mut mf_series: HashSet<(String, String)> = HashSet::new();
    let (fields, rows) = listing(&snapshot.funds, &["cik", "seriesId", "classId", "symbol"])?;
    let (cik_col, series_col, class_col, sym_col) = (
        column(fields, "cik"),
        column(fields, "seriesId"),
        column(fields, "classId"),
        column(fields, "symbol"),
    );
    for row in rows.iter().filter_map(Value::as_array) {
        if let Ok((cik, series_id, _, _)) =
            classify_fund_row(row, cik_col, series_col, class_col, sym_col)
        {
            mf_series.insert((cik, series_id));
        }
    }
    Ok((exchanges, mf_series))
}

fn recovery_required(state: &Map<String, Value>) -> bool {
    match state.get("recovery_probe_required") {
        None => true,
        Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
    }
}

fn stored_streak(value: &Value) -> i32 {
    let n = match value {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().parse::<i64>().map_or(0.0, |n| n as f64),
        Value::Bool(true) => 1.0,
        _ => 0.0,
    };
    n.clamp(0.0, 32.0) as i32
}

fn timestamp(state: &Map<String, Value>, field: &str) -> Option<DateTime<Utc>> {
    state
        .get(field)
        .and_then(Value::as_str)
        .and_then(parse_timestamp)
}

fn parse_timestamp(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw.trim())
        .ok()
        .map(|time| time.to_utc())
}

fn utc_string(now: DateTime<Utc>) -> Value {
    json!(now.to_rfc3339_opts(SecondsFormat::Micros, false))
}

fn after_seconds(now: DateTime<Utc>, seconds: f64) -> Result<DateTime<Utc>> {
    let micros = (seconds * 1_000_000.0).round();
    ensure!(micros < i64::MAX as f64, "SEC rate deadline out of range");
    now.checked_add_signed(TimeDelta::microseconds(micros as i64))
        .context("SEC rate deadline out of range")
}

fn retry_after_seconds(header: Option<&str>, now: DateTime<Utc>) -> f64 {
    let raw = header.unwrap_or("").trim();
    if let Ok(seconds) = raw.parse::<f64>() {
        return if seconds.is_finite() {
            seconds.max(0.0)
        } else {
            0.0
        };
    }
    let target = DateTime::parse_from_rfc2822(raw)
        .map(|time| time.to_utc())
        .or_else(|_| {
            NaiveDateTime::parse_from_str(raw, "%A, %d-%b-%y %T GMT").map(|time| time.and_utc())
        })
        .or_else(|_| {
            NaiveDateTime::parse_from_str(raw, "%a %b %e %T %Y").map(|time| time.and_utc())
        });
    target
        .ok()
        .and_then(|time| (time - now).to_std().ok())
        .map_or(0.0, |duration| duration.as_secs_f64())
}

#[cfg(test)]
#[path = "sec_sync/tests.rs"]
mod tests;
