//! 백테스트 거래 비용 기본표 해석. LEAN 경로 `backtester/lean_backend/costs.py` 와 같은 규칙.
//!
//! 정본은 `backtester/lean_backend/backtest_cost_defaults.json` 하나다(컴파일 시 포함).
//! - 수수료: 사용자 입력(0 포함) 또는 선택한 증권사의 공식 기본 요율(시장·거래소·상품별).
//!   증권사도 입력도 없으면 거부 — 모든 증권사에 공통인 수수료는 없다.
//! - 국장 매도세: 사용자 입력 또는 체결일 기간표(증권거래세 + 농어촌특별세, 각각 절사).
//! - 미장 매도: 거래세 없음, SEC(결제일 기준을 체결일로 환산한 기간표) + FINRA TAF(체결일).
//! 백테스트 구간을 표가 덮지 못하거나 표를 해석하지 못하면 0 으로 계산하지 않고 거부한다.
use std::collections::BTreeMap;

use rust_decimal::{prelude::ToPrimitive, Decimal};
use serde::{Deserialize, Serialize};

use super::krx_tick::KrxInstrument;

const TABLE_JSON: &str = include_str!("../../../backtester/lean_backend/backtest_cost_defaults.json");
const OPEN_END: &str = "9999-12-31";

#[derive(Deserialize)]
struct Table {
    schema_version: u32,
    as_of: String,
    market_profiles: BTreeMap<String, MarketProfile>,
    brokers: Vec<BrokerRow>,
    kr_sell_tax: Vec<TaxRow>,
    us_sell_fees: UsSellFees,
}

