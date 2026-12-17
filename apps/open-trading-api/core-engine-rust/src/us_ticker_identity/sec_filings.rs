//! Pure parsers for US exchange listing/delisting filings (Form 25/25-NSE,
//! CERT, 8-A12B) and streaming Central-Directory ZIP extraction of bulk
//! submissions archives.
//!
//! Boundary invariant: this module contains zero network code and zero external
//! host URLs. All outbound transport and URL construction live exclusively in
//! `sec_sync.rs`.

use super::identity_map::{
    FilingForm, HistoricalDelistingEvidence, SecFilingLifecycleEvidence,
};
use anyhow::{bail, ensure, Context, Result};
use chrono::{Days, NaiveDate};
use flate2::read::DeflateDecoder;
use regex_automata::meta::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::LazyLock;

/// Maximum uncompressed size of a single per-CIK submissions JSON entry read
/// from a bulk archive (protects against corrupt/hostile archive entries).
const MAX_SUBMISSION_JSON_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum compressed size allocated before inflating one ZIP entry.
const MAX_COMPRESSED_ENTRY_BYTES: u64 = MAX_SUBMISSION_JSON_BYTES + 1024 * 1024;
/// Maximum Central Directory size we load into memory when scanning a bulk ZIP.
const MAX_CENTRAL_DIR_BYTES: u64 = 256 * 1024 * 1024;
/// Statutory effective delay for Form 25 / 25-NSE removal from listing under
/// 17 CFR 240.12d2-2(d)(1): 10 calendar days after the filing date.
///
/// Contract: `filing_date + 10d` (`valid_to_basis = "form25_rule_10d"`) is a
/// rule-based statutory estimate of delisting effectiveness, NOT verification
/// of the security's actual last exchange trading day. The actual last trading
/// day can only be confirmed from historical price data.
const FORM25_STATUTORY_EFFECTIVE_DAYS: u64 = 10;
/// In exchange transfers (e.g. NYSE -> Nasdaq), the new exchange's 8-A12B/CERT
/// is routinely filed up to 30 days BEFORE the old exchange files Form 25-NSE.
const EXCHANGE_TRANSFER_GUARD_DAYS: u64 = 30;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SubmissionFilingCandidate {
    pub cik: String,
    pub form: String,
    pub filing_date: NaiveDate,
    pub accession_number: String,
    pub primary_document: String,
    #[serde(default)]
    pub primary_doc_description: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct IxbrlCoverFiling {
    pub form: String,
    pub filing_date: NaiveDate,
    pub accession_number: String,
    pub primary_document: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CikSubmissionsSummary {
    pub cik: String,
    #[serde(default)]
    pub is_investment_company: bool,
    /// Latest filing date of any CERT or 8-A12B observed for this CIK (used to
    /// prevent stale Form 25 exchange-transfer filings from delisting an active
    /// re-listed security).
    #[serde(default)]
    pub latest_listing_filing_date: Option<NaiveDate>,
    #[serde(default)]
    pub candidates: Vec<SubmissionFilingCandidate>,
    #[serde(default)]
    pub tickers: Vec<String>,
    #[serde(default)]
    pub exchanges: Vec<Option<String>>,
    #[serde(default)]
    pub ixbrl_cover_filings: Vec<IxbrlCoverFiling>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedForm25 {
    pub issuer_cik: String,
    pub canonical_exchange: Option<&'static str>,
    pub description_class_security: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form25EvaluationReject {
    InvalidXml,
    CikMismatch,
    UnmappedExchange,
    NonEquityClass,
    MultiSeriesFundUnmatched,
    MultiClassEquityUnmatched,
    SupersededByExchangeTransfer,
    CurrentlyListedOnExchange,
    HistoricalTickerUnavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FirstTradingDateSkip {
    PdfNotParsed,
    NonEquityCover,
    NoExplicitDateStated,
    AmbiguousMultipleDates,
    OutOfFilingWindow,
    SymbolNotReferenced,
    ExchangeMismatch,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExplicitFirstTradingDate {
    pub date: NaiveDate,
    pub exchange: Option<&'static str>,
}

/// Normalize a raw SEC filing primaryDocument by stripping leading XSLT
/// presentation prefixes such as `xslF25X02/primary_doc.xml` -> `primary_doc.xml`.
pub(crate) fn raw_primary_document_name(primary_document: &str) -> Option<&str> {
    let trimmed = primary_document.trim();
    if trimmed.is_empty() {
        return None;
    }
    let stripped = match trimmed.split_once('/') {
        Some((prefix, rest)) if prefix.starts_with("xsl") && !rest.is_empty() => rest,
        _ => trimmed,
    };
    if stripped.contains("..") || stripped.starts_with('/') || stripped.is_empty() {
        return None;
    }
    Some(stripped)
}

pub(crate) fn is_pdf_document(primary_document: &str, bytes: &[u8]) -> bool {
    primary_document.trim().to_ascii_lowercase().ends_with(".pdf")
        || bytes.starts_with(b"%PDF")
}

/// Extract the 10-digit EDGAR submitter CIK prefix from a standard accession
/// number (`CCCCCCCCCC-YY-NNNNNN`).
pub(crate) fn accession_submitter_cik(accession_number: &str) -> Option<&str> {
    let prefix = accession_number.trim().split('-').next()?;
    (prefix.len() == 10 && prefix.bytes().all(|b| b.is_ascii_digit())).then_some(prefix)
}

/// SEC EDGAR indexes exchange-filed Form `25-NSE` under BOTH the issuer's CIK
/// and the submitting exchange's own CIK. In the exchange's own submissions
/// feed, the 10-digit accession submitter prefix equals the feed's CIK.
/// Skipping `form == "25-NSE"` entries whose submitter prefix equals `cand.cik`
/// drops exchange self-indexed copies locally while leaving issuer-filed Form
/// `25` untouched. Structurally, the only edge case this skips is a rare
/// filing where submitter CIK == issuer CIK on `25-NSE`, which fails closed
/// (omits `valid_to`, never produces a false delisting).
pub(crate) fn is_exchange_self_indexed_25_nse(cand: &SubmissionFilingCandidate) -> bool {
    cand.form == "25-NSE" && accession_submitter_cik(&cand.accession_number) == Some(cand.cik.as_str())
}

/// Form `25` / `25-NSE` XML parsing (`parse_form25_xml`) requires an XML
/// primary document (`<notificationOfRemoval>`). Legacy `.htm`, `.paper`, and
/// `.txt` Form 25 filings always fail `InvalidXml` and are skipped locally
/// before spending HTTP document budget.
pub(crate) fn is_form25_xml_document(primary_document: &str) -> bool {
    primary_document.trim().to_ascii_lowercase().ends_with(".xml")
}

/// Map official Form 25-NSE / 8-A12B exchange strings to canonical identity-map
/// exchanges (`NAS` / `NYS` / `AMS`). NYSE Arca maps to `AMS` to match the
/// identity-map's existing convention for NYSE Arca ETFs; Cboe BZX / BATS and
/// other unrecognized venues stay `None` (never guessed).
pub(crate) fn map_filing_exchange(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower.contains("nasdaq texas") || lower.contains("cboe") || lower.contains("bats") {
        return None;
    }
    if lower.contains("nasdaq") {
        return Some("NAS");
    }
    if lower.contains("nyse american")
        || lower.contains("nyse mkt")
        || lower.contains("nyse amex")
        || lower.contains("nyse alternext")
        || lower.contains("nyse arca")
        || contains_ascii_word(&lower, "arca")
        || lower.contains("american stock exchange")
        || lower == "amex"
    {
        return Some("AMS");
    }
    if lower == "nyse" || lower.contains("new york stock exchange") {
        return Some("NYS");
    }
    None
}

/// Extract normalized tickers and their parallel current exchange labels from
/// a submissions JSON payload. Indexes stay aligned so an OTC-only ticker can
/// never be adopted as a past exchange listing.
fn extract_payload_tickers_and_exchanges(
    obj: &serde_json::Map<String, Value>,
) -> (Vec<String>, Vec<Option<String>>) {
    let mut tickers = Vec::new();
    let mut exchanges = Vec::new();
    let Some(items) = obj.get("tickers").and_then(Value::as_array) else {
        return (tickers, exchanges);
    };
    let exchange_items = obj.get("exchanges").and_then(Value::as_array);
    for (index, item) in items.iter().enumerate() {
        let Some(raw) = item.as_str() else {
            continue;
        };
        let upper = raw.trim().to_ascii_uppercase();
        let Some(symbol) = crate::us_candle_store::normalize_symbol(&upper) else {
            continue;
        };
        if symbol != upper {
            continue;
        }
        let exchange = exchange_items
            .and_then(|items| items.get(index))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_owned);
        tickers.push(symbol);
        exchanges.push(exchange);
    }
    (tickers, exchanges)
}

/// Extract candidate Form 25 / 25-NSE / CERT / 8-A12B filings from a single
/// `CIK{010}.json` or paginated `CIK{010}-submissions-NNN.json` payload.
pub(crate) fn extract_submission_candidates(
    expected_cik: &str,
    payload: &Value,
) -> Result<CikSubmissionsSummary> {
    let obj = payload
        .as_object()
        .context("SEC submissions payload must be a JSON object")?;
    let is_investment_company = obj
        .get("entityType")
        .and_then(Value::as_str)
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("investment"));
    let (tickers, exchanges) = extract_payload_tickers_and_exchanges(obj);
    let mut summary = CikSubmissionsSummary {
        cik: expected_cik.to_owned(),
        is_investment_company,
        latest_listing_filing_date: None,
        candidates: Vec::new(),
        tickers,
        exchanges,
        ixbrl_cover_filings: Vec::new(),
    };
    let table = obj
        .get("filings")
        .and_then(|f| f.get("recent"))
        .and_then(Value::as_object)
        .unwrap_or(obj);
    append_candidates_from_columnar(expected_cik, table, &mut summary);
    Ok(summary)
}

/// Merge an additional paginated submissions file (`CIK...-submissions-NNN.json`)
/// into an existing [`CikSubmissionsSummary`].
pub(crate) fn merge_paginated_submissions(
    summary: &mut CikSubmissionsSummary,
    payload: &Value,
) -> Result<()> {
    let obj = payload
        .as_object()
        .context("paginated submissions payload must be a JSON object")?;
    append_candidates_from_columnar(&summary.cik.clone(), obj, summary);
    Ok(())
}

fn is_truthy_inline_xbrl(value: &Value) -> bool {
    value.as_i64() == Some(1)
        || value.as_u64() == Some(1)
        || value.as_bool() == Some(true)
        || value.as_str() == Some("1")
}

fn is_ixbrl_cover_document_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".htm") || lower.ends_with(".html") || lower.ends_with(".xhtml")
}

fn append_candidates_from_columnar(
    cik: &str,
    table: &serde_json::Map<String, Value>,
    summary: &mut CikSubmissionsSummary,
) {
    let Some(forms) = table.get("form").and_then(Value::as_array) else {
        return;
    };
    let Some(dates) = table.get("filingDate").and_then(Value::as_array) else {
        return;
    };
    let Some(accessions) = table.get("accessionNumber").and_then(Value::as_array) else {
        return;
    };
    let Some(docs) = table.get("primaryDocument").and_then(Value::as_array) else {
        return;
    };
    let descs = table
        .get("primaryDocDescription")
        .and_then(Value::as_array);
    let len = forms
        .len()
        .min(dates.len())
        .min(accessions.len())
        .min(docs.len());
    let mut seen_acc: HashSet<String> = summary
        .candidates
        .iter()
        .map(|c| c.accession_number.clone())
        .collect();
    for i in 0..len {
        let Some(raw_form) = forms[i].as_str() else {
            continue;
        };
        let form = raw_form.trim().to_ascii_uppercase();
        if !matches!(form.as_str(), "25" | "25-NSE" | "CERT" | "8-A12B") {
            continue;
        }
        let Some(date_str) = dates[i].as_str() else {
            continue;
        };
        let Ok(filing_date) = NaiveDate::parse_from_str(date_str.trim(), "%Y-%m-%d") else {
            continue;
        };
        if matches!(form.as_str(), "CERT" | "8-A12B") {
            summary.latest_listing_filing_date = Some(
                summary
                    .latest_listing_filing_date
                    .map_or(filing_date, |prev| prev.max(filing_date)),
            );
        }
        let Some(accession) = accessions[i].as_str().map(str::trim).filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(primary_document) = docs[i]
            .as_str()
            .and_then(raw_primary_document_name)
            .map(str::to_owned)
        else {
            continue;
        };
        if !seen_acc.insert(accession.to_owned()) {
            continue;
        }
        let description = descs
            .and_then(|arr| arr.get(i))
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_owned();
        summary.candidates.push(SubmissionFilingCandidate {
            cik: cik.to_owned(),
            form,
            filing_date,
            accession_number: accession.to_owned(),
            primary_document,
            primary_doc_description: description,
        });
    }
    summary.candidates.sort_by(|a, b| {
        b.filing_date
            .cmp(&a.filing_date)
            .then_with(|| a.accession_number.cmp(&b.accession_number))
    });

    let Some(inline_xbrl) = table.get("isInlineXBRL").and_then(Value::as_array) else {
        return;
    };
    let mut seen_ixbrl: HashSet<String> = summary
        .ixbrl_cover_filings
        .iter()
        .map(|filing| filing.accession_number.clone())
        .collect();
    let ixbrl_len = len.min(inline_xbrl.len());
    for i in 0..ixbrl_len {
        if !is_truthy_inline_xbrl(&inline_xbrl[i]) {
            continue;
        }
        let Some(raw_form) = forms[i].as_str() else {
            continue;
        };
        let form = raw_form.trim().to_ascii_uppercase();
        if !matches!(form.as_str(), "10-K" | "10-Q" | "8-K" | "20-F") {
            continue;
        }
        let Some(date_str) = dates[i].as_str() else {
            continue;
        };
        let Ok(filing_date) = NaiveDate::parse_from_str(date_str.trim(), "%Y-%m-%d") else {
            continue;
        };
        let Some(accession) = accessions[i].as_str().map(str::trim).filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(primary_document) = docs[i]
            .as_str()
            .and_then(raw_primary_document_name)
            .filter(|name| is_ixbrl_cover_document_name(name))
            .map(str::to_owned)
        else {
            continue;
        };
        if !seen_ixbrl.insert(accession.to_owned()) {
            continue;
        }
        summary.ixbrl_cover_filings.push(IxbrlCoverFiling {
            form,
            filing_date,
            accession_number: accession.to_owned(),
            primary_document,
        });
    }
    if !summary.ixbrl_cover_filings.is_empty() {
        summary.ixbrl_cover_filings.sort_by(|a, b| {
            b.filing_date
                .cmp(&a.filing_date)
                .then_with(|| b.accession_number.cmp(&a.accession_number))
        });
    }
}

/// Result of scanning a bulk `submissions.zip`: current identity-map target
/// CIKs plus historical non-current delisted CIKs carrying Form 25 evidence.
pub(crate) struct BulkSubmissionsScan {
    pub targets: BTreeMap<String, CikSubmissionsSummary>,
    pub historical: BTreeMap<String, CikSubmissionsSummary>,
    pub historical_entries_skipped_error: usize,
}

/// Fast streaming byte pre-check before any `serde_json` parse of a non-current
/// CIK submissions entry. Skips historical CIK JSON payloads that never contain
/// a Form `25` / `25-NSE` filing.
pub(crate) fn contains_form25_marker(bytes: &[u8]) -> bool {
    contains_subslice(bytes, b"\"25-NSE\"") || contains_subslice(bytes, b"\"25\"")
}

/// Fast byte pre-check for a non-current submissions payload that references
/// paginated `CIK...-submissions-NNN.json` files even when the main file's
/// `recent` table carries no Form 25 marker (Minor 1 false-negative fix).
pub(crate) fn contains_paginated_files_marker(bytes: &[u8]) -> bool {
    contains_subslice(bytes, b"\"files\"") && contains_subslice(bytes, b"-submissions-")
}

/// Fast byte pre-check for a paginated non-current submissions file carrying
/// CERT / 8-A12B candidates (needed to update `latest_listing_filing_date`
/// even when the page has no Form 25 marker; Minor 2).
fn contains_listing_filing_marker(bytes: &[u8]) -> bool {
    contains_subslice(bytes, b"\"CERT\"") || contains_subslice(bytes, b"\"8-A12B\"")
}

/// Fast byte pre-check for a paginated submissions file carrying Inline XBRL
/// cover candidates (`isInlineXBRL` column).
fn contains_inline_xbrl_marker(bytes: &[u8]) -> bool {
    contains_subslice(bytes, b"\"isInlineXBRL\"")
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    let first = needle[0];
    let mut offset = 0usize;
    while let Some(rel) = haystack[offset..].iter().position(|&b| b == first) {
        let pos = offset + rel;
        if pos + needle.len() > haystack.len() {
            return false;
        }
        if &haystack[pos..pos + needle.len()] == needle {
            return true;
        }
        offset = pos + 1;
    }
    false
}

fn filter_historical_superseded_candidates(summary: &mut CikSubmissionsSummary) {
    let latest_listing = summary.latest_listing_filing_date;
    summary.candidates.retain(|candidate| {
        !within_exchange_transfer_guard(candidate.filing_date, latest_listing)
    });
}

fn ixbrl_cover_form_rank(form: &str) -> u8 {
    match form.trim().to_ascii_uppercase().as_str() {
        "8-K" => 3,
        "10-Q" => 2,
        "10-K" => 1,
        "20-F" => 0,
        _ => 0,
    }
}

/// Select the single best pre-delisting Inline XBRL cover filing for a Form 25
/// candidate: within `[form25_filing_date - 365d, form25_filing_date]`, newest
/// `filing_date` first, then smaller cover forms (`8-K` > `10-Q` > `10-K` >
/// `20-F`), then `accession_number` descending.
pub(crate) fn select_ixbrl_cover_for_form25<'a>(
    filings: &'a [IxbrlCoverFiling],
    form25_filing_date: NaiveDate,
) -> Option<&'a IxbrlCoverFiling> {
    let earliest = form25_filing_date.checked_sub_days(Days::new(365))?;
    filings
        .iter()
        .filter(|filing| {
            filing.filing_date <= form25_filing_date && filing.filing_date >= earliest
        })
        .max_by(|a, b| {
            a.filing_date
                .cmp(&b.filing_date)
                .then_with(|| {
                    ixbrl_cover_form_rank(&a.form).cmp(&ixbrl_cover_form_rank(&b.form))
                })
                .then_with(|| a.accession_number.cmp(&b.accession_number))
        })
}

fn prune_ixbrl_cover_filings_for_form25(summary: &mut CikSubmissionsSummary) {
    let mut selected: BTreeMap<String, IxbrlCoverFiling> = BTreeMap::new();
    for candidate in &summary.candidates {
        if !matches!(candidate.form.as_str(), "25" | "25-NSE") {
            continue;
        }
        if let Some(cover) =
            select_ixbrl_cover_for_form25(&summary.ixbrl_cover_filings, candidate.filing_date)
        {
            selected
                .entry(cover.accession_number.clone())
                .or_insert_with(|| cover.clone());
        }
    }
    let mut pruned: Vec<IxbrlCoverFiling> = selected.into_values().collect();
    pruned.sort_by(|a, b| {
        b.filing_date
            .cmp(&a.filing_date)
            .then_with(|| b.accession_number.cmp(&a.accession_number))
    });
    summary.ixbrl_cover_filings = pruned;
}

/// Test-only target-only bulk scan wrapper (kept out of production build so
/// no dead-code warning is emitted now that production uses the historical
/// scan entry point).
#[cfg(test)]
pub(crate) fn scan_submissions_zip(
    zip_path: &Path,
    target_ciks: &HashSet<String>,
) -> Result<BTreeMap<String, CikSubmissionsSummary>> {
    Ok(scan_submissions_zip_internal(zip_path, target_ciks, None, None)?.targets)
}

/// Extract target CIK submissions summaries plus historical non-current CIKs
/// that filed Form `25` / `25-NSE`. Non-target non-active CIK entries are
/// inflated and byte-prechecked (`contains_form25_marker` /
/// `contains_paginated_files_marker`) before any JSON parse; only Form 25
/// candidates and their ticker/listing metadata are kept. Malformed or
/// oversized non-target entries are counted and skipped without aborting the
/// bulk scan (M2); target entry errors still propagate.
pub(crate) fn scan_submissions_zip_with_historical(
    zip_path: &Path,
    target_ciks: &HashSet<String>,
    active_ciks: &HashSet<String>,
    historical_since: Option<NaiveDate>,
) -> Result<BulkSubmissionsScan> {
    scan_submissions_zip_internal(
        zip_path,
        target_ciks,
        Some(active_ciks),
        historical_since,
    )
}

