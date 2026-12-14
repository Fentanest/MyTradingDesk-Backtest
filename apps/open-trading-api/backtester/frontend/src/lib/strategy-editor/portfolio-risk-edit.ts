import {
  DEFAULT_POSITION_SIZING,
  DEFAULT_RISK_MANAGEMENT,
  type PositionSizing,
  type PositionSizingBasis,
  type RiskManagement,
} from "@/generated/frontend-shared/strategy/builder-types";

type VolatilityTarget = RiskManagement["volatilityTarget"];

/** 포트폴리오 위험 한도 네 칸. 비우면 null(YAML 에 적지 않음 = 꺼짐, opt-in). 범위는 riskValidation 과 같다. */
export const PORTFOLIO_RISK_FIELDS: {
  key: "maxOpenPositions" | "dailyLossLimitPct" | "maxDrawdownLimitPct" | "minCashReservePct";
  label: string;
  hint: string;
  min: number;
  max: number;
  step: number;
  suffix: string;
  integer?: boolean;
}[] = [
  {
    key: "maxOpenPositions",
    label: "최대 동시 보유 종목 수",
    hint: "1 이상의 정수. 아직 보유하지 않은 신규 종목의 진입에만 적용하며, 이미 보유한 종목의 추가 매수는 허용합니다.",
    min: 1,
    max: 1000,
    step: 1,
    suffix: "종목",
    integer: true,
  },
  {
    key: "dailyLossLimitPct",
    label: "일일 손실 한도",
    hint: "0 초과 100 이하. 발동하면 그날 신규 진입만 막고, 보유 종목의 손절·익절·매도 신호 청산은 계속 허용합니다.",
    min: 0.1,
    max: 100,
    step: 0.1,
    suffix: "%",
  },
  {
    key: "maxDrawdownLimitPct",
    label: "누적 최대 낙폭 한도",
    hint: "0 초과 100 이하. 발동하면 신규 진입만 막고 보유 청산은 허용하며, 낙폭이 회복되면 진입을 다시 허용합니다.",
    min: 0.1,
    max: 100,
    step: 0.1,
    suffix: "%",
  },
  {
    key: "minCashReservePct",
    label: "최소 현금 유보 비율",
    hint: "0 이상 100 미만. 총자산 기준으로 이 비율 이상의 현금을 남기도록 매수 수량을 줄입니다.",
    min: 0,
    max: 99.9,
    step: 1,
    suffix: "%",
  },
];

/** 입력값 → 저장값. 정수 칸은 소수를 버린다. null(빈 칸)은 그대로 꺼짐이다. */
export function portfolioRiskValue(integer: boolean | undefined, value: number | null): number | null {
  if (value === null) return null;
  return integer ? Math.trunc(value) : value;
}

/** 변동성 목표를 켜고 끈다. 켤 때 무효한 값만 builder_ui_defaults(20봉·최대 1배·목표 15%)로 채운다. */
export function toggleVolatilityTarget(current: VolatilityTarget): VolatilityTarget {
  if (current.enabled) return { ...current, enabled: false };
  const d = DEFAULT_RISK_MANAGEMENT.volatilityTarget;
  return {
    enabled: true,
    targetAnnualPct: current.targetAnnualPct > 0 ? current.targetAnnualPct : d.targetAnnualPct,
    lookbackBars: Number.isInteger(current.lookbackBars) && current.lookbackBars >= 3 ? current.lookbackBars : d.lookbackBars,
    maxScale: current.maxScale > 0 ? current.maxScale : d.maxScale,
  };
}

/**
 * 진입 크기 기준 전환. atr_risk 로 들어가면 ATR 기간·배수를 기본값(14·2)으로 채우고, 트레이드당 위험 %는
 * 손절폭 기준(risk_pct)에서 온 값만 이어받고 나머지는 1% 로 시작한다(주 수·평가금액 %가 위험 %로 둔갑하지 않게).
 * 떠날 때는 ATR 값을 상태에 남겨 다시 돌아오면 복원되고, YAML 에는 atr_risk 일 때만 적힌다.
 */
export function sizingBasisChange(current: PositionSizing, basis: PositionSizingBasis): Partial<PositionSizing> {
  if (basis !== "atr_risk") return { basis };
  const value = current.basis === "risk_pct" && current.value > 0 && current.value <= 100 ? current.value : 1;
  return {
    basis,
    value,
    atrPeriod: current.atrPeriod ?? DEFAULT_POSITION_SIZING.atrPeriod,
    atrMultiplier: current.atrMultiplier ?? DEFAULT_POSITION_SIZING.atrMultiplier,
  };
}

/** atr_risk 사이징의 화면 안내용 오류(YAML 검증기와 같은 규칙: 값 0 초과 100 이하, 기간 1 이상 정수, 배수 0 초과). */
export function atrRiskSizingErrors(sizing: PositionSizing): string[] {
  if (!sizing.enabled || sizing.basis !== "atr_risk") return [];
  const errors: string[] = [];
  if (!(sizing.value > 0 && sizing.value <= 100)) errors.push("트레이드당 위험 비율은 0 초과 100 이하여야 합니다.");
  if (!(Number.isInteger(sizing.atrPeriod) && (sizing.atrPeriod ?? 0) >= 1)) errors.push("ATR 기간은 1 이상의 정수여야 합니다.");
  if (!((sizing.atrMultiplier ?? 0) > 0)) errors.push("ATR 배수는 0보다 커야 합니다.");
  return errors;
}
