import type { RiskManagement, StrategyOrderConfig } from "./builder-types";
import { riskBlockRequiredError, riskFieldError, strategyOrderError } from "./yamlNormalization";

/** 계약 1.2 RISK_FIELD_INVALID 경로 → 화면 안내. 판정 자체는 riskFieldError(가져오기와 같은 규칙). */
const FIELD_HINTS: Record<string, string> = {
  "stop_loss.enabled": "손절의 켜짐 여부(enabled)가 비어 있습니다.",
  "take_profit.enabled": "익절의 켜짐 여부(enabled)가 비어 있습니다.",
  "trailing_stop.enabled": "고점 추적 청산의 켜짐 여부(enabled)가 비어 있습니다.",
  "break_even.enabled": "본전 이동의 켜짐 여부(enabled)가 비어 있습니다.",
  "stop_loss.percent": "켜진 손절에는 퍼센트 값이 필요합니다.",
  "take_profit.percent": "켜진 익절에는 퍼센트 값이 필요합니다.",
  "trailing_stop.percent": "켜진 고점 추적 청산에는 퍼센트 값이 필요합니다.",
  "break_even.percent": "켜진 본전 이동에는 퍼센트 값이 필요합니다.",
  "stop_loss.basis": "손절 기준은 진입가 대비(entry_pct)·총자본 대비(equity_pct, 별칭 capital_pct·account_pct)·ATR(atr)만 쓸 수 있습니다.",
  "take_profit.basis": "익절 기준 값이 올바르지 않습니다.",
  "trailing_stop.basis": "고점 추적 청산 기준 값이 올바르지 않습니다.",
  "break_even.basis": "본전 이동 기준 값이 올바르지 않습니다.",
  "trailing_stop.bull_percent": "고점 추적 청산의 강세장 폭은 0 이상이어야 하고, 「강세장 판정」을 켰을 때만 쓸 수 있습니다.",
  "trailing_stop.activation_profit_pct": "고점 추적 청산의 작동 수익률은 0 이상이어야 합니다.",
  "profit_protect.activation_profit_pct": "수익 보호의 활성 수익률은 0보다 커야 합니다.",
  "profit_protect.protect_profit_pct": "수익 보호의 보호 수익률은 0 이상이고 활성 수익률보다 작아야 합니다.",
  "regime_guard.bull_floor": "강세장 판정의 RSI 하한은 0~100 사이여야 합니다.",
  "regime_guard.regime_lookback": "강세장 판정의 확인 봉 수는 1 이상의 정수여야 합니다.",
  "regime_guard.rsi_period": "강세장 판정의 RSI 기간은 1 이상의 정수여야 합니다.",
  "regime_guard.trend_period": "강세장 판정의 추세 EMA 기간은 1 이상의 정수여야 합니다.",
  "regime_guard.bull_sell_fraction": "강세장 일반 매도 비율은 0 초과 1 이하여야 합니다.",
  "stop_loss.atr_period": "ATR 기준 손절에는 1 이상의 정수 ATR 기간이 필요합니다.",
  "stop_loss.atr_multiplier": "ATR 기준 손절에는 0보다 큰 ATR 배수가 필요합니다.",
  "take_profit.atr_period": "ATR 기준 익절에는 1 이상의 정수 ATR 기간이 필요합니다.",
  "take_profit.atr_multiplier": "ATR 기준 익절에는 0보다 큰 ATR 배수가 필요합니다.",
  "take_profit.r_multiple": "R배수 익절에는 0보다 큰 R배수와 켜진 손절이 필요합니다.",
  "trailing_stop.atr_period": "ATR 기준 고점 추적 청산에는 1 이상의 정수 ATR 기간이 필요합니다.",
  "trailing_stop.atr_multiplier": "ATR 기준 고점 추적 청산에는 0보다 큰 ATR 배수가 필요합니다.",
  "time_stop.max_bars": "보유 봉 수 한도는 1 이상의 정수여야 합니다.",
  "time_stop.max_days": "보유 거래일 한도는 1 이상의 정수여야 합니다.",
  "reentry_cooldown.bars": "재진입 대기 봉 수는 1 이상의 정수여야 합니다.",
  "reentry_cooldown.after": "재진입 대기 기준은 any_exit 또는 loss_exit 만 쓸 수 있습니다.",
  "max_open_positions": "최대 동시 보유 종목 수는 1 이상의 정수여야 합니다.",
  "daily_loss_limit_pct": "일일 손실 한도는 0 초과 100 이하 퍼센트여야 합니다.",
  "max_drawdown_limit_pct": "누적 낙폭 한도는 0 초과 100 이하 퍼센트여야 합니다.",
  "min_cash_reserve_pct": "최소 현금 유보는 0 이상 100 미만 퍼센트여야 합니다.",
  "volatility_target.enabled": "변동성 목표 설정의 켜짐 값이 올바르지 않습니다.",
  "volatility_target.target_annual_pct": "변동성 목표의 목표 연율 변동성(%)은 0보다 커야 하며 켜면 반드시 입력해야 합니다.",
  "volatility_target.lookback_bars": "변동성 목표의 측정 봉 수는 3 이상의 정수여야 하며 켜면 반드시 입력해야 합니다.",
  "volatility_target.max_scale": "변동성 목표의 최대 배율은 0보다 커야 하며 켜면 반드시 입력해야 합니다.",
  "max_scale_in_count": "추가매수 횟수 한도는 1 이상의 정수여야 합니다.",
  "max_daily_buys_per_symbol": "종목별 하루 매수 횟수는 1 이상의 정수여야 합니다.",
};

