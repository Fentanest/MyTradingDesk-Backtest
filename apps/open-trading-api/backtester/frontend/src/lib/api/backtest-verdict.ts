import type { BacktestResult } from "@/types/backtest";
import { benchmarkSeriesForResult, resultMarketDisplay } from "./backtest-benchmark";
import { totalFeesRecorded } from "./backtest-display";
import { compareBacktestChartKeys } from "../backtest-time";

export type VerdictTone = "positive" | "negative" | "neutral" | "warning";

export interface BacktestVerdictOptions {
  /** 비교 지수 표시 이름. 없으면 결과의 검증된 벤치마크 라벨을 쓴다. */
  benchmarkLabel?: string | null;
  /** 통화 포맷터. 없으면 시장 통화 기준 기본 포맷을 쓴다. */
  formatMoney?: (value: number) => string;
  /** 단일 종목 보유 비교에 쓸 종목 이름. */
  symbolLabel?: string | null;
}

export interface BacktestKpiCaptions {
  totalReturn: string;
  excessReturn: string;
  maxDrawdown: string;
  winRateTrades: string;
  profitLossRatio: string;
  sharpe: string;
}

export interface BacktestVerdictSummary {
  isZeroTrade: boolean;
  tone: VerdictTone;
  headline: string;
  detail: string;
  sentences: string[];
  zeroTradeReason?: string;
  zeroTradeChecklist: string[];
  excessReturnPct: number | null;
  benchmarkReturnPct: number | null;
  benchmarkLabel: string | null;
  buyHoldReturnPct: number | null;
  buyHoldSymbol: string | null;
  kpiCaptions: BacktestKpiCaptions;
}