fn scan_submissions_zip_internal(
    zip_path: &Path,
    target_ciks: &HashSet<String>,
    active_ciks: Option<&HashSet<String>>,
    historical_since: Option<NaiveDate>,
) -> Result<BulkSubmissionsScan> {
    let mut file = File::open(zip_path)
        .with_context(|| format!("open bulk submissions archive {}", zip_path.display()))?;
    let file_len = file.metadata()?.len();
    let entries = read_zip_central_directory(&mut file, file_len)?;
    let historical_mode = active_ciks.is_some();
    let mut summaries: BTreeMap<String, CikSubmissionsSummary> = BTreeMap::new();
    let mut historical_work: BTreeMap<String, CikSubmissionsSummary> = BTreeMap::new();
    let mut historical_interest: HashSet<String> = HashSet::new();
    let mut historical_entries_skipped_error = 0usize;
    let mut paginated: Vec<(String, ZipEntryMeta)> = Vec::new();

    for entry in entries {
        let Some((cik, is_paginated)) = classify_submission_entry_name(&entry.name) else {
            continue;
        };
        let is_target = target_ciks.is_empty() || target_ciks.contains(&cik);
        if is_paginated {
            if is_target || historical_mode {
                paginated.push((cik, entry));
            }
            continue;
        }
        if is_target {
            let bytes = read_zip_entry_bytes(&mut file, file_len, &entry)?;
            let value: Value = serde_json::from_slice(&bytes)
                .with_context(|| format!("parse {} in bulk submissions archive", entry.name))?;
            let mut summary = extract_submission_candidates(&cik, &value)?;
            summary.ixbrl_cover_filings.clear();
            summaries.insert(cik, summary);
            continue;
        }
        if !historical_mode {
            continue;
        }
        if active_ciks.is_some_and(|set| set.contains(&cik)) {
            continue;
        }
        let bytes = match read_zip_entry_bytes(&mut file, file_len, &entry) {
            Ok(bytes) => bytes,
            Err(error) => {
                historical_entries_skipped_error += 1;
                tracing::debug!("skipping malformed historical bulk entry {}: {error:#}", entry.name);
                continue;
            }
        };
        let has_form25_marker = contains_form25_marker(&bytes);
        let has_paginated_files = contains_paginated_files_marker(&bytes);
        if !has_form25_marker && !has_paginated_files {
            continue;
        }
        let value: Value = match serde_json::from_slice(&bytes) {
            Ok(value) => value,
            Err(error) => {
                historical_entries_skipped_error += 1;
                tracing::debug!("skipping malformed historical bulk entry {}: {error:#}", entry.name);
                continue;
            }
        };
        let mut summary = match extract_submission_candidates(&cik, &value) {
            Ok(summary) => summary,
            Err(error) => {
                historical_entries_skipped_error += 1;
                tracing::debug!("skipping malformed historical bulk entry {}: {error:#}", entry.name);
                continue;
            }
        };
        let recent_len = value
            .get("filings")
            .and_then(|filings| filings.get("recent"))
            .and_then(|recent| recent.get("form"))
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let had_form25 = summary.candidates.iter().any(|candidate| {
            matches!(candidate.form.as_str(), "25" | "25-NSE")
                && !is_exchange_self_indexed_25_nse(candidate)
                && is_form25_xml_document(&candidate.primary_document)
        });
        if had_form25 || recent_len >= 1000 || has_paginated_files {
            historical_interest.insert(cik.clone());
        }
        summary.candidates.retain(|candidate| {
            matches!(candidate.form.as_str(), "25" | "25-NSE")
                && !is_exchange_self_indexed_25_nse(candidate)
                && is_form25_xml_document(&candidate.primary_document)
                && historical_since.is_none_or(|since| candidate.filing_date >= since)
        });
        filter_historical_superseded_candidates(&mut summary);
        historical_work.insert(cik, summary);
    }

    for (cik, entry) in paginated {
        let is_target = target_ciks.is_empty() || target_ciks.contains(&cik);
        if is_target {
            let Some(summary) = summaries.get_mut(&cik) else {
                continue;
            };
            let bytes = read_zip_entry_bytes(&mut file, file_len, &entry)?;
            let value: Value = serde_json::from_slice(&bytes)
                .with_context(|| format!("parse {} in bulk submissions archive", entry.name))?;
            merge_paginated_submissions(summary, &value)?;
            summary.ixbrl_cover_filings.clear();
            continue;
        }
        if !historical_mode || !historical_interest.contains(&cik) {
            continue;
        }
        if !historical_work.contains_key(&cik) {
            continue;
        }
        let bytes = match read_zip_entry_bytes(&mut file, file_len, &entry) {
            Ok(bytes) => bytes,
            Err(error) => {
                historical_entries_skipped_error += 1;
                tracing::debug!("skipping malformed historical bulk entry {}: {error:#}", entry.name);
                continue;
            }
        };
        if !contains_form25_marker(&bytes)
            && !contains_listing_filing_marker(&bytes)
            && !contains_inline_xbrl_marker(&bytes)
        {
            continue;
        }
        let value: Value = match serde_json::from_slice(&bytes) {
            Ok(value) => value,
            Err(error) => {
                historical_entries_skipped_error += 1;
                tracing::debug!("skipping malformed historical bulk entry {}: {error:#}", entry.name);
                continue;
            }
        };
        let page_summary = match extract_submission_candidates(&cik, &value) {
            Ok(summary) => summary,
            Err(error) => {
                historical_entries_skipped_error += 1;
                tracing::debug!("skipping malformed historical bulk entry {}: {error:#}", entry.name);
                continue;
            }
        };
        let Some(summary) = historical_work.get_mut(&cik) else {
            continue;
        };
        let mut seen: HashSet<String> = summary
            .candidates
            .iter()
            .map(|candidate| candidate.accession_number.clone())
            .collect();
        for candidate in page_summary.candidates {
            if !matches!(candidate.form.as_str(), "25" | "25-NSE") {
                continue;
            }
            if is_exchange_self_indexed_25_nse(&candidate)
                || !is_form25_xml_document(&candidate.primary_document)
            {
                continue;
            }
            if historical_since.is_some_and(|since| candidate.filing_date < since) {
                continue;
            }
            if seen.insert(candidate.accession_number.clone()) {
                summary.candidates.push(candidate);
            }
        }
        if let Some(latest) = page_summary.latest_listing_filing_date {
            summary.latest_listing_filing_date = Some(
                summary
                    .latest_listing_filing_date
                    .map_or(latest, |prev| prev.max(latest)),
            );
        }
        summary.candidates.sort_by(|a, b| {
            b.filing_date
                .cmp(&a.filing_date)
                .then_with(|| a.accession_number.cmp(&b.accession_number))
        });
        filter_historical_superseded_candidates(summary);
        if !page_summary.ixbrl_cover_filings.is_empty() {
            let mut seen_ixbrl: HashSet<String> = summary
                .ixbrl_cover_filings
                .iter()
                .map(|filing| filing.accession_number.clone())
                .collect();
            for filing in page_summary.ixbrl_cover_filings {
                if seen_ixbrl.insert(filing.accession_number.clone()) {
                    summary.ixbrl_cover_filings.push(filing);
                }
            }
            summary.ixbrl_cover_filings.sort_by(|a, b| {
                b.filing_date
                    .cmp(&a.filing_date)
                    .then_with(|| b.accession_number.cmp(&a.accession_number))
            });
        }
    }

    let mut historical = BTreeMap::new();
    for (cik, mut summary) in historical_work {
        filter_historical_superseded_candidates(&mut summary);
        if summary.candidates.is_empty() {
            continue;
        }
        prune_ixbrl_cover_filings_for_form25(&mut summary);
        historical.insert(cik, summary);
    }
    Ok(BulkSubmissionsScan {
        targets: summaries,
        historical,
        historical_entries_skipped_error,
    })
}

fn classify_submission_entry_name(name: &str) -> Option<(String, bool)> {
    let base = name.rsplit('/').next().unwrap_or(name);
    let rest = base.strip_prefix("CIK")?.strip_suffix(".json")?;
    if rest.len() == 10 && rest.bytes().all(|b| b.is_ascii_digit()) {
        return Some((rest.to_owned(), false));
    }
    let (cik, suffix) = rest.split_once("-submissions-")?;
    if cik.len() == 10
        && cik.bytes().all(|b| b.is_ascii_digit())
        && !suffix.is_empty()
        && suffix.bytes().all(|b| b.is_ascii_digit())
    {
        return Some((cik.to_owned(), true));
    }
    None
}

#[derive(Clone, Debug)]
struct ZipEntryMeta {
    name: String,
    compression_method: u16,
    crc32: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_header_offset: u64,
}

fn read_zip_central_directory(file: &mut File, file_len: u64) -> Result<Vec<ZipEntryMeta>> {
    ensure!(file_len >= 22, "ZIP archive too short ({file_len} bytes)");
    let search_len = file_len.min(65_536 + 22) as usize;
    let search_start = file_len - search_len as u64;
    file.seek(SeekFrom::Start(search_start))?;
    let mut tail = vec![0u8; search_len];
    file.read_exact(&mut tail)?;

    // Locate End of Central Directory (0x06054b50) from the back and verify
    // that the comment length matches the exact trailing bytes.
    let eocd_pos = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|&i| {
            if &tail[i..i + 4] != b"PK\x05\x06" {
                return false;
            }
            let comment_len = u16::from_le_bytes([tail[i + 20], tail[i + 21]]) as usize;
            i + 22 + comment_len == tail.len()
        })
        .context("ZIP EOCD signature not found")?;

    let mut total_entries = u16::from_le_bytes([tail[eocd_pos + 10], tail[eocd_pos + 11]]) as u64;
    let mut cd_size = u32::from_le_bytes([
        tail[eocd_pos + 12],
        tail[eocd_pos + 13],
        tail[eocd_pos + 14],
        tail[eocd_pos + 15],
    ]) as u64;
    let mut cd_offset = u32::from_le_bytes([
        tail[eocd_pos + 16],
        tail[eocd_pos + 17],
        tail[eocd_pos + 18],
        tail[eocd_pos + 19],
    ]) as u64;

    // Support ZIP64 EOCD locator (0x07064b50) directly before EOCD.
    if eocd_pos >= 20 && &tail[eocd_pos - 20..eocd_pos - 16] == b"PK\x06\x07" {
        let zip64_eocd_offset =
            u64::from_le_bytes(tail[eocd_pos - 12..eocd_pos - 4].try_into().unwrap());
        let zip64_end = zip64_eocd_offset
            .checked_add(56)
            .context("ZIP64 EOCD offset overflow")?;
        ensure!(zip64_end <= file_len, "ZIP64 EOCD offset out of bounds");
        file.seek(SeekFrom::Start(zip64_eocd_offset))?;
        let mut z64 = [0u8; 56];
        file.read_exact(&mut z64)?;
        ensure!(&z64[0..4] == b"PK\x06\x06", "invalid ZIP64 EOCD signature");
        total_entries = u64::from_le_bytes(z64[32..40].try_into().unwrap());
        cd_size = u64::from_le_bytes(z64[40..48].try_into().unwrap());
        cd_offset = u64::from_le_bytes(z64[48..56].try_into().unwrap());
    }

    let cd_end = cd_offset
        .checked_add(cd_size)
        .context("ZIP central directory offset overflow")?;
    ensure!(
        cd_size <= MAX_CENTRAL_DIR_BYTES && cd_end <= file_len,
        "ZIP central directory bounds invalid"
    );

    file.seek(SeekFrom::Start(cd_offset))?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd)?;

    let mut entries = Vec::with_capacity(total_entries.min(250_000) as usize);
    let mut cursor = 0usize;
    while cursor + 46 <= cd.len() {
        ensure!(
            &cd[cursor..cursor + 4] == b"PK\x01\x02",
            "invalid ZIP central directory entry header"
        );
        let method = u16::from_le_bytes([cd[cursor + 10], cd[cursor + 11]]);
        let crc32 = u32::from_le_bytes(cd[cursor + 16..cursor + 20].try_into().unwrap());
        let mut comp_size =
            u32::from_le_bytes(cd[cursor + 20..cursor + 24].try_into().unwrap()) as u64;
        let mut uncomp_size =
            u32::from_le_bytes(cd[cursor + 24..cursor + 28].try_into().unwrap()) as u64;
        let name_len = u16::from_le_bytes([cd[cursor + 28], cd[cursor + 29]]) as usize;
        let extra_len = u16::from_le_bytes([cd[cursor + 30], cd[cursor + 31]]) as usize;
        let comment_len = u16::from_le_bytes([cd[cursor + 32], cd[cursor + 33]]) as usize;
        let mut local_offset =
            u32::from_le_bytes(cd[cursor + 42..cursor + 46].try_into().unwrap()) as u64;

        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        let extra_end = name_end + extra_len;
        let next_cursor = extra_end + comment_len;
        ensure!(
            next_cursor <= cd.len(),
            "truncated ZIP central directory entry"
        );

        let name = String::from_utf8_lossy(&cd[name_start..name_end]).into_owned();
        if comp_size == 0xFFFF_FFFF || uncomp_size == 0xFFFF_FFFF || local_offset == 0xFFFF_FFFF {
            parse_zip64_extra(
                &cd[name_end..extra_end],
                &mut uncomp_size,
                &mut comp_size,
                &mut local_offset,
            );
        }
        entries.push(ZipEntryMeta {
            name,
            compression_method: method,
            crc32,
            compressed_size: comp_size,
            uncompressed_size: uncomp_size,
            local_header_offset: local_offset,
        });
        cursor = next_cursor;
    }
    Ok(entries)
}

fn parse_zip64_extra(extra: &[u8], uncomp: &mut u64, comp: &mut u64, offset: &mut u64) {
    let mut pos = 0usize;
    while pos + 4 <= extra.len() {
        let id = u16::from_le_bytes([extra[pos], extra[pos + 1]]);
        let len = u16::from_le_bytes([extra[pos + 2], extra[pos + 3]]) as usize;
        pos += 4;
        if pos + len > extra.len() {
            break;
        }
        if id == 0x0001 {
            let mut field = pos;
            if *uncomp == 0xFFFF_FFFF && field + 8 <= pos + len {
                *uncomp = u64::from_le_bytes(extra[field..field + 8].try_into().unwrap());
                field += 8;
            }
            if *comp == 0xFFFF_FFFF && field + 8 <= pos + len {
                *comp = u64::from_le_bytes(extra[field..field + 8].try_into().unwrap());
                field += 8;
            }
            if *offset == 0xFFFF_FFFF && field + 8 <= pos + len {
                *offset = u64::from_le_bytes(extra[field..field + 8].try_into().unwrap());
            }
            return;
        }
        pos += len;
    }
}

fn read_zip_entry_bytes(file: &mut File, file_len: u64, entry: &ZipEntryMeta) -> Result<Vec<u8>> {
    ensure!(
        entry.uncompressed_size <= MAX_SUBMISSION_JSON_BYTES,
        "ZIP entry {} exceeds max uncompressed size ({})",
        entry.name,
        entry.uncompressed_size
    );
    ensure!(
        entry.compressed_size <= MAX_COMPRESSED_ENTRY_BYTES,
        "ZIP entry {} exceeds max compressed size ({})",
        entry.name,
        entry.compressed_size
    );
    if entry.compression_method == 0 {
        ensure!(
            entry.compressed_size == entry.uncompressed_size,
            "stored ZIP entry {} has mismatched sizes",
            entry.name
        );
    }
    let lh_end = entry
        .local_header_offset
        .checked_add(30)
        .context("ZIP local header offset overflow")?;
    ensure!(lh_end <= file_len, "ZIP local header out of bounds");
    file.seek(SeekFrom::Start(entry.local_header_offset))?;
    let mut lh = [0u8; 30];
    file.read_exact(&mut lh)?;
    ensure!(
        &lh[0..4] == b"PK\x03\x04",
        "invalid ZIP local file header for {}",
        entry.name
    );
    let name_len = u16::from_le_bytes([lh[26], lh[27]]) as u64;
    let extra_len = u16::from_le_bytes([lh[28], lh[29]]) as u64;
    let data_start = lh_end
        .checked_add(name_len)
        .and_then(|v| v.checked_add(extra_len))
        .context("ZIP entry data offset overflow")?;
    let data_end = data_start
        .checked_add(entry.compressed_size)
        .context("ZIP entry data end overflow")?;
    ensure!(
        data_end <= file_len,
        "ZIP entry {} payload out of bounds",
        entry.name
    );
    file.seek(SeekFrom::Start(data_start))?;

    let mut compressed = vec![0u8; entry.compressed_size as usize];
    file.read_exact(&mut compressed)?;

    let out = match entry.compression_method {
        0 => compressed,
        8 => {
            let mut decoder = DeflateDecoder::new(&compressed[..]);
            let mut out = Vec::with_capacity(entry.uncompressed_size.min(4 * 1024 * 1024) as usize);
            let mut limited = (&mut decoder).take(MAX_SUBMISSION_JSON_BYTES + 1);
            limited.read_to_end(&mut out)?;
            ensure!(
                out.len() as u64 <= MAX_SUBMISSION_JSON_BYTES,
                "decompressed ZIP entry {} exceeds size limit",
                entry.name
            );
            out
        }
        other => bail!(
            "unsupported ZIP compression method {other} for {}",
            entry.name
        ),
    };
    let mut crc = flate2::Crc::new();
    crc.update(&out);
    ensure!(
        crc.sum() == entry.crc32,
        "ZIP entry {} CRC32 mismatch (computed {:08x}, expected {:08x})",
        entry.name,
        crc.sum(),
        entry.crc32
    );
    Ok(out)
}

/// Parse a raw Form 25 / 25-NSE `<notificationOfRemoval>` XML payload.
pub(crate) fn parse_form25_xml(xml: &str) -> Option<ParsedForm25> {
    let cleaned = strip_xml_comments(xml);
    if !cleaned.contains("notificationOfRemoval") {
        return None;
    }
    let exchange_block = xml_tag_body(&cleaned, "exchange")?;
    let issuer_block = xml_tag_body(&cleaned, "issuer")?;
    let raw_cik = xml_tag_body(issuer_block, "cik")?.trim();
    let issuer_cik = pad_cik(raw_cik)?;
    let exchange_name =
        decode_entities(xml_tag_body(exchange_block, "entityName").unwrap_or("").trim());
    let description_class_security =
        decode_entities(xml_tag_body(&cleaned, "descriptionClassSecurity")?.trim());
    if description_class_security.is_empty() {
        return None;
    }
    let canonical_exchange = map_filing_exchange(&exchange_name);
    Some(ParsedForm25 {
        issuer_cik,
        canonical_exchange,
        description_class_security,
    })
}

/// Exchange-transfer guard: a fresh `CERT` / `8-A12B` (new exchange listing)
/// filed up to 30 days before a Form 25 on the old exchange supersedes it.
pub(crate) fn within_exchange_transfer_guard(
    filing_date: NaiveDate,
    latest_listing: Option<NaiveDate>,
) -> bool {
    latest_listing.is_some_and(|listed| {
        let cutoff = filing_date
            .checked_sub_days(Days::new(EXCHANGE_TRANSFER_GUARD_DAYS))
            .unwrap_or(filing_date);
        listed >= cutoff
    })
}