#[derive(Deserialize)]
struct BrokerRow {
    id: String,
    #[serde(flatten)]
    rates: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct MarketProfile {
    commission_axis: String,
    commission_by_product: BTreeMap<String, String>,
    sell_fees: SellFees,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum SellFees {
    TransactionTax,
    SecTaf,
}

#[derive(Deserialize, Clone)]
struct TaxRow {
    board: String,
    product: String,
    from: String,
    to: Option<String>,
    securities_tax: f64,
    rural_tax: f64,
}

#[derive(Deserialize)]
struct UsProducts {
    master_classification: BTreeMap<String, String>,
    stock_security_type: String,
    regulatory_fee_status: BTreeMap<String, String>,
}

/// 미장 종목 카탈로그(`shared/catalog/us/symbols.json`, KIS 마스터 승격본)의 상품 축.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct UsCatalogRow {
    #[serde(default)]
    pub security_type: String,
    #[serde(default)]
    pub classification: String,
}

/// 카탈로그를 읽는다. 없거나 깨졌으면 빈 표 — 모든 종목이 상품 미확인(예상 비용)이 된다.
pub fn load_us_catalog(data_root: &str) -> BTreeMap<String, UsCatalogRow> {
    #[derive(Deserialize)]
    struct Row {
        symbol: String,
        #[serde(flatten)]
        product: UsCatalogRow,
    }
    std::fs::read(std::path::Path::new(data_root).join("shared/catalog/us/symbols.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<Row>>(&bytes).ok())
        .map(|rows| rows.into_iter().map(|row| (row.symbol, row.product)).collect())
        .unwrap_or_default()
}

#[derive(Deserialize)]
struct UsSellFees {
    products: UsProducts,
    sec_section31: Vec<SecRow>,
    sec_rounding: Rounding,
    finra_taf: Vec<TafRow>,
    taf_rounding: Rounding,
}

#[derive(Deserialize)]
struct Rounding {
    mode: String,
    increment: f64,
    #[serde(default)]
    minimum: Option<f64>,
}

#[derive(Deserialize, Clone)]
struct SecRow {
    from: String,
    to: Option<String>,
    rate: f64,
}

#[derive(Deserialize, Clone)]
struct TafRow {
    from: String,
    to: Option<String>,
    per_share: f64,
    cap: f64,
}

/// 요청에 실린 비용 입력. `None` = 입력 없음(기본표), `Some(0.0)` = 사용자가 0 을 입력.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CostInputs {
    pub broker: Option<String>,
    pub commission_rate: Option<f64>,
    pub tax_rate: Option<f64>,
    pub slippage: Option<f64>,
}

/// 체결일 기간(포함). `from`/`to` 가 None 이면 열린 끝.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TaxPeriod {
    pub from: Option<String>,
    pub to: Option<String>,
    pub securities_tax: f64,
    pub rural_tax: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SecPeriod {
    pub from: String,
    pub to: Option<String>,
    pub rate: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TafPeriod {
    pub from: String,
    pub to: Option<String>,
    pub per_share: f64,
    pub cap: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct UsSellFeeSchedule {
    pub sec: Vec<SecPeriod>,
    pub taf: Vec<TafPeriod>,
    /// 종목별 상품(STOCK·ETF·ETN·OTHER)과 SEC·TAF 적용 상태(applied·exempt·unknown).
    /// unknown 은 면제로 바꾸지 않고 비용을 붙인 뒤 「예상 비용」으로 표시한다.
    pub products: BTreeMap<String, String>,
    pub status: BTreeMap<String, String>,
}

/// 실행에 적용할 비용. 결과 가정(`BacktestAssumptions`)에 그대로 남는다.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolvedCosts {
    pub broker: Option<String>,
    pub commission_input: Option<f64>,
    pub commission_rates: BTreeMap<String, f64>,
    pub slippage: f64,
    /// 사용자가 입력한 매도세(없으면 None). 적용값은 `sell_tax_schedule`.
    pub tax_rate_input: Option<f64>,
    pub sell_tax_schedule: BTreeMap<String, Vec<TaxPeriod>>,
    pub us_sell_fees: Option<UsSellFeeSchedule>,
    pub fee_schedule: String,
}

impl ResolvedCosts {
    /// 이 종목·체결일의 (증권거래세, 농특세). 사전 검사로 구간이 덮였어야 하며,
    /// 표를 벗어나면 패닉 대신 오류를 돌려 실행을 실패시킨다.
    pub fn sell_taxes(&self, symbol: &str, trading_date: &str) -> Result<(f64, f64), String> {
        self.sell_tax_schedule
            .get(symbol)
            .and_then(|rows| {
                rows.iter().find(|row| {
                    row.from.as_deref().unwrap_or("0000-01-01") <= trading_date
                        && trading_date <= row.to.as_deref().unwrap_or(OPEN_END)
                })
            })
            .map(|row| (row.securities_tax, row.rural_tax))
            .ok_or_else(|| format!("COST_HISTORY_UNAVAILABLE: {symbol} {trading_date} outside preflighted schedule"))
    }

    /// 미장 매도 규제 비용(SEC + TAF), 원장 단위. 국장·면제 확인 종목은 0.
    pub fn us_sell_fee_units(&self, symbol: &str, trading_date: &str, gross_units: i64, quantity: i64, scale: i64) -> Result<i64, String> {
        let Some(fees) = &self.us_sell_fees else { return Ok(0) };
        if fees.status.get(symbol).map(String::as_str) == Some("exempt") {
            return Ok(0);
        }
        let in_period = |from: &str, to: &Option<String>| from <= trading_date && trading_date <= to.as_deref().unwrap_or(OPEN_END);
        let sec = fees.sec.iter().find(|row| in_period(&row.from, &row.to))
            .ok_or_else(|| format!("COST_HISTORY_UNAVAILABLE: SEC {trading_date} outside preflighted schedule"))?;
        let taf = fees.taf.iter().find(|row| in_period(&row.from, &row.to))
            .ok_or_else(|| format!("COST_HISTORY_UNAVAILABLE: TAF {trading_date} outside preflighted schedule"))?;
        Ok(sec_fee_units(gross_units, sec.rate, scale) + taf_fee_units(quantity, taf.per_share, taf.cap, scale))
    }
}

fn dec(value: f64) -> Decimal {
    value.to_string().parse().unwrap_or_default()
}

fn next_day(day: &str) -> Option<String> {
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
        .and_then(|d| d.succ_opt())
        .map(|d| d.format("%Y-%m-%d").to_string())
}

/// 체결일 기간 (from, to). to 가 None 이면 열린 끝.
type Span<'a> = (&'a str, Option<&'a str>);

/// 기간 행들이 끊김 없이 이어지는지(표 무결성).
fn check_contiguous(key: &str, mut spans: Vec<Span<'_>>) -> Result<(), String> {
    spans.sort();
    for pair in spans.windows(2) {
        let (_, prev_to) = pair[0];
        let (next_from, _) = pair[1];
        if prev_to.and_then(next_day).as_deref() != Some(next_from) {
            return Err(format!("COST_TABLE_INVALID: {key} 기간이 이어지지 않음 {prev_to:?}→{next_from}"));
        }
    }
    Ok(())
}

/// [start, end] 를 덮는 행(겹치는 것만, from 순). 못 덮으면 None. 연속성은 적재 때 검사했다.
fn covering<T: Clone>(mut rows: Vec<T>, span: impl Fn(&T) -> (String, Option<String>), start: &str, end: &str) -> Option<Vec<T>> {
    rows.sort_by_key(|row| span(row).0);
    let hit: Vec<T> = rows.into_iter().filter(|row| {
        let (from, to) = span(row);
        from.as_str() <= end && to.as_deref().unwrap_or(OPEN_END) >= start
    }).collect();
    let first = hit.first().map(&span)?;
    let last = hit.last().map(&span)?;
    (first.0.as_str() <= start && last.1.as_deref().unwrap_or(OPEN_END) >= end).then_some(hit)
}

fn load(table_json: &str) -> Result<Table, String> {
    let table: Table = serde_json::from_str(table_json).map_err(|e| format!("COST_TABLE_UNAVAILABLE: {e}"))?;
    if table.schema_version != 2 {
        return Err("COST_TABLE_UNAVAILABLE: schema_version".to_string());
    }
    let mut groups: BTreeMap<(String, String), Vec<Span<'_>>> = BTreeMap::new();
    for row in &table.kr_sell_tax {
        groups.entry((row.board.clone(), row.product.clone())).or_default().push((&row.from, row.to.as_deref()));
    }
    for ((board, product), spans) in groups {
        check_contiguous(&format!("kr_sell_tax {board}/{product}"), spans)?;
    }
    let fees = &table.us_sell_fees;
    check_contiguous("sec_section31", fees.sec_section31.iter().map(|r| (r.from.as_str(), r.to.as_deref())).collect())?;
    check_contiguous("finra_taf", fees.finra_taf.iter().map(|r| (r.from.as_str(), r.to.as_deref())).collect())?;
    if !fees.products.regulatory_fee_status.values().all(|v| matches!(v.as_str(), "applied" | "exempt" | "unknown")) {
        return Err("COST_TABLE_UNSUPPORTED: regulatory_fee_status".to_string());
    }
    // 코드가 구현한 반올림만 받는다(표가 바뀌면 조용히 다른 규칙으로 계산하지 않는다).
    let cent_up = |r: &Rounding| r.mode == "up" && r.increment == 0.01;
    if !cent_up(&fees.sec_rounding) || fees.sec_rounding.minimum != Some(0.01) || !cent_up(&fees.taf_rounding) {
        return Err("COST_TABLE_UNSUPPORTED: us rounding".to_string());
    }
    Ok(table)
}

/// `YYYYMMDD` 와 `YYYY-MM-DD` 를 달력으로 엄격 해석해 `YYYY-MM-DD` 로 돌려준다.
/// 기간표 비교는 문자열 순서에 기대므로 표기가 섞이면 기간 판정이 틀어진다.
pub(crate) fn normalize_iso_date(raw: &str) -> Result<String, String> {
    let text = raw.trim();
    let parsed = if text.len() == 8 && text.bytes().all(|b| b.is_ascii_digit()) {
        chrono::NaiveDate::parse_from_str(text, "%Y%m%d").ok()
    } else if text.len() == 10 {
        chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()
    } else {
        None
    };
    parsed
        .map(|date| date.format("%Y-%m-%d").to_string())
        .ok_or_else(|| format!("COST_INPUT_INVALID: 날짜 {raw} (YYYY-MM-DD)"))
}

/// 시작·종료일을 정규화하고 순서를 확인한다.
pub(crate) fn normalize_iso_range(start: &str, end: &str) -> Result<(String, String), String> {
    let (start, end) = (normalize_iso_date(start)?, normalize_iso_date(end)?);
    if start > end {
        return Err(format!("COST_INPUT_INVALID: 시작일 {start}이 종료일 {end}보다 늦습니다"));
    }
    Ok((start, end))
}

fn explicit(name: &str, value: Option<f64>) -> Result<Option<f64>, String> {
    match value {
        Some(v) if !v.is_finite() || !(0.0..1.0).contains(&v) => {
            Err(format!("COST_INPUT_INVALID: {name}={v} (0 이상 1 미만 소수)"))
        }
        other => Ok(other),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn resolve(
    is_us: bool,
    venue: &str,
    symbols: &[String],
    instruments: &BTreeMap<String, KrxInstrument>,
    us_catalog: &BTreeMap<String, UsCatalogRow>,
    start_date: &str,
    end_date: &str,
    inputs: &CostInputs,
) -> Result<ResolvedCosts, String> {
    resolve_with(TABLE_JSON, is_us, venue, symbols, instruments, us_catalog, start_date, end_date, inputs)
}

#[allow(clippy::too_many_arguments)]
fn resolve_with(
    table_json: &str,
    is_us: bool,
    venue: &str,
    symbols: &[String],
    instruments: &BTreeMap<String, KrxInstrument>,
    us_catalog: &BTreeMap<String, UsCatalogRow>,
    start_date: &str,
    end_date: &str,
    inputs: &CostInputs,
) -> Result<ResolvedCosts, String> {
    let (start_date, end_date) = normalize_iso_range(start_date, end_date)?;
    let (start_date, end_date) = (start_date.as_str(), end_date.as_str());
    let table = load(table_json)?;
    // 시장명은 입력 어댑터에서만 선택한다. 이하 해석은 같은 프로필·종목 루프다.
    let market = if is_us { "us" } else { "kr" };
    let profile = table.market_profiles.get(market)
        .ok_or_else(|| format!("COST_TABLE_UNAVAILABLE: market_profiles {market}"))?;
    let commission_input = explicit("commission_rate", inputs.commission_rate)?;
    let tax_input = explicit("tax_rate", inputs.tax_rate)?;
    let slippage = explicit("slippage", inputs.slippage)?.unwrap_or(0.0);
    let broker = match inputs.broker.as_deref().map(str::trim).filter(|b| !b.is_empty()) {
        Some(id) => Some(table.brokers.iter().find(|b| b.id == id)
            .ok_or_else(|| format!("COST_INPUT_INVALID: broker={id}"))?),
        None => None,
    };
    let venue = if venue.trim().is_empty() { "krx".to_string() } else { venue.trim().to_ascii_lowercase() };
    let mut used_table = false;
    let mut commission_rates = BTreeMap::new();
    let mut sell_tax_schedule = BTreeMap::new();
    let mut us_sell_fees = None;

    if profile.sell_fees == SellFees::SecTaf {
        if tax_input.is_some_and(|rate| rate != 0.0) {
            return Err("COST_INPUT_INVALID: 미장 매도에는 거래세가 없습니다(tax_rate)".to_string());
        }
        let fees = &table.us_sell_fees;
        let sec = covering(fees.sec_section31.clone(), |r| (r.from.clone(), r.to.clone()), start_date, end_date);
        let taf = covering(fees.finra_taf.clone(), |r| (r.from.clone(), r.to.clone()), start_date, end_date);
        let (Some(sec), Some(taf)) = (sec, taf) else {
            return Err(format!(
                "COST_HISTORY_UNAVAILABLE: 미장 매도 SEC·TAF {start_date}~{end_date} — 근거 있는 요율 기간 밖입니다. 기간을 줄이세요"
            ));
        };
        used_table = true;
        let rules = &fees.products;
        let products: BTreeMap<String, String> = symbols.iter().map(|symbol| {
            let product = match us_catalog.get(symbol) {
                Some(row) => match rules.master_classification.get(row.classification.trim()) {
                    Some(product) => product.clone(),
                    None if row.classification.trim().is_empty() && row.security_type == rules.stock_security_type => "STOCK".to_string(),
                    None => "OTHER".to_string(),
                },
                None => "OTHER".to_string(),
            };
            (symbol.clone(), product)
        }).collect();
        let status = products.iter().map(|(symbol, product)| {
            (symbol.clone(), rules.regulatory_fee_status.get(product).cloned().unwrap_or_else(|| "unknown".to_string()))
        }).collect();
        us_sell_fees = Some(UsSellFeeSchedule {
            sec: sec.into_iter().map(|r| SecPeriod { from: r.from, to: r.to, rate: r.rate }).collect(),
            taf: taf.into_iter().map(|r| TafPeriod { from: r.from, to: r.to, per_share: r.per_share, cap: r.cap }).collect(),
            products,
            status,
        });
    }

    for symbol in symbols {
        let instrument = instruments.get(symbol);
        let (board, product) = instrument.map(|i| (i.market.as_str(), i.product.as_str())).unwrap_or(("", ""));
        let commission = match commission_input {
            Some(rate) => rate,
            None => {
                let Some(broker) = broker else {
                    return Err("COST_DEFAULT_UNAVAILABLE: commission — 증권사를 고르거나 수수료를 입력하세요".to_string());
                };
                used_table = true;
                let axis = profile.commission_by_product.get(product).unwrap_or(&profile.commission_axis);
                let rate = broker.rates.get(axis).and_then(|value| {
                    value.as_f64().or_else(|| value.get(&venue).and_then(serde_json::Value::as_f64))
                });
                rate.ok_or_else(|| format!(
                    "COST_DEFAULT_UNAVAILABLE: commission {} {axis}/{venue} — 수수료를 입력하세요", broker.id
                ))?
            }
        };
        commission_rates.insert(symbol.clone(), commission);
        if profile.sell_fees != SellFees::TransactionTax {
            continue;
        }
        let periods = match tax_input {
            Some(rate) => vec![TaxPeriod { from: None, to: None, securities_tax: rate, rural_tax: 0.0 }],
            None => {
                used_table = true;
                let rows = table.kr_sell_tax.iter()
                    .filter(|row| row.product == product && (row.board == "*" || row.board == board))
                    .cloned().collect();
                covering(rows, |r: &TaxRow| (r.from.clone(), r.to.clone()), start_date, end_date)
                    .ok_or_else(|| format!(
                        "COST_HISTORY_UNAVAILABLE: sell tax {symbol} {board}/{product} {start_date}~{end_date} — 근거 있는 세율 기간 밖입니다. 거래세를 입력하거나 기간을 줄이세요"
                    ))?
                    .into_iter()
                    .map(|r| TaxPeriod { from: Some(r.from), to: r.to, securities_tax: r.securities_tax, rural_tax: r.rural_tax })
                    .collect()
            }
        };
        sell_tax_schedule.insert(symbol.clone(), periods);
    }

    Ok(ResolvedCosts {
        broker: broker.map(|b| b.id.clone()),
        commission_input,
        commission_rates,
        slippage,
        tax_rate_input: tax_input,
        sell_tax_schedule,
        us_sell_fees,
        fee_schedule: if used_table { format!("official_basic_{}", table.as_of) } else { "user_explicit_rates".to_string() },
    })
}

/// 금액을 센트 단위로 올림한 원장 단위(`scale` = 1달러).
fn ceil_cents(amount: Decimal, scale: i64) -> i64 {
    let cent = scale / 100;
    (amount * Decimal::from(scale) / Decimal::from(cent)).ceil().to_i64().expect("fee fits ledger") * cent
}

/// SEC Section 31: 매도 금액 × 요율, 센트 올림, 0 보다 크면 최소 1센트.
pub fn sec_fee_units(gross_units: i64, rate: f64, scale: i64) -> i64 {
    if gross_units <= 0 || rate <= 0.0 {
        return 0;
    }
    let dollars = Decimal::from(gross_units) / Decimal::from(scale) * dec(rate);
    ceil_cents(dollars, scale).max(scale / 100)
}

/// FINRA TAF: 수량 × 주당 요율, 건당 상한, 센트 올림.
pub fn taf_fee_units(quantity: i64, per_share: f64, cap: f64, scale: i64) -> i64 {
    if quantity <= 0 || per_share <= 0.0 {
        return 0;
    }
    let dollars = (Decimal::from(quantity) * dec(per_share)).min(dec(cap));
    ceil_cents(dollars, scale)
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
            let instruments = case["symbols"].as_object().unwrap().iter()
                .map(|(s, m)| (s.clone(), kr(m["market"].as_str().unwrap(), m["product"].as_str().unwrap())))
                .collect();
            let input = &case["input"];
            let inputs = CostInputs {
                broker: input["broker"].as_str().map(str::to_string),
                commission_rate: input["commission_rate"].as_f64(),
                tax_rate: input["tax_rate"].as_f64(),
                slippage: input["slippage"].as_f64(),
            };
            let catalog = case.get("us_catalog").map(|v| serde_json::from_value(v.clone()).unwrap()).unwrap_or_default();
            let got = resolve(case["market"] == "us", case["venue"].as_str().unwrap(), &symbols, &instruments, &catalog,
                case["start_date"].as_str().unwrap(), case["end_date"].as_str().unwrap(), &inputs);
            match case.get("error").and_then(|e| e.as_str()) {
                Some(code) => assert!(got.as_ref().unwrap_err().starts_with(code), "{name}: {got:?}"),
                None => {
                    let got = got.unwrap_or_else(|e| panic!("{name}: {e}"));
                    let want = &case["expect"];
                    let rates: BTreeMap<String, f64> = serde_json::from_value(want["commission_rates"].clone()).unwrap();
                    assert_eq!(got.commission_rates, rates, "{name}");
                    assert_eq!(got.slippage, want["slippage"].as_f64().unwrap(), "{name}");
                    assert_eq!(got.tax_rate_input, want["tax_rate"].as_f64(), "{name}");
                    assert_eq!(got.fee_schedule, want["fee_schedule"].as_str().unwrap(), "{name}");
                    for (symbol, checks) in want["sell_taxes_on"].as_object().unwrap() {
                        for (day, pair) in checks.as_object().unwrap() {
                            let pair = pair.as_array().unwrap();
                            assert_eq!(got.sell_taxes(symbol, day).unwrap(), (pair[0].as_f64().unwrap(), pair[1].as_f64().unwrap()), "{name} {symbol} {day}");
                        }
                    }
                    if let Some(checks) = want.get("us_fee_units") {
                        assert!(got.sell_tax_schedule.is_empty(), "{name}");
                        let fees = got.us_sell_fees.as_ref().unwrap();
                        assert_eq!(serde_json::to_value(&fees.products).unwrap(), want["products"], "{name}");
                        assert_eq!(serde_json::to_value(&fees.status).unwrap(), want["status"], "{name}");
                        for row in checks.as_array().unwrap() {
                            assert_eq!(got.us_sell_fee_units(row["symbol"].as_str().unwrap(), row["date"].as_str().unwrap(),
                                row["gross_units"].as_i64().unwrap(), row["quantity"].as_i64().unwrap(), row["scale"].as_i64().unwrap()).unwrap(),
                                row["fee"].as_i64().unwrap(), "{name} {row}");
                        }
                    }
                }
            }
        }
    }

    /// LEAN 생성 수수료 모델(`test_lean_fee_model_matches_shared_fee_cases`)과 같은 사례:
    /// 같은 체결에 같은 원 단위 비용(수수료·증권거래세·농특세 각각 십진 절사).
    #[test]
    fn fee_cases_match_lean_fee_model() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../backtester/tests/fixtures/backtest_cost_fee_cases.json"
        ))
        .unwrap();
        for case in cases {
            let symbol = case["symbol"].as_str().unwrap().to_string();
            let date = case["date"].as_str().unwrap();
            let instruments = BTreeMap::from([(symbol.clone(), kr(case["market"].as_str().unwrap(), case["product"].as_str().unwrap()))]);
            let inputs = CostInputs { broker: case["broker"].as_str().map(str::to_string), ..CostInputs::default() };
            let costs = resolve(false, case["venue"].as_str().unwrap(), &[symbol.clone()], &instruments, &BTreeMap::new(), date, date, &inputs).unwrap();
            let request = super::super::RunRequest { costs: Some(costs), ..Default::default() };
            let gross = case["price"].as_i64().unwrap() * case["quantity"].as_i64().unwrap();
            let mut fee = super::super::portfolio::ledger_charge(gross, request.commission_rate_for(&symbol).unwrap());
            if case["side"] == "sell" {
                fee += request.sell_charge_units(&symbol, date, gross, case["quantity"].as_i64().unwrap(), 1).unwrap();
            }
            assert_eq!(fee, case["fee"].as_i64().unwrap(), "{}", case["name"]);
        }
    }

