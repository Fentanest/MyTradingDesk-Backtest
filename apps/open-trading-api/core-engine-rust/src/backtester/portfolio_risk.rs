//! BT #81 R3: 포트폴리오 위험 규칙의 순수 계산과 서킷브레이커 상태.
//!
//! 공유 현금 원장(`portfolio.rs`)이 부르는 계산만 모았다. WTS 워치봇(R5a)과 같은 입력에서
//! 같은 판단을 내려야 하므로 공식은 공용 고정자료
//! (`contracts/strategy/fixtures/portfolio-risk-parity-v1.json`)와 한 글자도 다르지 않아야 한다.
//! 모든 계산은 **fail-closed** 다: 자료가 모자라거나 값이 이상하면 수량 0(신규 진입 차단)이며
//! 원래 수량이나 고정 수량으로 되돌리지 않는다.

use serde::Serialize;

use super::CandleInterval;
use crate::graph_runtime::risk_policy::{EffectiveRiskPolicy, VolatilityTargetConfig};

/// 연환산 봉 수. 분봉은 `stream_minutes_per_day / 봉 길이 × 252`, 일 252·주 52·월 12.
/// 연봉이나 알 수 없는 주기는 `None` 이고, 호출자는 변동성 목표 진입을 차단한다.
pub(super) fn bars_per_year(interval: CandleInterval, stream_minutes_per_day: f64) -> Option<f64> {
    match interval {
        CandleInterval::Daily => Some(252.0),
        CandleInterval::Weekly => Some(52.0),
        CandleInterval::Monthly => Some(12.0),
        CandleInterval::Yearly => None,
        CandleInterval::Minute(minutes) => (minutes > 0 && stream_minutes_per_day.is_finite() && stream_minutes_per_day > 0.0)
            .then(|| 252.0 * (stream_minutes_per_day / f64::from(minutes))),
    }
}

/// 일일 손실 "하루"의 경계(`#108` 정본). 달력 조회 없이 봉 시각만으로 정한다.
/// 국장 분봉은 서울 날짜, 미장 분봉은 ET 20:00 에 다음 거래일로 넘어가는 세션 거래일,
/// 일봉 이상은 저장된 봉 날짜(시간대 재변환 금지).
pub(super) fn session_trading_date(is_us: bool, interval: CandleInterval, ts: i64) -> Result<String, String> {
    let at = chrono::DateTime::from_timestamp(ts, 0).ok_or_else(|| format!("CANDLE_TIMESTAMP_UNSUPPORTED: {ts}"))?;
    Ok(match (interval.is_intraday(), is_us) {
        (true, true) => crate::us_session::at(ts).trading_date,
        (true, false) => at.with_timezone(&crate::util::kst_offset()).date_naive().to_string(),
        (false, _) => at.date_naive().to_string(),
    })
}

/// 현금 유보액(원장 단위): `ceil(총자산 × pct / 100)`. 정수 원장에서 보수적으로 올린다.
pub(super) fn reserve_units(equity_units: i128, pct: f64) -> i128 {
    use rust_decimal::{prelude::ToPrimitive, Decimal};
    let pct: Decimal = pct.max(0.0).to_string().parse().unwrap_or_default();
    (Decimal::from(equity_units) * pct / Decimal::from(100)).ceil().to_i128().unwrap_or(i128::MAX)
}

/// 같은 계산을 f64 금액으로(원장 `scale` 단위 정수로 올림한 뒤 되돌린다).
pub(super) fn reserve_cash(equity: f64, pct: f64, scale: i64) -> f64 {
    reserve_units((equity * scale as f64).round() as i128, pct) as f64 / scale as f64
}

/// `atr_risk`: `floor(총자산 × risk% / (ATR × 배수))`. ATR 이 없거나 0 이하·비유한이면 0(차단).
pub(super) fn atr_risk_qty(atr: Option<f64>, total_equity: f64, risk_pct: f64, multiplier: f64) -> i64 {
    let Some(atr) = atr.filter(|v| v.is_finite() && *v > 0.0) else { return 0 };
    let risk_per_share = atr * multiplier;
    let risk_budget = total_equity * (risk_pct / 100.0);
    if !risk_per_share.is_finite() || risk_per_share <= 0.0 || !risk_budget.is_finite() || risk_budget <= 0.0 {
        return 0;
    }
    let qty = (risk_budget / risk_per_share).floor();
    if qty >= 1.0 { qty as i64 } else { 0 }
}