/**
 * 빌더 위험 관리 입력의 오류 문구(없으면 빈 배열). `outputRisk` 는 실제로 저장·내보내기될
 * YAML risk(`buildYamlStrategy(state).risk` — 가져온 문서가 적은 꺼진 블록 값 포함)이며, 가져오기와
 * 같은 계약 검사를 그대로 돌린다. 꺼진 값을 빼고 검사하지 않는다(그러면 자기 출력을 다시
 * 가져올 때 거부된다). 1.2 이전에 저장된 빌더 상태에 켜진 채 남은 삭제 규칙도 알린다
 * — 새 규칙으로 바꿔 주지 않는다.
 */
export function riskManagementErrors(risk: RiskManagement, outputRisk: unknown): string[] {
  const errors: string[] = [];
  const legacy = risk as unknown as { adaptiveExit?: { enabled?: boolean }; regimeGuard: Record<string, unknown> };
  if (legacy.adaptiveExit?.enabled === true) {
    errors.push("「적응형 청산」은 계약 1.2 에서 삭제되었습니다. 고점 추적 청산·수익 보호로 다시 설정하세요 (RISK_LEGACY_KEY_REMOVED: risk.adaptive_exit)");
  }
  if (risk.regimeGuard.enabled && "inhibitExitWhenBull" in legacy.regimeGuard) {
    errors.push("옛 「레짐 가드」(강세 청산 억제)는 계약 1.2 에서 삭제되었습니다. 강세장 판정을 다시 설정하세요 (RISK_LEGACY_KEY_REMOVED: risk.regime_guard.inhibit_exit_when_bull)");
  }
  const error = riskFieldError(outputRisk) ?? riskBlockRequiredError(outputRisk);
  if (error) {
    const path = error.replace(/^RISK_FIELD_INVALID: risk\./, "");
    errors.push(`${FIELD_HINTS[path] ?? "위험 관리 값을 확인하세요."} (${error})`);
  }
  return errors;
}

/** 1.2 에서 삭제된 옛 레짐 가드 하위 키. */
const LEGACY_REGIME_GUARD_KEYS: readonly string[] = ["inhibitExitWhenBull", "overheatRsi"];

export const LEGACY_RISK_CLEANUP_NOTICE = "1.2 이전 설정 중 사용하지 않던 적응형 청산·옛 레짐 가드 항목을 정리했습니다.";
export const LEGACY_RISK_ENABLED_CLEANUP_WARNING =
  "1.2 이전의 적응형 청산·레짐 가드 설정은 워치봇·백테스트에서 실행되지 않던 항목이라 제거했습니다. 필요하면 고점 추적 청산·수익 보호·강세장 판정 카드로 다시 설정하세요.";

