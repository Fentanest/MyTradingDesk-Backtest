//! Pure shared KR/US symbol master parsers, lifecycle/sanity helpers, and US
//! ticker normalization (D578-XCORE-RUST-007). Byte-identical between WTS and
//! BT with zero file/network I/O.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;

use anyhow::{bail, Context, Result};
use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Symbol {
    pub code: String,
    pub name: String,
    pub market: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomesticMasterSymbol {
    pub code: String,
    pub name: String,
    pub market: String,
    pub etf_gubun: String,
    pub security_group: String,
    pub is_spac: bool,
}

/// Append-only-in-meaning membership ledger for point-in-time backtests.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DomesticLifecycleLedger {
    pub schema_version: u32,
    pub updated_at: String,
    #[serde(default)]
    pub symbols: BTreeMap<String, DomesticLifecycleSymbol>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DomesticLifecycleSymbol {
    pub code: String,
    #[serde(default)]
    pub generations: Vec<DomesticLifecycleGeneration>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomesticLifecycleGeneration {
    pub generation: u32,
    pub name: String,
    pub market: String,
    pub etf_gubun: String,
    pub security_group: String,
    pub is_spac: bool,
    pub first_observed_at: String,
    pub last_observed_at: String,
    #[serde(default)]
    pub inactive_observed_at: Option<String>,
    #[serde(default)]
    pub relisted_after: Option<String>,
}

pub(crate) fn same_identity(
    left: &DomesticLifecycleGeneration,
    right: &DomesticMasterSymbol,
) -> bool {
    left.name == right.name
        && left.market == right.market
        && left.etf_gubun == right.etf_gubun
        && left.security_group == right.security_group
        && left.is_spac == right.is_spac
}

/// Return the one observed generation active at `at`. `None` is intentionally
/// ambiguous between inactive and pre-ledger history; callers that require PIT
/// membership must fail closed rather than backfill it from today's master.
pub fn lifecycle_generation_at<'a>(
    ledger: &'a DomesticLifecycleLedger,
    code: &str,
    at: &str,
) -> Option<&'a DomesticLifecycleGeneration> {
    let query = chrono::DateTime::parse_from_rfc3339(at).ok()?;
    ledger
        .symbols
        .get(code)?
        .generations
        .iter()
        .find(|generation| {
            let Ok(first) = chrono::DateTime::parse_from_rfc3339(&generation.first_observed_at)
            else {
                return false;
            };
            let before_inactive = generation
                .inactive_observed_at
                .as_deref()
                .map(chrono::DateTime::parse_from_rfc3339)
                .transpose()
                .ok()
                .flatten()
                .is_none_or(|inactive| query < inactive);
            first <= query && before_inactive
        })
}

/// Minimum ratio of rows accepted relative to the previous successful snapshot.
/// Setting `0` disables the floor check as an operational escape hatch.
pub(crate) fn sanity_min_ratio() -> f64 {
    std::env::var("SYMBOL_MASTER_SANITY_MIN_RATIO")
        .or_else(|_| std::env::var("KIS_MASTER_SANITY_MIN_RATIO"))
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| (0.0..=1.0).contains(v))
        .unwrap_or(0.7)
}

/// Extract the first entry of a single-entry ZIP archive (STORED or DEFLATE)
/// without data-descriptor streaming.
pub(crate) fn unzip_first_entry(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 30 || &data[0..4] != b"PK\x03\x04" {
        anyhow::bail!("not a ZIP archive (no PK header)");
    }
    let flags = u16::from_le_bytes([data[6], data[7]]);
    if flags & 0x08 != 0 {
        anyhow::bail!("zip local header has the data-descriptor bit set; size fields are unusable");
    }
    let compression = u16::from_le_bytes([data[8], data[9]]);
    let compressed_size = u32::from_le_bytes([data[18], data[19], data[20], data[21]]) as usize;
    let uncompressed_size = u32::from_le_bytes([data[22], data[23], data[24], data[25]]) as usize;
    let name_len = u16::from_le_bytes([data[26], data[27]]) as usize;
    let extra_len = u16::from_le_bytes([data[28], data[29]]) as usize;
    let body_start = 30 + name_len + extra_len;
    let body_end = body_start
        .checked_add(compressed_size)
        .context("zip header size overflow")?;
    if body_end > data.len() {
        anyhow::bail!(
            "zip body truncated: need {body_end} bytes, archive has {}",
            data.len()
        );
    }

    let body = &data[body_start..body_end];
    match compression {
        0 => Ok(body.to_vec()),
        8 => {
            const RESERVE_CAP: usize = 64 << 20;
            let reserve = uncompressed_size.max(body.len() * 2).min(RESERVE_CAP);
            let mut out = Vec::with_capacity(reserve);
            let mut decoder = DeflateDecoder::new(body);
            decoder.read_to_end(&mut out).context("inflate")?;
            Ok(out)
        }
        n => anyhow::bail!("unsupported zip compression method: {n}"),
    }
}

