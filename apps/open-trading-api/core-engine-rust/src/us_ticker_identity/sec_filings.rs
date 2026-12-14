//! Pure parsers for US exchange listing/delisting filings (Form 25/25-NSE,
//! CERT, 8-A12B) and streaming Central-Directory ZIP extraction of bulk
//! submissions archives.
//!
//! Boundary invariant: this module contains zero network code and zero external
//! host URLs. All outbound transport and URL construction live exclusively in
//! `sec_sync.rs`.

use super::identity_map::{FilingForm, SecFilingLifecycleEvidence};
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
/// Maximum Central Directory size we load into memory when scanning a bulk ZIP.
const MAX_CENTRAL_DIR_BYTES: u64 = 256 * 1024 * 1024;
/// Statutory effective delay for Form 25 / 25-NSE removal from listing under
/// 17 CFR 240.12d2-2(d)(1): 10 calendar days after the filing date.
const FORM25_STATUTORY_EFFECTIVE_DAYS: u64 = 10;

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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CikSubmissionsSummary {
    pub cik: String,
    #[serde(default)]
    pub entity_type: Option<String>,
    #[serde(default)]
    pub tickers: Vec<String>,
    #[serde(default)]
    pub exchanges: Vec<String>,
    /// Latest filing date of any CERT or 8-A12B observed for this CIK (used to
    /// prevent stale Form 25 exchange-transfer filings from delisting an active
    /// re-listed security).
    #[serde(default)]
    pub latest_listing_filing_date: Option<NaiveDate>,
    #[serde(default)]
    pub candidates: Vec<SubmissionFilingCandidate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ParsedForm25 {
    pub issuer_cik: String,
    pub issuer_name: String,
    pub exchange_name: String,
    pub canonical_exchange: Option<&'static str>,
    pub description_class_security: String,
    pub rule_provision: Option<String>,
    pub signature_date: Option<NaiveDate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form25EvaluationReject {
    InvalidXml,
    CikMismatch,
    UnmappedExchange,
    NonEquityClass,
    MultiSeriesFundUnmatched,
    SupersededByLaterListing,
    CurrentlyListedOnSameExchange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FirstTradingDateSkip {
    PdfNotParsed,
    NoExplicitDateStated,
    AmbiguousMultipleDates,
    OutOfFilingWindow,
    SymbolNotReferenced,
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

/// Map official Form 25-NSE `<exchange><entityName>` strings to canonical
/// identity-map exchanges (`NAS` / `NYS` / `AMS`). Unrecognized venues and
/// NYSE Arca stay `None` (never guessed, matching `sec_sync::mapped_exchange`).
pub(crate) fn map_filing_exchange(raw: &str) -> Option<&'static str> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower.contains("nasdaq") {
        return Some("NAS");
    }
    if lower.contains("nyse american")
        || lower.contains("nyse mkt")
        || lower.contains("american stock exchange")
        || lower == "amex"
    {
        return Some("AMS");
    }
    if lower.contains("arca") || lower.contains("cboe") || lower.contains("bats") {
        return None;
    }
    if lower == "nyse" || lower.contains("new york stock exchange") {
        return Some("NYS");
    }
    None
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
    let mut summary = CikSubmissionsSummary {
        cik: expected_cik.to_owned(),
        entity_type: obj
            .get("entityType")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        tickers: obj
            .get("tickers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(crate::us_candle_store::normalize_symbol)
            .collect(),
        exchanges: obj
            .get("exchanges")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        latest_listing_filing_date: None,
        candidates: Vec::new(),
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
}

/// Extract target CIK submissions summaries from a bulk `submissions.zip` file
/// by reading the ZIP Central Directory and inflating only entries whose CIK is
/// in `target_ciks` (or all CIK entries if `target_ciks` is empty).
pub(crate) fn scan_submissions_zip(
    zip_path: &Path,
    target_ciks: &HashSet<String>,
) -> Result<BTreeMap<String, CikSubmissionsSummary>> {
    let mut file = File::open(zip_path)
        .with_context(|| format!("open bulk submissions archive {}", zip_path.display()))?;
    let file_len = file.metadata()?.len();
    let entries = read_zip_central_directory(&mut file, file_len)?;
    let mut summaries: BTreeMap<String, CikSubmissionsSummary> = BTreeMap::new();
    let mut paginated: Vec<(String, ZipEntryMeta)> = Vec::new();

    for entry in entries {
        let Some((cik, is_paginated)) = classify_submission_entry_name(&entry.name) else {
            continue;
        };
        if !target_ciks.is_empty() && !target_ciks.contains(&cik) {
            continue;
        }
        if is_paginated {
            paginated.push((cik, entry));
            continue;
        }
        let bytes = read_zip_entry_bytes(&mut file, &entry)?;
        let value: Value = serde_json::from_slice(&bytes)
            .with_context(|| format!("parse {} in bulk submissions archive", entry.name))?;
        let summary = extract_submission_candidates(&cik, &value)?;
        summaries.insert(cik, summary);
    }

    for (cik, entry) in paginated {
        let Some(summary) = summaries.get_mut(&cik) else {
            continue;
        };
        let bytes = read_zip_entry_bytes(&mut file, &entry)?;
        let value: Value = serde_json::from_slice(&bytes)
            .with_context(|| format!("parse {} in bulk submissions archive", entry.name))?;
        merge_paginated_submissions(summary, &value)?;
    }

    Ok(summaries)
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

    // Locate End of Central Directory (0x06054b50) from the back.
    let eocd_pos = (0..=tail.len().saturating_sub(22))
        .rev()
        .find(|&i| &tail[i..i + 4] == b"PK\x05\x06")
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
        ensure!(
            zip64_eocd_offset + 56 <= file_len,
            "ZIP64 EOCD offset out of bounds"
        );
        file.seek(SeekFrom::Start(zip64_eocd_offset))?;
        let mut z64 = [0u8; 56];
        file.read_exact(&mut z64)?;
        ensure!(&z64[0..4] == b"PK\x06\x06", "invalid ZIP64 EOCD signature");
        total_entries = u64::from_le_bytes(z64[32..40].try_into().unwrap());
        cd_size = u64::from_le_bytes(z64[40..48].try_into().unwrap());
        cd_offset = u64::from_le_bytes(z64[48..56].try_into().unwrap());
    }

    ensure!(
        cd_size <= MAX_CENTRAL_DIR_BYTES && cd_offset.saturating_add(cd_size) <= file_len,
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
        let mut comp_size = u32::from_le_bytes(cd[cursor + 20..cursor + 24].try_into().unwrap()) as u64;
        let mut uncomp_size = u32::from_le_bytes(cd[cursor + 24..cursor + 28].try_into().unwrap()) as u64;
        let name_len = u16::from_le_bytes([cd[cursor + 28], cd[cursor + 29]]) as usize;
        let extra_len = u16::from_le_bytes([cd[cursor + 30], cd[cursor + 31]]) as usize;
        let comment_len = u16::from_le_bytes([cd[cursor + 32], cd[cursor + 33]]) as usize;
        let mut local_offset =
            u32::from_le_bytes(cd[cursor + 42..cursor + 46].try_into().unwrap()) as u64;

        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        let extra_end = name_end + extra_len;
        let next_cursor = extra_end + comment_len;
        ensure!(next_cursor <= cd.len(), "truncated ZIP central directory entry");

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

fn read_zip_entry_bytes(file: &mut File, entry: &ZipEntryMeta) -> Result<Vec<u8>> {
    ensure!(
        entry.uncompressed_size <= MAX_SUBMISSION_JSON_BYTES,
        "ZIP entry {} exceeds max size ({})",
        entry.name,
        entry.uncompressed_size
    );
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
    let data_start = entry.local_header_offset + 30 + name_len + extra_len;
    file.seek(SeekFrom::Start(data_start))?;

    let mut compressed = vec![0u8; entry.compressed_size as usize];
    file.read_exact(&mut compressed)?;

    match entry.compression_method {
        0 => Ok(compressed),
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
            Ok(out)
        }
        other => bail!(
            "unsupported ZIP compression method {other} for {}",
            entry.name
        ),
    }
}

/// Parse a raw Form 25 / 25-NSE `<notificationOfRemoval>` XML payload.
pub(crate) fn parse_form25_xml(xml: &str) -> Option<ParsedForm25> {
    if !xml.contains("notificationOfRemoval") {
        return None;
    }
    let exchange_block = xml_tag_body(xml, "exchange")?;
    let issuer_block = xml_tag_body(xml, "issuer")?;
    let raw_cik = xml_tag_body(issuer_block, "cik")?.trim();
    let issuer_cik = pad_cik(raw_cik)?;
    let issuer_name = decode_entities(xml_tag_body(issuer_block, "entityName").unwrap_or("").trim());
    let exchange_name =
        decode_entities(xml_tag_body(exchange_block, "entityName").unwrap_or("").trim());
    let description_class_security =
        decode_entities(xml_tag_body(xml, "descriptionClassSecurity")?.trim());
    if description_class_security.is_empty() {
        return None;
    }
    let rule_provision = xml_tag_body(xml, "ruleProvision")
        .map(|s| decode_entities(s.trim()))
        .filter(|s| !s.is_empty());
    let signature_date = xml_tag_body(xml, "signatureDate")
        .and_then(|s| NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok());
    let canonical_exchange = map_filing_exchange(&exchange_name);
    Some(ParsedForm25 {
        issuer_cik,
        issuer_name,
        exchange_name,
        canonical_exchange,
        description_class_security,
        rule_provision,
        signature_date,
    })
}

/// Evaluate whether a parsed Form 25 / 25-NSE XML proves delisting (`valid_to`)
/// for a target identity record. Fails closed on debt/warrant/preferred filings,
/// multi-series trust siblings, exchange transfers, and currently active listings.
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_form25_delisting(
    candidate: &SubmissionFilingCandidate,
    xml: &str,
    target_symbol: &str,
    target_series_id: Option<&str>,
    latest_listing_filing_date: Option<NaiveDate>,
    currently_listed_exchanges: &BTreeSet<String>,
    evidence_url: String,
) -> std::result::Result<SecFilingLifecycleEvidence, Form25EvaluationReject> {
    let parsed = parse_form25_xml(xml).ok_or(Form25EvaluationReject::InvalidXml)?;
    if parsed.issuer_cik != candidate.cik {
        return Err(Form25EvaluationReject::CikMismatch);
    }
    let exchange = parsed
        .canonical_exchange
        .ok_or(Form25EvaluationReject::UnmappedExchange)?;
    if latest_listing_filing_date.is_some_and(|listed| listed > candidate.filing_date) {
        return Err(Form25EvaluationReject::SupersededByLaterListing);
    }
    if currently_listed_exchanges.contains(exchange) {
        return Err(Form25EvaluationReject::CurrentlyListedOnSameExchange);
    }
    if target_series_id.is_some() {
        if !description_matches_fund_symbol(&parsed.description_class_security, target_symbol) {
            return Err(Form25EvaluationReject::MultiSeriesFundUnmatched);
        }
    } else if !is_primary_equity_class(&parsed.description_class_security) {
        return Err(Form25EvaluationReject::NonEquityClass);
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

/// Strictly distinguishes primary common equity classes from debt notes,
/// warrants, rights, units, preferred shares, and depositary preferred shares.
pub(crate) fn is_primary_equity_class(description: &str) -> bool {
    let lower = description.to_ascii_lowercase();
    if lower.contains('%') {
        return false;
    }
    const NON_EQUITY_MARKERS: &[&str] = &[
        "note",
        "debenture",
        "bond",
        "warrant",
        "right",
        "unit",
        "preferred",
        "preference",
        "senior",
        "subordinated",
        "convertible",
        "due 19",
        "due 20",
        "fixed rate",
        "floating rate",
        "medium-term",
        "deposit share",
        "depositary share",
        "trust preferred",
        "junior",
        "purchase contract",
    ];
    if NON_EQUITY_MARKERS.iter().any(|m| lower.contains(m)) {
        return false;
    }
    const PRIMARY_EQUITY_MARKERS: &[&str] = &[
        "common stock",
        "common share",
        "ordinary share",
        "american depositary share",
        "american depositary receipt",
        "capital stock",
        "shares of beneficial interest",
        "common units",
    ];
    PRIMARY_EQUITY_MARKERS.iter().any(|m| lower.contains(m))
}

fn description_matches_fund_symbol(description: &str, symbol: &str) -> bool {
    let upper = description.to_ascii_uppercase();
    let sym = symbol.to_ascii_uppercase();
    if sym.len() < 2 {
        return false;
    }
    // Require exact token boundary match around the ticker (e.g., "(SPCX)" or " SPCX ").
    let bytes = upper.as_bytes();
    let needle = sym.as_bytes();
    for pos in 0..=bytes.len().saturating_sub(needle.len()) {
        if &bytes[pos..pos + needle.len()] == needle {
            let left_ok = pos == 0 || !bytes[pos - 1].is_ascii_alphanumeric();
            let right_ok =
                pos + needle.len() == bytes.len() || !bytes[pos + needle.len()].is_ascii_alphanumeric();
            if left_ok && right_ok {
                return true;
            }
        }
    }
    false
}

/// Extract an explicitly stated exchange first trading date from a non-PDF
/// `8-A12B` or `CERT` document.
///
/// Strict no-guessing policy:
/// - PDF documents return `Err(PdfNotParsed)`.
/// - Plain filing dates are NEVER substituted for first trading dates.
/// - Ambiguous (multiple distinct) or out-of-window dates fail closed.
pub(crate) fn extract_explicit_first_trading_date(
    primary_document: &str,
    raw_bytes: &[u8],
    filing_date: NaiveDate,
    expected_symbol: Option<&str>,
) -> std::result::Result<NaiveDate, FirstTradingDateSkip> {
    if is_pdf_document(primary_document, raw_bytes) {
        return Err(FirstTradingDateSkip::PdfNotParsed);
    }
    let raw_text = String::from_utf8_lossy(raw_bytes);
    let plain = strip_html_and_normalize(&raw_text);

    if let Some(sym) = expected_symbol {
        if !description_matches_fund_symbol(&plain, sym) {
            return Err(FirstTradingDateSkip::SymbolNotReferenced);
        }
    }

    static TRADING_DATE_RE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(?:(?:expected\s+to\s+|will\s+|scheduled\s+to\s+)?(?:commence|begin)\s+trading[^.;\n]{0,120}?(?:on|effective)(?:\s+or\s+about)?\s+|first\s+day\s+of\s+trading[^.;\n]{0,80}?|trading[^.;\n]{0,80}?(?:commenced|began|will\s+commence|will\s+begin)[^.;\n]{0,80}?on\s+)(January|February|March|April|May|June|July|August|September|October|November|December)\s+([0-3]?\d),\s+((?:19|20)\d{2})",
        )
        .expect("valid explicit first trading date regex")
    });

    let mut found = BTreeSet::new();
    for caps in TRADING_DATE_RE.captures_iter(&plain) {
        let (Some(month), Some(day), Some(year)) = (caps.get_group(1), caps.get_group(2), caps.get_group(3)) else {
            continue;
        };
        let month_str = &plain[month.start..month.end];
        let day_str = &plain[day.start..day.end];
        let year_str = &plain[year.start..year.end];
        if let Some(date) = parse_english_date(month_str, day_str, year_str) {
            found.insert(date);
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
    Ok(date)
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

fn xml_tag_body<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(&xml[start..end])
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
            // Local file header
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&comp_len.to_le_bytes());
            out.extend_from_slice(&uncomp_len.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&payload);
            // Central directory header
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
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
        // EOCD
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
<notificationOfRemoval>
  <schemaVersion>X0203</schemaVersion>
  <exchange>
    <cik>0001354457</cik>
    <entityName>{exchange}</entityName>
  </exchange>
  <issuer>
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
    fn form25_accepts_common_stock_and_computes_statutory_10_day_valid_to() {
        let cand = SubmissionFilingCandidate {
            cik: "0001738177".into(),
            form: "25-NSE".into(),
            filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap(),
            accession_number: "0001354457-24-000111".into(),
            primary_document: "primary_doc.xml".into(),
            primary_doc_description: String::new(),
        };
        let xml = sample_form25_xml("0001738177", "Nasdaq Stock Market LLC", "Common Stock, par value $0.001 per share");
        let ev = evaluate_form25_delisting(
            &cand,
            &xml,
            "OLDX",
            None,
            None,
            &BTreeSet::new(),
            "https://example.invalid/25nse.xml".into(),
        )
        .expect("common stock Form 25-NSE must be accepted");
        assert_eq!(ev.valid_from, None);
        assert_eq!(ev.valid_to, Some(NaiveDate::from_ymd_opt(2024, 5, 11).unwrap()));
        assert_eq!(ev.exchange.as_deref(), Some("NAS"));
        assert_eq!(ev.form, FilingForm::TwentyFiveNse);
    }

    #[test]
    fn form25_rejects_debt_warrants_preferred_and_multi_series_siblings() {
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
            "Units, each consisting of one share of Common Stock and one-half Warrant",
            "5.25% Senior Subordinated Debentures due 2030",
        ] {
            let xml = sample_form25_xml("0000320193", "New York Stock Exchange LLC", desc);
            let err = evaluate_form25_delisting(
                &cand,
                &xml,
                "AAPL",
                None,
                None,
                &BTreeSet::new(),
                "https://example.invalid/debt25.xml".into(),
            )
            .unwrap_err();
            assert_eq!(err, Form25EvaluationReject::NonEquityClass, "desc={desc}");
        }

        // Multi-series trust sibling protection (e.g., EA Series Trust AOT ETF must not delist IA)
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
            "Sophus Capital Emerging Market ETF",
        );
        let err = evaluate_form25_delisting(
            &fund_cand,
            &xml,
            "QQAI",
            Some("S000086881"),
            None,
            &BTreeSet::new(),
            "https://example.invalid/etf25.xml".into(),
        )
        .unwrap_err();
        assert_eq!(err, Form25EvaluationReject::MultiSeriesFundUnmatched);
    }

    #[test]
    fn form25_rejects_exchange_transfer_and_currently_active_listing() {
        let cand = SubmissionFilingCandidate {
            cik: "0001738177".into(),
            form: "25-NSE".into(),
            filing_date: NaiveDate::from_ymd_opt(2024, 5, 1).unwrap(),
            accession_number: "0001354457-24-000333".into(),
            primary_document: "primary_doc.xml".into(),
            primary_doc_description: String::new(),
        };
        let xml = sample_form25_xml("0001738177", "New York Stock Exchange LLC", "Common Stock");
        assert_eq!(
            evaluate_form25_delisting(
                &cand,
                &xml,
                "XFER",
                None,
                Some(NaiveDate::from_ymd_opt(2024, 5, 5).unwrap()),
                &BTreeSet::new(),
                "https://example.invalid/xfer.xml".into(),
            )
            .unwrap_err(),
            Form25EvaluationReject::SupersededByLaterListing
        );
        let active = BTreeSet::from(["NYS".to_owned()]);
        assert_eq!(
            evaluate_form25_delisting(
                &cand,
                &xml,
                "XFER",
                None,
                None,
                &active,
                "https://example.invalid/active.xml".into(),
            )
            .unwrap_err(),
            Form25EvaluationReject::CurrentlyListedOnSameExchange
        );
    }

    #[test]
    fn first_trading_date_requires_explicit_text_and_never_guesses_pdf_or_filing_date() {
        let filing = NaiveDate::from_ymd_opt(2026, 6, 10).unwrap();
        // PDF CERT is never parsed/guessed.
        assert_eq!(
            extract_explicit_first_trading_date("SPCX_8A_Cert.pdf", b"%PDF-1.7 fake", filing, Some("SPCX")),
            Err(FirstTradingDateSkip::PdfNotParsed)
        );
        // Plain 8-A12B without explicit trading date stays provisional (no filingDate approximation!).
        let no_date_html = b"<html><body>FORM 8-A12B filed June 10, 2026 for Common Stock (SPCX) on The Nasdaq Stock Market LLC.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date("form8a.htm", no_date_html, filing, Some("SPCX")),
            Err(FirstTradingDateSkip::NoExplicitDateStated)
        );
        // Explicit first trading day statement succeeds.
        let explicit_html = b"<html><body>The Class A Common Stock (symbol: SPCX) is expected to commence trading on The Nasdaq Stock Market LLC on June 12, 2026.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date("form8a.htm", explicit_html, filing, Some("SPCX")),
            Ok(NaiveDate::from_ymd_opt(2026, 6, 12).unwrap())
        );
        // Ambiguous two different dates fail closed.
        let ambig_html = b"<html><body>SPCX will commence trading on Nasdaq on June 12, 2026; warrants begin trading on Nasdaq on June 15, 2026.</body></html>";
        assert_eq!(
            extract_explicit_first_trading_date("form8a.htm", ambig_html, filing, Some("SPCX")),
            Err(FirstTradingDateSkip::AmbiguousMultipleDates)
        );
    }

    #[test]
    fn scan_submissions_zip_reads_stored_deflated_and_paginated_entries() {
        let main_json = serde_json::json!({
            "entityType": "operating",
            "tickers": ["OLDX"],
            "exchanges": ["Nasdaq"],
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
    }
}
