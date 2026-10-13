//! Official Nasdaq Trader directory collector and parity gate.
//!
//! This module deliberately does not promote `us-symbols.json`. The existing
//! KIS public master remains a read-only safety net until count, symbol,
//! exchange, ETF and representative LS subscription gates all pass.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const NASDAQ_LISTED_URL: &str = "https://www.nasdaqtrader.com/dynamic/SymDir/nasdaqlisted.txt";
const OTHER_LISTED_URL: &str = "https://www.nasdaqtrader.com/dynamic/SymDir/otherlisted.txt";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NasdaqDirectorySymbol {
    pub symbol: String,
    pub name: String,
    /// Nasdaq Trader 원문 상장거래소. 브로커 주문/시세 라우팅 코드와 섞지 않는다.
    pub listing_exchange: String,
    /// Nasdaq Trader의 원 심볼 축. 클래스주 표기 변환은 이 값을 덮어쓰지 않는다.
    pub act_symbol: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cqs_symbol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nasdaq_symbol: Option<String>,
    pub etf: bool,
    pub source: String,
}

#[derive(Debug, Default)]
struct ParsedDirectory {
    symbols: Vec<NasdaqDirectorySymbol>,
    creation_time: String,
    listing_exchange_counts: BTreeMap<String, usize>,
}

fn listing_exchange_name(code: &str) -> String {
    match code {
        "Q" => "NASDAQ",
        "A" => "NYSE_AMERICAN",
        "N" => "NYSE",
        "P" => "NYSE_ARCA",
        "Z" => "CBOE_BZX",
        "V" => "IEX",
        other => other,
    }
    .to_string()
}

fn clean_symbol(value: &str) -> Option<String> {
    let symbol = value.trim().to_ascii_uppercase();
    (!symbol.is_empty()
        && symbol.len() <= 16
        && symbol.bytes().all(|byte| {
            byte.is_ascii_uppercase() || byte.is_ascii_digit() || b".-".contains(&byte)
        }))
    .then_some(symbol)
}

fn parse_nasdaq_listed(text: &str) -> Result<ParsedDirectory> {
    let mut lines = text.lines();
    let header = lines
        .next()
        .unwrap_or_default()
        .trim_start_matches('\u{feff}');
    if header != "Symbol|Security Name|Market Category|Test Issue|Financial Status|Round Lot Size|ETF|NextShares" {
        anyhow::bail!("unexpected nasdaqlisted header: {header}");
    }
    let mut out = ParsedDirectory::default();
    for line in lines {
        if line.starts_with("File Creation Time:") {
            out.creation_time = line.split('|').next().unwrap_or_default().to_string();
            continue;
        }
        let fields: Vec<&str> = line.split('|').collect();
        if fields.len() != 8 || fields[3].trim() != "N" {
            continue;
        }
        let Some(symbol) = clean_symbol(fields[0]) else {
            continue;
        };
        *out.listing_exchange_counts
            .entry("Q".to_string())
            .or_insert(0) += 1;
        out.symbols.push(NasdaqDirectorySymbol {
            symbol: symbol.clone(),
            name: fields[1].trim().to_string(),
            listing_exchange: listing_exchange_name("Q"),
            act_symbol: symbol.clone(),
            cqs_symbol: None,
            nasdaq_symbol: Some(symbol),
            etf: fields[6].trim() == "Y",
            source: "nasdaqlisted".to_string(),
        });
    }
    if out.creation_time.is_empty() || out.symbols.is_empty() {
        anyhow::bail!("nasdaqlisted missing creation time or symbols");
    }
    Ok(out)
}

fn parse_other_listed(text: &str) -> Result<ParsedDirectory> {
    let mut lines = text.lines();
    let header = lines
        .next()
        .unwrap_or_default()
        .trim_start_matches('\u{feff}');
    if header != "ACT Symbol|Security Name|Exchange|CQS Symbol|ETF|Round Lot Size|Test Issue|NASDAQ Symbol" {
        anyhow::bail!("unexpected otherlisted header: {header}");
    }
    let mut out = ParsedDirectory::default();
    for line in lines {
        if line.starts_with("File Creation Time:") {
            out.creation_time = line.split('|').next().unwrap_or_default().to_string();
            continue;
        }
        let fields: Vec<&str> = line.split('|').collect();
        if fields.len() != 8 || fields[6].trim() != "N" {
            continue;
        }
        let exchange_code = fields[2].trim();
        *out.listing_exchange_counts
            .entry(exchange_code.to_string())
            .or_insert(0) += 1;
        let Some(symbol) = clean_symbol(fields[0]) else {
            continue;
        };
        let cqs_symbol = clean_symbol(fields[3]);
        let nasdaq_symbol = clean_symbol(fields[7]);
        out.symbols.push(NasdaqDirectorySymbol {
            symbol: symbol.clone(),
            name: fields[1].trim().to_string(),
            listing_exchange: listing_exchange_name(exchange_code),
            act_symbol: symbol,
            cqs_symbol,
            nasdaq_symbol,
            etf: fields[4].trim() == "Y",
            source: "otherlisted".to_string(),
        });
    }
    if out.creation_time.is_empty() || out.symbols.is_empty() {
        anyhow::bail!("otherlisted missing creation time or symbols");
    }
    Ok(out)
}