/// `volatility_target` 의 실현 연율 변동성(%). 직전 확정 종가 `lookback + 1` 개(전부 유한·양수)의
/// 로그수익률 표본표준편차(N-1)에 `sqrt(연환산 봉 수) × 100`. 자료 부족·0 분산이면 `None`.
pub(super) fn realised_annual_pct(closes: &[f64], lookback_bars: usize, bars_per_year: f64) -> Option<f64> {
    let need = lookback_bars + 1;
    if lookback_bars < 3 || closes.len() < need || !bars_per_year.is_finite() || bars_per_year <= 0.0 {
        return None;
    }
    let window = &closes[closes.len() - need..];
    if window.iter().any(|c| !c.is_finite() || *c <= 0.0) {
        return None;
    }
    let returns: Vec<f64> = window.windows(2).map(|pair| (pair[1] / pair[0]).ln()).collect();
    let mean = returns.iter().sum::<f64>() / returns.len() as f64;
    let variance = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (returns.len() - 1) as f64;
    (variance.is_finite() && variance > f64::EPSILON).then(|| variance.sqrt() * bars_per_year.sqrt() * 100.0)
}

/// `min(목표 / 실현, max_scale)`. 계산 불가면 `None`(진입 차단).
pub(super) fn volatility_scale(closes: &[f64], config: &VolatilityTargetConfig, bars_per_year: Option<f64>) -> Option<f64> {
    let realised = realised_annual_pct(closes, config.lookback_bars, bars_per_year?)?;
    Some((config.target_annual_pct / realised).min(config.max_scale))
}

/// 결과에 싣는 포트폴리오 위험 진단. 위험 규칙이 켜진 실행에만 붙는다.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PortfolioRiskSummary {
    pub daily_loss_triggers: usize,
    pub max_drawdown_triggers: usize,
    /// 서킷브레이커가 막은 신규 매수(추가 매수·리밸런싱 매수 포함) 시도 수.
    pub circuit_breaker_blocked_entries: usize,
    pub max_open_positions_blocks: usize,
    pub min_cash_reserve_caps: usize,
    pub sizing_fail_closed_blocks: usize,
}

/// 종목 시뮬레이터가 세는 차단 건수. 원장이 합산해 `PortfolioRiskSummary` 로 옮긴다.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct BlockCounts {
    pub circuit_breaker: usize,
    pub max_open_positions: usize,
    pub min_cash_reserve: usize,
    pub sizing_fail_closed: usize,
}

/// 매수 직전에 원장이 종목 시뮬레이터에게 알려 주는 포트폴리오 상태.
#[derive(Debug, Clone, Copy)]
pub(super) struct BuyGate {
    pub entries_blocked: bool,
    pub open_positions: usize,
    /// 총자산 기준 유보 현금. 한 단계(Pass) 안에서는 고정이라 종목 순서가 바뀌어도 같다.
    pub reserve_cash: f64,
}

/// 서킷브레이커(일일 손실·동적 MDD)와 현금 유보 상태. 공유 현금 원장 하나가 하나씩 쓴다.
pub(super) struct RiskLedger {
    daily_limit: Option<f64>,
    mdd_limit: Option<f64>,
    reserve_pct: Option<f64>,
    scale: i64,
    day: Option<String>,
    day_start_equity: f64,
    peak_equity: f64,
    daily_blocked: bool,
    mdd_blocked: bool,
    reserve_cash: f64,
    pub summary: PortfolioRiskSummary,
}

impl RiskLedger {
    pub fn new(policy: &EffectiveRiskPolicy, initial_equity: f64, scale: i64) -> Self {
        Self {
            daily_limit: policy.daily_loss_limit_pct,
            mdd_limit: policy.max_drawdown_limit_pct,
            reserve_pct: policy.min_cash_reserve_pct,
            scale,
            day: None,
            day_start_equity: initial_equity,
            peak_equity: initial_equity,
            daily_blocked: false,
            mdd_blocked: false,
            reserve_cash: 0.0,
            summary: PortfolioRiskSummary::default(),
        }
    }

