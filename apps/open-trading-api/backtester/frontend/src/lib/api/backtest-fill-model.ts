import yaml from "js-yaml";
import type { BacktestFillModel } from "@/types/backtest";

export interface FillModelOption {
  value: BacktestFillModel;
  label: string;
  /** 결과 요약 배지용 짧은 이름. */
  resultLabel: string;
  hint: string;
  /** UI 에서 고를 수 없는 이유. 없으면 선택 가능. */
  disabledReason?: string;
}

export const DEFAULT_FILL_MODEL: BacktestFillModel = "candle_close";

export const ORDER_BOOK_DISABLED_REASON = "호가 스냅샷 데이터가 없어 선택할 수 없습니다";

export const FILL_MODEL_OPTIONS: FillModelOption[] = [
  { value: "candle_close", label: "종가 체결 (기본)", resultLabel: "종가 체결", hint: "신호가 난 봉의 종가로 체결합니다." },
  { value: "next_bar_open", label: "다음 봉 시가 체결", resultLabel: "다음 봉 시가 체결", hint: "신호 다음 봉의 시가로 체결합니다." },
  { value: "intraday_hl", label: "장중 고저 체결 (손절 우선)", resultLabel: "장중 고저 체결", hint: "봉의 고가·저가로 손절·익절 도달을 판정하며, 같은 봉에서 둘 다 닿으면 손절을 먼저 적용합니다." },
  { value: "order_book", label: "호가창 체결", resultLabel: "호가창 체결", hint: "호가 스냅샷으로 체결합니다.", disabledReason: ORDER_BOOK_DISABLED_REASON },
];

export const FILL_MODEL_RUST_ROUTING_NOTICE = "Rust 엔진 자동 실행 (LEAN 미지원 옵션)";

const SELECTABLE = new Set<string>(FILL_MODEL_OPTIONS.filter((option) => !option.disabledReason).map((option) => option.value));
const KNOWN = new Set<string>(FILL_MODEL_OPTIONS.map((option) => option.value));

/** 저장 결과·외부 값에서 체결 모델을 복원한다. 없거나 모르는 값, 선택 불가 값은 기본값. */
export function restoreFillModel(value: unknown): BacktestFillModel {
  return typeof value === "string" && SELECTABLE.has(value) ? (value as BacktestFillModel) : DEFAULT_FILL_MODEL;
}

/** 요청에 실을 값. 선택 불가(order_book)는 어떤 경로로 들어와도 기본값으로 막는다. */
export function fillModelForRequest(value: BacktestFillModel): BacktestFillModel {
  return SELECTABLE.has(value) ? value : DEFAULT_FILL_MODEL;
}

/** 결과 `assumptions.fill_model` 의 한국어 이름. 기록 없음/모르는 값은 null. */
export function fillModelResultLabel(value: string | null | undefined): string | null {
  if (!value || !KNOWN.has(value)) return null;
  return FILL_MODEL_OPTIONS.find((option) => option.value === value)?.resultLabel ?? null;
}

/** 종가 체결이 아니거나 활성 YAML 이 S1/S2 신규 리스크 규칙·O1 지정가/스톱 주문 유형을 쓰면 LEAN 이 아닌 Rust 로 간다. */
export function routesToRust(fillModel: BacktestFillModel, activeYaml?: string | null): boolean {
  return fillModel !== "candle_close" || yamlUsesNewRiskRules(activeYaml) || yamlUsesStrategyOrderType(activeYaml);
}

function yamlUsesStrategyOrderType(yamlText?: string | null): boolean {
  if (!yamlText || !/\border\s*:/.test(yamlText)) return false;
  try {
    const order = (yaml.load(yamlText) as { strategy?: { order?: { type?: unknown } } } | null)?.strategy?.order;
    const kind = typeof order?.type === "string" ? order.type.trim().toLowerCase() : "";
    return kind === "limit" || kind === "stop";
  } catch {
    return false; // 문법 오류는 실행 전 검사가 알려 준다. 안내 문구만 건너뛴다.
  }
}

const NEW_RISK_PATTERNS = [
  /^\s*basis:\s*["']?(atr|r_multiple)["']?\s*(#.*)?$/m,
  /^\s*(max_bars|max_days|reentry_cooldown|max_scale_in_count)\s*:/m,
];

function yamlUsesNewRiskRules(yaml?: string | null): boolean {
  return !!yaml && NEW_RISK_PATTERNS.some((pattern) => pattern.test(yaml));
}
