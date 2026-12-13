//! Historical KRW fills. KRX rules §32/§18/§27; ETF §32 effective 2005-07-18 / 2023-12-11.
//! The 1998-03-02 lower bound is the approved scope, not a verified pre-2005 archive.
use std::{collections::BTreeMap, path::Path};
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KrxInstrument {
    pub market: String,
    pub product: String,
}

pub fn tick_size(price: f64, date: &str, instrument: &KrxInstrument) -> Result<f64> {
    if date < "1998-03-02" { bail!("KRX_TICK_DATE_UNSUPPORTED: {date}"); }
    if !matches!(instrument.market.as_str(), "KOSPI" | "KOSDAQ" | "KONEX")
        || !matches!(instrument.product.as_str(), "STOCK" | "ETF" | "ETN" | "ELW") {
        bail!("KRX_TICK_METADATA_UNAVAILABLE: market/product");
    }
    let p = price.abs();
    if instrument.product == "ELW" && date >= "2010-10-04" { return Ok(5.0); }
    if instrument.product == "ETF" && date < "2005-07-18" {
        // §32 inherited table: ETF 10,000..50,000 exception. Amendment 88's
        // appendix delays §32 to July 18 (May 13 is the amendment date).
        return Ok(if p < 5_000.0 { 5.0 } else if p < 50_000.0 { 10.0 }
            else if p < 100_000.0 { 100.0 } else if p < 500_000.0 { 500.0 } else { 1_000.0 });
    }
    if matches!(instrument.product.as_str(), "ETF" | "ETN") {
        return Ok(if date >= "2023-12-11" && p < 2_000.0 { 1.0 } else { 5.0 });
    }
    let current = date >= "2023-01-25";
    Ok(if current {
        if p < 2_000.0 { 1.0 } else if p < 5_000.0 { 5.0 }
        else if p < 20_000.0 { 10.0 } else if p < 50_000.0 { 50.0 }
        else if p < 200_000.0 { 100.0 } else if p < 500_000.0 { 500.0 } else { 1_000.0 }
    } else if date >= "2010-10-04" && p < 1_000.0 { 1.0 }
    else if p < 5_000.0 { 5.0 } else if p < 10_000.0 { 10.0 }
    else if p < 50_000.0 { 50.0 }
    else if instrument.market != "KOSPI" || p < 100_000.0 { 100.0 }
    else if p < 500_000.0 { 500.0 } else { 1_000.0 })
}

pub fn load_instruments(data_root: &str, symbols: &[String], start: &str, end: &str) -> Result<BTreeMap<String, KrxInstrument>> {
    let (start, end) = super::costs::normalize_iso_range(start, end).map_err(anyhow::Error::msg)?;
    let start = start.as_str();
    if start < "1998-03-02" { bail!("KRX_TICK_DATE_UNSUPPORTED: {start}"); }
    let catalog_dir = Path::new(data_root).join("shared/catalog/kr");
    // ① current master. A missing file is not fatal: delisted codes may still be
    // resolved from ② the observed lifecycle ledger. An unreadable/corrupt file is.
    let rows: Option<Vec<serde_json::Value>> = match std::fs::read(catalog_dir.join("symbols.json")) {
        Ok(bytes) => Some(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => bail!("KRX_TICK_METADATA_UNAVAILABLE: catalog"),
    };
    let ledger = lifecycle_ledger(&catalog_dir)?;
    // S7A-F1: use today's master market/product even for pre-reform bars.
    // This approximates transferred listings; no historical lifecycle coverage required.
    symbols.iter().map(|symbol| {
        let current = rows.as_ref().and_then(|rows| rows.iter().find(|r| r["code"].as_str() == Some(symbol)));
        let instrument = match current {
            Some(row) => instrument_from(symbol, row["market"].as_str(), row["security_group"].as_str(), row["etf_gubun"].as_str())?,
            None => lifecycle_instrument(ledger.as_ref(), symbol, start, &end)?,
        };
        tick_size(1.0, "2023-01-25", &instrument)?;
        Ok((symbol.clone(), instrument))
    }).collect()
}

fn instrument_from(symbol: &str, market: Option<&str>, group: Option<&str>, etf_gubun: Option<&str>) -> Result<KrxInstrument> {
    // LS t8436 numeric groups map to KRX §32(2) stock-table products.
    let product = match (group, etf_gubun) {
        (Some("EW"), _) => "ELW",
        (_, Some("1")) => "ETF",
        (_, Some("2")) => "ETN",
        (Some("01" | "03" | "04" | "06" | "10" | "12" | "14" | "ST" | "MF" | "RT" | "SC" | "IF" | "DR" | "FS" | "SW" | "SR" | "BC"), Some("0")) => "STOCK",
        _ => bail!("KRX_TICK_METADATA_UNAVAILABLE: {symbol}: product"),
    };
    Ok(KrxInstrument { market: market.unwrap_or("").to_uppercase(), product: product.into() })
}

fn lifecycle_ledger(catalog_dir: &Path) -> Result<Option<crate::master::DomesticLifecycleLedger>> {
    match std::fs::read(catalog_dir.join("symbol-lifecycle.json")) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).ok()),
        Err(_) => Ok(None),
    }
}

