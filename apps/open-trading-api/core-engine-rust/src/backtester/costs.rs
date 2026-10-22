//! 백테스트 거래 비용 기본표 해석. LEAN 경로 `backtester/lean_backend/costs.py` 와 같은 규칙.
//!
//! 정본은 `backtester/lean_backend/backtest_cost_defaults.json` 하나다(컴파일 시 포함).
//! 사용자가 입력한 값이 있으면(0 포함) 그 값을, 없으면 표의 공식 기본 요율을 쓴다.
//! 표를 해석하지 못하거나 표에 없는 조합이면 0 으로 계산하지 않고 실행을 거부한다.
use std::collections::BTreeMap;

use rust_decimal::{prelude::ToPrimitive, Decimal};
use serde::Deserialize;

use super::krx_tick::KrxInstrument;

const TABLE_JSON: &str = include_str!("../../../backtester/lean_backend/backtest_cost_defaults.json");

#[derive(Deserialize)]
struct Table {
    schema_version: u32,
    as_of: String,
    commission: Vec<CommissionRow>,
    kr_sell_tax: Vec<TaxRow>,
    us_sell_fees: UsSellFees,
}

#[derive(Deserialize)]
struct CommissionRow {
    market: String,
    venue: String,
    rate: f64,
}

#[derive(Deserialize)]
struct TaxRow {
    board: String,
    product: String,
    rate: f64,
}

#[derive(Deserialize)]
struct UsSellFees {
    valid_through: String,
    sec_section31: SecRow,
    finra_taf: TafRow,
}

#[derive(Deserialize)]
struct SecRow {
    rate: f64,
    rounding: String,
    increment: f64,
    minimum: f64,
}

#[derive(Deserialize)]
struct TafRow {
    status: String,
}

/// 요청에 실린 비용 입력. `None` = 입력 없음(기본표), `Some(0.0)` = 사용자가 0 을 입력.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CostInputs {
    pub commission_rate: Option<f64>,
    pub tax_rate: Option<f64>,
    pub slippage: Option<f64>,
}

/// 실행에 적용할 비용. 결과 가정(`BacktestAssumptions`)에 그대로 남는다.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedCosts {
    pub commission_rate: f64,
    pub slippage: f64,
    /// 사용자가 입력한 매도세(없으면 None). 적용값은 `sell_tax_rates`.
    pub tax_rate_input: Option<f64>,
    pub sell_tax_rates: BTreeMap<String, f64>,
    /// 미장 매도 SEC Section 31 요율(센트 올림, 최소 0.01달러). 국장은 None.
    pub us_sec_fee_rate: Option<f64>,
    pub fee_schedule: String,
}

fn explicit(name: &str, value: Option<f64>) -> Result<Option<f64>, String> {
    match value {
        Some(v) if !v.is_finite() || !(0.0..1.0).contains(&v) => {
            Err(format!("COST_INPUT_INVALID: {name}={v} (0 이상 1 미만 소수)"))
        }
        other => Ok(other),
    }
}

pub fn resolve(
    is_us: bool,
    venue: &str,
    symbols: &[String],
    instruments: &BTreeMap<String, KrxInstrument>,
    inputs: &CostInputs,
    today: &str,
) -> Result<ResolvedCosts, String> {
    resolve_with(TABLE_JSON, is_us, venue, symbols, instruments, inputs, today)
}

