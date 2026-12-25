import assert from "node:assert/strict";
import test from "node:test";
import type { BacktestResult } from "@/types/backtest";
import {
  buildBacktestVerdictSummary,
  buildBacktestKpiCaptions,
  buildZeroTradeCauses,
  humanizePrerollDiagnostic,
  parsePrerollRequiredBars,
  parsePrerollSpan,
  type ZeroTradeCause,
} from "./backtest-verdict";

function makeResult(patch: Partial<BacktestResult> = {}): BacktestResult {
  return {
    run_id: "bt-fixture",
    engine: "rust",
    strategy_name: "시험 전략",
    start_date: "2026-01-02",
    end_date: "2026-06-30",
    interval: "1d",
    assumptions: { market: "kr", session: "J", venue: "krx", symbols: ["005930"], start_date: "2026-01-02", end_date: "2026-06-30", interval: "1d", initial_capital: 100_000_000, commission_rate: null, tax_rate: null, slippage: 0, fill_model: "candle_close", portfolio_allocation: "equal_static", membership_mode: "warn" },
    initial_capital: 100_000_000,
    final_capital: 110_000_000,
    net_profit: 10_000_000,
    net_profit_percent: 10,
    trades_count: 5,
    trades: [],
    equity_curve: { "2026-01-02": 100_000_000, "2026-06-30": 110_000_000 },
    benchmark_curve: { "2026-01-02": 0, "2026-06-30": 5 },
    symbol_curves: { "005930": { "2026-01-02": 100_000_000, "2026-06-30": 108_000_000 } },
    metrics: {
      basic: { total_return: 10_000_000, annual_return: 20, max_drawdown: 4.5, start_equity: 100_000_000, end_equity: 110_000_000 },
      risk: { sharpe_ratio: 1.25, sortino_ratio: 1.5, calmar_ratio: 1.1, probabilistic_sharpe: 80 },
      greeks: { alpha: 0.01, beta: 0.9 },
      volatility: { annual_std_dev: 0.15, annual_variance: 0.0225 },
      benchmark: { information_ratio: 0.8, tracking_error: 0.05, treynor_ratio: 0.1 },
      trading: { total_orders: 10, win_rate: 60, loss_rate: 40, avg_win: 4.2, avg_loss: -2.1, profit_loss_ratio: 2, profit_factor: 1.8, expectancy: 1.1, avg_holding_bars: 12, avg_holding_days: 12 },
      other: { total_fees: 12_345, portfolio_turnover: 0.4, estimated_capacity: 1_000_000_000, drawdown_recovery: 5 },
    },
    membership_mode: "warn",
    membership_evidence: [],
    ...patch,
  } as BacktestResult;
}

test("일반 결과는 기간·자본 변화·벤치마크·단순 보유·거래 통계를 두 문장으로 요약한다", () => {
  const summary = buildBacktestVerdictSummary(makeResult());
  assert.equal(summary.isZeroTrade, false);
  assert.equal(summary.tone, "positive");
  assert.match(summary.headline, /2026-01-02 ~ 2026-06-30/);
  assert.match(summary.headline, /100,000,000원에서 110,000,000원으로 \+10\.00%/);
  assert.match(summary.detail, /KOSPI\(5\.00%\)보다 \+5\.00%p 앞섰고/);
  assert.match(summary.detail, /005930 단순 보유\(\+8\.00%\) 대비 \+2\.00%p 우수했습니다/);
  assert.match(summary.detail, /총 5회 매매/);
  assert.match(summary.detail, /승률 60\.0%/);
  assert.match(summary.detail, /최대 낙폭 4\.50%/);
  assert.match(summary.detail, /총 비용 12,345원/);
  assert.equal(summary.excessReturnPct, 5);
  assert.equal(summary.buyHoldReturnPct, 8);
  assert.equal(summary.sentences.length, 2);
  assert.match(summary.kpiCaptions.totalReturn, /10,000,000원 손익/);
  assert.match(summary.kpiCaptions.excessReturn, /KOSPI 5\.00% 대비 \+5\.00%p/);
  assert.match(summary.kpiCaptions.maxDrawdown, /4\.50%/);
  assert.match(summary.kpiCaptions.winRateTrades, /5회 매매 · 승률 60\.0%/);
  assert.match(summary.kpiCaptions.profitLossRatio, /2\.00/);
  assert.match(summary.kpiCaptions.sharpe, /우수/);
});

