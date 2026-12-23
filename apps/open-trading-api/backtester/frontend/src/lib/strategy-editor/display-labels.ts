/**
 * 전략 편집기 표시 라벨 공용 헬퍼.
 *
 * 가격 필드 한국어 라벨, 지표 이름 압축(영문 약어 뒤 괄호 설명 제거), 조건 편집기
 * 지표 옵션 라벨, 장중 분봉 전용 지표 판별을 한 곳에 둔다.
 */
import type { BuilderIndicator } from "@/generated/frontend-shared/strategy/builder-types";
import { CANDLESTICK_PATTERNS, getIndicatorById } from "@/generated/frontend-shared/strategy/constants";

export const PRICE_FIELD_LABELS: Record<string, string> = {
  close: "종가",
  open: "시가",
  high: "고가",
  low: "저가",
  price: "현재가",
  volume: "거래량",
};

/**
 * 영문 약어 뒤 괄호 설명만 떼어 요약·스트립·드롭다운에 간결하게 쓴다.
 * 예: `"RSI (상대강도지수)"` → `"RSI"`, `"MACD (이동평균 수렴·발산)"` → `"MACD"`.
 * 한글 시작 이름(`"와일더 이동평균 (RMA)"`)은 그대로 둔다.
 */
export function compactIndicatorNameKo(nameKo: string): string {
  return nameKo.replace(/^([A-Z][A-Z0-9]*)\s*\([^)]+\)$/, "$1");
}

/** 비-`value` 출력의 한국어 표시명. `value`·미지정은 null(별도 표시 없음). */
export function getIndicatorOutputLabel(
  indicatorId: string | undefined,
  outputId: string | undefined,
): string | null {
  if (!outputId || outputId === "value") return null;
  return getIndicatorById(indicatorId ?? "")?.outputs.find((output) => output.id === outputId)?.name ?? outputId;
}

/** 캔들스틱 별칭(`morning_star_1` 등)에서 숫자 접미사를 떼어 한국어 패턴명을 찾는다. */
export function candlestickPatternLabel(alias: string): string {
  const pattern = CANDLESTICK_PATTERNS.find((candidate) => candidate.id === alias.replace(/_\d+$/, ""));
  return pattern?.nameKo ?? pattern?.name ?? alias;
}

export function getIndicatorDisplayName(indicator: BuilderIndicator): string {
  if (indicator.displayName) return indicator.displayName;

  const def = getIndicatorById(indicator.indicatorId);
  if (!def) return indicator.alias;

  const baseName = compactIndicatorNameKo(def.nameKo);
  const mainParam = Object.values(indicator.params)[0];
  const paramStr = mainParam !== undefined ? `(${mainParam})` : "";
  return `${baseName}${paramStr}`;
}

export function buildIndicatorNameCounts(indicators: BuilderIndicator[]): Map<string, number> {
  const counts = new Map<string, number>();
  indicators.forEach((indicator) => {
    const name = getIndicatorDisplayName(indicator);
    counts.set(name, (counts.get(name) ?? 0) + 1);
  });
  return counts;
}

export function getIndicatorOptionLabel(indicator: BuilderIndicator, counts: Map<string, number>): string {
  const displayName = getIndicatorDisplayName(indicator);
  return (counts.get(displayName) ?? 0) > 1 ? `${displayName} · ${indicator.alias}` : displayName;
}

/** 일봉 전략에서 장중 분봉 전용 지표에만 띄우는 1줄 컨텍스트 칩 대상. */
export const INTRADAY_ONLY_INDICATOR_IDS = new Set(["time_window_guard", "opening_range", "session_vwap"]);

export function isIntradayOnlyIndicator(indicatorId: string): boolean {
  return INTRADAY_ONLY_INDICATOR_IDS.has(indicatorId);
}