/// ② Observed lifecycle generations overlapping `start..=end`. Several overlapping
/// generations must agree on market/product; otherwise the tick table is ambiguous.
fn lifecycle_instrument(ledger: Option<&crate::master::DomesticLifecycleLedger>, symbol: &str, start: &str, end: &str) -> Result<KrxInstrument> {
    let unavailable = || anyhow::anyhow!("KRX_TICK_METADATA_UNAVAILABLE: {symbol}");
    let generations = &ledger.and_then(|l| l.symbols.get(symbol)).ok_or_else(unavailable)?.generations;
    let mut found: Option<KrxInstrument> = None;
    for generation in generations {
        let day = |value: &str| chrono::DateTime::parse_from_rfc3339(value).ok()
            .map(|t| t.with_timezone(&chrono::Utc).format("%Y-%m-%d").to_string());
        let Some(first) = day(&generation.first_observed_at) else { continue };
        let last = generation.inactive_observed_at.as_deref().and_then(day);
        if first.as_str() > end || last.as_deref().is_some_and(|last| last < start) { continue; }
        let candidate = instrument_from(symbol, Some(&generation.market), Some(&generation.security_group), Some(&generation.etf_gubun))?;
        if found.as_ref().is_some_and(|f| f.market != candidate.market || f.product != candidate.product) {
            bail!("KRX_TICK_METADATA_UNAVAILABLE: {symbol}: ambiguous lifecycle generations");
        }
        found = Some(candidate);
    }
    found.ok_or_else(unavailable)
}