    #[test]
    fn us_sell_uses_dated_sec_and_taf_without_transaction_tax() {
        let symbols = vec!["AAPL".to_string(), "SPY".to_string(), "VXX".to_string(), "ZZZZ".to_string()];
        let none = BTreeMap::new();
        let row = |security_type: &str, classification: &str| UsCatalogRow { security_type: security_type.into(), classification: classification.into() };
        let catalog = BTreeMap::from([
            ("AAPL".to_string(), row("2", "")),
            ("SPY".to_string(), row("3", "001")),
            ("VXX".to_string(), row("3", "006")),
        ]);
        let toss = CostInputs { broker: Some("toss".into()), ..CostInputs::default() };
        let got = resolve(true, "", &symbols, &none, &catalog, "2011-01-03", "2026-10-21", &toss).unwrap();
        assert_eq!(got.commission_rates["AAPL"], 0.001);
        assert!(got.sell_tax_schedule.is_empty());
        // 결정 12: 주식·ETF 는 적용, ETN·카탈로그에 없는 종목은 미확인(예상 비용으로 붙인다, 면제·거부 아님).
        let fees_schedule = got.us_sell_fees.as_ref().unwrap();
        assert_eq!(fees_schedule.products["SPY"], "ETF");
        assert_eq!(fees_schedule.products["VXX"], "ETN");
        assert_eq!(fees_schedule.status["AAPL"], "applied");
        assert_eq!(fees_schedule.status["VXX"], "unknown");
        assert_eq!(fees_schedule.status["ZZZZ"], "unknown");
        // 체결일 기준(결제일 환산). 매도 10,000달러·100주.
        let fees = |symbol, day| got.us_sell_fee_units(symbol, day, 10_000 * 10_000, 100, 10_000).unwrap();
        assert_eq!(fees("AAPL", "2026-04-01"), 200); // SEC 0 + TAF 100×0.000195=0.0195 → 0.02
        assert_eq!(fees("AAPL", "2026-04-02"), 2_100 + 200); // 결제 4/6(4/3 Good Friday) → $20.60
        assert_eq!(fees("VXX", "2026-04-02"), 2_100 + 200); // ETN 도 같은 비용(예상 비용 표시)
        assert_eq!(fees("AAPL", "2026-10-01"), 2_100); // TAF 중단
        assert_eq!(fees("AAPL", "2025-05-12"), 2_800 + 200); // $27.80 → 0.278 → 0.28
        // T+3 시기: 2015-02-10 체결은 결제 2/13 → $22.10, 2/11 체결은 결제 2/17(2/16 휴장) → $18.40.
        assert_eq!(fees("AAPL", "2015-02-10"), 2_300 + 200); // 0.221 → 0.23, TAF 100×0.000119 → 0.02
        assert_eq!(fees("AAPL", "2015-02-11"), 1_900 + 200); // 0.184 → 0.19
        assert_eq!(fees("AAPL", "2011-01-03"), 1_700 + 100); // $16.90 → 0.169 → 0.17, TAF 0.0075 → 0.01
        // 국장 매도세를 미장에 넣으면 거부. 0 명시는 허용.
        let taxed = CostInputs { tax_rate: Some(0.002), ..toss.clone() };
        assert!(resolve(true, "", &symbols, &none, &catalog, "2026-01-02", "2026-03-31", &taxed).unwrap_err().starts_with("COST_INPUT_INVALID"));
        // 근거 있는 기간(TAF 판본 2010-11-01~) 밖이면 거부.
        assert!(resolve(true, "", &symbols, &none, &catalog, "2010-06-01", "2011-03-31", &toss).unwrap_err().starts_with("COST_HISTORY_UNAVAILABLE"));
        // 증권사 없이 수수료 입력도 없으면 거부. 한투 영업점 미장 = H3 0.25%.
        assert!(resolve(true, "", &symbols, &none, &catalog, "2026-01-02", "2026-03-31", &CostInputs::default()).unwrap_err().starts_with("COST_DEFAULT_UNAVAILABLE"));
        let branch = CostInputs { broker: Some("kis_branch".into()), ..CostInputs::default() };
        assert_eq!(resolve(true, "", &symbols, &none, &catalog, "2026-01-02", "2026-03-31", &branch).unwrap().commission_rates["AAPL"], 0.0025);
    }