fn resolve_with(
    table_json: &str,
    is_us: bool,
    venue: &str,
    symbols: &[String],
    instruments: &BTreeMap<String, KrxInstrument>,
    inputs: &CostInputs,
    today: &str,
) -> Result<ResolvedCosts, String> {
    let table: Table = serde_json::from_str(table_json)
        .map_err(|e| format!("COST_TABLE_UNAVAILABLE: {e}"))?;
    if table.schema_version != 1 {
        return Err("COST_TABLE_UNAVAILABLE: schema_version".to_string());
    }
    let commission_input = explicit("commission_rate", inputs.commission_rate)?;
    let tax_input = explicit("tax_rate", inputs.tax_rate)?;
    let slippage = explicit("slippage", inputs.slippage)?.unwrap_or(0.0);
    let (market, venue) = if is_us {
        ("us", "us".to_string())
    } else {
        ("kr", venue.trim().to_ascii_lowercase())
    };
    let venue = if venue.is_empty() { "krx".to_string() } else { venue };
    let mut used_table = false;
    let commission_rate = match commission_input {
        Some(rate) => rate,
        None => {
            used_table = true;
            table
                .commission
                .iter()
                .find(|row| row.market == market && row.venue == venue)
                .map(|row| row.rate)
                .ok_or_else(|| {
                    format!("COST_DEFAULT_UNAVAILABLE: commission {market}/{venue} — 수수료를 직접 입력하세요")
                })?
        }
    };

    let mut sell_tax_rates = BTreeMap::new();
    let mut us_sec_fee_rate = None;
    if is_us {
        if tax_input.is_some_and(|rate| rate != 0.0) {
            return Err("COST_INPUT_INVALID: 미장 매도에는 거래세가 없습니다(tax_rate)".to_string());
        }
        let fees = &table.us_sell_fees;
        if today > fees.valid_through.as_str() {
            return Err(format!(
                "COST_TABLE_EXPIRED: 미장 매도 비용표 유효 기간({}) 지남 — 비용표 갱신 필요",
                fees.valid_through
            ));
        }
        let sec = &fees.sec_section31;
        if fees.finra_taf.status != "suspended"
            || sec.rounding != "up"
            || sec.increment != 0.01
            || sec.minimum != 0.01
        {
            return Err("COST_TABLE_UNSUPPORTED: us_sell_fees".to_string());
        }
        used_table = true;
        us_sec_fee_rate = Some(sec.rate);
        for symbol in symbols {
            sell_tax_rates.insert(symbol.clone(), 0.0);
        }
    } else {
        for symbol in symbols {
            let rate = match tax_input {
                Some(rate) => rate,
                None => {
                    used_table = true;
                    let (board, product) = instruments
                        .get(symbol)
                        .map(|i| (i.market.as_str(), i.product.as_str()))
                        .unwrap_or(("", ""));
                    table
                        .kr_sell_tax
                        .iter()
                        .find(|row| row.product == product && (row.board == "*" || row.board == board))
                        .map(|row| row.rate)
                        .ok_or_else(|| {
                            format!("COST_DEFAULT_UNAVAILABLE: sell tax {symbol} {board}/{product} — 거래세를 직접 입력하세요")
                        })?
                }
            };
            sell_tax_rates.insert(symbol.clone(), rate);
        }
    }
    Ok(ResolvedCosts {
        commission_rate,
        slippage,
        tax_rate_input: tax_input,
        sell_tax_rates,
        us_sec_fee_rate,
        fee_schedule: if used_table {
            format!("official_basic_{}", table.as_of)
        } else {
            "user_explicit_rates".to_string()
        },
    })
}