/// Evaluate whether a parsed Form 25 / 25-NSE XML proves delisting (`valid_to`)
/// for a target identity record. Fails closed on debt/warrant/preferred filings,
/// multi-series trust siblings, multi-class equities, exchange transfers, and
/// currently active listings on ANY US exchange.
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_form25_delisting(
    candidate: &SubmissionFilingCandidate,
    xml: &str,
    target_symbol: &str,
    target_series_id: Option<&str>,
    is_investment_company: bool,
    equity_records_for_cik: usize,
    latest_listing_filing_date: Option<NaiveDate>,
    currently_listed_exchanges: &BTreeSet<String>,
    fund_is_currently_active: bool,
    evidence_url: String,
) -> std::result::Result<SecFilingLifecycleEvidence, Form25EvaluationReject> {
    let parsed = parse_form25_xml(xml).ok_or(Form25EvaluationReject::InvalidXml)?;
    if parsed.issuer_cik != candidate.cik {
        return Err(Form25EvaluationReject::CikMismatch);
    }
    let exchange = parsed
        .canonical_exchange
        .ok_or(Form25EvaluationReject::UnmappedExchange)?;
    if target_series_id.is_some() {
        // Multi-series investment trusts host dozens of ETFs under one CIK.
        // A sibling ETF's fresh CERT/8-A12B must NOT block delisting of a
        // different delisted sibling, so the CIK-wide 30-day transfer guard
        // applies only to operating companies / single-series CEFs below.
        // Retain the explicit active-listing + ticker-match double guard.
        if fund_is_currently_active {
            return Err(Form25EvaluationReject::CurrentlyListedOnExchange);
        }
        if !matches_explicit_ticker_in_text(&parsed.description_class_security, target_symbol) {
            return Err(Form25EvaluationReject::MultiSeriesFundUnmatched);
        }
    } else {
        // Exchange transfer guard: new exchange 8-A12B/CERT is routinely filed
        // up to 30 days BEFORE the old exchange files Form 25-NSE.
        if within_exchange_transfer_guard(candidate.filing_date, latest_listing_filing_date) {
            return Err(Form25EvaluationReject::SupersededByExchangeTransfer);
        }
        // Operating company OR closed-end fund (`series_id == None`) actively
        // listed on ANY exchange (e.g., after NYSE -> Nasdaq transfer) must
        // never be delisted by an old exchange's Form 25.
        if !currently_listed_exchanges.is_empty() {
            return Err(Form25EvaluationReject::CurrentlyListedOnExchange);
        }
        if !is_primary_equity_class(&parsed.description_class_security) {
            return Err(Form25EvaluationReject::NonEquityClass);
        }
        if is_investment_company
            && !matches_explicit_ticker_in_text(&parsed.description_class_security, target_symbol)
        {
            return Err(Form25EvaluationReject::MultiSeriesFundUnmatched);
        }
        // Multi-class operating company under one CIK: never broadcast one
        // share class's Form 25 onto sibling classes without explicit ticker match.
        if equity_records_for_cik > 1
            && !matches_explicit_ticker_in_text(&parsed.description_class_security, target_symbol)
        {
            return Err(Form25EvaluationReject::MultiClassEquityUnmatched);
        }
    }

    let effective_delist = candidate
        .filing_date
        .checked_add_days(Days::new(FORM25_STATUTORY_EFFECTIVE_DAYS))
        .ok_or(Form25EvaluationReject::InvalidXml)?;
    let form = if candidate.form == "25-NSE" {
        FilingForm::TwentyFiveNse
    } else {
        FilingForm::TwentyFive
    };
    Ok(SecFilingLifecycleEvidence {
        cik: candidate.cik.clone(),
        symbol: Some(target_symbol.to_owned()),
        series_id: target_series_id.map(str::to_owned),
        exchange: Some(exchange.to_owned()),
        valid_from: None,
        valid_to: Some(effective_delist),
        form,
        evidence_url,
    })
}

/// Exchange labels belonging to OTC / Pink Sheets venues are never proof of a
/// national-exchange historical listing.
fn is_otc_exchange_label(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower.contains("otc")
        || lower.contains("pink")
        || lower.contains("grey")
        || lower.contains("gray")
        || lower.contains("over-the-counter")
}

const EXPLICIT_TICKER_LABEL_BLACKLIST: &[&str] = &[
    "NA",
    "NONE",
    "NULL",
    "TBD",
    "TBA",
    "NYSE",
    "NASDAQ",
    "AMEX",
    "ARCA",
    "CBOE",
    "TXSE",
    "IEX",
    "MEMX",
    "OTC",
    "OTCQB",
    "OTCQX",
    "PINK",
    "LLC",
    "INC",
    "CORP",
    "LTD",
    "USD",
    "USA",
    "ETF",
    "ADR",
    "ADS",
    "CLASS",
    "STOCK",
    "SHARE",
    "SHARES",
    "COMMON",
    "PREFERRED",
    "UNIT",
    "UNITS",
    "NOTE",
    "NOTES",
    "WARRANT",
    "WARRANTS",
    "UNKNOWN",
    "PENDING",
    "CUSIP",
    "ISIN",
    "SEDOL",
    "FIGI",
    "CIK",
    "EXCHANGE",
    "SYMBOL",
    "TICKER",
    "NOT",
    "TO",
    "UNLISTED",
    "DELISTED",
    "EXPIRED",
    "MATURED",
    "REDEEMED",
    "UNASSIGNED",
    "NIL",
    "BLANK",
    "EMPTY",
    "OMITTED",
    "VARIOUS",
    "MULTIPLE",
    "SEE",
    "BELOW",
    "ABOVE",
];

fn is_blacklisted_ticker_token(token: &str) -> bool {
    if EXPLICIT_TICKER_LABEL_BLACKLIST.contains(&token) {
        return true;
    }
    let compact: String = token
        .chars()
        .filter(|ch| *ch != '.' && *ch != '-')
        .collect();
    if EXPLICIT_TICKER_LABEL_BLACKLIST.contains(&compact.as_str()) {
        return true;
    }
    let parts: Vec<&str> = token.split(['.', '-']).collect();
    if parts.iter().any(|piece| piece.is_empty() || piece.len() > 5) {
        return true;
    }
    parts
        .iter()
        .any(|piece| piece.len() >= 2 && EXPLICIT_TICKER_LABEL_BLACKLIST.contains(&piece))
}

/// Parse an explicit `Ticker: XYZ` / `Trading Symbol: XYZ` / `Symbol: XYZ`
/// label from Form 25 `<descriptionClassSecurity>`. Returns exactly one valid
/// US symbol or fails closed (`None`).
///
/// Strictness (S2-B1 / S2-B1-R):
/// - tokens must be on the same line as the label and start with ASCII `A..=Z`,
/// - lowercase prose and digit-leading tokens are never promoted,
/// - the token must terminate the field (after optional horizontal spaces):
///   only line end, EOF, `)`, `]`, `,`, `;` or a sentence-final `.` are allowed,
///   so multi-word placeholders (`NOT APPLICABLE`, `N A`) are rejected,
/// - placeholders/exchanges/generic words are rejected by exact token,
///   dot/hyphen-stripped token (`N.A` -> `NA`) and >=2-char segment checks
///   (`NYSE-ABC` -> `NYSE`), while a one-letter class (`BRK.B`) remains valid.
fn extract_explicit_labeled_ticker(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let mut found: BTreeSet<String> = BTreeSet::new();
    for label in ["trading symbol:", "ticker:", "symbol:"] {
        let mut start = 0usize;
        while let Some(rel) = lower[start..].find(label) {
            let after_label = start + rel + label.len();
            start = after_label;
            let tail = &text[after_label..];
            let bytes = tail.as_bytes();
            let mut skip = 0usize;
            while skip < bytes.len() && matches!(bytes[skip], b' ' | b'\t') {
                skip += 1;
            }
            // Same-line only: a line break right after the label is rejected.
            if skip >= bytes.len() || matches!(bytes[skip], b'\r' | b'\n') {
                continue;
            }
            let tail = &tail[skip..];
            let bytes = tail.as_bytes();
            if !bytes.first().is_some_and(|byte| byte.is_ascii_uppercase()) {
                continue;
            }
            let mut token_len = 0usize;
            while token_len < bytes.len() {
                let byte = bytes[token_len];
                if byte.is_ascii_uppercase() || byte.is_ascii_digit() {
                    token_len += 1;
                } else if (byte == b'.' || byte == b'-')
                    && token_len > 0
                    && bytes.get(token_len + 1).is_some_and(|next| {
                        next.is_ascii_uppercase() || next.is_ascii_digit()
                    })
                {
                    token_len += 1;
                } else {
                    break;
                }
            }
            if token_len == 0 {
                continue;
            }
            // After the token, skip horizontal spaces only; the field must end
            // at EOF/newline or a closing punctuation mark, never another word.
            let mut cursor = token_len;
            while cursor < bytes.len() && matches!(bytes[cursor], b' ' | b'\t') {
                cursor += 1;
            }
            let boundary_ok = match bytes.get(cursor).copied() {
                None | Some(b'\r' | b'\n' | b')' | b']' | b',' | b';') => true,
                Some(b'.') => matches!(
                    bytes.get(cursor + 1).copied(),
                    None | Some(b'\r' | b'\n' | b')' | b']' | b',' | b';')
                ),
                _ => false,
            };
            if !boundary_ok {
                continue;
            }
            let token = &tail[..token_len];
            if !token
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_uppercase())
            {
                continue;
            }
            if is_blacklisted_ticker_token(token) {
                continue;
            }
            if let Some(normalized) = crate::us_candle_store::normalize_symbol(token) {
                if normalized == token {
                    found.insert(normalized);
                }
            }
        }
    }
    if found.len() == 1 {
        found.into_iter().next()
    } else {
        None
    }
}

/// Evaluate whether a Form `25` / `25-NSE` XML proves a historical delisting
/// for a non-current CIK. Never guesses tickers from `submissions.json`'s
/// current ticker list alone: a ticker is adopted ONLY when
/// (1) the Form 25 `<descriptionClassSecurity>` carries an explicit
///     `Ticker:` / `Trading Symbol:` / `Symbol:` label, OR
/// (2) a submissions `(ticker, exchange)` pair is non-OTC, its exchange maps to
///     the Form 25 canonical exchange, AND that ticker appears explicitly in
///     the Form 25 `<descriptionClassSecurity>` text.
/// Anything else fails closed with `HistoricalTickerUnavailable`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_historical_form25_delisting(
    candidate: &SubmissionFilingCandidate,
    xml: &str,
    tickers: &[String],
    exchanges: &[Option<String>],
    latest_listing_filing_date: Option<NaiveDate>,
    evidence_url: String,
) -> std::result::Result<Vec<HistoricalDelistingEvidence>, Form25EvaluationReject> {
    let parsed = parse_form25_xml(xml).ok_or(Form25EvaluationReject::InvalidXml)?;
    if parsed.issuer_cik != candidate.cik {
        return Err(Form25EvaluationReject::CikMismatch);
    }
    let exchange = parsed
        .canonical_exchange
        .ok_or(Form25EvaluationReject::UnmappedExchange)?;
    if within_exchange_transfer_guard(candidate.filing_date, latest_listing_filing_date) {
        return Err(Form25EvaluationReject::SupersededByExchangeTransfer);
    }
    if !is_primary_equity_class(&parsed.description_class_security) {
        return Err(Form25EvaluationReject::NonEquityClass);
    }
    let resolved_tickers: Vec<String> =
        if let Some(symbol) = extract_explicit_labeled_ticker(&parsed.description_class_security) {
            vec![symbol]
        } else {
            let matched: Vec<String> = tickers
                .iter()
                .enumerate()
                .filter_map(|(index, ticker)| {
                    let label = exchanges.get(index).and_then(|exchange| exchange.as_deref())?;
                    if is_otc_exchange_label(label) {
                        return None;
                    }
                    if map_filing_exchange(label) != Some(exchange) {
                        return None;
                    }
                    matches_explicit_ticker_in_text(&parsed.description_class_security, ticker)
                        .then(|| ticker.clone())
                })
                .collect();
            if matched.is_empty() {
                return Err(Form25EvaluationReject::HistoricalTickerUnavailable);
            }
            matched
        };
    let effective_delist = candidate
        .filing_date
        .checked_add_days(Days::new(FORM25_STATUTORY_EFFECTIVE_DAYS))
        .ok_or(Form25EvaluationReject::InvalidXml)?;
    let form = if candidate.form == "25-NSE" {
        FilingForm::TwentyFiveNse
    } else {
        FilingForm::TwentyFive
    };
    Ok(resolved_tickers
        .into_iter()
        .map(|symbol| HistoricalDelistingEvidence {
            cik: candidate.cik.clone(),
            symbol,
            exchange: exchange.to_owned(),
            valid_to: effective_delist,
            form: form.clone(),
            evidence_url: evidence_url.clone(),
        })
        .collect())
}

/// Strict Inline XBRL cover-page fallback rejection reasons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IxbrlCoverReject {
    NoCandidate,
    Ambiguous,
    ExchangeMismatch,
    NonEquity,
    ParseOrCik,
}

/// True iff the submissions payload carries any non-OTC exchange-labeled
/// ticker that maps to a supported national exchange. OTC-migrated issuers
/// (`LESLQ` / `OTC`) return false and remain eligible for the iXBRL cover
/// fallback.
pub(crate) fn has_non_otc_submissions_ticker(
    tickers: &[String],
    exchanges: &[Option<String>],
) -> bool {
    tickers.iter().enumerate().any(|(index, _ticker)| {
        exchanges
            .get(index)
            .and_then(|exchange| exchange.as_deref())
            .is_some_and(|label| {
                !is_otc_exchange_label(label) && map_ixbrl_exchange(label).is_some()
            })
    })
}

