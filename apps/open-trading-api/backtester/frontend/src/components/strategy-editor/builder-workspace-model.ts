/**
 * 빌더 작업공간의 표시·기본 전략 적재 규칙(SW-P16 D37·D48).
 *
 * - 분류는 화면에 한국어 이름으로만 낸다. 저장 값(YAML category)은 그대로 둔다.
 * - 기본 전략 적재는 목록 실패·일부 상세 실패를 「전략 0개」와 구분해 돌려준다.
 */

import type { BuilderIndicator, BuilderState } from "@/generated/frontend-shared/strategy/builder-types";
import type { ParamValue } from "@/generated/frontend-shared/strategy/file-types";

export const STRATEGY_CATEGORY_OPTIONS: readonly { value: string; label: string }[] = [
  { value: "trend", label: "추세" },
  { value: "momentum", label: "모멘텀" },
  { value: "mean_reversion", label: "평균회귀" },
  { value: "volatility", label: "변동성" },
  { value: "volume", label: "거래량" },
  { value: "intraday", label: "장중" },
  { value: "composite", label: "복합" },
  { value: "custom", label: "커스텀" },
];

export function strategyCategoryLabel(category: string | null | undefined): string {
  return STRATEGY_CATEGORY_OPTIONS.find((option) => option.value === category)?.label ?? "기타";
}

// All reference semantics live in resolveParamRef; these adapters only format widgets.
export { resolveParamRef, operandForDisplay } from "@/generated/frontend-shared/strategy/resolveParamRef";
import { resolveParamRef, type DisplayParams } from "@/generated/frontend-shared/strategy/resolveParamRef";

export function resolveParamForDisplay(value: ParamValue, params: DisplayParams, location: string): ParamValue {
  const result = resolveParamRef(location, value, params);
  return result.status === "resolved" ? result.value! : value;
}

export function indicatorsForDisplay(indicators: readonly BuilderIndicator[], params: DisplayParams): BuilderIndicator[] {
  return indicators.map((indicator) => ({ ...indicator,
    indicatorId: String(resolveParamForDisplay(indicator.indicatorId, params, "strategy.indicators[].id")),
    params: Object.fromEntries(Object.entries(indicator.params).map(([key, value]) =>
      [key, resolveParamForDisplay(value, params, `strategy.indicators[].params.${key}`)])),
  }));
}

export function refDisplay(raw: ParamValue | undefined, params: DisplayParams, location = "strategy.indicators[].id") {
  const result = resolveParamRef(location, raw, params);
  return { value: String(result.value ?? raw ?? ""), unresolved: result.status === "unresolved" ? result.ref ?? null : null,
    label: result.label, result };
}

export function unresolvedRefLabel(ref: string): string { return `참조: ${ref}(해석 불가)`; }

export function refOptionLabel(raw: ParamValue | undefined, params: DisplayParams, known: readonly string[], location = "strategy.indicators[].id", context: Parameters<typeof resolveParamRef>[3] = {}): string | null {
  const result = resolveParamRef(location, raw, params, context);
  if (result.label) return result.label;
  // 직접 값은 결과가 보정(예: candle_reference → last_closed)돼도 원문 그대로 보인다.
  const shown = !result.ref && typeof raw === "string" ? raw : String(result.value);
  if (raw === undefined || known.includes(shown)) return null;
  return `${result.ref ? `참조: ${result.ref} = ` : ""}${shown}(목록에 없음)`;
}

export function numericInputDisplay(raw: ParamValue | undefined, fallback: number | undefined, params: DisplayParams, location = "strategy.indicators[].params.period"): { value: number | ""; placeholder?: string } {
  const result = resolveParamRef(location, raw ?? fallback, params);
  if (result.label) return { value: "", placeholder: result.label };
  return typeof result.value === "number" ? { value: result.value } : { value: "", placeholder: String(result.value ?? "") };
}

// Compatibility for existing non-widget callers; widgets use numericInputDisplay.
export function paramInputNumber(raw: ParamValue | undefined, fallback: number | undefined, params: DisplayParams): number | undefined {
  const result = resolveParamRef("strategy.indicators[].params.period", raw, params);
  return result.status === "resolved" && typeof result.value === "number" ? result.value : result.ref ? undefined : fallback;
}
