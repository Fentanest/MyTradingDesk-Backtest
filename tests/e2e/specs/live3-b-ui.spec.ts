import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";

// LIVE3-B N02/N03: a completed result is still there after visiting another
// menu, and a daily run's split boundary reads as the candle date.
const gateway = process.env.WEB_GATEWAY_URL!;
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const jobId = "bt-live3-done";
const result = {
  run_id: jobId,
  strategy_name: "LIVE3 회귀 전략",
  start_date: "2026-09-01",
  end_date: "2026-09-03",
  interval: "1d",
  initial_capital: 100000,
  final_capital: 101000,
  net_profit: 1000,
  net_profit_percent: 1,
  assumptions: { market: "us", session: "regular", venue: "regular", initial_capital: 100000, commission_rate: 0, tax_rate: 0, slippage: 0 },
  metrics: {
    basic: { total_return: 1, annual_return: 12, max_drawdown: 1, start_equity: 100000, end_equity: 101000 },
    risk: { sharpe_ratio: 1, sortino_ratio: 1, calmar_ratio: 1, probabilistic_sharpe: 50 },
    greeks: { alpha: null, beta: null },
    volatility: { annual_std_dev: 10, annual_variance: 1 },
    benchmark: { information_ratio: null, tracking_error: null, treynor_ratio: null },
    trading: { total_orders: 1, win_rate: 100, loss_rate: 0, avg_win: 1, avg_loss: 0, profit_loss_ratio: 1, profit_factor: 1, expectancy: 1 },
    other: { total_fees: 0, portfolio_turnover: 1, estimated_capacity: 0, drawdown_recovery: 1 },
  },
  equity_curve: { "2026-09-01": 100000, "2026-09-02": 100500, "2026-09-03": 101000 },
  trades_count: 0,
  trades: [],
  membership_mode: "warn",
  membership_evidence: [],
  validation: {
    seed: 42,
    rolling_oos: {
      folds: [], fold_count: 1, train_start: "2026-09-01", train_end: "2026-09-02", train_return_pct: 0.5,
      oos_start: "2026-09-03", oos_end: "2026-09-03", oos_return_pct: 0.5, aggregate_oos_return_pct: 0.5,
      boundary_basis: "fixture", boundary_timezone: "UTC-date-label", selection_mode: "submitted_configuration_no_parameter_search",
    },
  },
};

const menuLink = (page: Page, name: string) => page.getByRole("link", { name, exact: true }).filter({ visible: true }).first();

test("LIVE3 완료 결과는 다른 메뉴에 다녀와도 다시 열리고 일봉 경계는 캔들 날짜 기준이다", async ({ page }) => {
  await page.route(`**/api/backtest/${jobId}/status`, route => route.fulfill(json({ success: true, data: { state: "completed", progress: 100 } })));
  await page.route(`**/api/backtest/${jobId}/result`, route => route.fulfill(json({ success: true, data: result })));
  await page.route(/\/api\/collection-targets\//, route => route.fulfill(json({ error: "unavailable" }, 503)));
  // Seed the session's job once, before the first load; later moves are in-app links.
  await page.addInitScript(id => {
    if (sessionStorage.getItem("live3-seeded")) return;
    sessionStorage.setItem("live3-seeded", "1");
    sessionStorage.setItem("backtest:active-job:v1", JSON.stringify({ jobId: id, savedAt: Date.now() }));
  }, jobId);
  await page.goto(`${gateway}/backtest/backtest`);
  await expect(page.getByTestId("backtest-result-header")).toBeVisible();
  await page.locator("details", { hasText: "구간 분리·거래 순서 검증" }).locator("> summary").click();
  await expect(page.getByText(/캔들 날짜 기준/)).toBeVisible();

  await menuLink(page, "내 수집 종목").click();
  await expect(page).toHaveURL(/\/backtest\/collection-targets/);
  await menuLink(page, "백테스트 · 전략").click();
  await expect(page).toHaveURL(/\/backtest\/backtest/);
  await expect(page.getByTestId("backtest-result-header")).toBeVisible();
  await expect(page.getByText("실행 결과가 없습니다")).toHaveCount(0);
});
