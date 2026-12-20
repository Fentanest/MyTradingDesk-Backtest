import type { BacktestFillModel, BacktestRequest, OptimizationObjective, PortfolioAllocation, UsOrderWindow } from "@/types/backtest";
import { fillModelForRequest } from "@/lib/api/backtest-fill-model";
import { buildDynamicUniverse, type DynamicUniverseDraft } from "@/lib/api/backtest-dynamic-universe";
import { buildParameterGrid, buildWalkForward, MAX_GRID_CANDIDATES, type WalkForwardDraft } from "@/lib/api/backtest-optimization";
import { resolveBacktestSession, resolveBacktestVenue } from "@/lib/api/backtest-run-check";

export interface BacktestCheckRequestInput {
  importedYaml: string | null;
  selectedId: string | null;
  savedYaml: string | null;
  selectedStocks: string[];
  startDate: string;
  endDate: string;
  interval: string;
  market: "kr" | "us";
  benchmarkOption: { benchmark_target?: string };
  venue: string;
  usSession: UsOrderWindow | undefined;
  initialCapital: number;
  paramOverrides: Record<string, number | string | boolean>;
  portfolioAllocation: PortfolioAllocation;
  rebalanceEveryBars: number;
  dynamicUniverseDraft: DynamicUniverseDraft;
  fillModel: BacktestFillModel;
  parameterGridText: string;
  walkForwardDraft: WalkForwardDraft;
  optimizationObjective: OptimizationObjective;
}

export interface BacktestSettingsKeyInput {
  checkKey: string;
  parameterGridText: string;
  broker: string;
  commissionRate: string;
  taxRate: string;
  slippage: string;
  fillModel: BacktestFillModel;
  oosFractionPct: number;
  bootstrapSamples: number;
  validationSeed: number;
  volumeParticipationPct: number;
  membershipMode: "off" | "warn" | "strict";
  optimizationObjective: OptimizationObjective;
  walkForwardDraft: WalkForwardDraft;
  portfolioAllocation: PortfolioAllocation;
  rebalanceEveryBars: number;
  dynamicUniverseDraft: DynamicUniverseDraft;
}

/**
 * 사전 점검(`POST /api/backtest/check`)과 실행이 같은 라우팅 입력으로 Rust/LEAN 경로를
 * 판정하도록, 실행 요청의 체결·배분·탐색·워크포워드 필드를 그대로 싣는다.
 * 편집 중인 탐색·워크포워드 입력이 아직 해석되지 않으면 렌더링을 막지 않고 그 항목만 보류한다.
 */
export function buildBacktestCheckRequest(input: BacktestCheckRequestInput): BacktestRequest {
  let parameterGrid: Record<string, Array<number | string | boolean>> | undefined;
  if (input.parameterGridText.trim()) {
    try {
      const parsed = JSON.parse(input.parameterGridText) as unknown;
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
        parameterGrid = buildParameterGrid(parsed as Record<string, unknown>);
      }
    } catch {
      // 입력 도중에는 조합 탐색 항목만 보류하고 나머지 사전 점검은 계속한다.
    }
  }
  let walkForward: ReturnType<typeof buildWalkForward>;
  try {
    walkForward = buildWalkForward(input.walkForwardDraft);
  } catch {
    // 폴드 수·비율을 고치는 중에는 워크포워드 항목만 보류한다(실행 시 같은 검증이 막는다).
  }
  const searchOptions = parameterGrid || walkForward
    ? {
        parameter_grid: parameterGrid,
        walk_forward: walkForward,
        optimization_objective: input.optimizationObjective,
        max_grid_candidates: MAX_GRID_CANDIDATES,
        max_grid_parallelism: 2,
      }
    : {};

  return {
    ...(input.importedYaml
      ? { yaml_content: input.importedYaml }
      : { strategy_id: input.selectedId ?? undefined, ...(input.savedYaml ? { yaml_content: input.savedYaml } : {}) }),
    symbols: input.selectedStocks,
    start_date: input.startDate,
    end_date: input.endDate,
    interval: input.interval,
    market: input.market,
    ...input.benchmarkOption,
    venue: resolveBacktestVenue(input.market, input.venue),
    session: resolveBacktestSession(input.market, input.venue, input.usSession),
    initial_capital: input.initialCapital,
    param_overrides: input.paramOverrides,
    fill_model: fillModelForRequest(input.fillModel),
    portfolio_allocation: input.portfolioAllocation,
    rebalance_every_bars: input.portfolioAllocation === "equal_rebalance" ? input.rebalanceEveryBars : undefined,
    dynamic_universe:
      input.portfolioAllocation === "dynamic_universe"
        ? buildDynamicUniverse(input.dynamicUniverseDraft, input.market)
        : undefined,
    ...searchOptions,
  };
}

export function buildBacktestSettingsKey(input: BacktestSettingsKeyInput): string {
  return JSON.stringify([
    input.checkKey,
    input.parameterGridText,
    input.broker,
    input.commissionRate,
    input.taxRate,
    input.slippage,
    input.fillModel,
    input.oosFractionPct,
    input.bootstrapSamples,
    input.validationSeed,
    input.volumeParticipationPct,
    input.membershipMode,
    input.optimizationObjective,
    input.walkForwardDraft,
    input.portfolioAllocation,
    input.rebalanceEveryBars,
    input.dynamicUniverseDraft,
  ]);
}