test("시장 대비 부진·단순 보유 대비 부진은 음수 톤과 함께 표시하고 비교 지수가 없으면 숨긴다", () => {
  const usNoBenchmark = makeResult({
    assumptions: { ...makeResult().assumptions!, market: "us", initial_capital: 100_000 },
    initial_capital: 100_000,
    final_capital: 95_000,
    net_profit: -5_000,
    net_profit_percent: -5,
    benchmark_curve: undefined,
    symbol_curves: { AAPL: { "2026-01-02": 100_000, "2026-06-30": 102_000 } },
  });
  const summary = buildBacktestVerdictSummary(usNoBenchmark, { symbolLabel: "애플" });
  assert.equal(summary.tone, "negative");
  assert.equal(summary.benchmarkReturnPct, null);
  assert.match(summary.detail, /비교 지수 곡선이 없어/);
  assert.match(summary.detail, /애플 단순 보유\(\+2\.00%\) 대비 -7\.00%p 부진했습니다/);
  assert.match(summary.kpiCaptions.excessReturn, /비교 지수가 없어/);
});

test("0거래 결과는 안내 문장 하나와 원인 순위 목록을 만든다", () => {
  const zero = makeResult({ trades_count: 0, trades: [], net_profit: 0, net_profit_percent: 0, final_capital: 100_000_000 });
  const summary = buildBacktestVerdictSummary(zero);
  assert.equal(summary.isZeroTrade, true);
  assert.equal(summary.tone, "warning");
  assert.equal(summary.headline, "이 기간에는 매매가 한 번도 없었어요.");
  assert.equal(summary.detail, "가능성이 높은 원인부터 확인해 보세요.");
  assert.equal(summary.sentences.filter((line) => line === "이 기간에는 매매가 한 번도 없었어요.").length, 1);
  assert.equal(summary.zeroTradeCauses?.[0]?.kind, "no_signal_match");
  assert.equal(summary.zeroTradeCauses?.[0]?.rank, 1);
  assert.ok(summary.zeroTradeChecklist.length >= 1);
  assert.match(summary.kpiCaptions.totalReturn, /자본이 변하지 않았습니다/);
  assert.match(summary.kpiCaptions.winRateTrades, /체결된 거래가 없습니다/);
  assert.match(summary.kpiCaptions.profitLossRatio, /계산할 수 없습니다/);
  assert.equal(buildBacktestKpiCaptions(zero).sharpe, summary.kpiCaptions.sharpe);
});

test("0거래에 준비 자료 부족이 있으면 데이터 원인을 무조건 1순위로 승격한다", () => {
  const epoch = (date: string) => Date.parse(`${date}T00:00:00Z`) / 1000;
  const diagnostic = {
    market: "kr",
    symbol: "000250",
    timeframe: "1d",
    session: "J",
    target: "self",
    required_bars: 21,
    acquired_preroll_bars: 0,
    shortfall_bars: 20,
    affected_bars: 20,
    affected_start: epoch("2026-11-10"),
    affected_end: epoch("2026-12-07"),
    first_ready_at: epoch("2026-12-08"),
    excluded_after_end_bars: 0,
    message: "준비 자료 부족: 000250 self 1d — 시작 전 확보 0 / 요구 21, 영향 20봉 (2026-11-10 ~ 2026-12-07)",
  };
  const zero = makeResult({
    trades_count: 0,
    trades: [],
    net_profit: 0,
    net_profit_percent: 0,
    final_capital: 100_000_000,
    data_warnings: ["구성 이력 경고"],
    preroll_diagnostics: [diagnostic],
  });
  const summary = buildBacktestVerdictSummary(zero);
  assert.equal(summary.isZeroTrade, true);
  assert.equal(summary.headline, "이 기간에는 매매가 한 번도 없었어요.");
  const causes = summary.zeroTradeCauses as ZeroTradeCause[];
  // 우선순위가 뒤집히면 이 단언이 반드시 실패한다.
  assert.equal(causes[0]?.kind, "warmup_shortage");
  assert.equal(causes[0]?.rank, 1);
  assert.equal(causes[0]?.title, "데이터가 부족했어요");
  assert.equal(causes[0]?.description, "지표 계산에 필요한 앞쪽 데이터 21일치가 없어요 (2026-11-10 ~ 2026-12-07)");
  assert.equal(causes[0]?.suggestedStartDate, "2026-12-08");
  assert.equal(causes[0]?.symbol, "000250");
  assert.equal(causes[0]?.market, "kr");
  assert.equal(causes[1]?.kind, "no_signal_match");
  assert.equal(causes[1]?.rank, 2);
  assert.ok(!causes.some((cause) => /self 1d/.test(cause.description)));
  assert.equal(buildZeroTradeCauses(zero)[0]?.kind, "warmup_shortage");
});