/// Parse one fixed-width domestic master file (code at 0..9, 40-byte CP949 name at 21..61).
#[allow(dead_code)]
pub fn parse_mst(bytes: &[u8], market: &'static str) -> Vec<Symbol> {
    let mut out = Vec::new();
    for line in bytes.split(|b| *b == b'\n') {
        if line.len() < 61 {
            continue;
        }
        let code = ascii_trim(&line[0..9]);
        if code.is_empty() {
            continue;
        }
        let name = decode_name(&line[21..61]);
        if name.is_empty() {
            continue;
        }
        out.push(Symbol {
            code,
            name,
            market: market.to_string(),
        });
    }
    out
}

#[allow(dead_code)]
pub(crate) fn ascii_trim(b: &[u8]) -> String {
    String::from_utf8_lossy(b).trim().to_string()
}

/// Decode a CP949 byte slice via `encoding_rs::EUC_KR`.
#[allow(dead_code)]
pub(crate) fn decode_name(b: &[u8]) -> String {
    let end = b
        .iter()
        .rposition(|&c| c != 0 && c != b' ')
        .map(|i| i + 1)
        .unwrap_or(0);
    let slice = &b[..end];
    let (decoded, _enc, _had_errors) = encoding_rs::EUC_KR.decode(slice);
    decoded.trim().to_string()
}

/// Specification for one US exchange master file.
#[derive(Debug, Clone, Copy)]
pub struct MasterSourceSpec {
    pub exchange: &'static str,
    pub exchange_id: &'static str,
    pub file: &'static str,
}

/// Ordered US master download sources; earlier exchange wins on symbol collision.
pub const SOURCES: [MasterSourceSpec; 3] = [
    MasterSourceSpec {
        exchange: "NAS",
        exchange_id: "22",
        file: "nasmst.cod.zip",
    },
    MasterSourceSpec {
        exchange: "NYS",
        exchange_id: "21",
        file: "nysmst.cod.zip",
    },
    MasterSourceSpec {
        exchange: "AMS",
        exchange_id: "23",
        file: "amsmst.cod.zip",
    },
];