/// Map official SEC DEI `dei:SecurityExchangeName` codes and full exchange
/// names to canonical identity-map exchanges (`NAS` / `NYS` / `AMS`). Fails
/// closed for unmapped venues (`Cboe`, `BATS`, `IEX`, `MEMX`, `LTSE`, `TXSE`,
/// `MIAX`, Chicago/National/Texas venues, OTC) and mixed-exchange prose.
pub(crate) fn map_ixbrl_exchange(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let tokens: BTreeSet<&str> = lower
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect();
    const UNMAPPED_TOKENS: &[&str] = &[
        "cboe", "cboebzx", "cboebyx", "cboeedga", "cboeedgx", "bats", "iex", "iexg", "memx",
        "ltse", "txse", "miax", "chx", "nysechx", "nysenat", "bstx",
    ];
    if UNMAPPED_TOKENS.iter().any(|token| tokens.contains(token))
        || lower.contains("nasdaq texas")
        || lower.contains("nyse texas")
        || lower.contains("nyse chicago")
        || lower.contains("nyse national")
        || lower.contains("over-the-counter")
        || lower.contains("otc")
    {
        return None;
    }
    if matches!(lower.as_str(), "nyseamer" | "nysearca") {
        return Some("AMS");
    }
    if mapped_exchanges_in_text(raw).len() > 1 {
        return None;
    }
    map_filing_exchange(raw)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedIxbrlContext {
    has_typed_member: bool,
    explicit_members: BTreeSet<(String, String)>,
}

fn find_tag_end(bytes: &[u8], start_lt: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    let mut i = start_lt + 1;
    while i < bytes.len() {
        let byte = bytes[i];
        match quote {
            Some(open) if byte == open => quote = None,
            Some(_) => {}
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None if byte == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

fn parse_tag_attributes(tag: &str) -> Vec<(String, String)> {
    let bytes = tag.as_bytes();
    let mut attrs = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
            && bytes[i] != b'>'
        {
            i += 1;
        }
        let name = tag[name_start..i].to_owned();
        if name.is_empty() {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let quote = bytes[i];
                i += 1;
                let value_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                let value = tag[value_start..i].to_owned();
                if i < bytes.len() {
                    i += 1;
                }
                attrs.push((name, value));
            } else {
                let value_start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && bytes[i] != b'>'
                {
                    i += 1;
                }
                attrs.push((name, tag[value_start..i].to_owned()));
            }
        } else {
            attrs.push((name, String::new()));
        }
    }
    attrs
}

fn attr_value<'a>(attrs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn find_open_tag<'a>(
    lower: &str,
    from: usize,
    names: &[&'a str],
) -> Option<(usize, &'a str)> {
    let mut search = from;
    while let Some(rel) = lower[search..].find('<') {
        let pos = search + rel;
        let rest = &lower[pos + 1..];
        for &name in names {
            if rest.starts_with(name) {
                let next = rest.as_bytes().get(name.len()).copied();
                if next.is_some_and(|byte| {
                    byte.is_ascii_whitespace() || byte == b'>' || byte == b'/'
                }) {
                    return Some((pos, name));
                }
            }
        }
        search = pos + 1;
    }
    None
}

fn find_close_tag(lower: &str, from: usize, tag_name: &str) -> Option<(usize, usize)> {
    let needle = format!("</{tag_name}");
    let mut search = from;
    while let Some(rel) = lower[search..].find(&needle) {
        let start = search + rel;
        let after = start + needle.len();
        let rest = &lower[after..];
        let trimmed = rest.trim_start();
        if trimmed.starts_with('>') {
            let gt = after + (rest.len() - trimmed.len());
            return Some((start, gt + 1));
        }
        search = after;
    }
    None
}

fn find_matching_tag_close(
    lower: &str,
    from: usize,
    tag_name: &str,
) -> Option<(usize, usize)> {
    let open_needle = format!("<{tag_name}");
    let close_needle = format!("</{tag_name}");
    let mut depth = 0usize;
    let mut search = from;
    while let Some(rel) = lower[search..].find('<') {
        let pos = search + rel;
        let rest = &lower[pos..];
        if rest.starts_with(&close_needle) {
            let after = pos + close_needle.len();
            let rest_after = &lower[after..];
            let trimmed = rest_after.trim_start();
            if trimmed.starts_with('>') {
                let gt = after + (rest_after.len() - trimmed.len());
                if depth == 0 {
                    return Some((pos, gt + 1));
                }
                depth -= 1;
                search = gt + 1;
                continue;
            }
        } else if rest.starts_with(&open_needle) {
            let next = rest.as_bytes().get(open_needle.len()).copied();
            if next.is_some_and(|byte| {
                byte.is_ascii_whitespace() || byte == b'>' || byte == b'/'
            }) {
                if let Some(gt) = find_tag_end(lower.as_bytes(), pos) {
                    let tag_content = &lower[pos + 1..gt];
                    if !tag_content.trim_end().ends_with('/') {
                        depth += 1;
                    }
                    search = gt + 1;
                    continue;
                }
            }
        }
        search = pos + 1;
    }
    None
}

fn parse_ixbrl_context_body(body: &str) -> ParsedIxbrlContext {
    let lower = body.to_ascii_lowercase();
    let has_typed_member =
        lower.contains("<xbrldi:typedmember") || lower.contains("<typedmember");
    let mut explicit_members = BTreeSet::new();
    let mut cursor = 0usize;
    while let Some((open_pos, tag_name)) =
        find_open_tag(&lower, cursor, &["xbrldi:explicitmember", "explicitmember"])
    {
        let Some(gt) = find_tag_end(body.as_bytes(), open_pos) else {
            break;
        };
        let tag_content = &body[open_pos + 1..gt];
        let attrs = parse_tag_attributes(tag_content);
        let dimension = attr_value(&attrs, "dimension")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if tag_content.trim_end().ends_with('/') {
            explicit_members.insert((dimension, String::new()));
            cursor = gt + 1;
            continue;
        }
        match find_matching_tag_close(&lower, gt + 1, tag_name) {
            Some((close_start, close_end)) => {
                let raw_member = &body[gt + 1..close_start];
                let member = strip_html_and_normalize(raw_member).trim().to_owned();
                explicit_members.insert((dimension, member));
                cursor = close_end;
            }
            None => {
                explicit_members.insert((dimension, String::new()));
                cursor = gt + 1;
            }
        }
    }
    ParsedIxbrlContext {
        has_typed_member,
        explicit_members,
    }
}

fn parse_ixbrl_contexts(
    cleaned: &str,
    lower: &str,
) -> std::result::Result<BTreeMap<String, ParsedIxbrlContext>, IxbrlCoverReject> {
    let mut contexts: BTreeMap<String, ParsedIxbrlContext> = BTreeMap::new();
    let mut cursor = 0usize;
    while let Some((open_pos, tag_name)) =
        find_open_tag(lower, cursor, &["xbrli:context", "context"])
    {
        let Some(gt) = find_tag_end(cleaned.as_bytes(), open_pos) else {
            return Err(IxbrlCoverReject::ParseOrCik);
        };
        let tag_content = &cleaned[open_pos + 1..gt];
        if tag_content.trim_end().ends_with('/') {
            cursor = gt + 1;
            continue;
        }
        let attrs = parse_tag_attributes(tag_content);
        let id = attr_value(&attrs, "id").map(str::trim).unwrap_or("");
        let Some((close_start, close_end)) = find_close_tag(lower, gt + 1, tag_name) else {
            return Err(IxbrlCoverReject::ParseOrCik);
        };
        let body = &cleaned[gt + 1..close_start];
        let parsed = parse_ixbrl_context_body(body);
        if !id.is_empty() {
            let conflicting = contexts
                .get(id)
                .is_some_and(|existing| existing != &parsed);
            if conflicting {
                return Err(IxbrlCoverReject::Ambiguous);
            }
            contexts.entry(id.to_owned()).or_insert(parsed);
        }
        cursor = close_end;
    }
    Ok(contexts)
}

/// Strict fail-closed Inline XBRL cover-page ticker extraction. Fails closed on
/// axis mixing, typed/duplicate-collision contexts, partial triples, multiple
/// primary-equity classes, exchange mismatch/unmapped venues, non-equity rows,
/// missing contexts, and CIK mismatch.
pub(crate) fn extract_ixbrl_cover_ticker(
    expected_cik: &str,
    expected_exchange: &str,
    html: &str,
) -> std::result::Result<String, IxbrlCoverReject> {
    let cleaned = strip_xml_comments(html);
    let lower = cleaned.to_ascii_lowercase();
    let contexts = parse_ixbrl_contexts(&cleaned, &lower)?;
    let expected_cik = pad_cik(expected_cik).ok_or(IxbrlCoverReject::ParseOrCik)?;

    let mut ciks: Vec<String> = Vec::new();
    let mut symbols_by_ctx: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut exchanges_by_ctx: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut titles_by_ctx: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut no_symbol_flags_by_ctx: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    let mut cursor = 0usize;
    while let Some((open_pos, tag_name)) = find_open_tag(&lower, cursor, &["ix:nonnumeric"]) {
        let Some(gt) = find_tag_end(cleaned.as_bytes(), open_pos) else {
            return Err(IxbrlCoverReject::ParseOrCik);
        };
        let tag_content = &cleaned[open_pos + 1..gt];
        if tag_content.trim_end().ends_with('/') {
            cursor = gt + 1;
            continue;
        }
        let attrs = parse_tag_attributes(tag_content);
        let concept = attr_value(&attrs, "name")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let is_target_concept = matches!(
            concept.as_str(),
            "dei:entitycentralindexkey"
                | "dei:tradingsymbol"
                | "dei:securityexchangename"
                | "dei:security12btitle"
                | "dei:notradingsymbolflag"
        );
        if !is_target_concept {
            // Step into non-target wrapper `<ix:nonNumeric>` blocks (e.g.
            // `us-gaap:*TextBlock`) so nested DEI cover tags are never skipped.
            cursor = gt + 1;
            continue;
        }
        let context_ref = attr_value(&attrs, "contextRef")
            .unwrap_or("")
            .trim()
            .to_owned();
        let Some((close_start, close_end)) =
            find_matching_tag_close(&lower, gt + 1, tag_name)
        else {
            return Err(IxbrlCoverReject::ParseOrCik);
        };
        let value = strip_html_and_normalize(&cleaned[gt + 1..close_start])
            .trim()
            .to_owned();
        cursor = close_end;
        match concept.as_str() {
            "dei:entitycentralindexkey" => ciks.push(value),
            "dei:tradingsymbol" => {
                symbols_by_ctx
                    .entry(context_ref)
                    .or_default()
                    .insert(value);
            }
            "dei:securityexchangename" => {
                exchanges_by_ctx
                    .entry(context_ref)
                    .or_default()
                    .insert(value);
            }
            "dei:security12btitle" => {
                titles_by_ctx
                    .entry(context_ref)
                    .or_default()
                    .insert(value);
            }
            "dei:notradingsymbolflag" => {
                no_symbol_flags_by_ctx
                    .entry(context_ref)
                    .or_default()
                    .insert(value);
            }
            _ => {}
        }
    }

    for raw_cik in &ciks {
        let padded = pad_cik(raw_cik).ok_or(IxbrlCoverReject::ParseOrCik)?;
        if padded != expected_cik {
            return Err(IxbrlCoverReject::ParseOrCik);
        }
    }

    if symbols_by_ctx.is_empty() && exchanges_by_ctx.is_empty() && titles_by_ctx.is_empty() {
        return Err(IxbrlCoverReject::ParseOrCik);
    }
    let mut referenced_contexts: BTreeSet<String> = BTreeSet::new();
    referenced_contexts.extend(symbols_by_ctx.keys().cloned());
    referenced_contexts.extend(exchanges_by_ctx.keys().cloned());
    referenced_contexts.extend(titles_by_ctx.keys().cloned());
    referenced_contexts.extend(no_symbol_flags_by_ctx.keys().cloned());
    for context_ref in &referenced_contexts {
        if context_ref.is_empty() || !contexts.contains_key(context_ref) {
            return Err(IxbrlCoverReject::ParseOrCik);
        }
        if contexts
            .get(context_ref)
            .is_some_and(|context| context.has_typed_member)
        {
            return Err(IxbrlCoverReject::Ambiguous);
        }
    }
    let mut triple_contexts: BTreeSet<&str> = BTreeSet::new();
    for context_ref in symbols_by_ctx
        .keys()
        .chain(exchanges_by_ctx.keys())
        .chain(titles_by_ctx.keys())
    {
        triple_contexts.insert(context_ref.as_str());
    }
    let mut saw_dimensionless = false;
    let mut saw_dimensional = false;
    for context_ref in &triple_contexts {
        let Some(context) = contexts.get(*context_ref) else {
            continue;
        };
        if context.explicit_members.is_empty() {
            saw_dimensionless = true;
        } else {
            saw_dimensional = true;
        }
    }
    if saw_dimensionless && saw_dimensional {
        return Err(IxbrlCoverReject::Ambiguous);
    }

    let mut validated: Vec<(String, String, String, String)> = Vec::new();
    let mut saw_non_equity_no_symbol = false;
    for context_ref in &referenced_contexts {
        let flag_true = no_symbol_flags_by_ctx
            .get(context_ref)
            .is_some_and(|values| {
                values
                    .iter()
                    .any(|value| value.trim().eq_ignore_ascii_case("true"))
            });
        let symbol_values = symbols_by_ctx.get(context_ref);
        let exchange_values = exchanges_by_ctx.get(context_ref);
        let title_values = titles_by_ctx.get(context_ref);
        if flag_true {
            if symbol_values
                .is_some_and(|values| values.iter().any(|value| !value.trim().is_empty()))
            {
                return Err(IxbrlCoverReject::Ambiguous);
            }
            continue;
        }
        let has_any =
            symbol_values.is_some() || exchange_values.is_some() || title_values.is_some();
        if !has_any {
            continue;
        }
        let nonempty = |values: Option<&BTreeSet<String>>| -> Vec<String> {
            values
                .into_iter()
                .flat_map(|set| set.iter())
                .filter(|value| !value.trim().is_empty())
                .map(|value| value.trim().to_owned())
                .collect()
        };
        let symbols = nonempty(symbol_values);
        let exchanges = nonempty(exchange_values);
        let titles = nonempty(title_values);
        if symbols.len() > 1 || exchanges.len() > 1 || titles.len() > 1 {
            return Err(IxbrlCoverReject::Ambiguous);
        }
        // Exchange-listed corporate debt/notes often omit `dei:TradingSymbol`
        // without setting `NoTradingSymbolFlag`. Skip unambiguously non-equity
        // rows without aborting a valid Common Stock row in the same table.
        if symbols.is_empty()
            && titles.len() == 1
            && exchanges.len() <= 1
            && !is_primary_equity_class(&titles[0])
        {
            saw_non_equity_no_symbol = true;
            continue;
        }
        if symbols.len() != 1 || exchanges.len() != 1 || titles.len() != 1 {
            return Err(IxbrlCoverReject::Ambiguous);
        }
        validated.push((
            context_ref.clone(),
            symbols[0].clone(),
            exchanges[0].clone(),
            titles[0].clone(),
        ));
    }

    let mut by_dimension: BTreeMap<BTreeSet<(String, String)>, (String, String, String)> =
        BTreeMap::new();
    for (context_ref, symbol_raw, exchange_raw, title_raw) in &validated {
        let Some(context) = contexts.get(context_ref) else {
            return Err(IxbrlCoverReject::ParseOrCik);
        };
        let existing = by_dimension.get(&context.explicit_members).cloned();
        if let Some((existing_symbol, existing_exchange, existing_title)) = existing {
            if existing_symbol.as_str() != symbol_raw.as_str()
                || existing_exchange.as_str() != exchange_raw.as_str()
                || existing_title.as_str() != title_raw.as_str()
            {
                return Err(IxbrlCoverReject::Ambiguous);
            }
        } else {
            by_dimension.insert(
                context.explicit_members.clone(),
                (
                    symbol_raw.clone(),
                    exchange_raw.clone(),
                    title_raw.clone(),
                ),
            );
        }
    }

    let mut matched_symbols: BTreeSet<String> = BTreeSet::new();
    let mut saw_exchange_mismatch = false;
    let mut saw_non_equity = saw_non_equity_no_symbol;
    for (_context_ref, symbol_raw, exchange_raw, title_raw) in validated {
        let mapped = map_ixbrl_exchange(&exchange_raw);
        if !matches!(mapped, Some(mapped_exchange) if mapped_exchange == expected_exchange) {
            saw_exchange_mismatch = true;
            continue;
        }
        if !is_primary_equity_class(&title_raw) {
            saw_non_equity = true;
            continue;
        }
        let trimmed = symbol_raw.trim();
        let upper = trimmed.to_ascii_uppercase();
        if trimmed.is_empty()
            || trimmed != upper.as_str()
            || !matches!(trimmed.as_bytes().first().copied(), Some(b'A'..=b'Z'))
            || is_blacklisted_ticker_token(trimmed)
        {
            return Err(IxbrlCoverReject::ParseOrCik);
        }
        let Some(normalized) = crate::us_candle_store::normalize_symbol(trimmed) else {
            return Err(IxbrlCoverReject::ParseOrCik);
        };
        if normalized != trimmed {
            return Err(IxbrlCoverReject::ParseOrCik);
        }
        matched_symbols.insert(normalized);
    }

    if matched_symbols.len() > 1 {
        return Err(IxbrlCoverReject::Ambiguous);
    }
    if let Some(symbol) = matched_symbols.into_iter().next() {
        return Ok(symbol);
    }
    if saw_non_equity {
        Err(IxbrlCoverReject::NonEquity)
    } else if saw_exchange_mismatch {
        Err(IxbrlCoverReject::ExchangeMismatch)
    } else {
        Err(IxbrlCoverReject::ParseOrCik)
    }
}

/// Re-validate a historical Form 25-NSE XML and verify the pre-delisting iXBRL
/// cover ticker, returning a `HistoricalDelistingEvidence` effective 10 days
/// after the Form 25 filing date.
pub(crate) fn evaluate_historical_form25_with_ixbrl_cover(
    candidate: &SubmissionFilingCandidate,
    form25_xml: &str,
    latest_listing_filing_date: Option<NaiveDate>,
    ixbrl_html: &str,
    evidence_url: String,
) -> std::result::Result<HistoricalDelistingEvidence, IxbrlCoverReject> {
    let parsed = parse_form25_xml(form25_xml).ok_or(IxbrlCoverReject::ParseOrCik)?;
    if parsed.issuer_cik != candidate.cik {
        return Err(IxbrlCoverReject::ParseOrCik);
    }
    let exchange = parsed
        .canonical_exchange
        .ok_or(IxbrlCoverReject::ExchangeMismatch)?;
    if within_exchange_transfer_guard(candidate.filing_date, latest_listing_filing_date) {
        return Err(IxbrlCoverReject::ExchangeMismatch);
    }
    if !is_primary_equity_class(&parsed.description_class_security) {
        return Err(IxbrlCoverReject::NonEquity);
    }
    let symbol = extract_ixbrl_cover_ticker(&candidate.cik, exchange, ixbrl_html)?;
    let effective_delist = candidate
        .filing_date
        .checked_add_days(Days::new(FORM25_STATUTORY_EFFECTIVE_DAYS))
        .ok_or(IxbrlCoverReject::ParseOrCik)?;
    let form = if candidate.form == "25-NSE" {
        FilingForm::TwentyFiveNse
    } else {
        FilingForm::TwentyFive
    };
    Ok(HistoricalDelistingEvidence {
        cik: candidate.cik.clone(),
        symbol,
        exchange: exchange.to_owned(),
        valid_to: effective_delist,
        form,
        evidence_url,
    })
}

/// Case-insensitive whole-word / whole-phrase ASCII boundary check so short
/// security terms (`unit`, `note`, `bond`, `right`) never collide with prose
/// words like `united states`, `footnote`, or `copyright`.
fn contains_ascii_word(lower_haystack: &str, lower_needle: &str) -> bool {
    let bytes = lower_haystack.as_bytes();
    let needle = lower_needle.as_bytes();
    if needle.is_empty() || bytes.len() < needle.len() {
        return false;
    }
    let mut start = 0usize;
    while let Some(rel) = lower_haystack[start..].find(lower_needle) {
        let pos = start + rel;
        let left_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
        let end = pos + needle.len();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

/// Strictly distinguishes primary common equity classes in Form 25-NSE
/// `<descriptionClassSecurity>` from debt notes, warrants, rights, SPAC units,
/// preferred shares, and preferred depositary shares.
pub(crate) fn is_primary_equity_class(description: &str) -> bool {
    let lower = description.to_ascii_lowercase();
    if lower.contains('%') {
        return false;
    }
    const HARD_NON_EQUITY_WORDS: &[&str] = &[
        "note",
        "notes",
        "debenture",
        "debentures",
        "bond",
        "bonds",
        "warrant",
        "warrants",
        "right",
        "rights",
        "preferred",
        "preference",
        "senior",
        "subordinated",
        "convertible",
        "fixed rate",
        "floating rate",
        "medium-term",
        "trust preferred",
        "junior",
        "purchase contract",
        "purchase contracts",
    ];
    if HARD_NON_EQUITY_WORDS
        .iter()
        .any(|w| contains_ascii_word(&lower, w))
        || lower.contains("due 19")
        || lower.contains("due 20")
    {
        return false;
    }
    // Check ADS / ADR / MLP common units before blocking SPAC "unit" or preferred
    // "depositary share" descriptions.
    if lower.contains("american depositary share") || lower.contains("american depositary receipt")
    {
        return true;
    }
    if lower.contains("depositary share") || lower.contains("deposit share") {
        return false;
    }
    if contains_ascii_word(&lower, "common unit") || contains_ascii_word(&lower, "common units") {
        return true;
    }
    if contains_ascii_word(&lower, "unit") || contains_ascii_word(&lower, "units") {
        return false;
    }
    const PRIMARY_EQUITY_MARKERS: &[&str] = &[
        "common stock",
        "common share",
        "ordinary share",
        "capital stock",
        "shares of beneficial interest",
    ];
    PRIMARY_EQUITY_MARKERS.iter().any(|m| lower.contains(m))
}

/// Equity cover-page check for Form `8-A12B` / non-PDF `CERT` filings.
/// Uses ASCII word boundaries so standard EDGAR headers ("UNITED STATES
/// SECURITIES AND EXCHANGE COMMISSION") or boilerplate ("voting rights",
/// "footnote") do not false-reject genuine common-equity filings, while still
/// blocking debt, preferred, warrant, poison-pill purchase-right, and SPAC unit
/// registrations.
fn is_primary_equity_cover(cover: &str) -> bool {
    let lower = cover.to_ascii_lowercase();
    if lower.contains('%') {
        return false;
    }
    const NON_EQUITY_COVER_TERMS: &[&str] = &[
        "debenture",
        "debentures",
        "warrant",
        "warrants",
        "preferred",
        "preference",
        "purchase right",
        "purchase rights",
        "subscription right",
        "subscription rights",
        "senior note",
        "senior notes",
        "subordinated note",
        "subordinated notes",
        "convertible note",
        "convertible notes",
        "medium-term note",
        "medium-term notes",
        "promissory note",
        "promissory notes",
        "fixed rate",
        "floating rate",
        "trust preferred",
        "purchase contract",
        "purchase contracts",
    ];
    if NON_EQUITY_COVER_TERMS
        .iter()
        .any(|w| contains_ascii_word(&lower, w))
        || lower.contains("due 19")
        || lower.contains("due 20")
    {
        return false;
    }
    if lower.contains("american depositary share") || lower.contains("american depositary receipt")
    {
        return true;
    }
    if lower.contains("depositary share") || lower.contains("deposit share") {
        return false;
    }
    if contains_ascii_word(&lower, "common unit") || contains_ascii_word(&lower, "common units") {
        return true;
    }
    if contains_ascii_word(&lower, "unit") || contains_ascii_word(&lower, "units") {
        return false;
    }
    const PRIMARY_EQUITY_MARKERS: &[&str] = &[
        "common stock",
        "common share",
        "ordinary share",
        "capital stock",
        "shares of beneficial interest",
    ];
    PRIMARY_EQUITY_MARKERS.iter().any(|m| lower.contains(m))
}

/// Collect every distinct canonical exchange (`NAS` / `AMS` / `NYS`) explicitly
/// referenced in a free-text sentence. Unlike `map_filing_exchange` (which
/// classifies a single exchange entity name), this detects mixed-exchange
/// transfer sentences (e.g., `"cease on Nasdaq and commence on NYSE Arca"`) so
/// `extract_explicit_first_trading_date` fails closed instead of attributing a
/// transfer date to the first matching venue.
fn mapped_exchanges_in_text(text: &str) -> BTreeSet<&'static str> {
    let lower = text.to_ascii_lowercase();
    let mut found = BTreeSet::new();
    if lower.is_empty() {
        return found;
    }
    let nasdaq_scrubbed = if lower.contains("nasdaq texas") {
        lower.replace("nasdaq texas", " ")
    } else {
        lower.clone()
    };
    if nasdaq_scrubbed.contains("nasdaq") {
        found.insert("NAS");
    }
    if lower.contains("nyse american")
        || lower.contains("nyse mkt")
        || lower.contains("nyse amex")
        || lower.contains("nyse alternext")
        || lower.contains("nyse arca")
        || contains_ascii_word(&lower, "arca")
        || lower.contains("american stock exchange")
        || contains_ascii_word(&lower, "amex")
    {
        found.insert("AMS");
    }
    // Strip compound "nyse <other>" venue names before checking standalone
    // "nyse" so "NYSE Arca" / "NYSE American" / "NYSE Amex" / "NYSE Texas"
    // never also match NYS.
    let mut nyse_scrubbed = lower;
    for compound in [
        "nyse american",
        "nyse mkt",
        "nyse amex",
        "nyse alternext",
        "nyse arca",
        "nyse chicago",
        "nyse texas",
        "nyse national",
    ] {
        if nyse_scrubbed.contains(compound) {
            nyse_scrubbed = nyse_scrubbed.replace(compound, " ");
        }
    }
    if contains_ascii_word(&nyse_scrubbed, "nyse")
        || nyse_scrubbed.contains("new york stock exchange")
    {
        found.insert("NYS");
    }
    found
}

fn mentions_unmapped_exchange(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if contains_ascii_word(&lower, "cboe")
        || contains_ascii_word(&lower, "bats")
        || contains_ascii_word(&lower, "iex")
        || contains_ascii_word(&lower, "txse")
        || contains_ascii_word(&lower, "memx")
        || contains_ascii_word(&lower, "miax")
        || contains_ascii_word(&lower, "ltse")
        || lower.contains("nyse chicago")
        || lower.contains("nyse texas")
        || lower.contains("nyse national")
        || lower.contains("nasdaq texas")
        || contains_ascii_word(&lower, "otc")
        || lower.contains("over-the-counter")
    {
        return true;
    }
    // General fail-closed guard: after scrubbing all known mapped exchanges
    // and standard SEC statute phrases, any remaining "exchange" or
    // "stock market" reference indicates an unmapped venue (e.g., Texas Stock
    // Exchange, Investors Exchange, Long-Term Stock Exchange, Chicago Stock
    // Exchange) and must fail closed instead of inheriting `expected_exchange`.
    let mut scrubbed = lower;
    for allowed in [
        "securities and exchange commission",
        "securities exchange act",
        "exchange act",
        "nasdaq global select market",
        "nasdaq global market",
        "nasdaq capital market",
        "nasdaq stock market",
        "new york stock exchange",
        "american stock exchange",
        "nyse american exchange",
        "nyse mkt exchange",
        "nyse amex exchange",
        "nyse alternext exchange",
        "nyse arca equities exchange",
        "nyse arca exchange",
        "nyse american",
        "nyse mkt",
        "nyse amex",
        "nyse alternext",
        "nyse arca",
    ] {
        if scrubbed.contains(allowed) {
            scrubbed = scrubbed.replace(allowed, " ");
        }
    }
    contains_ascii_word(&scrubbed, "exchange") || scrubbed.contains("stock market")
}

/// Case-sensitive explicit ticker match requiring symbol/ticker context or
/// delimited uppercase token (e.g., `(SPCX)`, `"SPCX"`, `symbol: SPCX`,
/// `ticker: SPCX`). Prevents ordinary English words (`on`, `it`, `for`, `all`,
/// `core`, `bond`, `us`, `ai`, `ig`) from ever false-matching.
pub(crate) fn matches_explicit_ticker_in_text(text: &str, symbol: &str) -> bool {
    let sym = symbol.trim();
    if sym.len() < 2 || !sym.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'.' || b == b'-') {
        return false;
    }
    let bytes = text.as_bytes();
    let needle = sym.as_bytes();
    for pos in 0..=bytes.len().saturating_sub(needle.len()) {
        if &bytes[pos..pos + needle.len()] != needle {
            continue;
        }
        let left_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
        let right_ok =
            pos + needle.len() == bytes.len() || !bytes[pos + needle.len()].is_ascii_alphanumeric();
        if !left_ok || !right_ok {
            continue;
        }
        // Case 1: enclosed in parentheses or quotes, e.g. "(SPCX)" or "\"SPCX\"".
        let left_ch = pos.checked_sub(1).map(|i| bytes[i]);
        let right_ch = bytes.get(pos + needle.len()).copied();
        if matches!(
            (left_ch, right_ch),
            (Some(b'('), Some(b')'))
                | (Some(b'"'), Some(b'"'))
                | (Some(b'\''), Some(b'\''))
                | (Some(b'['), Some(b']'))
        ) {
            return true;
        }
        // Case 2: preceded within ~48 bytes by explicit "symbol" or "ticker" label.
        // Align to a valid UTF-8 char boundary so multi-byte EDGAR punctuation
        // (e.g., `§`, `—`, smart quotes, NBSP) never panics.
        let ctx_start = text.ceil_char_boundary(pos.saturating_sub(48));
        let ctx = text[ctx_start..pos].to_ascii_lowercase();
        if ctx.contains("symbol") || ctx.contains("ticker") {
            return true;
        }
    }
    false
}

/// Extract an explicitly stated exchange first trading date from a non-PDF
/// `8-A12B` or `CERT` document.
///
/// Strict no-guessing policy:
/// - PDF documents return `Err(PdfNotParsed)`.
/// - Operating equities require primary common-equity wording in the cover/title
///   (blocks debt/preferred/warrant/poison-pill 8-A12B contamination).
/// - Plain filing dates are NEVER substituted for first trading dates.
/// - Ticker reference must be case-sensitive & explicit (never lowercase prose).
/// - Ambiguous (multiple distinct) or out-of-window dates fail closed.
pub(crate) fn extract_explicit_first_trading_date(
    primary_document: &str,
    raw_bytes: &[u8],
    filing_date: NaiveDate,
    expected_symbol: Option<&str>,
    expected_exchange: Option<&str>,
    is_equity: bool,
) -> std::result::Result<ExplicitFirstTradingDate, FirstTradingDateSkip> {
    if is_pdf_document(primary_document, raw_bytes) {
        return Err(FirstTradingDateSkip::PdfNotParsed);
    }
    let raw_text = String::from_utf8_lossy(raw_bytes);
    let plain = strip_html_and_normalize(&raw_text);

    if is_equity {
        let cover_end = plain.floor_char_boundary(plain.len().min(4_000));
        if !is_primary_equity_cover(&plain[..cover_end]) {
            return Err(FirstTradingDateSkip::NonEquityCover);
        }
    }

    if let Some(sym) = expected_symbol {
        if !matches_explicit_ticker_in_text(&plain, sym) {
            return Err(FirstTradingDateSkip::SymbolNotReferenced);
        }
    }

    static TRADING_DATE_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(?:(?:expected\s+to\s+|will\s+|scheduled\s+to\s+)?(?:commence|begin)\s+trading[^.;\n]{0,120}?(?:on|effective)(?:\s+or\s+about)?\s+|first\s+day\s+of\s+trading[^.;\n]{0,60}?(?:is|will\s+be|was|on)\s+|trading[^.;\n]{0,80}?(?:commenced|began|will\s+commence|will\s+begin)[^.;\n]{0,80}?on\s+)(January|February|March|April|May|June|July|August|September|October|November|December)\s+([0-3]?\d),\s+((?:19|20)\d{2})",
        )
        .expect("valid explicit first trading date regex")
    });

    let mut found = BTreeSet::new();
    let mut matched_exchanges = BTreeSet::new();
    for caps in TRADING_DATE_RE.captures_iter(&plain) {
        let (Some(full), Some(month), Some(day), Some(year)) = (
            caps.get_group(0),
            caps.get_group(1),
            caps.get_group(2),
            caps.get_group(3),
        ) else {
            continue;
        };
        let month_str = &plain[month.start..month.end];
        let day_str = &plain[day.start..day.end];
        let year_str = &plain[year.start..year.end];
        if let Some(date) = parse_english_date(month_str, day_str, year_str) {
            let sentence = &plain[full.start..full.end];
            if mentions_unmapped_exchange(sentence) {
                return Err(FirstTradingDateSkip::ExchangeMismatch);
            }
            let sentence_exchanges = mapped_exchanges_in_text(sentence);
            if sentence_exchanges.len() > 1 {
                return Err(FirstTradingDateSkip::ExchangeMismatch);
            }
            found.insert(date);
            matched_exchanges.extend(sentence_exchanges);
        }
    }

    if found.is_empty() {
        return Err(FirstTradingDateSkip::NoExplicitDateStated);
    }
    if found.len() > 1 {
        return Err(FirstTradingDateSkip::AmbiguousMultipleDates);
    }
    let date = *found.iter().next().unwrap();
    let min_date = filing_date
        .checked_sub_days(Days::new(14))
        .unwrap_or(filing_date);
    let max_date = filing_date
        .checked_add_days(Days::new(60))
        .unwrap_or(filing_date);
    if date < min_date || date > max_date {
        return Err(FirstTradingDateSkip::OutOfFilingWindow);
    }
    if matched_exchanges.len() > 1 {
        return Err(FirstTradingDateSkip::ExchangeMismatch);
    }
    let detected_exchange = matched_exchanges.into_iter().next();
    if let (Some(exp), Some(det)) = (expected_exchange, detected_exchange) {
        if exp != det {
            return Err(FirstTradingDateSkip::ExchangeMismatch);
        }
    }
    Ok(ExplicitFirstTradingDate {
        date,
        exchange: detected_exchange,
    })
}