#[derive(Debug, Deserialize)]
struct CurrentManifestSymbol {
    symbol: String,
    exchange: String,
    #[serde(default)]
    exchcd: String,
    #[serde(default)]
    security_type: String,
}

pub async fn collect_parity(data_root: &str, http: &reqwest::Client) -> Result<Value> {
    // Exactly two official directory requests. No KIS or LS request occurs here.
    let (nasdaq_text, other_text) = tokio::try_join!(
        async {
            http.get(NASDAQ_LISTED_URL)
                .send()
                .await?
                .error_for_status()?
                .text()
                .await
        },
        async {
            http.get(OTHER_LISTED_URL)
                .send()
                .await?
                .error_for_status()?
                .text()
                .await
        },
    )?;
    let nasdaq = parse_nasdaq_listed(&nasdaq_text)?;
    let other = parse_other_listed(&other_text)?;

    let mut by_symbol = BTreeMap::new();
    for row in nasdaq.symbols.into_iter().chain(other.symbols) {
        by_symbol.entry(row.symbol.clone()).or_insert(row);
    }
    let symbols: Vec<NasdaqDirectorySymbol> = by_symbol.into_values().collect();
    let fetched_at = chrono::Utc::now().to_rfc3339();
    let catalog = json!({
        "fetched_at": fetched_at,
        "sources": [
            {"url": NASDAQ_LISTED_URL, "creation_time": nasdaq.creation_time},
            {"url": OTHER_LISTED_URL, "creation_time": other.creation_time},
        ],
        "listing_exchange_counts": {
            "nasdaqlisted": nasdaq.listing_exchange_counts,
            "otherlisted": other.listing_exchange_counts,
        },
        "symbols": symbols,
    });

    let current_path = crate::us_candle_store::manifest_path(data_root);
    let current: Vec<CurrentManifestSymbol> = serde_json::from_str(
        &std::fs::read_to_string(&current_path)
            .with_context(|| format!("read {}", current_path.display()))?,
    )
    .context("parse current us-symbols.json")?;
    let official_rows = catalog["symbols"].as_array().context("catalog symbols")?;
    let official: BTreeMap<String, (&str, bool)> = official_rows
        .iter()
        .filter_map(|row| {
            Some((
                row.get("symbol")?.as_str()?.to_string(),
                (
                    row.get("listing_exchange")?.as_str()?,
                    row.get("etf")?.as_bool()?,
                ),
            ))
        })
        .collect();
    let current_map: BTreeMap<String, (&str, bool)> = current
        .iter()
        .map(|row| {
            (
                row.symbol.trim().to_ascii_uppercase(),
                (row.exchange.as_str(), row.security_type.trim() == "3"),
            )
        })
        .collect();
    let official_set: BTreeSet<&String> = official.keys().collect();
    let current_set: BTreeSet<&String> = current_map.keys().collect();
    let missing_from_current: Vec<&String> =
        official_set.difference(&current_set).copied().collect();
    let missing_from_official: Vec<&String> =
        current_set.difference(&official_set).copied().collect();
    // 상장거래소와 broker market은 서로 다른 축이라 문자열 동등 비교를 하지
    // 않는다. 대신 모든 행에 현재 manifest의 라우팅 후보와 그 근거를 붙여
    // live LS tick gate가 개별 상장거래소별로 판정하게 한다.
    let current_by_symbol: BTreeMap<String, &CurrentManifestSymbol> = current
        .iter()
        .map(|row| (row.symbol.trim().to_ascii_uppercase(), row))
        .collect();
    let shadow_symbols = official_rows
        .iter()
        .filter_map(|row| {
            let symbol = row.get("symbol")?.as_str()?;
            let listing = row.get("listing_exchange")?.as_str()?;
            let current = current_by_symbol.get(symbol);
            let (broker_market, ls_exchcd, routing_evidence) = match listing {
                "NASDAQ" => (Some("NAS"), Some("82"), "official_ls_nasdaq_route"),
                "NYSE" => (Some("NYS"), Some("81"), "official_ls_nyse_route"),
                _ => (
                    current.map(|item| item.exchange.as_str()),
                    current
                        .map(|item| item.exchcd.as_str())
                        .filter(|value| !value.is_empty()),
                    if current.is_some() {
                        "current_manifest_unverified"
                    } else {
                        "unavailable"
                    },
                ),
            };
            Some(json!({
                "symbol": symbol,
                "name": row.get("name"),
                "listing_exchange": listing,
                "act_symbol": row.get("act_symbol"),
                "cqs_symbol": row.get("cqs_symbol"),
                "nasdaq_symbol": row.get("nasdaq_symbol"),
                "etf": row.get("etf"),
                "broker_market": broker_market,
                "ls_exchcd": ls_exchcd,
                "routing_evidence": routing_evidence,
                "live_tick_verified": false,
            }))
        })
        .collect::<Vec<_>>();
    let etf_mismatch = official
        .iter()
        .filter(|(symbol, (_, etf))| {
            current_map
                .get(*symbol)
                .is_some_and(|(_, current_etf)| current_etf != etf)
        })
        .count();
    let core_samples = ["AAPL", "NVDA", "IBM", "QQQ"];
    let core_samples_ok = core_samples
        .iter()
        .all(|symbol| official.contains_key(*symbol) && current_map.contains_key(*symbol));
    let count_match = official.len() == current_map.len();
    let symbol_match = missing_from_current.is_empty() && missing_from_official.is_empty();
    let ls_subscription_probe_passed = false;
    let promotion_allowed = count_match
        && symbol_match
        && etf_mismatch == 0
        && core_samples_ok
        && ls_subscription_probe_passed;
    let report = json!({
        "checked_at": fetched_at,
        "status": if promotion_allowed { "pass" } else { "blocked" },
        "promotion_allowed": promotion_allowed,
        "official_supported_count": official.len(),
        "current_kis_manifest_count": current_map.len(),
        "count_match": count_match,
        "missing_from_current_count": missing_from_current.len(),
        "missing_from_current_sample": missing_from_current.into_iter().take(30).collect::<Vec<_>>(),
        "missing_from_official_count": missing_from_official.len(),
        "missing_from_official_sample": missing_from_official.into_iter().take(30).collect::<Vec<_>>(),
        "listing_and_routing_axes_separate": true,
        "etf_mismatch_count": etf_mismatch,
        "core_samples": core_samples,
        "core_samples_ok": core_samples_ok,
        "ls_subscription_probe_passed": ls_subscription_probe_passed,
        "decision": "keep_read_only_kis_public_master_until_all_parity_gates_pass",
    });

    let root = Path::new(data_root).join("catalog/nasdaq");
    crate::backfill_util::write_atomic(
        &root.join("us-master-latest.json"),
        &serde_json::to_string_pretty(&catalog)?,
    )?;
    crate::backfill_util::write_atomic(
        &root.join("parity-latest.json"),
        &serde_json::to_string_pretty(&report)?,
    )?;
    crate::backfill_util::write_atomic(
        &root.join("shadow-routing-latest.json"),
        &serde_json::to_string_pretty(&json!({
            "generated_at": fetched_at,
            "promotion_allowed": false,
            "contract": {
                "listing_exchange_is_not_broker_market": true,
                "p_z_v_are_never_blanket_mapped_to_ams": true,
                "live_trade_tick_required_before_promotion": true,
                "raw_symbol_axes_are_preserved": true,
            },
            "symbols": shadow_symbols,
        }))?,
    )?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_official_directories_and_preserves_arca_as_listing_axis() {
        let nasdaq = "Symbol|Security Name|Market Category|Test Issue|Financial Status|Round Lot Size|ETF|NextShares\nAAPL|Apple|Q|N|N|100|N|N\nZZZZ|Test|Q|Y|N|100|N|N\nFile Creation Time: 0826202603:02|||||||\n";
        let other = "ACT Symbol|Security Name|Exchange|CQS Symbol|ETF|Round Lot Size|Test Issue|NASDAQ Symbol\nIBM|IBM|N|IBM|N|100|N|IBM\nSPY|SPDR|P|SPY|Y|100|N|SPY\nTEST|Test|A|TEST|N|100|Y|TEST\nFile Creation Time: 0826202603:02||||||\n";
        let nasdaq = parse_nasdaq_listed(nasdaq).unwrap();
        let other = parse_other_listed(other).unwrap();
        assert_eq!(nasdaq.symbols.len(), 1);
        assert_eq!(nasdaq.symbols[0].listing_exchange, "NASDAQ");
        assert_eq!(other.symbols.len(), 2);
        assert_eq!(other.symbols[0].listing_exchange, "NYSE");
        assert_eq!(other.symbols[1].listing_exchange, "NYSE_ARCA");
        assert_eq!(other.listing_exchange_counts.get("P"), Some(&1));
    }
}