    #[test]
    fn unreadable_or_broken_table_refuses_instead_of_zero() {
        let symbols = vec!["005930".to_string()];
        let inst = BTreeMap::from([("005930".to_string(), kr("KOSPI", "STOCK"))]);
        let inputs = CostInputs { broker: Some("kiwoom".into()), ..CostInputs::default() };
        let err = resolve_with("{", false, "krx", &symbols, &inst, &BTreeMap::new(), "2026-01-02", "2026-03-31", &inputs).unwrap_err();
        assert!(err.starts_with("COST_TABLE_UNAVAILABLE"), "{err}");
        // 기간 사이에 빈 날이 생기면 표 자체를 거부한다.
        let gap = TABLE_JSON.replace("\"to\": \"2019-05-29\"", "\"to\": \"2019-05-28\"");
        let err = resolve_with(&gap, false, "krx", &symbols, &inst, &BTreeMap::new(), "2026-01-02", "2026-03-31", &inputs).unwrap_err();
        assert!(err.starts_with("COST_TABLE_INVALID"), "{err}");
    }

    #[test]
    fn sec_and_taf_round_up_to_cent() {
        assert_eq!(sec_fee_units(100 * 10_000, 0.0000206, 10_000), 100); // 0.00206 → 최소 0.01
        assert_eq!(sec_fee_units(10_000 * 10_000, 0.0, 10_000), 0);
        assert_eq!(taf_fee_units(1_000_000, 0.000195, 9.79, 10_000), 97_900); // 상한 9.79
    }