/**
 * 1.2 이전 빌더 상태의 옛 위험 관리 항목을 켜짐과 무관하게 지운다(실행되지 않던 메타데이터라
 * 실행 의미는 그대로). 옛 하위 키가 있던 켜진 레짐 가드는 옛 가드이므로 끈다 — 새 강세장 판정으로
 * 저절로 바뀌지 않게. `enabled` 는 켜져 있던 옛 항목이 있었는지(경고 문구 구분용).
 */
export function pruneLegacyRisk<T>(risk: T): { risk: T; pruned: boolean; enabled: boolean } {
  if (!risk || typeof risk !== "object") return { risk, pruned: false, enabled: false };
  const next = { ...(risk as Record<string, unknown>) };
  let pruned = false;
  let enabled = false;
  if ("adaptiveExit" in next) {
    enabled ||= (next.adaptiveExit as { enabled?: unknown } | null)?.enabled === true;
    delete next.adaptiveExit;
    pruned = true;
  }
  const regime = next.regimeGuard as Record<string, unknown> | null | undefined;
  if (regime && LEGACY_REGIME_GUARD_KEYS.some((key) => key in regime)) {
    enabled ||= regime.enabled === true;
    next.regimeGuard = {
      ...Object.fromEntries(Object.entries(regime).filter(([key]) => !LEGACY_REGIME_GUARD_KEYS.includes(key))),
      enabled: false,
    };
    pruned = true;
  }
  return { risk: (pruned ? next : risk) as T, pruned, enabled };
}

/** O1: `ORDER_FIELD_INVALID` 경로 → 화면 안내. */
const ORDER_FIELD_HINTS: Record<string, string> = {
  type: "주문 유형은 시장가(market)·지정가(limit)·스톱(stop)만 쓸 수 있습니다.",
  offset_pct: "가격 오프셋(%)은 -20 이상 20 이하의 수여야 하고, 시장가에는 쓸 수 없으며, 스톱은 0이 아니어야 합니다.",
  offset_ticks: "가격 오프셋(틱)은 -500 이상 500 이하의 정수여야 하고, %와 함께 쓸 수 없으며, 스톱은 0이 아니어야 합니다.",
  time_in_force: "유효기간은 BAR(다음 1봉)·DAY(당일)만 쓸 수 있고 시장가에는 쓸 수 없습니다.",
};

/** O1: 전략 주문 유형 입력의 오류 문구(없으면 빈 배열). 가져오기와 같은 계약 검사를 돌린다. */
export function strategyOrderErrors(order: StrategyOrderConfig | undefined): string[] {
  const error = strategyOrderError({ order });
  if (!error) return [];
  const field = error.replace(/^ORDER_FIELD_INVALID: strategy\.order\./, "");
  return [`${ORDER_FIELD_HINTS[field] ?? "전략 주문 유형 값을 확인하세요."} (${error})`];
}

export const STRATEGY_ORDER_BACKTEST_ONLY_NOTICE =
  "백테스트 전용 옵션입니다. 워치봇 실매매에서는 미지원으로 거절됩니다.";

/**
 * O1: 워치봇이 실행하지 못하는 주문 설정이면 안내 문구, 아니면 null. WTS 는 지정가+DAY+% 오프셋만
 * 실행하고 스톱·BAR(생략 포함)·틱 오프셋은 활성화 시점에 거절한다(침묵 시장가 폴백 없음).
 */
export function strategyOrderBacktestOnlyNotice(order: StrategyOrderConfig | undefined): string | null {
  const kind = order?.type?.trim().toLowerCase();
  if (!order || !kind || kind === "market") return null;
  const tif = (order.time_in_force ?? "BAR").trim().toUpperCase();
  return kind === "stop" || tif !== "DAY" || order.offset_ticks !== undefined ? STRATEGY_ORDER_BACKTEST_ONLY_NOTICE : null;
}
