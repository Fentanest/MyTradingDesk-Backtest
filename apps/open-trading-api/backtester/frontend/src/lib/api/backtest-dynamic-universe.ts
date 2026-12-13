import type { DynamicUniverseFilters, DynamicUniverseRankBy, DynamicUniverseRequest } from "@/types/backtest";

/** 엔진의 상한과 같아야 한다(`core-engine-rust` MAX_DYNAMIC_*). */
export const MAX_DYNAMIC_CANDIDATES = 200;
export const MAX_DYNAMIC_TOP_N = 50;

/** 숫자 칸은 빈 문자열 = 미사용으로 둔다. */
export interface DynamicUniverseDraft {
  schedule: DynamicUniverseRequest["rebalance_schedule"];
  everyNBars: string;
  topN: string;
  rankBy: DynamicUniverseRankBy;
  rankOrder: "desc" | "asc";
  minPrice: string;
  maxPrice: string;
  advDays: string;
  minAdv: string;
  returnDays: string;
  minReturnPct: string;
  volatilityDays: string;
  minVolatilityPct: string;
  maxVolatilityPct: string;
  rsiDays: string;
  minRsi: string;
  maxRsi: string;
}

export const DEFAULT_DYNAMIC_UNIVERSE_DRAFT: DynamicUniverseDraft = {
  schedule: "monthly", everyNBars: "20", topN: "10", rankBy: "return_pct", rankOrder: "desc",
  minPrice: "", maxPrice: "", advDays: "", minAdv: "", returnDays: "20", minReturnPct: "",
  volatilityDays: "", minVolatilityPct: "", maxVolatilityPct: "", rsiDays: "", minRsi: "", maxRsi: "",
};

export const RANK_BY_LABEL: Record<DynamicUniverseRankBy, string> = {
  close: "종가", adv: "평균 거래대금", return_pct: "기간 수익률", volatility_pct: "변동성", rsi: "RSI",
};

const num = (value: string): number | undefined => {
  const text = value.trim();
  if (!text) return undefined;
  const parsed = Number(text);
  return Number.isFinite(parsed) ? parsed : undefined;
};

/** 순위 기준이 계산에 쓰는 기간 칸. 비어 있으면 엔진이 거절한다. */
function rankDays(draft: DynamicUniverseDraft): string | null {
  return { adv: draft.advDays, return_pct: draft.returnDays, volatility_pct: draft.volatilityDays, rsi: draft.rsiDays, close: "1" }[draft.rankBy];
}

/** 실행 전에 알 수 있는 입력 오류 문구(없으면 null). 엔진도 같은 값을 다시 검사한다. */
export function dynamicUniverseProblem(draft: DynamicUniverseDraft, candidateCount: number): string | null {
  const topN = num(draft.topN);
  if (!topN || !Number.isInteger(topN) || topN < 1 || topN > MAX_DYNAMIC_TOP_N) return `편입 종목 수는 1~${MAX_DYNAMIC_TOP_N}개로 입력해 주세요.`;
  if (candidateCount > MAX_DYNAMIC_CANDIDATES) return `후보 종목은 최대 ${MAX_DYNAMIC_CANDIDATES}개입니다.`;
  if (draft.schedule === "every_n_bars") {
    const every = num(draft.everyNBars);
    if (!every || !Number.isInteger(every) || every < 1) return "리밸런싱 봉 간격은 1 이상의 정수로 입력해 주세요.";
  }
  const days = rankDays(draft);
  if (!days || !num(days)) return `${RANK_BY_LABEL[draft.rankBy]} 순위에는 계산 기간(봉 수)이 필요합니다.`;
  const volDays = num(draft.volatilityDays);
  const usesVolatility = draft.rankBy === "volatility_pct" || num(draft.minVolatilityPct) !== undefined || num(draft.maxVolatilityPct) !== undefined;
  if (usesVolatility && (!volDays || !Number.isInteger(volDays) || volDays < 2)) {
    return "변동성 계산 기간은 2 이상의 정수로 입력해 주세요.";
  }
  const pair = (low: string, high: string) => num(low) !== undefined && num(high) !== undefined && Number(low) > Number(high);
  if (pair(draft.minPrice, draft.maxPrice) || pair(draft.minVolatilityPct, draft.maxVolatilityPct) || pair(draft.minRsi, draft.maxRsi)) return "최소값이 최대값보다 클 수 없습니다.";
  return null;
}

export function buildDynamicUniverse(draft: DynamicUniverseDraft, market: "kr" | "us"): DynamicUniverseRequest {
  const filters: DynamicUniverseFilters = {};
  const put = <K extends keyof DynamicUniverseFilters>(key: K, value: string) => {
    const parsed = num(value);
    if (parsed !== undefined) filters[key] = parsed;
  };
  put("min_price", draft.minPrice); put("max_price", draft.maxPrice);
  put("adv_days", draft.advDays); put("min_adv", draft.minAdv);
  put("return_days", draft.returnDays); put("min_return_pct", draft.minReturnPct);
  put("volatility_days", draft.volatilityDays); put("min_volatility_pct", draft.minVolatilityPct); put("max_volatility_pct", draft.maxVolatilityPct);
  put("rsi_days", draft.rsiDays); put("min_rsi", draft.minRsi); put("max_rsi", draft.maxRsi);
  return {
    rebalance_schedule: draft.schedule,
    ...(draft.schedule === "every_n_bars" ? { every_n_bars: num(draft.everyNBars) } : {}),
    top_n: num(draft.topN) ?? 0,
    market,
    filters,
    rank_by: draft.rankBy,
    rank_order: draft.rankOrder,
  };
}

/** 저장된 실행 설정에서 입력 칸을 복원한다. */
export function dynamicUniverseDraftFrom(request: DynamicUniverseRequest | undefined): DynamicUniverseDraft {
  if (!request) return DEFAULT_DYNAMIC_UNIVERSE_DRAFT;
  const text = (value: number | undefined) => value === undefined ? "" : String(value);
  const f = request.filters ?? {};
  return {
    schedule: request.rebalance_schedule, everyNBars: text(request.every_n_bars) || "20", topN: text(request.top_n),
    rankBy: request.rank_by, rankOrder: request.rank_order ?? "desc",
    minPrice: text(f.min_price), maxPrice: text(f.max_price), advDays: text(f.adv_days), minAdv: text(f.min_adv),
    returnDays: text(f.return_days), minReturnPct: text(f.min_return_pct),
    volatilityDays: text(f.volatility_days), minVolatilityPct: text(f.min_volatility_pct), maxVolatilityPct: text(f.max_volatility_pct),
    rsiDays: text(f.rsi_days), minRsi: text(f.min_rsi), maxRsi: text(f.max_rsi),
  };
}
