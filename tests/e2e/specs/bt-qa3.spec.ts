import { expect, test, type Page } from "@playwright/test";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:13003";
// Reuse the installed browser; this task never downloads a runner or browser.
test.use({ launchOptions: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH ? { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH } : {}, serviceWorkers: "block" });
test.beforeEach(async ({ page, isMobile }) => {
  if (isMobile) await page.setViewportSize({ width: 412, height: 915 });
});
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const job = "lean-qa3";
const result = {
  run_id: job, strategy_name: "차트 확인 전략", start_date: "2026-09-01", end_date: "2026-09-30", interval: "1d",
  initial_capital: 100000000, final_capital: 102900000, net_profit: 2900000, net_profit_percent: 2.9,
  metrics: {
    basic: { total_return: 2.9, annual_return: 12, max_drawdown: 1, start_equity: 100000000, end_equity: 102900000 },
    risk: { sharpe_ratio: 1, sortino_ratio: 1, calmar_ratio: 1, probabilistic_sharpe: 50 }, greeks: { alpha: null, beta: null },
    volatility: { annual_std_dev: 0.1, annual_variance: 0.01 }, benchmark: { information_ratio: null, tracking_error: null, treynor_ratio: null },
    trading: { total_orders: 0, win_rate: 0, loss_rate: 0, avg_win: 0, avg_loss: 0, profit_loss_ratio: 0, profit_factor: 0, expectancy: 0 },
    other: { total_fees: 0, portfolio_turnover: 0, estimated_capacity: 0, drawdown_recovery: 0 },
  },
  equity_curve: Object.fromEntries(Array.from({ length: 30 }, (_, n) => [`2026-09-${String(n + 1).padStart(2, "0")}`, 100000000 + n * 100000])),
  trades_count: 0, trades: [], membership_mode: "warn", membership_evidence: [],
};
async function offline(page: Page) {
  await page.route("**/api/**", route => route.fulfill(json({ error: "offline_unavailable" }, 503)));
  await page.route("**/api/strategies", route => route.fulfill(json({ strategies: [] })));
  await page.route("**/api/symbols/status", route => route.fulfill(json({ total_count: 1, needs_update: false })));
  await page.route("**/api/symbols/005930", route => route.fulfill(json({ code: "005930", name: "삼성전자" })));
  await page.route("**/api/symbols/search?**", route => route.fulfill(json({ items: [{ code: "005930", name: "삼성전자" }] })));
  await page.route("**/api/workspace/backtester/stocks", route => route.fulfill(json({ status: "success", data: { entries: [] } })));
  await page.route("**/api/backtest/confirmed-end-date?**", route => route.fulfill(json({ success: true, data: { end_date: "2026-09-30" } })));
}

test("QA3 확대 후 차트 끌기로 과거 구간을 이동한다", async ({ page }, info) => {
  await offline(page);
  await page.route(`**/api/backtest/${job}/status`, route => route.fulfill(json({ success: true, data: { state: "completed", progress: 100 } })));
  await page.route(`**/api/backtest/${job}/result`, route => route.fulfill(json({ success: true, data: result })));
  await page.goto(`${gateway}/backtest/backtest?run=${job}`);
  const range = page.getByTestId("backtest-chart-range");
  await expect(range).toContainText("2026-09-01 ~ 2026-09-30");
  await page.getByRole("button", { name: "확대", exact: true }).click();
  const before = await range.innerText();
  const chart = page.locator(".ds-backtest-equity-chart");
  // Keep the plot above the fixed mobile action bar before dragging.
  await chart.evaluate(element => element.scrollIntoView({ block: "start" }));
  const box = (await chart.boundingBox())!;
  await page.mouse.move(box.x + box.width * 0.7, box.y + box.height * 0.5);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.3, box.y + box.height * 0.5, { steps: 10 });
  await page.mouse.up();
  await page.screenshot({ path: info.outputPath("chart-drag.png") });
  expect(await range.innerText()).not.toBe(before);
  await page.getByRole("button", { name: "전체 기간", exact: true }).click();
  await expect(range).toContainText("2026-09-01 ~ 2026-09-30");
});

test("QA3 종목을 모두 지우면 확정 날짜 안내도 초기화한다", async ({ page }, info) => {
  await offline(page);
  await page.goto(`${gateway}/backtest/backtest`);
  await page.getByRole("button", { name: "삼성전자", exact: true }).click();
  await expect(page.getByText("선택 종목 모두에 확정 근거가 있는 마지막 봉 날짜입니다.", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "삼성전자 제거", exact: true }).click();
  await page.locator('input[type="date"]').last().scrollIntoViewIfNeeded();
  await page.screenshot({ path: info.outputPath("empty-date-hint.png") });
  await expect(page.getByText("종목 선택 후 마지막 확정 봉 날짜를 확인합니다.", { exact: true })).toBeVisible();
  await expect(page.locator('input[type="date"]').last()).toHaveValue("");
});
