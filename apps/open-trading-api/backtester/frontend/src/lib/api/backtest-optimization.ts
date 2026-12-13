import yaml from "js-yaml";
import type { WalkForwardRequest, OptimizationObjective } from "@/types/backtest";

/** Rust 엔진 `optimization.rs` 의 목적함수·위험 관리 탐색 항목과 같은 목록. */
export const OPTIMIZATION_OBJECTIVES: ReadonlyArray<{ value: OptimizationObjective; label: string }> = [
  { value: "sharpe", label: "샤프 비율 (기본)" },
  { value: "sortino", label: "소르티노 비율" },
  { value: "calmar", label: "칼마 비율" },
  { value: "total_return", label: "총 수익률" },
  { value: "profit_factor", label: "손익비(수익 팩터)" },
];

export const RISK_GRID_OPTIONS: ReadonlyArray<{ key: string; label: string }> = [
  { key: "risk.stop_loss_pct", label: "손절 (%)" },
  { key: "risk.take_profit_pct", label: "익절 (%)" },
  { key: "risk.trailing_stop_pct", label: "트레일링 스탑 (%)" },
  { key: "risk.break_even_pct", label: "본전 보호 (%)" },
  { key: "risk.max_daily_buys_per_symbol", label: "종목별 일 최대 매수 횟수" },
  { key: "risk.profit_protect.activation_profit_pct", label: "수익 보호 발동 수익률 (%)" },
  { key: "risk.profit_protect.protect_profit_pct", label: "수익 보호 보장 수익률 (%)" },
];

/** 서버가 허용하는 조합 수 상한(`expand_parameter_grid` 의 clamp). */
export const MAX_GRID_CANDIDATES = 64;

export type GridValue = number | string | boolean;

function decimals(value: number): number {
  const text = String(value);
  if (text.includes("e-")) return Number(text.split("e-")[1]) + (text.split("e-")[0].split(".")[1]?.length ?? 0);
  return text.split(".")[1]?.length ?? 0;
}

/**
 * min~max 를 step 간격으로 나눈 값. 부동소수점 누적 오차를 피하려고 시작값·간격 소수 자릿수로 반올림하고,
 * 상한(`limit`) 을 넘으면 값을 만들지 않고 안내 문구를 돌려준다.
 */
export function generateRange(
  min: number,
  max: number,
  step: number,
  limit: number = MAX_GRID_CANDIDATES,
): { values: number[] } | { error: string } {
  if (![min, max, step].every(Number.isFinite)) return { error: "최솟값·최댓값·간격을 숫자로 입력해 주세요." };
  if (step <= 0) return { error: "간격은 0보다 커야 합니다." };
  if (max < min) return { error: "최댓값은 최솟값보다 작을 수 없습니다." };
  const count = Math.floor((max - min) / step + 1e-9) + 1;
  if (count > limit) return { error: `조합이 ${count}개로 최대 ${limit}개를 넘습니다. 범위를 줄이거나 간격을 키워 주세요.` };
  const places = Math.max(decimals(min), decimals(step));
  return { values: Array.from({ length: count }, (_, index) => Number((min + index * step).toFixed(places))) };
}

/** 입력칸 문자열("10, 20 30")이나 값 배열을 탐색 후보 배열로. 잘못된 값이 있으면 오류를 던진다. */
export function parseGridDraft(draft: unknown): GridValue[] {
  const values = typeof draft === "string"
    ? draft.trim().split(/[,，\s]+/).filter(Boolean).map(Number)
    : draft;
  if (!Array.isArray(values) || values.length === 0 ||
      values.some(value => typeof value === "number" ? !Number.isFinite(value) : typeof value !== "string" && typeof value !== "boolean")) {
    throw new Error("탐색할 숫자를 쉼표로 구분해 입력해 주세요.");
  }
  return values as GridValue[];
}

export function buildParameterGrid(drafts: Record<string, unknown>): Record<string, GridValue[]> | undefined {
  // 추가만 하고 비워 둔 항목은 탐색하지 않는다.
  const entries = Object.entries(drafts).filter(([, draft]) => typeof draft !== "string" || draft.trim() !== "").map(([key, draft]) => {
    if (!key.trim()) throw new Error("탐색할 설정 항목과 값을 하나 이상 입력해 주세요.");
    return [key, parseGridDraft(draft)] as const;
  });
  return entries.length ? Object.fromEntries(entries) : undefined;
}

/** 서버가 만들 조합 수(축별 후보 수의 곱). 축이 없으면 1. */
export function countCandidates(grid: Record<string, GridValue[]> | undefined): number {
  return grid ? Object.values(grid).reduce((total, values) => total * values.length, 1) : 1;
}

/** 가져온 전략 파일에서 탐색할 수 있는 설정 이름(`strategy.params`). 읽을 수 없으면 빈 목록. */
export function yamlParamNames(source: string): string[] {
  try {
    const doc = yaml.load(source) as { strategy?: { params?: unknown } } | null;
    const params = doc?.strategy?.params;
    return params && typeof params === "object" && !Array.isArray(params) ? Object.keys(params) : [];
  } catch {
    return [];
  }
}

export interface WalkForwardDraft {
  mode: "off" | "rolling" | "anchored";
  folds: number;
  oosRatioPct: number;
}

export function buildWalkForward(draft: WalkForwardDraft): WalkForwardRequest | undefined {
  if (draft.mode === "off") return undefined;
  if (!Number.isInteger(draft.folds) || draft.folds < 2 || draft.folds > 10) {
    throw new Error("워크포워드 폴드 수는 2개 이상 10개 이하로 입력해 주세요.");
  }
  if (!Number.isFinite(draft.oosRatioPct) || draft.oosRatioPct < 10 || draft.oosRatioPct > 50) {
    throw new Error("워크포워드 검증 구간 비율은 10% 이상 50% 이하로 입력해 주세요.");
  }
  return { mode: draft.mode, folds: draft.folds, oos_ratio: draft.oosRatioPct / 100 };
}

/** 열화율 표시: 0 = 열화 없음, 1 = IS 점수를 전부 잃음, null = 계산 불가. */
export function formatDegradation(ratio: number | null | undefined): string {
  return typeof ratio === "number" && Number.isFinite(ratio) ? `${(ratio * 100).toFixed(1)}%` : "-";
}