#[cfg(test)]
pub(super) fn fixture_instruments() -> BTreeMap<String, KrxInstrument> {
    // Explicit STOCK/KOSPI metadata for synthetic replay fixtures, never a runtime default.
    ["S1", "S2", "S3", "OLD", "S", "fixture", "005930", "000660", "A", "B", "C", "AAA", "BBB", "TEST"]
        .into_iter().map(|s| (s.into(), KrxInstrument {market:"KOSPI".into(), product:"STOCK".into()})).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn historical_catalog_uses_current_classification_or_fails_explicitly() {
        let root_dir = crate::test_temp::TestTempDir::new("s7af1-tick");
        let root = root_dir.to_path_buf();
        let catalog = root.join("shared/catalog/kr");
        std::fs::create_dir_all(&catalog).unwrap();
        let symbols = vec!["S".into()];
        for (market, group, flag, product) in [("KOSDAQ", "ST", "0", "STOCK"),
            ("KOSPI", "RT", "0", "STOCK"), ("KOSPI", "EF", "1", "ETF"),
            ("KOSPI", "EN", "2", "ETN"), ("KOSPI", "EW", "0", "ELW")] {
            std::fs::write(catalog.join("symbols.json"), serde_json::to_vec(&serde_json::json!(
                [{"code":"S","market":market,"security_group":group,"etf_gubun":flag}])).unwrap()).unwrap();
            let metadata = load_instruments(root.to_str().unwrap(), &symbols, "2005-07-15", "2005-07-18").unwrap();
            assert_eq!(metadata["S"].market, market);
            assert_eq!(metadata["S"].product, product);
        }
        // LS t8436 bu12gubun: DR, mutual fund, REIT, ship, infra, foreign stock.
        for group in ["01", "03", "04", "06", "10", "12", "14", "SW", "SR", "BC"] {
            std::fs::write(catalog.join("symbols.json"), serde_json::to_vec(&serde_json::json!(
                [{"code":"S","market":"KOSPI","security_group":group,"etf_gubun":"0"}])).unwrap()).unwrap();
            assert_eq!(load_instruments(root.to_str().unwrap(), &symbols, "2010-01-01", "2010-01-02").unwrap()["S"].product, "STOCK");
        }
        let special: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../api-gateway-go/handlers/testdata/pricing-catalog-special-50.json")).unwrap();
        assert_eq!(special.len(), 50);
        std::fs::write(catalog.join("symbols.json"), serde_json::to_vec(&special).unwrap()).unwrap();
        let codes = special.iter().filter(|r| r["security_group"] != "")
            .map(|r| r["code"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let loaded = load_instruments(root.to_str().unwrap(), &codes, "2026-01-01", "2026-01-02").unwrap();
        assert_eq!(loaded.len(), 48);
        assert!(loaded.values().all(|i| i.product == "STOCK"));
        let unknown = special.iter().filter(|r| r["security_group"] == "").collect::<Vec<_>>();
        assert_eq!(unknown.len(), 2);
        for row in unknown {
            let code = row["code"].as_str().unwrap().to_string();
            assert!(load_instruments(root.to_str().unwrap(), &[code], "2026-01-01", "2026-01-02")
                .unwrap_err().to_string().contains("KRX_TICK_METADATA_UNAVAILABLE"));
        }
        for row in [serde_json::json!({"code":"OTHER"}),
            serde_json::json!({"code":"S","market":"","security_group":"ST","etf_gubun":"0"}),
            serde_json::json!({"code":"S","market":"UNKNOWN","security_group":"ST","etf_gubun":"0"}),
            serde_json::json!({"code":"S","market":"KOSPI","security_group":"","etf_gubun":"0"}),
            serde_json::json!({"code":"S","market":"KOSPI","security_group":"UNKNOWN","etf_gubun":"0"})] {
            std::fs::write(catalog.join("symbols.json"), serde_json::to_vec(&vec![row]).unwrap()).unwrap();
            assert!(load_instruments(root.to_str().unwrap(), &symbols, "2020-01-01", "2020-01-02")
                .unwrap_err().to_string().contains("KRX_TICK_METADATA_UNAVAILABLE"));
        }
        assert!(load_instruments(root.to_str().unwrap(), &symbols, "1998-03-01", "2000-01-01")
            .unwrap_err().to_string().contains("KRX_TICK_DATE_UNSUPPORTED"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn delisted_symbol_resolves_from_observed_lifecycle_generation_or_fails_closed() {
        let root_dir = crate::test_temp::TestTempDir::new("s3a-tick-lifecycle");
        let root = root_dir.to_path_buf();
        let catalog = root.join("shared/catalog/kr");
        std::fs::create_dir_all(&catalog).unwrap();
        let generation = |group: &str, flag: &str, first: &str, inactive: Option<&str>| serde_json::json!({
            "generation":1,"name":"x","market":"KOSDAQ","etf_gubun":flag,"security_group":group,"is_spac":false,
            "first_observed_at":first,"last_observed_at":first,"inactive_observed_at":inactive});
        let write = |gens: Vec<serde_json::Value>| std::fs::write(catalog.join("symbol-lifecycle.json"),
            serde_json::to_vec(&serde_json::json!({"schema_version":1,"updated_at":"2026-01-01T00:00:00Z",
                "symbols":{"D1":{"code":"D1","generations":gens}}})).unwrap()).unwrap();
        let r = root.to_str().unwrap();
        let codes = vec!["D1".to_string()];
        // symbols.json absent, ledger resolves the delisted code.
        write(vec![generation("ST", "0", "2024-01-01T00:00:00Z", Some("2025-01-01T00:00:00Z"))]);
        let got = load_instruments(r, &codes, "2024-06-01", "2024-06-30").unwrap();
        assert_eq!((got["D1"].market.as_str(), got["D1"].product.as_str()), ("KOSDAQ", "STOCK"));
        // symbols.json present without the code: still ledger.
        std::fs::write(catalog.join("symbols.json"), b"[]").unwrap();
        assert!(load_instruments(r, &codes, "2024-06-01", "2024-06-30").is_ok());
        // Period outside every observed generation: fail closed.
        assert!(load_instruments(r, &codes, "2020-01-01", "2020-01-31").unwrap_err().to_string().contains("KRX_TICK_METADATA_UNAVAILABLE"));
        // Unclassified generation: fail closed (no KOSPI/STOCK default).
        write(vec![generation("", "0", "2024-01-01T00:00:00Z", None)]);
        assert!(load_instruments(r, &codes, "2024-06-01", "2024-06-30").unwrap_err().to_string().contains("KRX_TICK_METADATA_UNAVAILABLE"));
        // Overlapping generations that disagree on product: fail closed.
        write(vec![generation("ST", "0", "2024-01-01T00:00:00Z", Some("2024-07-01T00:00:00Z")),
            generation("EF", "1", "2024-07-01T00:00:00Z", None)]);
        assert!(load_instruments(r, &codes, "2024-06-01", "2024-08-01").unwrap_err().to_string().contains("KRX_TICK_METADATA_UNAVAILABLE"));
        // Both sources absent.
        std::fs::remove_file(catalog.join("symbol-lifecycle.json")).unwrap();
        std::fs::remove_file(catalog.join("symbols.json")).unwrap();
        assert!(load_instruments(r, &codes, "2024-06-01", "2024-06-30").unwrap_err().to_string().contains("KRX_TICK_METADATA_UNAVAILABLE"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn historical_boundaries_and_products() {
        let mut i = KrxInstrument {market:"KOSPI".into(), product:"STOCK".into()};
        for (d,p,want) in [("1998-03-02",999.,5.),("2010-10-03",999.,5.),("2010-10-04",999.,1.),
            ("2023-01-24",1500.,5.),("2023-01-25",1500.,1.),("2023-01-24",15000.,50.),
            ("2023-01-25",15000.,10.),("2023-01-24",150000.,500.),("2023-01-25",150000.,100.)] {
            assert_eq!(tick_size(p,d,&i).unwrap(),want);
        }
        assert!(tick_size(999.,"1998-03-01",&i).is_err());
        for market in ["KOSDAQ","KONEX"] { i.market=market.into();
            assert_eq!(tick_size(600000.,"2023-01-24",&i).unwrap(),100.);
            assert_eq!(tick_size(600000.,"2023-01-25",&i).unwrap(),1000.);
        }
        for product in ["ETF","ETN"] { i.product=product.into();
            assert_eq!(tick_size(1999.,"2023-01-25",&i).unwrap(),5.);
            assert_eq!(tick_size(1999.,"2023-12-10",&i).unwrap(),5.);
            assert_eq!(tick_size(1999.,"2023-12-11",&i).unwrap(),1.);
            assert_eq!(tick_size(2000.,"2023-12-11",&i).unwrap(),5.);
        }
        i.product="ELW".into();
        i.market="KOSPI".into();
        assert_eq!(tick_size(15001.,"2010-10-03",&i).unwrap(),50.);
        assert_eq!(tick_size(15001.,"2010-10-04",&i).unwrap(),5.);
        assert_eq!(tick_size(1999.,"2023-12-11",&i).unwrap(),5.);
        assert_eq!(tick_size(2000.,"2023-12-11",&i).unwrap(),5.);
        i.product="ETF".into();
        for (p,want) in [(4999.,5.),(5000.,10.),(10000.,10.),(50000.,100.),(100000.,500.),(500000.,1000.)] {
            assert_eq!(tick_size(p,"2005-07-17",&i).unwrap(),want);
            assert_eq!(tick_size(p,"2005-07-18",&i).unwrap(),5.);
        }
        i.market="".into(); assert!(tick_size(100.,"2023-01-25",&i).is_err());
    }
}