/// SEC Section 31: 매도 금액 × 요율을 센트 단위로 올림, 0 보다 크면 최소 1센트.
/// `gross_units` 는 `scale` 단위(미장 원장은 1달러 = 10,000).
pub fn us_sec_fee_units(gross_units: i64, rate: f64, scale: i64) -> i64 {
    if gross_units <= 0 || rate <= 0.0 {
        return 0;
    }
    let cent = scale / 100;
    let rate: Decimal = rate.to_string().parse().unwrap_or_default();
    let cents = (Decimal::from(gross_units) * rate / Decimal::from(cent)).ceil();
    cents.to_i64().expect("sec fee fits ledger").max(1) * cent
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kr(market: &str, product: &str) -> KrxInstrument {
        KrxInstrument { market: market.into(), product: product.into() }
    }

    /// LEAN(Python)과 같은 사례표를 읽어 같은 결과를 내는지 본다.
    #[test]
    fn shared_cases_match_lean_resolver() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../backtester/tests/fixtures/backtest_cost_cases.json"
        ))
        .unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let symbols: Vec<String> = case["symbols"].as_object().unwrap().keys().cloned().collect();
            let instruments = case["symbols"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(s, m)| (s.clone(), kr(m["market"].as_str().unwrap(), m["product"].as_str().unwrap())))
                .collect();
            let inputs = CostInputs {
                commission_rate: case["input"]["commission_rate"].as_f64(),
                tax_rate: case["input"]["tax_rate"].as_f64(),
                slippage: case["input"]["slippage"].as_f64(),
            };
            let got = resolve(false, case["venue"].as_str().unwrap(), &symbols, &instruments, &inputs, "2026-10-22");
            match case.get("error").and_then(|e| e.as_str()) {
                Some(code) => assert!(got.unwrap_err().starts_with(code), "{name}"),
                None => {
                    let got = got.unwrap();
                    let want = &case["expect"];
                    assert_eq!(got.commission_rate, want["commission_rate"].as_f64().unwrap(), "{name}");
                    assert_eq!(got.slippage, want["slippage"].as_f64().unwrap(), "{name}");
                    assert_eq!(got.tax_rate_input, want["tax_rate"].as_f64(), "{name}");
                    assert_eq!(got.fee_schedule, want["fee_schedule"].as_str().unwrap(), "{name}");
                    let taxes: BTreeMap<String, f64> = serde_json::from_value(want["sell_tax_rates"].clone()).unwrap();
                    assert_eq!(got.sell_tax_rates, taxes, "{name}");
                }
            }
        }
    }

    #[test]
    fn us_sell_has_no_transaction_tax_and_charges_sec() {
        let symbols = vec!["AAPL".to_string()];
        let none = BTreeMap::new();
        let got = resolve(true, "", &symbols, &none, &CostInputs::default(), "2026-10-22").unwrap();
        assert_eq!(got.commission_rate, 0.0025);
        assert_eq!(got.sell_tax_rates["AAPL"], 0.0);
        assert_eq!(got.us_sec_fee_rate, Some(0.0000206));
        assert_eq!(got.slippage, 0.0);
        // 국장 매도세를 미장에 넣으면 조용히 버리지 않고 거부한다. 0 명시는 허용.
        let taxed = CostInputs { tax_rate: Some(0.002), ..CostInputs::default() };
        assert!(resolve(true, "", &symbols, &none, &taxed, "2026-10-22").unwrap_err().starts_with("COST_INPUT_INVALID"));
        let zero = CostInputs { tax_rate: Some(0.0), commission_rate: Some(0.0), ..CostInputs::default() };
        assert_eq!(resolve(true, "", &symbols, &none, &zero, "2026-10-22").unwrap().commission_rate, 0.0);
        // FINRA TAF 중단 기간이 끝나면 표 갱신 전까지 거부.
        assert!(resolve(true, "", &symbols, &none, &CostInputs::default(), "2027-01-01").unwrap_err().starts_with("COST_TABLE_EXPIRED"));
    }

    #[test]
    fn unreadable_table_refuses_instead_of_zero() {
        let symbols = vec!["005930".to_string()];
        let inst = BTreeMap::from([("005930".to_string(), kr("KOSPI", "STOCK"))]);
        let err = resolve_with("{", false, "krx", &symbols, &inst, &CostInputs::default(), "2026-10-22").unwrap_err();
        assert!(err.starts_with("COST_TABLE_UNAVAILABLE"), "{err}");
    }

    #[test]
    fn sec_fee_rounds_up_to_cent_with_one_cent_minimum() {
        // 10,000달러 × 0.00206% = 0.206 → 0.21달러. 100달러 → 0.00206 → 최소 0.01달러.
        assert_eq!(us_sec_fee_units(10_000 * 10_000, 0.0000206, 10_000), 2_100);
        assert_eq!(us_sec_fee_units(100 * 10_000, 0.0000206, 10_000), 100);
        assert_eq!(us_sec_fee_units(0, 0.0000206, 10_000), 0);
    }
}