    /// BT #92: 표 밖 체결일/종목은 패닉이 아니라 오류로 끝난다.
    #[test]
    fn bt92_schedule_misses_return_errors_instead_of_panicking() {
        let symbols = vec!["005930".to_string()];
        let inst = BTreeMap::from([("005930".to_string(), kr("KOSPI", "STOCK"))]);
        let inputs = CostInputs { broker: Some("kiwoom".into()), ..CostInputs::default() };
        let kr_costs = resolve(false, "krx", &symbols, &inst, &BTreeMap::new(), "2026-01-02", "2026-03-31", &inputs).unwrap();
        let unknown_symbol = kr_costs.sell_taxes("999999", "2026-01-05").unwrap_err();
        assert!(unknown_symbol.starts_with("COST_HISTORY_UNAVAILABLE"), "{unknown_symbol}");
        let outside_range = kr_costs.sell_taxes("005930", "1900-01-01").unwrap_err();
        assert!(outside_range.starts_with("COST_HISTORY_UNAVAILABLE"), "{outside_range}");

        let row = UsCatalogRow { security_type: "2".into(), classification: String::new() };
        let catalog = BTreeMap::from([("AAPL".to_string(), row)]);
        let toss = CostInputs { broker: Some("toss".into()), ..CostInputs::default() };
        let us_costs = resolve(true, "", &["AAPL".to_string()], &BTreeMap::new(), &catalog, "2011-01-03", "2026-10-21", &toss).unwrap();
        let sec_outside = us_costs.us_sell_fee_units("AAPL", "1990-01-01", 10_000 * 10_000, 100, 10_000).unwrap_err();
        assert!(sec_outside.starts_with("COST_HISTORY_UNAVAILABLE"), "{sec_outside}");

        let request = super::super::RunRequest { costs: Some(kr_costs), ..Default::default() };
        assert!(request.commission_rate_for("999999").unwrap_err().starts_with("COMMISSION_RATE_UNAVAILABLE"));
    }
}