fn parse_english_date(month: &str, day: &str, year: &str) -> Option<NaiveDate> {
    let m = match month.to_ascii_lowercase().as_str() {
        "january" => 1,
        "february" => 2,
        "march" => 3,
        "april" => 4,
        "may" => 5,
        "june" => 6,
        "july" => 7,
        "august" => 8,
        "september" => 9,
        "october" => 10,
        "november" => 11,
        "december" => 12,
        _ => return None,
    };
    let d: u32 = day.parse().ok()?;
    let y: i32 = year.parse().ok()?;
    NaiveDate::from_ymd_opt(y, m, d)
}

fn strip_xml_comments(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start + 4..].find("-->") {
            Some(end) => rest = &rest[start + 4 + end + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// Extract inner body of `<tag>` or `<tag attr="...">` up to `</tag>`.
fn xml_tag_body<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open_prefix = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut search_from = 0usize;
    while let Some(rel) = xml[search_from..].find(&open_prefix) {
        let pos = search_from + rel;
        let after = pos + open_prefix.len();
        let next = xml.as_bytes().get(after).copied()?;
        if next == b'>' || next.is_ascii_whitespace() {
            let gt = xml[after..].find('>')? + after;
            let body_start = gt + 1;
            let body_end = xml[body_start..].find(&close)? + body_start;
            return Some(&xml[body_start..body_end]);
        }
        search_from = after;
    }
    None
}

fn pad_cik(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u64 = trimmed.parse().ok()?;
    (1..=9_999_999_999)
        .contains(&n)
        .then(|| format!("{n:010}"))
}

fn decode_entities(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&#160;", " ")
        .replace("&#8220;", "\"")
        .replace("&#8221;", "\"")
        .replace("&ldquo;", "\"")
        .replace("&rdquo;", "\"")
        .replace("&#8217;", "'")
}

fn strip_html_and_normalize(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(65_536));
    let mut in_tag = false;
    for ch in raw.chars() {
        match ch {
            '<' => {
                in_tag = true;
                out.push(' ');
            }
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    let decoded = decode_entities(&out);
    let mut normalized = String::with_capacity(decoded.len());
    let mut prev_ws = false;
    for ch in decoded.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                normalized.push(' ');
                prev_ws = true;
            }
        } else {
            normalized.push(ch);
            prev_ws = false;
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::DeflateEncoder, Compression};
    use std::io::Write;

    fn build_zip(entries: &[(&str, &[u8], bool)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, data, deflate) in entries {
            let offset = out.len() as u32;
            let (method, payload) = if deflate {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
                enc.write_all(data).unwrap();
                (8u16, enc.finish().unwrap())
            } else {
                (0u16, data.to_vec())
            };
            let comp_len = payload.len() as u32;
            let uncomp_len = data.len() as u32;
            let name_bytes = name.as_bytes();
            let name_len = name_bytes.len() as u16;
            let mut crc = flate2::Crc::new();
            crc.update(data);
            let crc = crc.sum();
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&comp_len.to_le_bytes());
            out.extend_from_slice(&uncomp_len.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&payload);
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&comp_len.to_le_bytes());
            cd.extend_from_slice(&uncomp_len.to_le_bytes());
            cd.extend_from_slice(&name_len.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&offset.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }
        let cd_offset = out.len() as u32;
        let cd_size = cd.len() as u32;
        let count = entries.len() as u16;
        out.extend_from_slice(&cd);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn sample_form25_xml(cik: &str, exchange: &str, desc: &str) -> String {
        format!(
            r#"<?xml version="1.0"?>
<!-- sample comment -->
<notificationOfRemoval xmlns="urn:example">
  <schemaVersion>X0203</schemaVersion>
  <exchange>
    <cik>0001354457</cik>
    <entityName>{exchange}</entityName>
  </exchange>
  <issuer id="1">
    <cik>{cik}</cik>
    <entityName>Example Corp</entityName>
  </issuer>
  <descriptionClassSecurity>{desc}</descriptionClassSecurity>
  <ruleProvision>17 CFR 240.12d2-2(b)</ruleProvision>
  <signatureData>
    <signatureDate>2024-05-01</signatureDate>
  </signatureData>
</notificationOfRemoval>"#
        )
    }

    #[test]
    fn form25_accepts_common_stock_ads_common_units_and_computes_10_day_valid_to() {
        let cand = SubmissionFilingCandidate {
            cik: "0001738177".into(),
            form: "25-NSE".into(),
            filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap(),
            accession_number: "0001354457-24-000111".into(),
            primary_document: "primary_doc.xml".into(),
            primary_doc_description: String::new(),
        };
        for desc in [
            "Common Stock, par value $0.001 per share",
            "American Depositary Shares, each representing one Ordinary Share",
            "Common Units representing limited partner interests",
        ] {
            let xml = sample_form25_xml("0001738177", "Nasdaq Stock Market LLC", desc);
            let ev = evaluate_form25_delisting(
                &cand,
                &xml,
                "OLDX",
                None,
                false,
                1,
                None,
                &BTreeSet::new(),
                false,
                "https://example.invalid/25nse.xml".into(),
            )
            .unwrap_or_else(|e| panic!("expected acceptance for {desc}: {e:?}"));
            assert_eq!(ev.valid_from, None);
            assert_eq!(ev.valid_to, Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap()));
            assert_eq!(ev.exchange.as_deref(), Some("NAS"));
            assert_eq!(ev.form, FilingForm::TwentyFiveNse);
        }
    }

    #[test]
    fn form25_rejects_debt_warrants_preferred_and_multi_series_or_multi_class_siblings() {
        let cand = SubmissionFilingCandidate {
            cik: "0000320193".into(),
            form: "25-NSE".into(),
            filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap(),
            accession_number: "0001354457-24-000222".into(),
            primary_document: "primary_doc.xml".into(),
            primary_doc_description: String::new(),
        };
        for desc in [
            "3.850% Notes due 2043",
            "Redeemable Warrants, each whole warrant exercisable for one share of Common Stock",
            "6.00% Series A Preferred Stock",
            "Depositary Shares, each representing 1/1000th of a Preferred Share",
            "Units, each consisting of one share of Common Stock and one-half Warrant",
            "5.25% Senior Subordinated Debentures due 2030",
        ] {
            let xml = sample_form25_xml("0000320193", "New York Stock Exchange LLC", desc);
            let err = evaluate_form25_delisting(
                &cand,
                &xml,
                "AAPL",
                None,
                false,
                1,
                None,
                &BTreeSet::new(),
                false,
                "https://example.invalid/debt25.xml".into(),
            )
            .unwrap_err();
            assert_eq!(err, Form25EvaluationReject::NonEquityClass, "desc={desc}");
        }

        // Multi-series trust sibling protection (audit M-1: even English word tickers like CORE/IG
        // must NOT match an unrelated ETF name like "Alpha Core Bond ETF" or "Foo IG Corporate Bond ETF").
        let fund_cand = SubmissionFilingCandidate {
            cik: "0001592900".into(),
            form: "25-NSE".into(),
            filing_date: NaiveDate::from_ymd_opt(2026, 8, 19).unwrap(),
            accession_number: "0001143362-26-000314".into(),
            primary_document: "primary_doc.xml".into(),
            primary_doc_description: String::new(),
        };
        let xml = sample_form25_xml(
            "0001592900",
            "Nasdaq Stock Market LLC",
            "Foo IG Core Bond ETF",
        );
        for sibling in ["IG", "CORE", "BOND", "QQAI"] {
            let err = evaluate_form25_delisting(
                &fund_cand,
                &xml,
                sibling,
                Some("S000086881"),
                true,
                1,
                None,
                &BTreeSet::new(),
                false,
                "https://example.invalid/etf25.xml".into(),
            )
            .unwrap_err();
            assert_eq!(err, Form25EvaluationReject::MultiSeriesFundUnmatched, "sibling={sibling}");
        }

        // Multi-class operating company protection (2 equities under same CIK).
        let mc_xml = sample_form25_xml("0000320193", "New York Stock Exchange LLC", "Class B Common Stock");
        assert_eq!(
            evaluate_form25_delisting(
                &cand,
                &mc_xml,
                "FOOA",
                None,
                false,
                2,
                None,
                &BTreeSet::new(),
                false,
                "https://example.invalid/mc.xml".into(),
            )
            .unwrap_err(),
            Form25EvaluationReject::MultiClassEquityUnmatched
        );

        // Audit R2-m2: Closed-end fund (`is_investment_company == true, series_id == None`)
        // must STILL enforce `currently_listed_exchanges` AND `is_primary_equity_class`.
        let cef_pref_xml = sample_form25_xml(
            "0000320193",
            "New York Stock Exchange LLC",
            "6.25% Term Preferred Shares (BGH)",
        );
        assert_eq!(
            evaluate_form25_delisting(
                &cand,
                &cef_pref_xml,
                "BGH",
                None,
                true,
                1,
                None,
                &BTreeSet::new(),
                false,
                "https://example.invalid/cef-pref.xml".into(),
            )
            .unwrap_err(),
            Form25EvaluationReject::NonEquityClass
        );
        let cef_common_xml = sample_form25_xml(
            "0000320193",
            "New York Stock Exchange LLC",
            "Common Shares of Beneficial Interest (BGH)",
        );
        assert_eq!(
            evaluate_form25_delisting(
                &cand,
                &cef_common_xml,
                "BGH",
                None,
                true,
                1,
                None,
                &BTreeSet::from(["NYS".to_owned()]),
                false,
                "https://example.invalid/cef-active.xml".into(),
            )
            .unwrap_err(),
            Form25EvaluationReject::CurrentlyListedOnExchange
        );
        assert!(evaluate_form25_delisting(
            &cand,
            &cef_common_xml,
            "BGH",
            None,
            true,
            1,
            None,
            &BTreeSet::new(),
            false,
            "https://example.invalid/cef-delist.xml".into(),
        )
        .is_ok());
    }

    #[test]
    fn form25_rejects_exchange_transfer_even_when_cert_precedes_form25_and_active_on_any_exchange() {
        let cand = SubmissionFilingCandidate {
            cik: "0001738177".into(),
            form: "25-NSE".into(),
            filing_date: NaiveDate::from_ymd_opt(2024, 5, 11).unwrap(),
            accession_number: "0001354457-24-000333".into(),
            primary_document: "primary_doc.xml".into(),
            primary_doc_description: String::new(),
        };
        let xml = sample_form25_xml("0001738177", "New York Stock Exchange LLC", "Common Stock");
        // Audit B-2: new exchange CERT filed May 5 BEFORE old exchange Form 25-NSE on May 11.
        assert_eq!(
            evaluate_form25_delisting(
                &cand,
                &xml,
                "XFER",
                None,
                false,
                1,
                Some(NaiveDate::from_ymd_opt(2024, 5, 5).unwrap()),
                &BTreeSet::new(),
                false,
                "https://example.invalid/xfer.xml".into(),
            )
            .unwrap_err(),
            Form25EvaluationReject::SupersededByExchangeTransfer
        );
        // Audit B-2: actively listed on Nasdaq ("NAS") while Form 25 is from NYSE ("NYS").
        let active_other = BTreeSet::from(["NAS".to_owned()]);
        assert_eq!(
            evaluate_form25_delisting(
                &cand,
                &xml,
                "XFER",
                None,
                false,
                1,
                None,
                &active_other,
                false,
                "https://example.invalid/active.xml".into(),
            )
            .unwrap_err(),
            Form25EvaluationReject::CurrentlyListedOnExchange
        );
    }

    #[test]
    fn first_trading_date_enforces_no_guessing_equity_cover_and_case_sensitive_symbol() {
        let filing = NaiveDate::from_ymd_opt(2026, 6, 10).unwrap();
        // PDF CERT is never parsed/guessed.
        assert_eq!(
            extract_explicit_first_trading_date("SPCX_8A_Cert.pdf", b"%PDF-1.7 fake", filing, Some("SPCX"), Some("NAS"), true),
            Err(FirstTradingDateSkip::PdfNotParsed)
        );
        // Plain 8-A12B without explicit trading date stays provisional.
        let no_date_html = b"<html><body>FORM 8-A12B filed June 10, 2026 for Common Stock (SPCX) on The Nasdaq Stock Market LLC.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date("form8a.htm", no_date_html, filing, Some("SPCX"), Some("NAS"), true),
            Err(FirstTradingDateSkip::NoExplicitDateStated)
        );
        // Audit B-3: non-equity 8-A12B (preferred/debt/rights) referencing common ticker is rejected.
        let pref_html = b"<html><body>FORM 8-A12B: 6.5% Series A Preferred Stock convertible into Common Stock (SPCX) will commence trading on The Nasdaq Stock Market LLC on June 12, 2026.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date("pref-8a12b.htm", pref_html, filing, Some("SPCX"), Some("NAS"), true),
            Err(FirstTradingDateSkip::NonEquityCover)
        );
        // Audit B-3: lowercase English prose word "on" / "all" must NOT match ticker "ON" / "ALL".
        let prose_html = b"<html><body>Common Stock (OTHER) will commence trading on The Nasdaq Stock Market LLC on June 12, 2026 for all investors.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date("other-8a12b.htm", prose_html, filing, Some("ON"), Some("NAS"), true),
            Err(FirstTradingDateSkip::SymbolNotReferenced)
        );
        assert_eq!(
            extract_explicit_first_trading_date("other-8a12b.htm", prose_html, filing, Some("ALL"), Some("NAS"), true),
            Err(FirstTradingDateSkip::SymbolNotReferenced)
        );
        // Audit B-3: "prior to the first day of trading ... as of June 10, 2026" must NOT match.
        let loose_html = b"<html><body>Common Stock (SPCX) registration prior to the first day of trading on Nasdaq as of June 10, 2026.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date("loose-8a12b.htm", loose_html, filing, Some("SPCX"), Some("NAS"), true),
            Err(FirstTradingDateSkip::NoExplicitDateStated)
        );
        // Explicit first trading day statement on matching exchange succeeds.
        let explicit_html = b"<html><body>The Class A Common Stock (symbol: SPCX) is expected to commence trading on The Nasdaq Stock Market LLC on June 12, 2026.</body></html>";
        let ok = extract_explicit_first_trading_date("form8a.htm", explicit_html, filing, Some("SPCX"), Some("NAS"), true)
            .expect("explicit first trading date must succeed");
        assert_eq!(ok.date, NaiveDate::from_ymd_opt(2026, 6, 12).unwrap());
        assert_eq!(ok.exchange, Some("NAS"));
        // Mismatched exchange fails closed.
        assert_eq!(
            extract_explicit_first_trading_date("form8a.htm", explicit_html, filing, Some("SPCX"), Some("NYS"), true),
            Err(FirstTradingDateSkip::ExchangeMismatch)
        );
        // Audit R2-M1 & R2-m1: Real EDGAR header ("UNITED STATES SECURITIES AND EXCHANGE
        // COMMISSION") + multi-byte UTF-8 punctuation (`§`, `—`, smart quotes) straddling
        // the 48-byte context window before an undelimited uppercase ticker must NOT panic
        // and must NOT false-reject "UNITED" as SPAC "unit".
        let edgar_utf8_html = concat!(
            "<html><body>UNITED STATES SECURITIES AND EXCHANGE COMMISSION — Washington, D.C. ",
            "FORM 8-A12B pursuant to Section 12(b) § ",
            "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx— ",
            "under trading symbol SPCX Common Stock with full voting rights is expected to ",
            "commence trading on The Nasdaq Stock Market LLC on June 12, 2026.</body></html>"
        )
        .as_bytes();
        let ok_utf8 = extract_explicit_first_trading_date(
            "real-edgar-8a12b.htm",
            edgar_utf8_html,
            filing,
            Some("SPCX"),
            Some("NAS"),
            true,
        )
        .expect("real EDGAR cover with UTF-8 punctuation must succeed without panic");
        assert_eq!(ok_utf8.date, NaiveDate::from_ymd_opt(2026, 6, 12).unwrap());
        assert_eq!(ok_utf8.exchange, Some("NAS"));
        // Also sweep every 0..6 byte padding offset before a multi-byte em-dash to guarantee
        // `matches_explicit_ticker_in_text` never hits a non-char-boundary panic.
        for pad in 0..8usize {
            let s = format!("{}——{} symbol: SPCX", "a".repeat(pad), "b".repeat(44 - pad));
            assert!(matches_explicit_ticker_in_text(&s, "SPCX"));
        }
        // Audit R2-m3: Unmapped exchange (NYSE Arca) explicitly named in trading-date sentence
        // must be rejected as ExchangeMismatch.
        let arca_html = b"<html><body>Common Stock (SPCX) will commence trading on NYSE Arca on June 12, 2026.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date("arca-8a12b.htm", arca_html, filing, Some("SPCX"), Some("NAS"), true),
            Err(FirstTradingDateSkip::ExchangeMismatch)
        );
        // Ambiguous two different dates fail closed.
        let ambig_html = b"<html><body>Common Stock (SPCX) will commence trading on Nasdaq on June 12, 2026; Class B will begin trading on Nasdaq on June 15, 2026.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date("form8a.htm", ambig_html, filing, Some("SPCX"), Some("NAS"), true),
            Err(FirstTradingDateSkip::AmbiguousMultipleDates)
        );
    }

    #[test]
    fn bt155_multi_series_etf_sibling_delisting_ignores_recent_sibling_cert_but_keeps_active_guard() {
        let cand = SubmissionFilingCandidate {
            cik: "0001592900".into(),
            form: "25-NSE".into(),
            filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap(),
            accession_number: "0001143362-24-000777".into(),
            primary_document: "primary_doc.xml".into(),
            primary_doc_description: String::new(),
        };
        let xml = sample_form25_xml(
            "0001592900",
            "Nasdaq Stock Market LLC",
            "SPDR S&P 500 ETF Trust (SPCX)",
        );
        // Sibling ETF registered a CERT only 5 days before this Form 25-NSE.
        let recent_sibling_cert = NaiveDate::from_ymd_opt(2024, 4, 26);
        let ev = evaluate_form25_delisting(
            &cand,
            &xml,
            "SPCX",
            Some("S000086881"),
            true,
            1,
            recent_sibling_cert,
            &BTreeSet::new(),
            false,
            "https://example.invalid/spcx-25nse.xml".into(),
        )
        .expect("delisted ETF sibling must not be blocked by another sibling's recent CERT");
        assert_eq!(ev.valid_from, None);
        assert_eq!(
            ev.valid_to,
            Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap())
        );
        assert_eq!(ev.exchange.as_deref(), Some("NAS"));
        // Active sibling ETF remains protected by the double guard.
        let err = evaluate_form25_delisting(
            &cand,
            &xml,
            "SPCX",
            Some("S000086881"),
            true,
            1,
            recent_sibling_cert,
            &BTreeSet::new(),
            true,
            "https://example.invalid/spcx-active.xml".into(),
        )
        .unwrap_err();
        assert_eq!(err, Form25EvaluationReject::CurrentlyListedOnExchange);
        // Unmatched sibling still fails closed.
        let other_xml = sample_form25_xml(
            "0001592900",
            "Nasdaq Stock Market LLC",
            "Other Sibling ETF (OTHER)",
        );
        let err = evaluate_form25_delisting(
            &cand,
            &other_xml,
            "SPCX",
            Some("S000086881"),
            true,
            1,
            recent_sibling_cert,
            &BTreeSet::new(),
            false,
            "https://example.invalid/spcx-unmatched.xml".into(),
        )
        .unwrap_err();
        assert_eq!(err, Form25EvaluationReject::MultiSeriesFundUnmatched);
    }

    #[test]
    fn scan_submissions_zip_reads_stored_deflated_paginated_and_rejects_oversized_compressed() {
        let main_json = serde_json::json!({
            "entityType": "operating",
            "filings": {
                "recent": {
                    "form": ["25-NSE", "10-K"],
                    "filingDate": ["2024-05-01", "2024-03-01"],
                    "accessionNumber": ["0001354457-24-000111", "0001738177-24-000010"],
                    "primaryDocument": ["xslF25X02/primary_doc.xml", "oldx-10k.htm"],
                    "primaryDocDescription": ["", "10-K"]
                }
            }
        });
        let page_json = serde_json::json!({
            "form": ["8-A12B"],
            "filingDate": ["2020-01-10"],
            "accessionNumber": ["0001738177-20-000001"],
            "primaryDocument": ["oldx-8a12b.htm"],
            "primaryDocDescription": ["FORM 8-A12B"]
        });
        let skipped_json = serde_json::json!({"filings": {"recent": {"form": [], "filingDate": [], "accessionNumber": [], "primaryDocument": []}}});
        let zip_bytes = build_zip(&[
            ("CIK0001738177.json", &serde_json::to_vec(&main_json).unwrap(), true),
            ("CIK0001738177-submissions-001.json", &serde_json::to_vec(&page_json).unwrap(), false),
            ("CIK0009999999.json", &serde_json::to_vec(&skipped_json).unwrap(), true),
        ]);
        let dir = crate::test_temp::TestTempDir::new("bt125-zip");
        let zip_path = dir.join("submissions.zip");
        std::fs::write(&zip_path, zip_bytes).unwrap();

        let targets = HashSet::from(["0001738177".to_owned()]);
        let summaries = scan_submissions_zip(&zip_path, &targets).unwrap();
        assert_eq!(summaries.len(), 1);
        let s = summaries.get("0001738177").unwrap();
        assert_eq!(s.candidates.len(), 2);
        assert_eq!(s.candidates[0].form, "25-NSE");
        assert_eq!(s.candidates[0].primary_document, "primary_doc.xml");
        assert_eq!(s.candidates[1].form, "8-A12B");
        assert_eq!(s.latest_listing_filing_date, Some(NaiveDate::from_ymd_opt(2020, 1, 10).unwrap()));

        // Audit M-2: forged compressed_size > file_len must return Err without OOM panic.
        let mut corrupt = build_zip(&[("CIK0001738177.json", b"{}", true)]);
        let cd_pos = corrupt.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        corrupt[cd_pos + 20..cd_pos + 24].copy_from_slice(&0x7FFF_FFFFu32.to_le_bytes());
        let bad_path = dir.join("bad.zip");
        std::fs::write(&bad_path, corrupt).unwrap();
        assert!(scan_submissions_zip(&bad_path, &targets).is_err());

        // Minor 1: CRC32 mismatch must be rejected.
        let mut bad_crc = build_zip(&[("CIK0001738177.json", b"{}", true)]);
        let cd_pos = bad_crc.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bad_crc[cd_pos + 16..cd_pos + 20].copy_from_slice(&0u32.to_le_bytes());
        let crc_path = dir.join("bad-crc.zip");
        std::fs::write(&crc_path, bad_crc).unwrap();
        let crc_err = scan_submissions_zip(&crc_path, &targets).unwrap_err();
        assert!(format!("{crc_err:#}").contains("CRC32"), "{crc_err:#}");
    }

    #[test]
    fn bt155_stage2_minor1_paginated_non_target_form25_is_discovered_via_files_marker() {
        let empty_recent = || {
            serde_json::json!({
                "form": [],
                "filingDate": [],
                "accessionNumber": [],
                "primaryDocument": [],
                "primaryDocDescription": []
            })
        };
        let main_with_files = serde_json::json!({
            "entityType": "operating",
            "tickers": ["PAGX"],
            "exchanges": ["NASDAQ"],
            "filings": {
                "recent": empty_recent(),
                "files": [{
                    "name": "CIK0009300001-submissions-001.json",
                    "filingCount": 1,
                    "filingFrom": "2001-01-01",
                    "filingTo": "2020-01-01"
                }]
            }
        });
        let main_without_files = serde_json::json!({
            "entityType": "operating",
            "tickers": ["NOPG"],
            "exchanges": ["NASDAQ"],
            "filings": {"recent": empty_recent()}
        });
        let page_json = serde_json::json!({
            "form": ["25-NSE"],
            "filingDate": ["2019-03-01"],
            "accessionNumber": ["0001354457-19-000001"],
            "primaryDocument": ["xslF25X02/primary_doc.xml"],
            "primaryDocDescription": [""]
        });
        let nointerest_page = serde_json::json!({
            "form": ["25-NSE"],
            "filingDate": ["2019-03-01"],
            "accessionNumber": ["0001354457-19-000002"],
            "primaryDocument": ["xslF25X02/primary_doc.xml"],
            "primaryDocDescription": [""]
        });
        let zip_bytes = build_zip(&[
            (
                "CIK0009300001.json",
                &serde_json::to_vec(&main_with_files).unwrap(),
                false,
            ),
            (
                "CIK0009300001-submissions-001.json",
                &serde_json::to_vec(&page_json).unwrap(),
                true,
            ),
            (
                "CIK0009300002.json",
                &serde_json::to_vec(&main_without_files).unwrap(),
                false,
            ),
            (
                "CIK0009300002-submissions-001.json",
                &serde_json::to_vec(&nointerest_page).unwrap(),
                true,
            ),
        ]);
        let dir = crate::test_temp::TestTempDir::new("bt155-minor1-zip");
        let zip_path = dir.join("submissions.zip");
        std::fs::write(&zip_path, zip_bytes).unwrap();
        let targets = HashSet::from(["0009999999".to_owned()]);
        let active = HashSet::new();
        let scan =
            scan_submissions_zip_with_historical(&zip_path, &targets, &active, None).unwrap();
        assert!(scan.targets.is_empty());
        let found = scan
            .historical
            .get("0009300001")
            .expect("paginated non-target Form 25 must be discovered via filings.files reference");
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.candidates[0].form, "25-NSE");
        assert_eq!(found.candidates[0].filing_date, NaiveDate::from_ymd_opt(2019, 3, 1).unwrap());
        assert_eq!(found.exchanges, vec![Some("NASDAQ".to_owned())]);
        assert_eq!(scan.historical_entries_skipped_error, 0);
        assert!(
            !scan.historical.contains_key("0009300002"),
            "main file without any paginated files reference stays out of historical scan"
        );
    }

    #[test]
    fn bt155_stage2_s2b1_explicit_label_parser_rejects_placeholders_and_accepts_clean_symbols() {
        let cand = SubmissionFilingCandidate {
            cik: "0001738177".into(),
            form: "25-NSE".into(),
            filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap(),
            accession_number: "0001354457-24-000111".into(),
            primary_document: "primary_doc.xml".into(),
            primary_doc_description: String::new(),
        };
        for desc in [
            "Common Stock; Ticker: N/A",
            "Common Stock (Symbol: none)",
            "Common Stock (Ticker: TBD)",
            "Common Stock (Trading Symbol: NYSE: ABC)",
            "Common Stock, Symbol:\n   Class A",
            "Common Stock (Symbol: LLC)",
            "Common Stock (Ticker: OTC)",
            "Common Stock (Ticker: -)",
            "Common Stock (Ticker: abc)",
            "Common Stock (Trading Symbol: NOT APPLICABLE)",
            "Common Stock (Ticker: TO BE DETERMINED)",
            "Common Stock (Ticker: N A)",
            "Common Stock (Ticker: N.A.)",
            "Common Stock (Ticker: N.A)",
            "Common Stock (Ticker: UNKNOWN)",
            "Common Stock (Ticker: PENDING)",
            "Common Stock (Symbol: 1234)",
            "Common Stock (Ticker: NYSE-ABC)",
            "Common Stock (Ticker: NASDAQ-GS)",
            "Common Stock (Symbol: CUSIP 123)",
            "Common Stock (Ticker: NOTAPPLICABLE)",
            "Common Stock (Ticker: NYSEARCA)",
        ] {
            let xml = sample_form25_xml("0001738177", "Nasdaq Stock Market LLC", desc);
            let err = evaluate_historical_form25_delisting(
                &cand,
                &xml,
                &[],
                &[],
                None,
                "https://example.invalid/hist-25.xml".into(),
            )
            .unwrap_err();
            assert_eq!(
                err,
                Form25EvaluationReject::HistoricalTickerUnavailable,
                "desc={desc}"
            );
        }
        assert_eq!(extract_explicit_labeled_ticker("Ticker: BBBY").as_deref(), Some("BBBY"));
        assert_eq!(
            extract_explicit_labeled_ticker("Ticker: BRK.B").as_deref(),
            Some("BRK.B")
        );
        assert_eq!(
            extract_explicit_labeled_ticker("Ticker: \t BBBY").as_deref(),
            Some("BBBY")
        );
        for (desc, expected) in [
            ("Common Stock (Ticker: BBBY)", "BBBY"),
            ("Common Stock, Trading Symbol: SIVB, par value $0.001", "SIVB"),
            ("Common Stock (Ticker: BRK.B)", "BRK.B"),
            ("Common Stock (Ticker: \t BBBY)", "BBBY"),
        ] {
            let xml = sample_form25_xml("0001738177", "Nasdaq Stock Market LLC", desc);
            let found = evaluate_historical_form25_delisting(
                &cand,
                &xml,
                &[],
                &[],
                None,
                "https://example.invalid/hist-25.xml".into(),
            )
            .unwrap();
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].symbol, expected);
            assert_eq!(found[0].exchange, "NAS");
            assert_eq!(
                found[0].valid_to,
                NaiveDate::from_ymd_opt(2024, 5, 11).unwrap()
            );
        }
    }

    #[test]
    fn bt155_stage2_minor5_mismatched_ticker_exchange_arrays_fail_closed_at_missing_index() {
        let cand = SubmissionFilingCandidate {
            cik: "0001738177".into(),
            form: "25-NSE".into(),
            filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap(),
            accession_number: "0001354457-24-000221".into(),
            primary_document: "primary_doc.xml".into(),
            primary_doc_description: String::new(),
        };
        let payload = |tickers: Value, exchanges: Value| {
            serde_json::json!({
                "entityType": "operating",
                "tickers": tickers,
                "exchanges": exchanges,
                "filings": {"recent": {
                    "form": [],
                    "filingDate": [],
                    "accessionNumber": [],
                    "primaryDocument": []
                }}
            })
        };
        let longer = extract_submission_candidates(
            "0001738177",
            &payload(serde_json::json!(["AAA", "BBB"]), serde_json::json!(["NASDAQ"])),
        )
        .unwrap();
        assert_eq!(longer.tickers, vec!["AAA".to_owned(), "BBB".to_owned()]);
        assert_eq!(longer.exchanges, vec![Some("NASDAQ".to_owned()), None]);
        let xml_bbb = sample_form25_xml(
            "0001738177",
            "Nasdaq Stock Market LLC",
            "Common Stock (BBB)",
        );
        assert_eq!(
            evaluate_historical_form25_delisting(
                &cand,
                &xml_bbb,
                &longer.tickers,
                &longer.exchanges,
                None,
                "https://example.invalid/mismatch-len.xml".into(),
            )
            .unwrap_err(),
            Form25EvaluationReject::HistoricalTickerUnavailable
        );
        let xml_aaa = sample_form25_xml(
            "0001738177",
            "Nasdaq Stock Market LLC",
            "Common Stock (AAA)",
        );
        let found = evaluate_historical_form25_delisting(
            &cand,
            &xml_aaa,
            &longer.tickers,
            &longer.exchanges,
            None,
            "https://example.invalid/mismatch-len.xml".into(),
        )
        .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].symbol, "AAA");

        let shorter = extract_submission_candidates(
            "0001738177",
            &payload(serde_json::json!(["CCC"]), serde_json::json!(["NASDAQ", "NYSE"])),
        )
        .unwrap();
        assert_eq!(shorter.tickers, vec!["CCC".to_owned()]);
        assert_eq!(shorter.exchanges, vec![Some("NASDAQ".to_owned())]);
        let xml_ccc = sample_form25_xml(
            "0001738177",
            "Nasdaq Stock Market LLC",
            "Common Stock (CCC)",
        );
        let found = evaluate_historical_form25_delisting(
            &cand,
            &xml_ccc,
            &shorter.tickers,
            &shorter.exchanges,
            None,
            "https://example.invalid/mismatch-len.xml".into(),
        )
        .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].symbol, "CCC");
    }

    #[test]
    fn bt155_stage2_minor2_paginated_listing_date_updates_historical_guard() {
        let main = serde_json::json!({
            "entityType": "operating",
            "tickers": ["LSTD"],
            "exchanges": ["NASDAQ"],
            "filings": {
                "recent": {
                    "form": ["25-NSE"],
                    "filingDate": ["2024-05-01"],
                    "accessionNumber": ["0001354457-24-000003"],
                    "primaryDocument": ["xslF25X02/primary_doc.xml"],
                    "primaryDocDescription": [""]
                },
                "files": [{"name": "CIK0009300003-submissions-001.json"}]
            }
        });
        let page = serde_json::json!({
            "form": ["8-A12B"],
            "filingDate": ["2024-03-01"],
            "accessionNumber": ["0009300003-24-000004"],
            "primaryDocument": ["8a.htm"],
            "primaryDocDescription": [""]
        });
        let guarded_main = serde_json::json!({
            "entityType": "operating",
            "tickers": ["GRDX"],
            "exchanges": ["NASDAQ"],
            "filings": {
                "recent": {
                    "form": ["25-NSE"],
                    "filingDate": ["2024-05-01"],
                    "accessionNumber": ["0001354457-24-000005"],
                    "primaryDocument": ["xslF25X02/primary_doc.xml"],
                    "primaryDocDescription": [""]
                },
                "files": [{"name": "CIK0009300004-submissions-001.json"}]
            }
        });
        let guarded_page = serde_json::json!({
            "form": ["CERT"],
            "filingDate": ["2024-04-20"],
            "accessionNumber": ["0009300004-24-000006"],
            "primaryDocument": ["cert.htm"],
            "primaryDocDescription": [""]
        });
        let zip_bytes = build_zip(&[
            ("CIK0009300003.json", &serde_json::to_vec(&main).unwrap(), false),
            (
                "CIK0009300003-submissions-001.json",
                &serde_json::to_vec(&page).unwrap(),
                true,
            ),
            (
                "CIK0009300004.json",
                &serde_json::to_vec(&guarded_main).unwrap(),
                false,
            ),
            (
                "CIK0009300004-submissions-001.json",
                &serde_json::to_vec(&guarded_page).unwrap(),
                true,
            ),
        ]);
        let dir = crate::test_temp::TestTempDir::new("bt155-minor2-zip");
        let zip_path = dir.join("submissions.zip");
        std::fs::write(&zip_path, zip_bytes).unwrap();
        let targets = HashSet::from(["0009999999".to_owned()]);
        let active = HashSet::new();
        let scan =
            scan_submissions_zip_with_historical(&zip_path, &targets, &active, None).unwrap();
        let found = scan.historical.get("0009300003").unwrap();
        assert_eq!(
            found.latest_listing_filing_date,
            Some(NaiveDate::from_ymd_opt(2024, 3, 1).unwrap())
        );
        assert_eq!(found.candidates.len(), 1);
        assert!(
            !scan.historical.contains_key("0009300004"),
            "paginated CERT within the 30-day transfer guard supersedes the Form 25"
        );
    }

    #[test]
    fn bt167_exchange_self_indexed_25_nse_and_non_xml_filters_have_zero_false_positives() {
        let mk = |cik: &str, form: &str, acc: &str, doc: &str| SubmissionFilingCandidate {
            cik: cik.into(),
            form: form.into(),
            filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap(),
            accession_number: acc.into(),
            primary_document: doc.into(),
            primary_doc_description: String::new(),
        };
        // Representative SEC exchange CIKs self-indexed on 25-NSE -> true.
        for exch_cik in [
            "0000876661",
            "0001354457",
            "0001143362",
            "0001143313",
            "0001417835",
            "0001296945",
            "0000876882",
            "0000876798",
        ] {
            let acc = format!("{exch_cik}-24-000001");
            assert!(
                is_exchange_self_indexed_25_nse(&mk(exch_cik, "25-NSE", &acc, "primary_doc.xml")),
                "exchange CIK {exch_cik} self-indexed 25-NSE must be excluded"
            );
        }
        // Real issuer 25-NSE (submitter CIK != issuer CIK) -> false (0 false positives).
        assert!(!is_exchange_self_indexed_25_nse(&mk(
            "0001738177",
            "25-NSE",
            "0001354457-24-000111",
            "primary_doc.xml"
        )));
        // Issuer-filed voluntary Form 25 (submitter CIK == issuer CIK, form == "25") -> false.
        assert!(!is_exchange_self_indexed_25_nse(&mk(
            "0001738177",
            "25",
            "0001738177-24-000111",
            "primary_doc.xml"
        )));
        // Malformed accession prefix never panics or false-matches.
        assert!(!is_exchange_self_indexed_25_nse(&mk(
            "0001738177",
            "25-NSE",
            "bad-acc",
            "primary_doc.xml"
        )));

        // Non-XML extension check (case-insensitive).
        assert!(is_form25_xml_document("primary_doc.xml"));
        assert!(is_form25_xml_document("PRIMARY_DOC.XML"));
        assert!(!is_form25_xml_document("form25.htm"));
        assert!(!is_form25_xml_document("9999999997-05-026330.paper"));
        assert!(!is_form25_xml_document("miacform_25.txt"));
        assert!(!is_form25_xml_document(""));

        // Bulk historical scan excludes exchange self-indexed 25-NSEs (main + paginated)
        // and non-XML Form 25s, while keeping real issuer 25-NSEs and XML Form 25s.
        let exchange_main = serde_json::json!({
            "entityType": "other",
            "filings": {
                "recent": {
                    "form": ["25-NSE"],
                    "filingDate": ["2024-05-01"],
                    "accessionNumber": ["0000876661-24-000001"],
                    "primaryDocument": ["xslF25X02/primary_doc.xml"],
                    "primaryDocDescription": [""]
                },
                "files": [{"name": "CIK0000876661-submissions-001.json"}]
            }
        });
        let exchange_page = serde_json::json!({
            "form": ["25-NSE"],
            "filingDate": ["2023-05-01"],
            "accessionNumber": ["0000876661-23-000002"],
            "primaryDocument": ["xslF25X02/primary_doc.xml"],
            "primaryDocDescription": [""]
        });
        let real_issuer_25nse = serde_json::json!({
            "entityType": "operating",
            "filings": {
                "recent": {
                    "form": ["25-NSE", "25", "25"],
                    "filingDate": ["2024-05-01", "2024-04-01", "2024-03-01"],
                    "accessionNumber": [
                        "0000876661-24-000001",
                        "0009500001-24-000010",
                        "0009500001-24-000011"
                    ],
                    "primaryDocument": [
                        "xslF25X02/primary_doc.xml",
                        "form25.htm",
                        "9999999997-24-000011.paper"
                    ],
                    "primaryDocDescription": ["", "", ""]
                }
            }
        });
        let real_issuer_xml_25 = serde_json::json!({
            "entityType": "operating",
            "filings": {
                "recent": {
                    "form": ["25"],
                    "filingDate": ["2024-05-02"],
                    "accessionNumber": ["0009500002-24-000020"],
                    "primaryDocument": ["xslF25X02/primary_doc.xml"],
                    "primaryDocDescription": [""]
                }
            }
        });
        let non_xml_only_issuer = serde_json::json!({
            "entityType": "operating",
            "filings": {
                "recent": {
                    "form": ["25", "25"],
                    "filingDate": ["2024-05-03", "2024-05-04"],
                    "accessionNumber": ["0009500003-24-000030", "0009500003-24-000031"],
                    "primaryDocument": ["form25.htm", "legacy.txt"],
                    "primaryDocDescription": ["", ""]
                }
            }
        });
        let zip_bytes = build_zip(&[
            ("CIK0000876661.json", &serde_json::to_vec(&exchange_main).unwrap(), false),
            (
                "CIK0000876661-submissions-001.json",
                &serde_json::to_vec(&exchange_page).unwrap(),
                true,
            ),
            (
                "CIK0009500001.json",
                &serde_json::to_vec(&real_issuer_25nse).unwrap(),
                false,
            ),
            (
                "CIK0009500002.json",
                &serde_json::to_vec(&real_issuer_xml_25).unwrap(),
                false,
            ),
            (
                "CIK0009500003.json",
                &serde_json::to_vec(&non_xml_only_issuer).unwrap(),
                false,
            ),
        ]);
        let dir = crate::test_temp::TestTempDir::new("bt167-bulk-filter");
        let zip_path = dir.join("submissions.zip");
        std::fs::write(&zip_path, zip_bytes).unwrap();
        let targets = HashSet::from(["0009999999".to_owned()]);
        let active = HashSet::new();
        let scan =
            scan_submissions_zip_with_historical(&zip_path, &targets, &active, None).unwrap();
        assert!(
            !scan.historical.contains_key("0000876661"),
            "exchange CIK with only self-indexed 25-NSEs must be excluded from historical scan"
        );
        assert!(
            !scan.historical.contains_key("0009500003"),
            "issuer with only non-XML Form 25s must be excluded from historical scan"
        );
        let issuer1 = scan
            .historical
            .get("0009500001")
            .expect("real issuer 25-NSE must survive bulk scan");
        assert_eq!(issuer1.candidates.len(), 1);
        assert_eq!(issuer1.candidates[0].accession_number, "0000876661-24-000001");
        let issuer2 = scan
            .historical
            .get("0009500002")
            .expect("issuer-filed XML Form 25 must survive bulk scan");
        assert_eq!(issuer2.candidates.len(), 1);
        assert_eq!(issuer2.candidates[0].form, "25");
    }

    #[test]
    fn bt167_nyse_arca_maps_to_ams_while_cboe_stays_none_and_active_listings_stay_protected() {
        assert_eq!(map_filing_exchange("NYSE Arca, Inc."), Some("AMS"));
        assert_eq!(map_filing_exchange("NYSE ARCA"), Some("AMS"));
        assert_eq!(map_filing_exchange("Arca"), Some("AMS"));
        assert_eq!(map_filing_exchange("NYSE American LLC"), Some("AMS"));
        assert_eq!(map_filing_exchange("NYSE Amex LLC"), Some("AMS"));
        assert_eq!(map_filing_exchange("NYSE Alternext US LLC"), Some("AMS"));
        assert_eq!(map_filing_exchange("New York Stock Exchange LLC"), Some("NYS"));
        assert_eq!(map_filing_exchange("Nasdaq Stock Market LLC"), Some("NAS"));
        assert_eq!(map_filing_exchange("Cboe BZX Exchange, Inc."), None);
        assert_eq!(map_filing_exchange("BATS BZX Exchange"), None);
        assert_eq!(map_filing_exchange("Nasdaq Texas"), None);
        assert_eq!(map_filing_exchange("NYSE Texas"), None);

        let cand = SubmissionFilingCandidate {
            cik: "0001742912".into(),
            form: "25-NSE".into(),
            filing_date: NaiveDate::from_ymd_opt(2025, 7, 17).unwrap(),
            accession_number: "0001143362-25-000100".into(),
            primary_document: "primary_doc.xml".into(),
            primary_doc_description: String::new(),
        };
        let arca_xml = sample_form25_xml(
            "0001742912",
            "NYSE Arca, Inc.",
            "Tidal Trust I - Delisted Arca ETF (DELA)",
        );
        // Active NYSE Arca ETF sibling stays protected despite Arca -> AMS mapping.
        assert_eq!(
            evaluate_form25_delisting(
                &cand,
                &arca_xml,
                "DELA",
                Some("S000099001"),
                true,
                0,
                None,
                &BTreeSet::from(["AMS".to_owned()]),
                true,
                "https://example.invalid/arca-25.xml".into(),
            )
            .unwrap_err(),
            Form25EvaluationReject::CurrentlyListedOnExchange
        );
        // Active NYSE Arca operating equity stays protected despite Arca -> AMS mapping.
        let arca_eq_xml =
            sample_form25_xml("0001742912", "NYSE Arca, Inc.", "Common Stock (ACTA)");
        assert_eq!(
            evaluate_form25_delisting(
                &cand,
                &arca_eq_xml,
                "ACTA",
                None,
                false,
                1,
                None,
                &BTreeSet::from(["AMS".to_owned()]),
                false,
                "https://example.invalid/arca-eq.xml".into(),
            )
            .unwrap_err(),
            Form25EvaluationReject::CurrentlyListedOnExchange
        );
        // Inactive matched NYSE Arca ETF delists cleanly as AMS.
        let ev = evaluate_form25_delisting(
            &cand,
            &arca_xml,
            "DELA",
            Some("S000099001"),
            true,
            0,
            None,
            &BTreeSet::new(),
            false,
            "https://example.invalid/arca-25.xml".into(),
        )
        .expect("inactive matched NYSE Arca ETF must verify as AMS");
        assert_eq!(ev.exchange.as_deref(), Some("AMS"));
        assert_eq!(
            ev.valid_to,
            Some(NaiveDate::from_ymd_opt(2025, 7, 27).unwrap())
        );
        // Cboe BZX stays unmapped (None -> UnmappedExchange).
        let cboe_xml = sample_form25_xml(
            "0001742912",
            "Cboe BZX Exchange, Inc.",
            "Tidal Trust I - Cboe ETF (DELA)",
        );
        assert_eq!(
            evaluate_form25_delisting(
                &cand,
                &cboe_xml,
                "DELA",
                Some("S000099001"),
                true,
                0,
                None,
                &BTreeSet::new(),
                false,
                "https://example.invalid/cboe-25.xml".into(),
            )
            .unwrap_err(),
            Form25EvaluationReject::UnmappedExchange
        );

        // First-trading-date extraction accepts NYSE Arca for AMS, rejects for NAS,
        // and still rejects Cboe BZX even for AMS.
        let filing = NaiveDate::from_ymd_opt(2026, 6, 10).unwrap();
        let arca_html = b"<html><body>Common Stock (ARCAX) will commence trading on NYSE Arca on June 12, 2026.</body></html>";
        let ok = extract_explicit_first_trading_date(
            "arca-8a12b.htm",
            arca_html,
            filing,
            Some("ARCAX"),
            Some("AMS"),
            true,
        )
        .expect("NYSE Arca first trading date must map to AMS");
        assert_eq!(ok.exchange, Some("AMS"));
        assert_eq!(
            extract_explicit_first_trading_date(
                "arca-8a12b.htm",
                arca_html,
                filing,
                Some("ARCAX"),
                Some("NAS"),
                true,
            ),
            Err(FirstTradingDateSkip::ExchangeMismatch)
        );
        let cboe_html = b"<html><body>Common Stock (CBOEX) will commence trading on Cboe BZX Exchange on June 12, 2026.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date(
                "cboe-8a12b.htm",
                cboe_html,
                filing,
                Some("CBOEX"),
                Some("AMS"),
                true,
            ),
            Err(FirstTradingDateSkip::ExchangeMismatch)
        );
        // Audit M1 counterexample: mixed-exchange transfer sentence mentioning BOTH
        // Nasdaq and NYSE Arca must fail closed for BOTH expected_exchange=NAS and AMS
        // so an Arca listing start date is never attributed to a prior Nasdaq record.
        let mixed_nas_arca = b"<html><body>Common Stock (XFER) trading on The Nasdaq Stock Market will cease and trading will commence on NYSE Arca on June 12, 2026.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date(
                "mixed-nas-arca-8a12b.htm",
                mixed_nas_arca,
                filing,
                Some("XFER"),
                Some("NAS"),
                true,
            ),
            Err(FirstTradingDateSkip::ExchangeMismatch)
        );
        assert_eq!(
            extract_explicit_first_trading_date(
                "mixed-nas-arca-8a12b.htm",
                mixed_nas_arca,
                filing,
                Some("XFER"),
                Some("AMS"),
                true,
            ),
            Err(FirstTradingDateSkip::ExchangeMismatch)
        );
        let mixed_nyse_nas = b"<html><body>Common Stock (XFER) will commence trading on The Nasdaq Stock Market after transferring from the New York Stock Exchange on June 12, 2026.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date(
                "mixed-nyse-nas-8a12b.htm",
                mixed_nyse_nas,
                filing,
                Some("XFER"),
                Some("NAS"),
                true,
            ),
            Err(FirstTradingDateSkip::ExchangeMismatch)
        );
        let nyse_texas_html = b"<html><body>Common Stock (TXFX) will commence trading on NYSE Texas on June 12, 2026.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date(
                "texas-8a12b.htm",
                nyse_texas_html,
                filing,
                Some("TXFX"),
                Some("NYS"),
                true,
            ),
            Err(FirstTradingDateSkip::ExchangeMismatch)
        );
        // Audit M-R2-1: full-name unmapped exchanges (Texas Stock Exchange, Investors
        // Exchange, MIAX, Long-Term Stock Exchange, Chicago Stock Exchange) fail closed
        // via the general scrubbed-text guard instead of inheriting expected_exchange.
        for (venue, expected_exch) in [
            ("the Texas Stock Exchange", "NYS"),
            ("Investors Exchange LLC", "NAS"),
            ("MIAX Pearl Equities", "NAS"),
            ("the Long-Term Stock Exchange", "NYS"),
            ("the Chicago Stock Exchange", "NYS"),
            ("Nasdaq Texas", "NAS"),
        ] {
            let html = format!(
                "<html><body>Common Stock (UNMP) will commence trading on {venue} on June 12, 2026.</body></html>"
            );
            assert_eq!(
                extract_explicit_first_trading_date(
                    "unmapped-8a12b.htm",
                    html.as_bytes(),
                    filing,
                    Some("UNMP"),
                    Some(expected_exch),
                    true,
                ),
                Err(FirstTradingDateSkip::ExchangeMismatch),
                "unmapped venue {venue} must fail closed"
            );
        }
        // Audit m-R2-1: historical NYSE Amex / NYSE Alternext map cleanly to AMS.
        for venue in ["NYSE Amex", "NYSE Alternext US"] {
            let html = format!(
                "<html><body>Common Stock (AMEXX) will commence trading on {venue} on June 12, 2026.</body></html>"
            );
            let ok = extract_explicit_first_trading_date(
                "amex-8a12b.htm",
                html.as_bytes(),
                filing,
                Some("AMEXX"),
                Some("AMS"),
                true,
            )
            .unwrap_or_else(|e| panic!("{venue} must map to AMS: {e:?}"));
            assert_eq!(ok.exchange, Some("AMS"));
        }
    }

    fn bt155_stage3_cover(contexts: &str, facts: &str) -> String {
        format!(
            "<html xmlns:ix=\"http://www.xbrl.org/2013/inlineXBRL\" xmlns:xbrli=\"http://www.xbrl.org/2003/instance\" xmlns:xbrldi=\"http://xbrl.org/2006/xbrldi\" xmlns:dei=\"http://xbrl.sec.gov/dei/2024\"><body>{contexts}{facts}</body></html>"
        )
    }

    fn bt155_stage3_plain_context(id: &str) -> String {
        format!(
            "<xbrli:context id=\"{id}\"><xbrli:entity><xbrli:identifier scheme=\"http://www.sec.gov/CIK\">0001738177</xbrli:identifier></xbrli:entity></xbrli:context>"
        )
    }

    fn bt155_stage3_dim_context(id: &str, dimension: &str, member: &str) -> String {
        format!(
            "<xbrli:context id=\"{id}\"><xbrli:entity><xbrli:identifier scheme=\"http://www.sec.gov/CIK\">0001738177</xbrli:identifier></xbrli:entity><xbrli:segment><xbrldi:explicitMember dimension=\"{dimension}\">{member}</xbrldi:explicitMember></xbrli:segment></xbrli:context>"
        )
    }

    fn bt155_stage3_triple_facts(
        context_ref: &str,
        symbol: &str,
        exchange: &str,
        title: &str,
    ) -> String {
        format!(
            "<ix:nonNumeric contextRef=\"{context_ref}\" name=\"dei:TradingSymbol\">{symbol}</ix:nonNumeric><ix:nonNumeric name=\"dei:SecurityExchangeName\" contextRef=\"{context_ref}\">{exchange}</ix:nonNumeric><ix:nonNumeric contextRef=\"{context_ref}\" name=\"dei:Security12bTitle\">{title}</ix:nonNumeric>"
        )
    }

    fn bt155_stage3_columnar_json(rows: &[(&str, &str, &str, &str, bool)]) -> Value {
        let forms: Vec<&str> = rows.iter().map(|row| row.0).collect();
        let dates: Vec<&str> = rows.iter().map(|row| row.1).collect();
        let accessions: Vec<&str> = rows.iter().map(|row| row.2).collect();
        let docs: Vec<&str> = rows.iter().map(|row| row.3).collect();
        let inline: Vec<u8> = rows
            .iter()
            .map(|row| if row.4 { 1 } else { 0 })
            .collect();
        let descriptions: Vec<&str> = vec![""; rows.len()];
        serde_json::json!({
            "entityType": "operating",
            "tickers": [],
            "exchanges": [],
            "filings": {"recent": {
                "form": forms,
                "filingDate": dates,
                "accessionNumber": accessions,
                "primaryDocument": docs,
                "primaryDocDescription": descriptions,
                "isInlineXBRL": inline
            }}
        })
    }

    #[test]
    fn bt155_stage3_ixbrl_cover_extracts_single_and_multi_row_primary_equity_only() {
        let single_html = r#"<html xmlns:ix="http://www.xbrl.org/2013/inlineXBRL" xmlns:dei="http://xbrl.sec.gov/dei/2024"><body>
<!-- <ix:nonNumeric contextRef="c-1" name="dei:TradingSymbol">BAD</ix:nonNumeric> -->
<context id='c-1'><entity><identifier scheme="http://www.sec.gov/CIK">0001738177</identifier></entity></context>
<ix:header><ix:hidden><ix:nonNumeric name="dei:EntityCentralIndexKey" contextRef='c-1'>0001738177</ix:nonNumeric></ix:hidden></ix:header>
<ix:nonNumeric contextRef='c-1' name="dei:TradingSymbol"><span>LESL</span>&nbsp;</ix:nonNumeric>
<ix:nonNumeric name = 'dei:SecurityExchangeName' contextRef = "c-1"> &nbsp;NASDAQ&nbsp; </ix:nonNumeric>
<ix:nonNumeric contextRef="c-1" name="dei:Security12bTitle">Common Stock, par value $0.001</ix:nonNumeric>
</body></html>"#;
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", single_html),
            Ok("LESL".to_owned())
        );

        let multi_contexts = format!(
            "{}{}{}",
            bt155_stage3_dim_context(
                "c-common",
                "us-gaap:StatementClassOfStockAxis",
                "us-gaap:CommonStockMember",
            ),
            bt155_stage3_dim_context(
                "c-warrant",
                "us-gaap:StatementClassOfStockAxis",
                "us-gaap:WarrantMember",
            ),
            bt155_stage3_dim_context(
                "c-units",
                "us-gaap:StatementClassOfStockAxis",
                "us-gaap:UnitsMember",
            ),
        );
        let multi_facts = format!(
            "{}{}{}",
            bt155_stage3_triple_facts(
                "c-common",
                "ACME",
                "NASDAQ",
                "Common Stock, par value $0.0001",
            ),
            bt155_stage3_triple_facts(
                "c-warrant",
                "ACMEW",
                "NASDAQ",
                "Redeemable Warrants, each exercisable for one share",
            ),
            bt155_stage3_triple_facts(
                "c-units",
                "ACMEU",
                "NASDAQ",
                "Units, each consisting of one share of Common Stock and one Warrant",
            ),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker(
                "0001738177",
                "NAS",
                &bt155_stage3_cover(&multi_contexts, &multi_facts)
            ),
            Ok("ACME".to_owned())
        );

        for (venue, symbol) in [("NYSEAMER", "AMER"), ("NYSEARCA", "ACTA")] {
            let html = bt155_stage3_cover(
                &bt155_stage3_plain_context("c-1"),
                &bt155_stage3_triple_facts("c-1", symbol, venue, "Common Stock"),
            );
            assert_eq!(
                extract_ixbrl_cover_ticker("0001738177", "AMS", &html),
                Ok(symbol.to_owned()),
                "venue={venue}"
            );
        }
        assert_eq!(map_ixbrl_exchange("NYSEAMER"), Some("AMS"));
        assert_eq!(map_ixbrl_exchange("nysearca"), Some("AMS"));
    }

    #[test]
    fn bt155_stage3_ixbrl_cover_fails_closed_on_ambiguity_axis_mixing_mismatch_and_cik() {
        let cover = |contexts: String, facts: String| bt155_stage3_cover(&contexts, &facts);

        // Axis mixing: dimensionless + dimensional contexts both carrying 12(b) facts.
        let mixed = cover(
            format!(
                "{}{}",
                bt155_stage3_plain_context("c-1"),
                bt155_stage3_dim_context(
                    "c-2",
                    "us-gaap:StatementClassOfStockAxis",
                    "us-gaap:CommonStockMember",
                )
            ),
            format!(
                "{}{}",
                bt155_stage3_triple_facts("c-1", "AAA", "NASDAQ", "Common Stock"),
                bt155_stage3_triple_facts("c-2", "BBB", "NASDAQ", "Common Stock"),
            ),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &mixed),
            Err(IxbrlCoverReject::Ambiguous)
        );
        // Pure axis mixing where only the dimensionless row is primary equity
        // (dimensional row is a warrant): must still fail closed solely via the
        // axis-mixing guard rather than returning Ok("AAA").
        let mixed_single_primary = cover(
            format!(
                "{}{}",
                bt155_stage3_plain_context("c-1"),
                bt155_stage3_dim_context(
                    "c-2",
                    "us-gaap:StatementClassOfStockAxis",
                    "us-gaap:WarrantMember",
                )
            ),
            format!(
                "{}{}",
                bt155_stage3_triple_facts("c-1", "AAA", "NASDAQ", "Common Stock"),
                bt155_stage3_triple_facts("c-2", "AAAW", "NASDAQ", "Redeemable Warrants"),
            ),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &mixed_single_primary),
            Err(IxbrlCoverReject::Ambiguous)
        );

        // Duplicate values inside one contextRef for each 12(b) concept.
        let dup_symbol = cover(
            bt155_stage3_plain_context("c-1"),
            format!(
                "{}<ix:nonNumeric contextRef=\"c-1\" name=\"dei:TradingSymbol\">BBB</ix:nonNumeric>",
                bt155_stage3_triple_facts("c-1", "AAA", "NASDAQ", "Common Stock")
            ),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &dup_symbol),
            Err(IxbrlCoverReject::Ambiguous)
        );
        let dup_exchange = cover(
            bt155_stage3_plain_context("c-1"),
            format!(
                "{}<ix:nonNumeric contextRef=\"c-1\" name=\"dei:SecurityExchangeName\">NYSE</ix:nonNumeric>",
                bt155_stage3_triple_facts("c-1", "AAA", "NASDAQ", "Common Stock")
            ),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &dup_exchange),
            Err(IxbrlCoverReject::Ambiguous)
        );
        let dup_title = cover(
            bt155_stage3_plain_context("c-1"),
            format!(
                "{}<ix:nonNumeric contextRef=\"c-1\" name=\"dei:Security12bTitle\">Common Stock Class B</ix:nonNumeric>",
                bt155_stage3_triple_facts("c-1", "AAA", "NASDAQ", "Common Stock Class A")
            ),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &dup_title),
            Err(IxbrlCoverReject::Ambiguous)
        );

        // Multi-class primary equity on the same exchange.
        let multi_class = cover(
            format!(
                "{}{}",
                bt155_stage3_plain_context("c-1"),
                bt155_stage3_plain_context("c-2")
            ),
            format!(
                "{}{}",
                bt155_stage3_triple_facts("c-1", "FOOA", "NASDAQ", "Class A Common Stock"),
                bt155_stage3_triple_facts("c-2", "FOOB", "NASDAQ", "Class B Common Stock"),
            ),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &multi_class),
            Err(IxbrlCoverReject::Ambiguous)
        );

        // Partial triple (TradingSymbol only).
        let partial = cover(
            bt155_stage3_plain_context("c-1"),
            "<ix:nonNumeric contextRef=\"c-1\" name=\"dei:TradingSymbol\">AAA</ix:nonNumeric>"
                .to_owned(),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &partial),
            Err(IxbrlCoverReject::Ambiguous)
        );

        // Typed member in context.
        let typed_ctx = "<xbrli:context id=\"c-1\"><xbrli:entity><xbrli:identifier>0001738177</xbrli:identifier></xbrli:entity><xbrli:segment><xbrldi:typedMember dimension=\"foo:BarAxis\"><foo:Bar>X</foo:Bar></xbrldi:typedMember></xbrli:segment></xbrli:context>";
        let typed = cover(
            typed_ctx.to_owned(),
            bt155_stage3_triple_facts("c-1", "AAA", "NASDAQ", "Common Stock"),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &typed),
            Err(IxbrlCoverReject::Ambiguous)
        );

        // Duplicate context id with conflicting definitions.
        let conflict_ctx = format!(
            "{}{}",
            bt155_stage3_plain_context("c-1"),
            bt155_stage3_dim_context(
                "c-1",
                "us-gaap:StatementClassOfStockAxis",
                "us-gaap:CommonStockMember",
            ),
        );
        let conflict = cover(
            conflict_ctx,
            bt155_stage3_triple_facts("c-1", "AAA", "NASDAQ", "Common Stock"),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &conflict),
            Err(IxbrlCoverReject::Ambiguous)
        );

        // Missing context definition for referenced contextRef.
        let missing = cover(
            String::new(),
            bt155_stage3_triple_facts("missing", "AAA", "NASDAQ", "Common Stock"),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &missing),
            Err(IxbrlCoverReject::ParseOrCik)
        );

        // Wrong EntityCentralIndexKey.
        let wrong_cik = cover(
            bt155_stage3_plain_context("c-1"),
            format!(
                "<ix:nonNumeric contextRef=\"c-1\" name=\"dei:EntityCentralIndexKey\">0009999999</ix:nonNumeric>{}",
                bt155_stage3_triple_facts("c-1", "AAA", "NASDAQ", "Common Stock")
            ),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &wrong_cik),
            Err(IxbrlCoverReject::ParseOrCik)
        );

        // NoTradingSymbolFlag=true alone, and paired with a non-empty symbol.
        let flag_only = cover(
            bt155_stage3_plain_context("c-1"),
            "<ix:nonNumeric contextRef=\"c-1\" name=\"dei:NoTradingSymbolFlag\">true</ix:nonNumeric>"
                .to_owned(),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &flag_only),
            Err(IxbrlCoverReject::ParseOrCik)
        );
        let flag_with_symbol = cover(
            bt155_stage3_plain_context("c-1"),
            format!(
                "{}<ix:nonNumeric contextRef=\"c-1\" name=\"dei:NoTradingSymbolFlag\">TRUE</ix:nonNumeric>",
                bt155_stage3_triple_facts("c-1", "AAA", "NASDAQ", "Common Stock")
            ),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &flag_with_symbol),
            Err(IxbrlCoverReject::Ambiguous)
        );

        // Exchange mismatch against expected NAS.
        let exchange_mismatch = cover(
            bt155_stage3_plain_context("c-1"),
            bt155_stage3_triple_facts("c-1", "AAA", "NYSE", "Common Stock"),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &exchange_mismatch),
            Err(IxbrlCoverReject::ExchangeMismatch)
        );
        for venue in ["Cboe BZX", "IEXG", "TXSE", "OTC", "NYSECHX"] {
            let html = cover(
                bt155_stage3_plain_context("c-1"),
                bt155_stage3_triple_facts("c-1", "AAA", venue, "Common Stock"),
            );
            assert_eq!(
                extract_ixbrl_cover_ticker("0001738177", "NAS", &html),
                Err(IxbrlCoverReject::ExchangeMismatch),
                "venue={venue}"
            );
        }

        // Non-equity-only titles.
        for title in ["Redeemable Warrants", "Preferred Stock", "Notes"] {
            let html = cover(
                bt155_stage3_plain_context("c-1"),
                bt155_stage3_triple_facts("c-1", "AAA", "NASDAQ", title),
            );
            assert_eq!(
                extract_ixbrl_cover_ticker("0001738177", "NAS", &html),
                Err(IxbrlCoverReject::NonEquity),
                "title={title}"
            );
        }

        // Invalid symbols fail closed (placeholder/lowercase/exchange name).
        for symbol in ["N/A", "lesl", "NYSE"] {
            let html = cover(
                bt155_stage3_plain_context("c-1"),
                bt155_stage3_triple_facts("c-1", symbol, "NASDAQ", "Common Stock"),
            );
            assert_eq!(
                extract_ixbrl_cover_ticker("0001738177", "NAS", &html),
                Err(IxbrlCoverReject::ParseOrCik),
                "symbol={symbol}"
            );
        }

        // Section 12(g) title only (ignored; no 12(b) triple facts).
        let section12g = cover(
            bt155_stage3_plain_context("c-1"),
            "<ix:nonNumeric contextRef=\"c-1\" name=\"dei:Security12gTitle\">Common Stock</ix:nonNumeric>"
                .to_owned(),
        );
        assert_eq!(
            extract_ixbrl_cover_ticker("0001738177", "NAS", &section12g),
            Err(IxbrlCoverReject::ParseOrCik)
        );
    }

    #[test]
    fn bt155_stage3_bulk_scan_indexes_latest_pre_delisting_ixbrl_within_365d_only() {
        let noise = bt155_stage3_columnar_json(&[
            (
                "25-NSE",
                "2024-05-01",
                "0001354457-24-001001",
                "xslF25X02/primary_doc.xml",
                false,
            ),
            (
                "10-K",
                "2024-04-15",
                "0009920001-24-001002",
                "old-10k.htm",
                true,
            ),
            (
                "8-K",
                "2024-04-15",
                "0009920001-24-001003",
                "cover8k.htm",
                true,
            ),
            (
                "10-K",
                "2023-01-01",
                "0009920001-23-001004",
                "stale10k.htm",
                true,
            ),
            (
                "10-K",
                "2024-05-02",
                "0009920001-24-001005",
                "post10k.htm",
                true,
            ),
            (
                "8-K",
                "2024-04-10",
                "0009920001-24-001006",
                "nonixbrl-cover.htm",
                false,
            ),
            (
                "S-1",
                "2024-04-12",
                "0009920001-24-001007",
                "s1.htm",
                true,
            ),
            (
                "DEF 14A",
                "2024-04-13",
                "0009920001-24-001008",
                "def14a.htm",
                true,
            ),
            (
                "8-K",
                "2024-04-14",
                "0009920001-24-001009",
                "cover.txt",
                true,
            ),
        ]);
        let ten_k = bt155_stage3_columnar_json(&[
            (
                "25-NSE",
                "2024-05-01",
                "0001354457-24-002001",
                "primary_doc.xml",
                false,
            ),
            (
                "10-K",
                "2024-04-20",
                "0009920002-24-002002",
                "b1-10k.htm",
                true,
            ),
        ]);
        let ten_q_boundary = bt155_stage3_columnar_json(&[
            (
                "25-NSE",
                "2024-05-01",
                "0001354457-24-003001",
                "primary_doc.xml",
                false,
            ),
            (
                "10-Q",
                "2023-05-02",
                "0009920003-23-003002",
                "b2-10q.htm",
                true,
            ),
        ]);
        let twenty_f = bt155_stage3_columnar_json(&[
            (
                "25-NSE",
                "2024-05-01",
                "0001354457-24-004001",
                "primary_doc.xml",
                false,
            ),
            (
                "20-F",
                "2024-03-01",
                "0009920004-24-004002",
                "b3-20f.htm",
                true,
            ),
        ]);
        let stale_only = bt155_stage3_columnar_json(&[
            (
                "25-NSE",
                "2024-05-01",
                "0001354457-24-005001",
                "primary_doc.xml",
                false,
            ),
            (
                "10-K",
                "2023-05-01",
                "0009920005-23-005002",
                "b4-stale10k.htm",
                true,
            ),
        ]);
        let paginated_main = bt155_stage3_columnar_json(&[(
            "25-NSE",
            "2024-05-01",
            "0001354457-24-006001",
            "primary_doc.xml",
            false,
        )]);
        let paginated_page = bt155_stage3_columnar_json(&[(
            "8-K",
            "2024-04-01",
            "0009920006-24-006002",
            "page-cover.htm",
            true,
        )]);

        let zip_bytes = build_zip(&[
            (
                "CIK0009920001.json",
                &serde_json::to_vec(&noise).unwrap(),
                false,
            ),
            (
                "CIK0009920002.json",
                &serde_json::to_vec(&ten_k).unwrap(),
                false,
            ),
            (
                "CIK0009920003.json",
                &serde_json::to_vec(&ten_q_boundary).unwrap(),
                false,
            ),
            (
                "CIK0009920004.json",
                &serde_json::to_vec(&twenty_f).unwrap(),
                false,
            ),
            (
                "CIK0009920005.json",
                &serde_json::to_vec(&stale_only).unwrap(),
                false,
            ),
            (
                "CIK0009920006.json",
                &serde_json::to_vec(&paginated_main).unwrap(),
                false,
            ),
            (
                "CIK0009920006-submissions-001.json",
                &serde_json::to_vec(&paginated_page).unwrap(),
                false,
            ),
        ]);
        let dir = crate::test_temp::TestTempDir::new("bt155-stage3-ixbrl");
        let zip_path = dir.join("submissions.zip");
        std::fs::write(&zip_path, zip_bytes).unwrap();
        let targets = HashSet::from(["0009999999".to_owned()]);
        let active = HashSet::new();
        let scan =
            scan_submissions_zip_with_historical(&zip_path, &targets, &active, None).unwrap();
        assert_eq!(scan.historical_entries_skipped_error, 0);
        assert_eq!(
            scan.historical.get("0009920001").unwrap().ixbrl_cover_filings,
            vec![IxbrlCoverFiling {
                form: "8-K".into(),
                filing_date: NaiveDate::from_ymd_opt(2024, 4, 15).unwrap(),
                accession_number: "0009920001-24-001003".into(),
                primary_document: "cover8k.htm".into(),
            }]
        );
        assert_eq!(
            scan.historical.get("0009920002").unwrap().ixbrl_cover_filings,
            vec![IxbrlCoverFiling {
                form: "10-K".into(),
                filing_date: NaiveDate::from_ymd_opt(2024, 4, 20).unwrap(),
                accession_number: "0009920002-24-002002".into(),
                primary_document: "b1-10k.htm".into(),
            }]
        );
        assert_eq!(
            scan.historical.get("0009920003").unwrap().ixbrl_cover_filings,
            vec![IxbrlCoverFiling {
                form: "10-Q".into(),
                filing_date: NaiveDate::from_ymd_opt(2023, 5, 2).unwrap(),
                accession_number: "0009920003-23-003002".into(),
                primary_document: "b2-10q.htm".into(),
            }]
        );
        assert_eq!(
            scan.historical.get("0009920004").unwrap().ixbrl_cover_filings,
            vec![IxbrlCoverFiling {
                form: "20-F".into(),
                filing_date: NaiveDate::from_ymd_opt(2024, 3, 1).unwrap(),
                accession_number: "0009920004-24-004002".into(),
                primary_document: "b3-20f.htm".into(),
            }]
        );
        assert!(scan
            .historical
            .get("0009920005")
            .unwrap()
            .ixbrl_cover_filings
            .is_empty());
        assert_eq!(
            scan.historical.get("0009920006").unwrap().ixbrl_cover_filings,
            vec![IxbrlCoverFiling {
                form: "8-K".into(),
                filing_date: NaiveDate::from_ymd_opt(2024, 4, 1).unwrap(),
                accession_number: "0009920006-24-006002".into(),
                primary_document: "page-cover.htm".into(),
            }]
        );
    }

    #[test]
    fn bt155_stage3_r2_nested_textblock_truncated_tag_and_symbolless_debt_row() {
        // M1: DEI cover facts nested inside an outer `us-gaap:*TextBlock` wrapper
        // `<ix:nonNumeric>` must still be extracted.
        let nested_html = r#"<html><body>
<ix:header><ix:resources>
  <xbrli:context id="c1"><xbrli:entity><xbrli:identifier>0001821806</xbrli:identifier></xbrli:entity></xbrli:context>
</ix:resources></ix:header>
<ix:nonNumeric name="us-gaap:CoverPageTextBlock" contextRef="c1">
  <div>
    <ix:nonNumeric name="dei:EntityCentralIndexKey" contextRef="c1">0001821806</ix:nonNumeric>
    <ix:nonNumeric name="dei:Security12bTitle" contextRef="c1">Common Stock, par value $0.001</ix:nonNumeric>
    <ix:nonNumeric name="dei:TradingSymbol" contextRef="c1">LESL</ix:nonNumeric>
    <ix:nonNumeric name="dei:SecurityExchangeName" contextRef="c1">NASDAQ</ix:nonNumeric>
  </div>
</ix:nonNumeric>
</body></html>"#;
        assert_eq!(
            extract_ixbrl_cover_ticker("0001821806", "NAS", nested_html),
            Ok("LESL".to_owned())
        );

        // M2: Truncated/unclosed target `<ix:nonNumeric>` must fail closed (ParseOrCik)
        // instead of returning a partial match before truncation.
        let truncated_html = r#"<html><body>
<ix:header><ix:resources>
  <xbrli:context id="c1"><xbrli:entity><xbrli:identifier>0001821806</xbrli:identifier><xbrli:segment>
    <xbrldi:explicitMember dimension="us-gaap:StatementClassOfStockAxis">us-gaap:CommonClassAMember</xbrldi:explicitMember>
  </xbrli:segment></xbrli:entity></xbrli:context>
  <xbrli:context id="c2"><xbrli:entity><xbrli:identifier>0001821806</xbrli:identifier><xbrli:segment>
    <xbrldi:explicitMember dimension="us-gaap:StatementClassOfStockAxis">us-gaap:CommonClassBMember</xbrldi:explicitMember>
  </xbrli:segment></xbrli:entity></xbrli:context>
</ix:resources></ix:header>
<ix:nonNumeric name="dei:Security12bTitle" contextRef="c1">Class A Common Stock</ix:nonNumeric>
<ix:nonNumeric name="dei:TradingSymbol" contextRef="c1">FOOA</ix:nonNumeric>
<ix:nonNumeric name="dei:SecurityExchangeName" contextRef="c1">NASDAQ</ix:nonNumeric>
<ix:nonNumeric name="dei:TradingSymbol" contextRef="c2">FOOB"#;
        assert_eq!(
            extract_ixbrl_cover_ticker("0001821806", "NAS", truncated_html),
            Err(IxbrlCoverReject::ParseOrCik)
        );

        // M3: Listed debt/notes row omitting `dei:TradingSymbol` without
        // `NoTradingSymbolFlag` must not abort a valid Common Stock row in the same table.
        let equity_plus_symbolless_notes = r#"<html><body>
<ix:header><ix:resources>
  <xbrli:context id="c_eq"><xbrli:entity><xbrli:identifier>0001821806</xbrli:identifier><xbrli:segment>
    <xbrldi:explicitMember dimension="us-gaap:StatementClassOfStockAxis">us-gaap:CommonStockMember</xbrldi:explicitMember>
  </xbrli:segment></xbrli:entity></xbrli:context>
  <xbrli:context id="c_note"><xbrli:entity><xbrli:identifier>0001821806</xbrli:identifier><xbrli:segment>
    <xbrldi:explicitMember dimension="us-gaap:StatementClassOfStockAxis">ex:SeniorNotes2029Member</xbrldi:explicitMember>
  </xbrli:segment></xbrli:entity></xbrli:context>
</ix:resources></ix:header>
<ix:nonNumeric name="dei:Security12bTitle" contextRef="c_eq">Common Stock, $0.01 par value</ix:nonNumeric>
<ix:nonNumeric name="dei:TradingSymbol" contextRef="c_eq">ACME</ix:nonNumeric>
<ix:nonNumeric name="dei:SecurityExchangeName" contextRef="c_eq">NYSE</ix:nonNumeric>
<ix:nonNumeric name="dei:Security12bTitle" contextRef="c_note">5.50% Senior Notes due 2029</ix:nonNumeric>
<ix:nonNumeric name="dei:SecurityExchangeName" contextRef="c_note">NYSE</ix:nonNumeric>
</body></html>"#;
        assert_eq!(
            extract_ixbrl_cover_ticker("0001821806", "NYS", equity_plus_symbolless_notes),
            Ok("ACME".to_owned())
        );

        // A primary-equity row omitting `dei:TradingSymbol` STILL fails closed as Ambiguous.
        let primary_missing_symbol = r#"<html><body>
<ix:header><ix:resources>
  <xbrli:context id="c_eq"><xbrli:entity><xbrli:identifier>0001821806</xbrli:identifier></xbrli:entity></xbrli:context>
</ix:resources></ix:header>
<ix:nonNumeric name="dei:Security12bTitle" contextRef="c_eq">Common Stock</ix:nonNumeric>
<ix:nonNumeric name="dei:SecurityExchangeName" contextRef="c_eq">NYSE</ix:nonNumeric>
</body></html>"#;
        assert_eq!(
            extract_ixbrl_cover_ticker("0001821806", "NYS", primary_missing_symbol),
            Err(IxbrlCoverReject::Ambiguous)
        );
    }
}