    /// 평가액을 반영한다. 새 거래일 첫 평가면 일일 시작 자산을 다시 심고(자동 해제),
    /// 고점은 단조 상향한다. 한도 판정은 매번 다시 하므로 낙폭이 한도 밑으로 회복되면 풀린다.
    /// 경계값(정확히 한도)은 차단이며, 반올림 오차를 피하려 곱셈 꼴로 비교한다.
    pub fn refresh(&mut self, trading_date: &str, equity: f64) {
        if self.day.as_deref() != Some(trading_date) {
            self.day = Some(trading_date.to_string());
            self.day_start_equity = equity;
        }
        self.peak_equity = self.peak_equity.max(equity);
        let daily = self
            .daily_limit
            .is_some_and(|limit| self.day_start_equity > 0.0 && (self.day_start_equity - equity) * 100.0 >= limit * self.day_start_equity);
        let mdd = self
            .mdd_limit
            .is_some_and(|limit| self.peak_equity > 0.0 && (self.peak_equity - equity) * 100.0 >= limit * self.peak_equity);
        if daily && !self.daily_blocked {
            self.summary.daily_loss_triggers += 1;
        }
        if mdd && !self.mdd_blocked {
            self.summary.max_drawdown_triggers += 1;
        }
        self.daily_blocked = daily;
        self.mdd_blocked = mdd;
    }

    /// 매수 단계 시작 때 유보 현금을 정한다(수수료로 총자산이 조금씩 줄어도 한 단계 안에서는 고정).
    pub fn begin_buy_phase(&mut self, equity: f64) {
        self.reserve_cash = self.reserve_pct.map_or(0.0, |pct| reserve_cash(equity, pct, self.scale));
    }

    pub fn gate(&self, open_positions: usize) -> BuyGate {
        BuyGate {
            entries_blocked: self.daily_blocked || self.mdd_blocked,
            open_positions,
            reserve_cash: self.reserve_cash,
        }
    }

    pub fn add_counts(&mut self, counts: &BlockCounts) {
        self.summary.circuit_breaker_blocked_entries += counts.circuit_breaker;
        self.summary.max_open_positions_blocks += counts.max_open_positions;
        self.summary.min_cash_reserve_caps += counts.min_cash_reserve;
        self.summary.sizing_fail_closed_blocks += counts.sizing_fail_closed;
    }
}

#[cfg(test)]
mod parity {
    //! 공용 고정자료 전수 단언. 입력은 JSON 에서 읽고, 기대값은 JSON 의 값과 정확히(실수는 `abs_tol`) 맞춘다.
    use super::*;
    use crate::candle::Candle;
    use serde_json::Value;

    const FIXTURE: &str = include_str!("../../../../../contracts/strategy/fixtures/portfolio-risk-parity-v1.json");