test("준비 자료 부족 경고 문자열만 있어도 1순위가 되고 개발자 문법을 남기지 않는다", () => {
  const legacyWarning = "준비 자료 부족: 000250 self 1d — 시작 전 확보 0 / 요구 21, 영향 20봉 (2026-11-10 ~ 2026-12-07)";
  const zero = makeResult({
    trades_count: 0,
    trades: [],
    data_warnings: [legacyWarning],
    preroll_diagnostics: undefined,
  });
  const summary = buildBacktestVerdictSummary(zero);
  const first = summary.zeroTradeCauses?.[0];
  assert.equal(first?.kind, "warmup_shortage");
  assert.equal(first?.rank, 1);
  assert.match(first?.description ?? "", /지표 계산에 필요한 앞쪽 데이터 21일치가 없어요 \(2026-11-10 ~ 2026-12-07\)/);
  assert.ok(!summary.zeroTradeCauses?.some((cause) => cause.description.includes("self 1d")));
  assert.ok(!summary.detail.includes("self 1d"));
});

test("humanizePrerollDiagnostic 은 일봉은 일치, 분봉은 봉치로 번역하고 first_ready_at 없으면 affected_end를 쓴다", () => {
  const epoch = (date: string) => Date.parse(`${date}T00:00:00Z`) / 1000;
  const minute = {
    market: "us",
    symbol: "AAPL",
    timeframe: "5m",
    session: "regular",
    target: "self",
    required_bars: 30,
    acquired_preroll_bars: 5,
    shortfall_bars: 25,
    affected_bars: 25,
    affected_start: epoch("2026-11-10"),
    affected_end: epoch("2026-11-14"),
    first_ready_at: null,
    excluded_after_end_bars: 0,
    message: "",
  };
  assert.equal(
    humanizePrerollDiagnostic(minute),
    "지표 계산에 필요한 앞쪽 데이터 30봉치가 없어요 (2026-11-10 ~ 2026-11-14)",
  );
  const causes = buildZeroTradeCauses(makeResult({ trades_count: 0, trades: [], assumptions: { ...makeResult().assumptions!, market: "us", symbols: ["AAPL"] }, preroll_diagnostics: [minute] }));
  assert.equal(causes[0]?.kind, "warmup_shortage");
  assert.equal(causes[0]?.suggestedStartDate, "2026-11-14");
  assert.equal(causes[0]?.market, "us");
});

test("결과가 없으면 중립 안내를 돌려준다", () => {
  const summary = buildBacktestVerdictSummary(null);
  assert.equal(summary.tone, "neutral");
  assert.equal(summary.sentences.length, 1);
  assert.match(summary.headline, /아직 실행 결과가 없습니다/);
});

test("parsePrerollRequiredBars 와 parsePrerollSpan 은 공용 한국어 오류 문구 파서로 동작한다", () => {
  const warning = "준비 자료 부족: 000250 self 1d — 시작 전 확보 0 / 요구 21, 영향 20봉 (2026-11-10 ~ 2026-12-07)";
  assert.equal(parsePrerollRequiredBars(warning), 21);
  assert.deepEqual(parsePrerollSpan(warning), { from: "2026-11-10", to: "2026-12-07" });
  assert.equal(parsePrerollRequiredBars("요구 없음"), null);
  assert.equal(parsePrerollSpan("기간 없음"), null);
  assert.equal(parsePrerollRequiredBars(null), null);
  assert.equal(parsePrerollSpan(undefined), null);
});
