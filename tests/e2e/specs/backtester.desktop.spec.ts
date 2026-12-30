import { expect, test } from "../support/n13-offline";

// F-2 regression: the 100vh global frame keeps overflow hidden, so the
// backtester main must own vertical scrolling. The result anchor may receive
// focus/highlight, but a user's upward wheel gesture must immediately return to
// the settings/page head instead of being trapped at the focused destination.

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080";

const resultFixture = {
  run_id: "lean-v3-anchor-fixture",
  strategy_name: "V3 앵커 회귀 전략",
  start_date: "2026-08-31",
  end_date: "2026-09-02",
  interval: "1d",
  initial_capital: 100_000_000,
  final_capital: 101_000_000,
  net_profit: 1_000_000,
  net_profit_percent: 1,
  metrics: {
    basic: { total_return: 1, annual_return: 12, max_drawdown: 1, start_equity: 100_000_000, end_equity: 101_000_000 },
    risk: { sharpe_ratio: 1, sortino_ratio: 1, calmar_ratio: 1, probabilistic_sharpe: 50 },
    greeks: { alpha: 0, beta: 1 },
    volatility: { annual_std_dev: 10, annual_variance: 1 },
    benchmark: { information_ratio: 0, tracking_error: 0, treynor_ratio: 0 },
    trading: { total_orders: 1, win_rate: 100, loss_rate: 0, avg_win: 1, avg_loss: 0, profit_loss_ratio: 1, profit_factor: 1, expectancy: 1 },
    other: { total_fees: 0, portfolio_turnover: 1, estimated_capacity: 0, drawdown_recovery: 1 },
  },
  equity_curve: {
    "2026-08-31": 100_000_000,
    "2026-09-01": 100_500_000,
    "2026-09-02": 101_000_000,
  },
  trades_count: 1,
  trades: [{ symbol: "005930", direction: "Buy", quantity: 1, price: 80_000, time: "2026-09-01T05:00:00Z" }],
  membership_mode: "warn",
  membership_evidence: [],
};

async function mockCompletedResult(page: import("@playwright/test").Page, trades: boolean) {
  const jobId = trades ? "lean-v3-with-trade" : "lean-v3-zero-trades";
  const result = trades
    ? resultFixture
    : { ...resultFixture, run_id: jobId, trades_count: 0, trades: [] };
  await page.addInitScript(
    ({ key, value }) => window.sessionStorage.setItem(key, JSON.stringify(value)),
    {
      key: "backtest:active-job:v1",
      value: { jobId, savedAt: Date.now() },
    },
  );
  await page.route("**/api/strategies", async (route) => {
    await route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ strategies: [] }) });
  });
  await page.route(`**/api/backtest/${jobId}/status`, async (route) => {
    await route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ success: true, data: { job_id: jobId, state: "completed", progress: 100, logs: ["job completed"] } }),
    });
  });
  await page.route(`**/api/backtest/${jobId}/result`, async (route) => {
    await route.fulfill({
      status: 200,
      contentType: "application/json",
      body: JSON.stringify({ success: true, data: result }),
    });
  });
}