    fn fixture() -> Value {
        serde_json::from_str(FIXTURE).unwrap()
    }
    fn f(v: &Value) -> f64 {
        v.as_f64().unwrap()
    }
    fn close(a: f64, b: f64, tol: f64) {
        assert!((a - b).abs() <= tol, "{a} != {b} (tol {tol})");
    }
    fn candles(rows: &Value) -> Vec<Candle> {
        rows.as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let (h, l, c) = (f(&row[0]), f(&row[1]), f(&row[2]));
                Candle::new(i as i64 * 86_400, c, h, l, c, 1.0)
            })
            .collect()
    }
    fn closes(v: &Value) -> Vec<f64> {
        v.as_array().unwrap().iter().map(f).collect()
    }
    fn atr_of(rows: &Value, period: usize) -> Option<f64> {
        crate::graph_runtime::state::latest_atr(&candles(rows), period)
    }
    fn parse_ts(raw: &str) -> i64 {
        chrono::DateTime::parse_from_rfc3339(raw).unwrap().timestamp()
    }

    #[test]
    fn annualization_matches_every_fixture_case() {
        let fx = fixture();
        let cases = fx["annualization_bars_per_year"]["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 10);
        for case in cases {
            let interval = CandleInterval::parse(case["interval"].as_str().unwrap()).unwrap();
            let stream = case["stream_minutes_per_day"].as_f64().unwrap_or(0.0);
            let got = bars_per_year(interval, stream);
            match case["bars_per_year"].as_f64() {
                Some(expected) => close(got.unwrap_or_else(|| panic!("{case}")), expected, 1e-9),
                None => {
                    assert!(got.is_none(), "{case}");
                    assert_eq!(case["fail_closed"], true);
                }
            }
        }
    }

    #[test]
    fn atr_risk_and_volatility_target_match_the_fixture_and_fail_closed() {
        let fx = fixture();
        let block = &fx["atr_risk_and_volatility_target"];
        let tol = f(&fx["abs_tol"]);
        let period = block["atr_period"].as_u64().unwrap() as usize;
        let multiplier = f(&block["atr_multiplier"]);
        let expected = &block["expected"];
        let atr = atr_of(&block["bars_hlc"], period);
        close(atr.unwrap(), f(&expected["atr"]), tol);
        close(atr.unwrap() * multiplier, f(&expected["risk_per_share"]), tol);
        close(f(&block["equity"]) * f(&block["value_pct"]) / 100.0, f(&expected["risk_budget"]), tol);
        let base = atr_risk_qty(atr, f(&block["equity"]), f(&block["value_pct"]), multiplier);
        assert_eq!(base, expected["base_qty"].as_i64().unwrap());

        let vt = &block["volatility_target"];
        let config = VolatilityTargetConfig {
            target_annual_pct: f(&vt["target_annual_pct"]),
            lookback_bars: vt["lookback_bars"].as_u64().unwrap() as usize,
            max_scale: f(&vt["max_scale"]),
        };
        let bars = bars_per_year(CandleInterval::parse(vt["interval"].as_str().unwrap()).unwrap(), 0.0);
        assert_eq!(bars, vt["bars_per_year"].as_f64());
        let series = closes(&vt["closes"]);
        let want = &vt["expected"];
        let realised = realised_annual_pct(&series, config.lookback_bars, bars.unwrap()).unwrap();
        close(realised, f(&want["realised_annual_pct"]), 1e-6);
        let scale = volatility_scale(&series, &config, bars).unwrap();
        close(scale, f(&want["scale"]), tol);
        assert_eq!((base as f64 * scale).floor() as i64, want["final_qty"].as_i64().unwrap());

        let fails = block["fail_closed"].as_array().unwrap();
        assert_eq!(fails.len(), 6);
        for case in fails {
            let name = case["name"].as_str().unwrap();
            assert_eq!(case["expected"], "block_entry", "{name}");
            let blocked = match name {
                "atr_zero" | "atr_not_ready" => {
                    let atr = atr_of(&case["bars_hlc"], case["atr_period"].as_u64().unwrap() as usize);
                    atr_risk_qty(atr, f(&block["equity"]), f(&block["value_pct"]), multiplier) == 0
                }
                "qty_zero_after_floor" => {
                    let atr = atr_of(&case["bars_hlc"], case["atr_period"].as_u64().unwrap() as usize);
                    atr.is_some() && atr_risk_qty(atr, f(&case["equity"]), f(&block["value_pct"]), multiplier) == 0
                }
                "closes_below_lookback_plus_one" | "zero_variance" => {
                    let cfg = VolatilityTargetConfig { lookback_bars: case["lookback_bars"].as_u64().unwrap() as usize, ..config };
                    volatility_scale(&closes(&case["closes"]), &cfg, bars).is_none()
                }
                "unknown_bars_per_year" => {
                    let unknown = bars_per_year(CandleInterval::parse(case["interval"].as_str().unwrap()).unwrap(), 390.0);
                    unknown.is_none() && volatility_scale(&series, &config, unknown).is_none()
                }
                other => panic!("unhandled fixture case {other}"),
            };
            assert!(blocked, "{name} must fail closed without any fallback quantity");
        }
    }

    #[test]
    fn session_trading_date_matches_every_fixture_case() {
        let fx = fixture();
        let cases = fx["daily_loss_and_mdd_circuit_breaker"]["session_trading_date"].as_array().unwrap();
        assert_eq!(cases.len(), 6);
        for case in cases {
            let is_us = case["market"] == "US";
            let (interval, ts) = if case["granularity"] == "minute" {
                (CandleInterval::Minute(1), parse_ts(case["local_ts"].as_str().unwrap()))
            } else {
                let day = chrono::NaiveDate::parse_from_str(case["stored_date"].as_str().unwrap(), "%Y-%m-%d").unwrap();
                (CandleInterval::Daily, day.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp())
            };
            assert_eq!(session_trading_date(is_us, interval, ts).unwrap(), case["trading_date"].as_str().unwrap(), "{case}");
        }
    }

    fn breaker(daily: Option<f64>, mdd: Option<f64>, initial: f64) -> RiskLedger {
        let policy = EffectiveRiskPolicy { daily_loss_limit_pct: daily, max_drawdown_limit_pct: mdd, ..EffectiveRiskPolicy::default() };
        RiskLedger::new(&policy, initial, 1)
    }

    #[test]
    fn daily_loss_and_mdd_follow_the_fixture_including_boundaries_release_and_reseed() {
        let fx = fixture();
        let block = &fx["daily_loss_and_mdd_circuit_breaker"];
        let daily = &block["daily_loss"];
        let mut ledger = breaker(Some(f(&daily["limit_pct"])), None, f(&daily["day_start_equity"]));
        ledger.refresh("2026-12-14", f(&daily["day_start_equity"]));
        for step in daily["steps"].as_array().unwrap() {
            let equity = f(&step["equity"]);
            ledger.refresh("2026-12-14", equity);
            close((f(&daily["day_start_equity"]) - equity) / f(&daily["day_start_equity"]) * 100.0, f(&step["loss_pct"]), 1e-9);
            assert_eq!(ledger.gate(0).entries_blocked, step["new_buy"] == "block", "{step}");
        }
        // 다음 거래일 첫 평가가 일일 시작 자산을 다시 심어 자동으로 풀린다.
        let next = &daily["next_trading_day"];
        ledger.refresh("2026-12-15", f(&next["first_equity"]));
        assert_eq!(ledger.day_start_equity, f(&next["reseeded_day_start_equity"]));
        assert!(!ledger.gate(0).entries_blocked);
        assert_eq!(next["new_buy"], "allow");
        assert_eq!(ledger.summary.daily_loss_triggers, 1, "t2→t3 stays one continuous trigger");

        let mdd = &block["mdd"];
        let mut ledger = breaker(None, Some(f(&mdd["limit_pct"])), f(&mdd["initial_peak_equity"]));
        for step in mdd["steps"].as_array().unwrap() {
            ledger.refresh("2026-12-14", f(&step["equity"]));
            close(ledger.peak_equity, f(&step["peak_equity"]), 1e-9);
            close((ledger.peak_equity - f(&step["equity"])) / ledger.peak_equity * 100.0, f(&step["drawdown_pct"]), 1e-9);
            assert_eq!(ledger.gate(0).entries_blocked, step["new_buy"] == "block", "{step}");
        }
        assert_eq!(ledger.summary.max_drawdown_triggers, 1);
    }

    #[test]
    fn min_cash_reserve_rounds_up_caps_a_single_symbol_and_pre_deducts_across_symbols() {
        let fx = fixture();
        let block = &fx["min_cash_reserve_pct"];
        let pct = f(&block["pct"]);
        for case in block["reserve_rounding"].as_array().unwrap() {
            assert_eq!(reserve_units(case["equity"].as_i64().unwrap() as i128, pct), case["reserve"].as_i64().unwrap() as i128, "{case}");
        }
        let single = &block["single_symbol"];
        let reserve = reserve_cash(f(&single["equity"]), pct, 1);
        assert_eq!(reserve, f(&single["reserve"]));
        let spendable = f(&single["available_cash"]) - reserve;
        assert_eq!(spendable, f(&single["spendable_cash"]));
        assert_eq!((spendable / f(&single["unit_cost_incl_fee"])).floor() as i64, single["max_qty"].as_i64().unwrap());

        let multi = &block["multi_symbol_same_cycle"];
        let mut balance = f(&multi["available_cash"]) - reserve_cash(f(&multi["equity"]), pct, 1);
        assert_eq!(balance, f(&multi["spendable_start"]));
        for order in multi["order"].as_array().unwrap() {
            let unit = f(&order["unit_cost_incl_fee"]);
            let filled = ((balance / unit).floor() as i64).min(order["wanted_qty"].as_i64().unwrap());
            assert_eq!(filled, order["filled_qty"].as_i64().unwrap(), "{order}");
            balance -= filled as f64 * unit;
            assert_eq!(balance, f(&order["planned_cash_balance_after"]), "{order}");
        }
        let final_cash = f(&multi["available_cash"]) - (f(&multi["spendable_start"]) - balance);
        assert_eq!(final_cash, f(&multi["final_cash"]));
        assert_eq!(multi["final_cash_not_below_reserve"], final_cash >= reserve_cash(f(&multi["equity"]), pct, 1));
    }
}
