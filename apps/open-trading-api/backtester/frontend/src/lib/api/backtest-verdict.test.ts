import assert from "node:assert/strict";
import test from "node:test";
import type { BacktestResult } from "@/types/backtest";
import { buildBacktestKpiCaptions, buildBacktestVerdictSummary } from "./backtest-verdict";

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

test("0거래 결과는 원인 진단과 타점 차트 점검 안내를 만든다", () => {
  const zero = makeResult({ trades_count: 0, trades: [], net_profit: 0, net_profit_percent: 0, final_capital: 100_000_000 });
  const summary = buildBacktestVerdictSummary(zero);
  assert.equal(summary.isZeroTrade, true);
  assert.equal(summary.tone, "warning");
  assert.match(summary.headline, /매매가 발생하지 않았습니다/);
  assert.match(summary.detail, /타점 차트/);
  assert.ok(summary.zeroTradeReason && summary.zeroTradeReason.includes("한 번도 충족되지 않아"));
  assert.ok(summary.zeroTradeChecklist.length >= 2);
  assert.match(summary.kpiCaptions.totalReturn, /자본이 변하지 않았습니다/);
  assert.match(summary.kpiCaptions.winRateTrades, /체결된 거래가 없습니다/);
  assert.match(summary.kpiCaptions.profitLossRatio, /계산할 수 없습니다/);
  assert.equal(buildBacktestKpiCaptions(zero).sharpe, summary.kpiCaptions.sharpe);
});

test("결과가 없으면 중립 안내를 돌려준다", () => {
  const summary = buildBacktestVerdictSummary(null);
  assert.equal(summary.tone, "neutral");
  assert.equal(summary.sentences.length, 1);
  assert.match(summary.headline, /아직 실행 결과가 없습니다/);
});