test.describe("정식 LEAN 백테스터 워크벤치", () => {
  test.beforeEach(async ({ isMobile }) => {
    test.skip(Boolean(isMobile), "데스크톱 계약은 모바일 프로젝트에서 건너뛴다.");
  });

  test("전략·종목·기간 설정과 실행 엔진 출처를 노출한다", async ({ page }) => {
    await page.goto(`${gateway}/backtest/backtest`, {
      waitUntil: "domcontentloaded",
    });
    await expect(page.locator(".ds-topbar-title")).toHaveText(
      "백테스트 · 전략",
    );
    await expect(page.getByRole("heading", { name: "백테스트 · 전략 워크벤치", level: 1 })).toBeVisible();
    await page.locator('[data-popover="strategy"] > button').click();
    await expect(page.getByTestId("backtest-strategy-select")).toBeVisible();
    await page.locator('[data-popover="stock"] > button').click();
    await expect(page.getByTestId("backtest-stock-search-input")).toBeVisible();
    await expect(page.getByTestId("backtest-run-button")).toBeVisible();
    // 엔진 출처 문구는 화면에서 제거됐다(단일 엔진) — 옛 문구가 되살아나지 않는지만 확인한다.
    await expect(page.getByText("QuantConnect LEAN", { exact: true })).toHaveCount(0);
  });

  test("무결과에서 hash active·focus·highlight와 설정 CTA가 연결된다", async ({ page }) => {
    await page.route("**/api/strategies", async (route) => {
      await route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ strategies: [] }) });
    });
    await page.goto(`${gateway}/backtest/backtest`, { waitUntil: "domcontentloaded" });
    await page.getByTestId("workbench-tab-results").click();
    await expect(page.getByTestId("backtest-empty-result")).toBeVisible();

    // 셸에서 성과·체결 링크가 사라졌으므로 hash 이동으로 앵커 계약을 검증한다.
    await page.evaluate(() => { window.location.hash = "backtest-results"; });
    await expect(page).toHaveURL(/#backtest-results$/);
    const results = page.locator("#backtest-results");
    await expect(results).toBeFocused();
    await expect(results).toHaveClass(/ds-backtest-anchor-highlight/);
    const main = page.locator(".ds-backtester-main");
    await page.setViewportSize({ width: 1280, height: 420 });
    await page.evaluate(() => {
      const target = document.getElementById("backtest-results");
      target?.scrollIntoView({ behavior: "auto", block: "start" });
      target?.focus({ preventScroll: true });
    });
    await expect
      .poll(() =>
        main.evaluate((node) => ({
          overflowY: getComputedStyle(node).overflowY,
          scrollable: node.scrollHeight > node.clientHeight,
          scrollTop: node.scrollTop,
        })),
      )
      .toMatchObject({ overflowY: "auto", scrollable: true });
    await expect.poll(() => main.evaluate((node) => node.scrollTop)).toBeGreaterThan(0);
    await results.hover();
    await page.mouse.wheel(0, -2000);
    await expect.poll(() => main.evaluate((node) => node.scrollTop)).toBe(0);
    await expect(results).toBeFocused();
    await page.setViewportSize({ width: 1280, height: 720 });

    await page.getByRole("button", { name: "종목 선택 열기", exact: true }).click();
    await expect(page.locator("#backtest-popover-stock")).toBeVisible();
    await expect(page.locator("#backtest-popover-stock")).toHaveAttribute("role", "dialog");
    await page.locator('[data-popover="strategy"] > button').click();
    await page.getByTestId("backtest-strategy-select").selectOption("");
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "전략 선택 열기", exact: true }).click();
    await expect(page.locator("#backtest-popover-strategy")).toBeVisible();
    await expect(page.locator("#backtest-popover-strategy")).toHaveAttribute("role", "dialog");
    await expect(page.locator("#backtest-trades")).toContainText("거래 내역 (준비 전)");
  });

  test("결과가 있으면 성과 hash가 결과 header를 focus·highlight한다", async ({ page }) => {
    await mockCompletedResult(page, true);
    await page.goto(`${gateway}/backtest/backtest`, { waitUntil: "domcontentloaded" });
    const header = page.getByTestId("backtest-result-header");
    await expect(header).toBeVisible();

    // 셸에서 성과·체결 링크가 사라졌으므로 hash 이동으로 앵커 계약을 검증한다.
    await page.evaluate(() => { window.location.hash = "backtest-results"; });
    await expect(page).toHaveURL(/#backtest-results$/);
    await expect(header).toBeFocused();
    await expect(header).toHaveClass(/ds-backtest-anchor-highlight/);
  });

  test("거래 0건도 dead anchor 없이 hash·active·focus·highlight를 유지한다", async ({ page }) => {
    await mockCompletedResult(page, false);
    await page.goto(`${gateway}/backtest/backtest`, { waitUntil: "domcontentloaded" });
    const trades = page.getByTestId("backtest-trades-section");
    await expect(trades).toContainText("거래 내역 (0)");
    await expect(trades).toContainText("체결된 거래가 없습니다.");

    await page.evaluate(() => { window.location.hash = "backtest-trades"; });
    await expect(page).toHaveURL(/#backtest-trades$/);
    await expect(trades).toBeFocused();
    await expect(trades).toHaveClass(/ds-backtest-anchor-highlight/);
  });

  for (const market of ["kr", "us"] as const) {
    test(`공통 benchmark: ${market} 출처와 표시 범위`, async ({ page }, testInfo) => {
      await mockCompletedResult(page, false);
      await page.route("**/api/workspace/backtester/stocks", route => route.fulfill({
        status: 200, contentType: "application/json", body: JSON.stringify({ status: "success", data: { entries: [] } }),
      }));
      await page.route("**/api/candles/provider-bad-rows/summary?*", route => route.fulfill({
        status: 503, contentType: "application/json", body: JSON.stringify({ error: "fixture_provider_summary_unavailable" }),
      }));
      await page.route("**/api/backtest/lean-v3-zero-trades/result", route => route.fulfill({
        status: 200, contentType: "application/json", body: JSON.stringify({ success: true, data: {
          ...resultFixture, run_id: "lean-v3-zero-trades", trades: [], trades_count: 0,
          assumptions: { market, session: market === "kr" ? "J" : "regular", symbols: [], slippage: 0 },
          // This curve is known KOSPI for KR, but has no verified US source.
          benchmark_curve: { "2026-08-31": 0, "2026-09-01": 10, "2026-09-02": 20 },
        } }),
      }));
      await page.goto(`${gateway}/backtest/backtest`, { waitUntil: "domcontentloaded" });
      await expect(page.getByTestId("backtest-result-header")).toBeVisible();
      // 거래 0건 결과는 기본적으로 타점 차트 탭이 선택되므로 자산 곡선 탭으로 전환한다.
      await page.getByRole("tab", { name: "자산 곡선", exact: true }).click();
      const chart = page.locator(".ds-backtest-equity-card");
      await chart.scrollIntoViewIfNeeded();
      await page.getByTestId("backtest-advanced-analysis").locator("> summary").click();
      if (market === "kr") {
        await expect(chart.locator(".ds-backtest-chart-legend")).toContainText("KOSPI");
        await expect(page.getByTestId("backtest-advanced-analysis").getByText("KOSPI 기준", { exact: true })).toHaveCount(1);
        await expect(chart.locator(".recharts-surface").first()).toContainText("1.2억");
      } else {
        await expect(chart).not.toContainText("KOSPI");
        await expect(page.getByTestId("backtest-kpi-grid").getByText("비교 지수 미제공", { exact: true })).toHaveCount(1);
        await expect(page.getByTestId("backtest-advanced-analysis").getByText("비교 지수 미제공", { exact: true })).toHaveCount(1);
        await expect(chart.locator(".recharts-surface").first()).toContainText("$");
        await expect(chart.locator(".recharts-area")).toHaveCount(1);
      }
      await page.getByRole("button", { name: "확대", exact: true }).click();
      await page.getByRole("button", { name: "전체 기간", exact: true }).click();
      await chart.screenshot({ path: testInfo.outputPath(`benchmark-${market}-after.png`) });
    });
  }

});
