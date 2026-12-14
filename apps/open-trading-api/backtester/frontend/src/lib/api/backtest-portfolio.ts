import type { BacktestRequest, PortfolioAllocation, PortfolioRiskSummary } from "@/types/backtest";

/** 자본 배분 선택지. 국장·미장 공용이며 설명은 시장과 무관하다. */
export const PORTFOLIO_ALLOCATION_OPTIONS: { value: PortfolioAllocation; label: string; hint: string }[] = [
  { value: "equal_static", label: "종목별 균등 고정 비중", hint: "종목마다 자본을 똑같이 나눠 따로 운용합니다." },
  {
    value: "shared_cash",
    label: "공유 현금 (포트폴리오)",
    hint: "하나의 현금 풀을 공유하며 포트폴리오 위험 한도를 적용합니다.",
  },
  { value: "equal_rebalance", label: "주기적 균등 리밸런싱", hint: "정해진 봉 간격마다 종목 비중을 균등하게 되돌립니다." },
  { value: "dynamic_universe", label: "동적 유니버스 (주기 재스크리닝)", hint: "주기마다 점 시점 기준으로 종목을 다시 고릅니다." },
];

/** 사용자가 아직 고르지 않았을 때의 기본값: 다중 종목은 공유 현금, 단일 종목은 기존 균등 고정. */
export function defaultPortfolioAllocation(symbolCount: number): PortfolioAllocation {
  return symbolCount >= 2 ? "shared_cash" : "equal_static";
}

/** `choice` 는 사용자가 고른(또는 저장 입력에서 복원한) 값이고 null 이면 기본값을 따른다. 명시값은 덮어쓰지 않는다. */
export function effectivePortfolioAllocation(choice: PortfolioAllocation | null, symbolCount: number): PortfolioAllocation {
  return choice ?? defaultPortfolioAllocation(symbolCount);
}

/** 저장 입력에서 복원할 배분. 필드가 없던 옛 저장분은 당시 실제 동작이던 균등 고정이다. */
export function restoredPortfolioAllocation(input?: Pick<BacktestRequest, "portfolio_allocation" | "dynamic_universe"> | null): PortfolioAllocation {
  if (input?.dynamic_universe) return "dynamic_universe";
  return input?.portfolio_allocation ?? "equal_static";
}

/** 결과 가정의 배분 라벨. 기본(균등 고정)이나 모르는 값은 배지를 띄우지 않는다. */
export function portfolioAllocationResultLabel(value?: string | null): string | null {
  if (!value || value === "equal_static") return null;
  return PORTFOLIO_ALLOCATION_OPTIONS.find((option) => option.value === value)?.label ?? null;
}

const SUMMARY_ROWS: { key: keyof PortfolioRiskSummary; label: string }[] = [
  { key: "daily_loss_triggers", label: "일일 손실 한도 발동" },
  { key: "max_drawdown_triggers", label: "누적 낙폭 한도 발동" },
  { key: "circuit_breaker_blocked_entries", label: "서킷브레이커 진입 차단" },
  { key: "max_open_positions_blocks", label: "동시 보유 종목 수 차단" },
  { key: "min_cash_reserve_caps", label: "현금 유보 상한 적용" },
  { key: "sizing_fail_closed_blocks", label: "사이징 안전 차단" },
];

const asCount = (value: unknown): number => (typeof value === "number" && Number.isFinite(value) && value > 0 ? Math.trunc(value) : 0);

/** 위험 규칙이 켜진 실행(요약이 있는 결과)만 표시 항목을 만든다. 요약이 없으면 null. */
export function portfolioRiskSummaryRows(summary?: PortfolioRiskSummary | null): { key: keyof PortfolioRiskSummary; label: string; count: number }[] | null {
  if (!summary) return null;
  return SUMMARY_ROWS.map(({ key, label }) => ({ key, label, count: asCount(summary[key]) }));
}