const FIELD_COUNT: usize = 24;
const F_NATIONAL_CODE: usize = 0;
const F_EXCHANGE_ID: usize = 1;
const F_EXCHANGE_CODE: usize = 2;
const F_EXCHANGE_NAME: usize = 3;
const F_SYMBOL: usize = 4;
const F_KOREA_NAME: usize = 6;
const F_ENGLISH_NAME: usize = 7;
const F_SECURITY_TYPE: usize = 8;
const F_CURRENCY: usize = 9;
const F_INDUSTRY_CODE: usize = 19;
const F_TICK_SIZE_TYPE: usize = 21;
const F_CLASSIFICATION: usize = 22;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsMasterRecord {
    pub raw_symbol: String,
    pub exchange: String,
    pub exchange_id: String,
    pub exchange_name: String,
    pub name_ko: String,
    pub name_en: String,
    pub security_type: String,
    pub currency: String,
    pub industry_code: String,
    pub tick_size_type: String,
    pub classification: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ParseOutcome {
    pub records: Vec<UsMasterRecord>,
    pub skipped_field_count: usize,
    pub skipped_empty_symbol: usize,
    pub exchange_mismatch: usize,
}

/// Parse one tab-delimited 24-field US master (`.COD`) payload.
pub fn parse_cod(bytes: &[u8], spec: MasterSourceSpec) -> ParseOutcome {
    let mut out = ParseOutcome::default();
    for line in bytes.split(|b| *b == b'\n') {
        let line = match line.last() {
            Some(b'\r') => &line[..line.len() - 1],
            _ => line,
        };
        if line.is_empty() {
            continue;
        }
        let fields: Vec<&[u8]> = line.split(|b| *b == b'\t').collect();
        if fields.len() != FIELD_COUNT {
            out.skipped_field_count += 1;
            continue;
        }
        let raw_symbol = decode_field(fields[F_SYMBOL]);
        if raw_symbol.is_empty() {
            out.skipped_empty_symbol += 1;
            continue;
        }
        let exchange = decode_field(fields[F_EXCHANGE_CODE]);
        let exchange_id = decode_field(fields[F_EXCHANGE_ID]);
        if !exchange.eq_ignore_ascii_case(spec.exchange) || exchange_id != spec.exchange_id {
            out.exchange_mismatch += 1;
        }
        out.records.push(UsMasterRecord {
            raw_symbol,
            exchange,
            exchange_id,
            exchange_name: decode_field(fields[F_EXCHANGE_NAME]),
            name_ko: decode_field(fields[F_KOREA_NAME]),
            name_en: decode_field(fields[F_ENGLISH_NAME]),
            security_type: decode_field(fields[F_SECURITY_TYPE]),
            currency: decode_field(fields[F_CURRENCY]),
            industry_code: decode_field(fields[F_INDUSTRY_CODE]),
            tick_size_type: decode_field(fields[F_TICK_SIZE_TYPE]),
            classification: decode_field(fields[F_CLASSIFICATION]),
        });
        debug_assert_eq!(decode_field(fields[F_NATIONAL_CODE]), "US");
    }
    out
}

fn decode_field(b: &[u8]) -> String {
    let (decoded, _enc, _had_errors) = encoding_rs::EUC_KR.decode(b);
    decoded.trim().to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsMasterCatalogEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(flatten)]
    pub record: UsMasterRecord,
    pub exchcd: String,
    pub eligible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclude_reason: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsMasterSourceMeta {
    pub exchange: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
    pub zip_bytes: usize,
    pub raw_bytes: usize,
    pub records: usize,
    #[serde(default)]
    pub skipped_field_count: usize,
    #[serde(default)]
    pub skipped_empty_symbol: usize,
    #[serde(default)]
    pub exchange_mismatch: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archived_zip: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsMasterCounts {
    pub total: usize,
    pub eligible: usize,
    pub excluded: usize,
    pub by_exchange: BTreeMap<String, usize>,
    pub by_security_type: BTreeMap<String, usize>,
    pub by_exclude_reason: BTreeMap<String, usize>,
    pub eligible_by_exchcd: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsMasterCatalog {
    pub synced_at: String,
    pub sources: Vec<UsMasterSourceMeta>,
    pub counts: UsMasterCounts,
    pub symbols: Vec<UsMasterCatalogEntry>,
}

/// Validate per-exchange row counts against the previous catalog snapshot.
pub fn check_sanity(prev: Option<&UsMasterCatalog>, next: &UsMasterCatalog) -> Result<()> {
    for src in &next.sources {
        if src.records == 0 {
            bail!(
                "{} 마스터가 0건 — 기존 명단을 덮어쓰지 않는다 ({})",
                src.exchange,
                src.url
            );
        }
    }
    if next.counts.eligible == 0 {
        bail!("대상 종목이 0건 — 기존 명단을 덮어쓰지 않는다");
    }
    let Some(prev) = prev else {
        return Ok(());
    };
    let ratio = sanity_min_ratio();
    if ratio <= 0.0 {
        return Ok(());
    }
    for src in &next.sources {
        let Some(before) = prev
            .sources
            .iter()
            .find(|s| s.exchange == src.exchange)
            .map(|s| s.records)
        else {
            continue;
        };
        if before == 0 {
            continue;
        }
        let floor = (before as f64 * ratio).round() as usize;
        if src.records < floor {
            bail!(
                "{} 마스터가 {}건으로 직전 {}건 대비 {:.0}% 미만이다 — 기존 명단을 유지한다",
                src.exchange,
                src.records,
                before,
                ratio * 100.0
            );
        }
    }
    Ok(())
}

/// Pure JSON parser and symbol indexer for `us-symbols.json` manifest content.
pub(crate) fn parse_manifest_rows(
    text: &str,
    path_display: &str,
) -> Result<BTreeMap<String, Map<String, Value>>> {
    if text.trim().is_empty() {
        return Ok(BTreeMap::new());
    }
    let rows: Vec<Value> = serde_json::from_str(text)
        .with_context(|| format!("{path_display} 파싱 실패 — 덮어쓰지 않는다"))?;
    let mut index = BTreeMap::new();
    for row in rows {
        let Value::Object(obj) = row else {
            bail!("{path_display} 에 객체가 아닌 행이 있다 — 덮어쓰지 않는다");
        };
        let Some(symbol) = obj
            .get("symbol")
            .and_then(Value::as_str)
            .map(str::to_string)
        else {
            bail!("{path_display} 에 symbol 없는 행이 있다 — 덮어쓰지 않는다");
        };
        if index.insert(symbol.clone(), obj).is_some() {
            tracing::warn!("us-symbols.json 에 중복 심볼 {symbol} — 마지막 행을 남긴다");
        }
    }
    Ok(index)
}

/// Ticker normalization: uppercase `A-Z0-9.-`, 1..=16 chars, no `..` path traversal.
pub fn normalize_symbol(raw: &str) -> Option<String> {
    let s = raw.trim().to_ascii_uppercase();
    if s.is_empty() || s.len() > 16 {
        return None;
    }
    if s.bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
        && !s.contains("..")
    {
        Some(s)
    } else {
        None
    }
}

/// Build an immutable symbol lookup index over a slice of registry entries.
pub(crate) fn build_symbol_index<'a, T>(
    entries: &'a [T],
    key_fn: impl Fn(&'a T) -> &'a str,
) -> HashMap<&'a str, &'a T> {
    entries.iter().map(|e| (key_fn(e), e)).collect()
}