function finite(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function fmtPct(value: number, digits = 2, sign = true): string {
  if (!Number.isFinite(value)) return "미제공";
  const prefix = sign && value > 0 ? "+" : "";
  return `${prefix}${value.toFixed(digits)}%`;
}

function fmtPp(value: number): string {
  if (!Number.isFinite(value)) return "미제공";
  const prefix = value > 0 ? "+" : "";
  return `${prefix}${value.toFixed(2)}%p`;
}

function defaultMoney(result: BacktestResult, value: number): string {
  if (!Number.isFinite(value)) return "미제공";
  const currency = resultMarketDisplay(result).currency;
  if (currency === "USD") {
    return `${value.toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 })} USD`;
  }
  return `${Math.round(value).toLocaleString("ko-KR")}원`;
}

function periodLabel(result: BacktestResult): string {
  const start = result.start_date ?? result.assumptions?.start_date ?? "";
  const end = result.end_date ?? result.assumptions?.end_date ?? "";
  if (start && end) return `${start} ~ ${end}`;
  return start || end || "실행 기간";
}

function lastCurveValue(
  curve: Record<string, number> | undefined,
  market: "kr" | "us",
): number | null {
  if (!curve) return null;
  const keys = Object.keys(curve).sort((a, b) => compareBacktestChartKeys(a, b, market));
  for (let index = keys.length - 1; index >= 0; index -= 1) {
    const value = curve[keys[index]];
    if (finite(value)) return value;
  }
  return null;
}

function firstCurveValue(
  curve: Record<string, number> | undefined,
  market: "kr" | "us",
): number | null {
  if (!curve) return null;
  const keys = Object.keys(curve).sort((a, b) => compareBacktestChartKeys(a, b, market));
  for (const key of keys) {
    const value = curve[key];
    if (finite(value)) return value;
  }
  return null;
}

interface VerdictFacts {
  initial: number;
  final: number;
  netProfit: number;
  totalReturnPct: number;
  tradesCount: number;
  winRate: number | null;
  maxDrawdownPct: number;
  fees: number | null;
  sharpe: number | null;
  profitLossRatio: number | null;
  avgWin: number | null;
  avgLoss: number | null;
  benchmarkLabel: string | null;
  benchmarkReturnPct: number | null;
  excessReturnPct: number | null;
  buyHoldReturnPct: number | null;
  buyHoldSymbol: string | null;
  period: string;
  money: (value: number) => string;
}

function collectFacts(result: BacktestResult, options: BacktestVerdictOptions): VerdictFacts {
  const market = result.assumptions?.market === "us" ? "us" : "kr";
  const money = options.formatMoney ?? ((value: number) => defaultMoney(result, value));
  const metrics = result.metrics;
  const initial = finite(result.initial_capital)
    ? result.initial_capital
    : finite(metrics?.basic?.start_equity)
      ? metrics.basic.start_equity
      : finite(result.assumptions?.initial_capital)
        ? result.assumptions.initial_capital
        : 0;
  const netProfit = finite(result.net_profit)
    ? result.net_profit
    : finite(metrics?.basic?.total_return)
      ? metrics.basic.total_return
      : 0;
  const final = finite(result.final_capital)
    ? result.final_capital
    : finite(metrics?.basic?.end_equity)
      ? metrics.basic.end_equity
      : initial + netProfit;
  const totalReturnPct = finite(result.net_profit_percent)
    ? result.net_profit_percent
    : initial > 0
      ? ((final - initial) / initial) * 100
      : 0;
  const tradesCount = finite(result.trades_count)
    ? result.trades_count
    : result.trades?.length ?? 0;
  const winRate = finite(metrics?.trading?.win_rate) ? metrics.trading.win_rate : null;
  const maxDrawdownPct = finite(metrics?.basic?.max_drawdown)
    ? Math.abs(metrics.basic.max_drawdown)
    : 0;
  const fees = finite(metrics?.other?.total_fees) && totalFeesRecorded(result)
    ? metrics.other.total_fees
    : null;
  const sharpe = finite(metrics?.risk?.sharpe_ratio) ? metrics.risk.sharpe_ratio : null;
  const profitLossRatio = finite(metrics?.trading?.profit_loss_ratio)
    ? metrics.trading.profit_loss_ratio
    : null;
  const avgWin = finite(metrics?.trading?.avg_win) ? metrics.trading.avg_win : null;
  const avgLoss = finite(metrics?.trading?.avg_loss) ? metrics.trading.avg_loss : null;

  const benchmarkSeries = benchmarkSeriesForResult(result);
  const benchmarkLabel = options.benchmarkLabel ?? benchmarkSeries?.label ?? null;
  const benchmarkReturnPct = benchmarkSeries ? lastCurveValue(benchmarkSeries.curve, market) : null;
  const excessReturnPct = benchmarkReturnPct !== null
    ? totalReturnPct - benchmarkReturnPct
    : null;

  const symbols = Object.keys(result.symbol_curves ?? {});
  const buyHoldSymbol = symbols.length === 1 ? symbols[0] : null;
  let buyHoldReturnPct: number | null = null;
  if (buyHoldSymbol && result.symbol_curves) {
    const curve = result.symbol_curves[buyHoldSymbol];
    const first = firstCurveValue(curve, market);
    const last = lastCurveValue(curve, market);
    if (first !== null && last !== null && first > 0) {
      buyHoldReturnPct = ((last - first) / first) * 100;
    }
  }

  return {
    initial,
    final,
    netProfit,
    totalReturnPct,
    tradesCount,
    winRate,
    maxDrawdownPct,
    fees,
    sharpe,
    profitLossRatio,
    avgWin,
    avgLoss,
    benchmarkLabel,
    benchmarkReturnPct,
    excessReturnPct,
    buyHoldReturnPct,
    buyHoldSymbol,
    period: periodLabel(result),
    money,
  };
}

/** 6대 핵심 KPI 아래에 붙는 직관적 한국어 해석 캡션. */
export function buildBacktestKpiCaptions(
  result: BacktestResult,
  options: BacktestVerdictOptions = {},
  facts: VerdictFacts = collectFacts(result, options),
): BacktestKpiCaptions {
  const zero = facts.tradesCount === 0;
  const totalReturn = zero
    ? "거래가 없어 자본이 변하지 않았습니다."
    : `${facts.money(facts.netProfit)} 손익 (${facts.money(facts.initial)} → ${facts.money(facts.final)})`;
  const excessReturn = facts.benchmarkReturnPct === null
    ? "비교 지수가 없어 초과 수익을 계산하지 않았습니다."
    : `${facts.benchmarkLabel ?? "시장 지수"} ${fmtPct(facts.benchmarkReturnPct, 2, false)} 대비 ${fmtPp(facts.excessReturnPct ?? 0)}`;
  const maxDrawdown = facts.maxDrawdownPct === 0
    ? "고점 대비 뚜렷한 하락 구간이 없었습니다."
    : `고점 대비 최대 ${facts.maxDrawdownPct.toFixed(2)}% 하락한 구간이 있었습니다.`;
  const winRateTrades = zero
    ? "체결된 거래가 없습니다."
    : `${facts.tradesCount.toLocaleString("ko-KR")}회 매매 · 승률 ${facts.winRate === null ? "미제공" : `${facts.winRate.toFixed(1)}%`}`;
  const profitLossRatio = zero
    ? "청산 거래가 없어 손익비를 계산할 수 없습니다."
    : facts.profitLossRatio === null
      ? "손익비를 계산할 수 없습니다."
      : `평균 이익 ${fmtPct(facts.avgWin ?? 0)} ÷ 평균 손실 ${fmtPct(facts.avgLoss ?? 0)} = ${facts.profitLossRatio.toFixed(2)}`;
  const sharpe = zero
    ? "거래가 없어 변동성 대비 성과를 해석하기 어렵습니다."
    : facts.sharpe === null
      ? "샤프 비율을 계산할 수 없습니다."
      : facts.sharpe >= 1
        ? "변동성 대비 수익이 우수한 편입니다."
        : facts.sharpe >= 0
          ? "변동성 대비 수익이 보통 수준입니다."
          : "변동성을 감안하면 수익이 부족합니다.";
  return { totalReturn, excessReturn, maxDrawdown, winRateTrades, profitLossRatio, sharpe };
}

export function buildBacktestVerdictSummary(
  result: BacktestResult | null | undefined,
  options: BacktestVerdictOptions = {},
): BacktestVerdictSummary {
  if (!result) {
    const kpiCaptions: BacktestKpiCaptions = {
      totalReturn: "실행 결과가 없습니다.",
      excessReturn: "실행 결과가 없습니다.",
      maxDrawdown: "실행 결과가 없습니다.",
      winRateTrades: "실행 결과가 없습니다.",
      profitLossRatio: "실행 결과가 없습니다.",
      sharpe: "실행 결과가 없습니다.",
    };
    return {
      isZeroTrade: false,
      tone: "neutral",
      headline: "아직 실행 결과가 없습니다.",
      detail: "왼쪽에서 전략과 종목을 선택한 뒤 백테스트를 실행하세요.",
      sentences: ["아직 실행 결과가 없습니다."],
      zeroTradeChecklist: [],
      excessReturnPct: null,
      benchmarkReturnPct: null,
      benchmarkLabel: null,
      buyHoldReturnPct: null,
      buyHoldSymbol: null,
      kpiCaptions,
    };
  }

  const facts = collectFacts(result, options);
  const kpiCaptions = buildBacktestKpiCaptions(result, options, facts);
  const period = facts.period;

  if (facts.tradesCount === 0) {
    const reason = "보유·청산 조건이 한 번도 충족되지 않아 체결된 매매가 없습니다.";
    const headline = `${period} 기간 동안 매매가 발생하지 않았습니다.`;
    const detail = `${reason} 타점 차트에서 지표와 진입·청산 조건이 실제로 언제 참이 되는지 확인해 보세요.`;
    return {
      isZeroTrade: true,
      tone: "warning",
      headline,
      detail,
      sentences: [headline, detail],
      zeroTradeReason: reason,
      zeroTradeChecklist: [
        "진입 조건이 너무 엄격하지 않은지 확인하세요.",
        "조회 기간을 넓히거나 조건 기준값을 완화해 보세요.",
        "타점 차트에서 지표 값과 신호가 계산되는지 확인하세요.",
      ],
      excessReturnPct: facts.excessReturnPct,
      benchmarkReturnPct: facts.benchmarkReturnPct,
      benchmarkLabel: facts.benchmarkLabel,
      buyHoldReturnPct: facts.buyHoldReturnPct,
      buyHoldSymbol: facts.buyHoldSymbol,
      kpiCaptions,
    };
  }

  const headline = `${period} 동안 ${facts.money(facts.initial)}에서 ${facts.money(facts.final)}으로 ${fmtPct(facts.totalReturnPct)}를 기록했습니다.`;
  const relativeParts: string[] = [];
  if (facts.benchmarkReturnPct !== null) {
    const beat = (facts.excessReturnPct ?? 0) >= 0;
    relativeParts.push(
      `같은 기간 ${facts.benchmarkLabel ?? "시장 지수"}(${fmtPct(facts.benchmarkReturnPct, 2, false)})보다 ${fmtPp(facts.excessReturnPct ?? 0)} ${beat ? "앞섰고" : "뒤졌으며"}`,
    );
  } else {
    relativeParts.push("비교 지수 곡선이 없어 시장 대비 초과 수익은 계산하지 않았고");
  }
  if (facts.buyHoldReturnPct !== null && facts.buyHoldSymbol) {
    const holding = (options.symbolLabel || facts.buyHoldSymbol);
    const diff = facts.totalReturnPct - facts.buyHoldReturnPct;
    relativeParts.push(
      `${holding} 단순 보유(${fmtPct(facts.buyHoldReturnPct)}) 대비 ${fmtPp(diff)} ${diff >= 0 ? "우수했습니다" : "부진했습니다"}`,
    );
  }
  const winText = facts.winRate === null ? "승률 미제공" : `승률 ${facts.winRate.toFixed(1)}%`;
  const feeText = facts.fees === null ? "총 비용 미기록" : `총 비용 ${facts.money(facts.fees)}`;
  const detail = `${relativeParts.join(" ")}. 총 ${facts.tradesCount.toLocaleString("ko-KR")}회 매매, ${winText}, 최대 낙폭 ${facts.maxDrawdownPct.toFixed(2)}%, ${feeText}.`;
  const tone: VerdictTone = facts.totalReturnPct > 0
    ? "positive"
    : facts.totalReturnPct < 0
      ? "negative"
      : "neutral";

  return {
    isZeroTrade: false,
    tone,
    headline,
    detail,
    sentences: [headline, detail],
    zeroTradeChecklist: [],
    excessReturnPct: facts.excessReturnPct,
    benchmarkReturnPct: facts.benchmarkReturnPct,
    benchmarkLabel: facts.benchmarkLabel,
    buyHoldReturnPct: facts.buyHoldReturnPct,
    buyHoldSymbol: facts.buyHoldSymbol,
    kpiCaptions,
  };
}
