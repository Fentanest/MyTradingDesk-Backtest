import assert from "node:assert/strict";
import test from "node:test";
import {
  defaultPortfolioAllocation,
  effectivePortfolioAllocation,
  portfolioAllocationResultLabel,
  portfolioRiskSummaryRows,
  restoredPortfolioAllocation,
} from "./backtest-portfolio";

test("다중 종목은 공유 현금이 기본이고 단일 종목은 기존 균등 고정을 유지한다", () => {
  assert.equal(defaultPortfolioAllocation(0), "equal_static");
  assert.equal(defaultPortfolioAllocation(1), "equal_static");
  assert.equal(defaultPortfolioAllocation(2), "shared_cash");
  assert.equal(effectivePortfolioAllocation(null, 3), "shared_cash");
  assert.equal(effectivePortfolioAllocation(null, 1), "equal_static");
});

test("사용자가 명시한 배분은 종목 수가 바뀌어도 덮어쓰지 않는다", () => {
  for (const choice of ["equal_static", "equal_rebalance", "dynamic_universe", "shared_cash"] as const) {
    assert.equal(effectivePortfolioAllocation(choice, 5), choice);
    assert.equal(effectivePortfolioAllocation(choice, 1), choice);
  }
});

test("저장 입력 복원은 저장값을 그대로 쓰고 필드 없는 옛 저장분은 균등 고정이다", () => {
  assert.equal(restoredPortfolioAllocation({ portfolio_allocation: "equal_static" }), "equal_static");
  assert.equal(restoredPortfolioAllocation({ portfolio_allocation: "shared_cash" }), "shared_cash");
  assert.equal(restoredPortfolioAllocation({}), "equal_static");
  assert.equal(restoredPortfolioAllocation(undefined), "equal_static");
  assert.equal(
    restoredPortfolioAllocation({ dynamic_universe: { pool: "x" } as never, portfolio_allocation: "equal_static" }),
    "dynamic_universe",
  );
});

test("결과 가정 라벨은 공유 현금 등 비기본 배분에만 나온다", () => {
  assert.equal(portfolioAllocationResultLabel("shared_cash"), "공유 현금 (포트폴리오)");
  assert.equal(portfolioAllocationResultLabel("equal_static"), null);
  assert.equal(portfolioAllocationResultLabel(undefined), null);
  assert.equal(portfolioAllocationResultLabel("unknown"), null);
});

test("위험 요약은 있을 때만 여섯 항목을 만들고 없으면 null 이다", () => {
  assert.equal(portfolioRiskSummaryRows(undefined), null);
  const rows = portfolioRiskSummaryRows({
    daily_loss_triggers: 2,
    max_drawdown_triggers: 0,
    circuit_breaker_blocked_entries: 5,
    max_open_positions_blocks: 1,
    min_cash_reserve_caps: 3,
    sizing_fail_closed_blocks: Number.NaN,
  });
  assert.equal(rows?.length, 6);
  assert.deepEqual(rows?.map((row) => row.count), [2, 0, 5, 1, 3, 0]);
});
