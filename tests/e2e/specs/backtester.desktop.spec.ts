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

    // 셸에서 성과·체결 링크가 사라졌으므로 hash 이동으로 앱 자체의 앵커 스크롤·focus·highlight 계약을 검증한다.
    const main = page.locator(".ds-backtester-main");
    await page.setViewportSize({ width: 1280, height: 420 });
    await page.evaluate(() => { window.location.hash = "backtest-results"; });
    await expect(page).toHaveURL(/#backtest-results$/);
    const results = page.locator("#backtest-results");
    await expect(results).toBeFocused();
    await expect(results).toHaveClass(/ds-backtest-anchor-highlight/);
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

  test("자산 곡선 확대 구간이 탭 전환 후에도 유지되고 Recharts 경고가 없다", async ({ page }) => {
    const rechartsWarnings: string[] = [];
    page.on("console", (msg) => {
      if (msg.type() !== "warning" && msg.type() !== "error") return;
      const text = msg.text();
      if (/width\(|height\(/.test(text)) rechartsWarnings.push(text);
    });

    await mockCompletedResult(page, true);
    await page.route("**/api/backtest/lean-v3-with-trade/result", async (route) => {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({
          success: true,
          data: {
            ...resultFixture,
            start_date: "2026-08-28",
            end_date: "2026-09-02",
            equity_curve: {
              "2026-08-28": 100_000_000,
              "2026-08-29": 100_200_000,
              "2026-08-30": 100_400_000,
              "2026-08-31": 100_600_000,
              "2026-09-01": 100_800_000,
              "2026-09-02": 101_000_000,
            },
          },
        }),
      });
    });
    await page.goto(`${gateway}/backtest/backtest`, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("backtest-result-header")).toBeVisible();

    const zoomInBtn = page.getByRole("button", { name: "확대", exact: true });
    const zoomOutBtn = page.getByRole("button", { name: "축소", exact: true });
    const fullRangeBtn = page.getByRole("button", { name: "전체 기간", exact: true });
    const rangeLabel = page.getByTestId("backtest-chart-range");

    await expect(rangeLabel).toBeVisible();
    await expect(zoomOutBtn).toBeDisabled();
    const fullRangeText = await rangeLabel.textContent();
    expect(fullRangeText).toBeTruthy();

    await zoomInBtn.click();
    await expect(zoomOutBtn).toBeEnabled();
    const zoomedRangeText = await rangeLabel.textContent();
    expect(zoomedRangeText).toBeTruthy();
    expect(zoomedRangeText).not.toBe(fullRangeText);

    const chartPlot = page.locator(".ds-backtest-equity-chart");
    await chartPlot.scrollIntoViewIfNeeded();
    const box = await chartPlot.boundingBox();
    expect(box).toBeTruthy();
    const dragY = box!.y + box!.height * 0.5;
    await page.mouse.move(box!.x + box!.width * 0.75, dragY);
    await page.mouse.down();
    await page.mouse.move(box!.x + box!.width * 0.2, dragY, { steps: 8 });
    await page.mouse.up();

    await expect(rangeLabel).not.toHaveText(zoomedRangeText!);
    const draggedRangeText = await rangeLabel.textContent();
    expect(draggedRangeText).toBeTruthy();
    expect(draggedRangeText).not.toBe(fullRangeText);

    await page.getByTestId("workbench-tab-trades").click();
    await expect(page.getByTestId("backtest-trades-section")).toBeVisible();
    await page.getByTestId("workbench-tab-results").click();
    await expect(zoomOutBtn).toBeEnabled();
    await expect(rangeLabel).toHaveText(draggedRangeText!);

    await page.getByRole("tab", { name: "월별 수익률", exact: true }).click();
    await page.getByRole("tab", { name: "자산 곡선", exact: true }).click();
    await expect(zoomOutBtn).toBeEnabled();
    await expect(rangeLabel).toHaveText(draggedRangeText!);

    await fullRangeBtn.click();
    await expect(zoomOutBtn).toBeDisabled();
    await expect(rangeLabel).toHaveText(fullRangeText!);

    expect(rechartsWarnings).toEqual([]);
  });

  test("전략 정보 없는 0거래 레거시 결과 복원 시 현재 편집기 전략을 유지하고 경고·분리 표시한다", async ({ page }) => {
    const stratXYaml = `version: "1.2"
metadata:
  name: 전략 X
  description: R19 legacy restore fixture
  tags: []
strategy:
  id: strat_x
  category: trend
  builder_mode: stage_builder
  params:
    fast_period:
      type: int
      default: 10
      min: 2
      max: 30
      step: 1
      label: 단기 기간
      runtime_input: true
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: "$fast_period", source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
`;
    const stratYYaml = `version: "1.2"
metadata:
  name: 전략 Y
  description: R20 risk_pct without stop_loss fixture
  tags: []
strategy:
  id: strat_y
  category: trend
  builder_mode: stage_builder
  position_sizing:
    basis: risk_pct
    value: 1
  params:
    fast_period:
      type: int
      default: 10
      min: 2
      max: 30
      step: 1
      label: 단기 기간
      runtime_input: true
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: "$fast_period", source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
risk:
  stop_loss:
    enabled: false
    percent: 3
`;
    const linkedZeroResult = {
      ...resultFixture,
      run_id: "job_linked_zero",
      strategy_id: "strat_x",
      strategy_name: "전략 X",
      trades_count: 0,
      trades: [],
      input_settings: {
        strategy_id: "strat_x",
        symbols: ["005930"],
        broker: "kis",
      },
    };
    const legacyZeroResult = {
      ...resultFixture,
      run_id: "job_legacy_zero",
      strategy_name: "레거시 무전략 결과",
      trades_count: 0,
      trades: [],
    };
    const fetchFailZeroResult = {
      ...resultFixture,
      run_id: "job_fetch_fail_zero",
      strategy_id: "missing_strat",
      strategy_name: "삭제된 전략 결과",
      trades_count: 0,
      trades: [],
    };
    let delayStratXMs = 0;
    let stratXYamlResolvedCount = 0;

    await page.route("**/*", async (route) => {
      const api = new URL(route.request().url()).pathname.replace(/^\/backtest(?=\/api\/)/, "");
      if (!api.startsWith("/api/")) return route.fallback();
      const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
      if (api === "/api/strategies") {
        return reply({
          strategies: [
            {
              id: "strat_x",
              name: "전략 X",
              params: {
                fast_period: { type: "int", default: 10, min: 2, max: 30, step: 1, label: "단기 기간" },
              },
            },
            {
              id: "strat_y",
              name: "전략 Y",
              params: {
                fast_period: { type: "int", default: 10, min: 2, max: 30, step: 1, label: "단기 기간" },
              },
            },
          ],
        });
      }
      if (api === "/api/strategies/strat_x/yaml") {
        if (delayStratXMs > 0) {
          await new Promise((resolve) => setTimeout(resolve, delayStratXMs));
        }
        stratXYamlResolvedCount += 1;
        return reply({
          success: true,
          data: { id: "strat_x", storage_id: "strat_x", name: "전략 X", yaml: stratXYaml, template: false, readonly: false },
        });
      }
      if (api === "/api/strategies/strat_y/yaml") {
        return reply({
          success: true,
          data: { id: "strat_y", storage_id: "strat_y", name: "전략 Y", yaml: stratYYaml, template: false, readonly: false },
        });
      }
      if (api === "/api/strategies/missing_strat/yaml") {
        return reply({ success: false, detail: "not found" }, 404);
      }
      if (api === "/api/backtest/jobs") {
        return reply({
          success: true,
          data: [
            {
              job_id: "job_legacy_zero",
              state: "completed",
              progress: 100,
              result_available: true,
              strategy_name: "레거시 무전략 결과",
              symbols: ["005930"],
              start_date: "2026-08-31",
              end_date: "2026-09-02",
              created_at: "2026-12-29T10:00:00Z",
            },
            {
              job_id: "job_fetch_fail_zero",
              state: "completed",
              progress: 100,
              result_available: true,
              strategy_id: "missing_strat",
              strategy_name: "삭제된 전략 결과",
              symbols: ["005930"],
              start_date: "2026-08-31",
              end_date: "2026-09-02",
              created_at: "2026-12-29T09:00:00Z",
            },
          ],
        });
      }
      if (api === "/api/backtest/job_legacy_zero/status") {
        return reply({
          success: true,
          data: { job_id: "job_legacy_zero", state: "completed", progress: 100, logs: ["job completed"] },
        });
      }
      if (api === "/api/backtest/job_legacy_zero/result") {
        return reply({ success: true, data: legacyZeroResult });
      }
      if (api === "/api/backtest/job_fetch_fail_zero/status") {
        return reply({
          success: true,
          data: { job_id: "job_fetch_fail_zero", state: "completed", progress: 100, logs: ["job completed"] },
        });
      }
      if (api === "/api/backtest/job_fetch_fail_zero/result") {
        return reply({ success: true, data: fetchFailZeroResult });
      }
      if (api === "/api/backtest/job_linked_zero/status") {
        return reply({
          success: true,
          data: { job_id: "job_linked_zero", state: "completed", progress: 100, logs: ["job completed"] },
        });
      }
      if (api === "/api/backtest/job_linked_zero/result") {
        return reply({ success: true, data: linkedZeroResult });
      }
      if (api === "/api/strategy/signal-preview") {
        return reply({
          status: "success",
          candles: [],
          indicators: [],
          signals: [],
          meta: { market: "kr", symbol: "005930", timeframe: "1d", timezone: "Asia/Seoul", bar_count: 0, truncated: false, warnings: [] },
        });
      }
      return route.fallback();
    });

    // 1. 전략 X가 열린 상태에서 이전 실행 팝오버로 레거시 0거래 결과 복원
    await page.goto(`${gateway}/backtest/backtest?tab=design&id=strat_x`, { waitUntil: "domcontentloaded" });
    const nameInput = page.getByLabel("전략 이름");
    await expect(nameInput).toHaveValue("전략 X");

    await page.getByTestId("backtest-run-bar").getByRole("button", { name: /이전 실행/ }).click();
    await page
      .locator("#backtest-history-popover .se-bt-history-item")
      .first()
      .getByRole("button", { name: "결과 보기", exact: true })
      .click();

    await expect(page.getByTestId("backtest-result-header")).toContainText("레거시 무전략 결과");
    await expect(page.getByTestId("backtest-result-header")).toContainText(
      "이전 결과: 기록된 기간·비용만 복원했습니다. 전략 정보가 없어 현재 편집기 전략을 유지합니다.",
    );
    const warning = page.getByTestId("backtest-restore-strategy-warning");
    await expect(warning).toBeVisible();
    await expect(warning).toHaveAttribute("role", "alert");
    await expect(warning).toContainText("전략 정보가 없는 이전 실행 결과이므로 현재 편집기 전략을 그대로 유지합니다.");

    const equityTab = page.getByRole("tab", { name: "자산 곡선", exact: true });
    const signalsTab = page.getByRole("tab", { name: "타점 차트", exact: true });
    await expect(equityTab).toHaveAttribute("aria-selected", "true");
    await expect(signalsTab).toHaveAttribute("aria-selected", "false");

    const diagnosis = page.getByTestId("backtest-zero-trade-diagnosis");
    await expect(diagnosis).toBeVisible();
    await expect(diagnosis.getByRole("button", { name: /으로 다시 실행/ })).toHaveCount(0);

    await signalsTab.click();
    await expect(signalsTab).toHaveAttribute("aria-selected", "true");
    await expect(page.locator("#se-bt-panel-signals")).toContainText(
      "이전 실행의 전략 원문이 없어 현재 편집기에 열린 전략 기준으로 타점을 미리 봅니다.",
    );

    await page.getByTestId("workbench-tab-design").click();
    await expect(nameInput).toHaveValue("전략 X");

    // 1b. 전략 Y(risk_pct + 손절 꺼짐 + 런타임 파라미터)로 전환 후 접힌 결과를 다시 펼쳐도 문구·완화제안·손절진단 분리 유지
    await page.locator('[aria-label="내 전략 트리"] button.mr-tree-select', { hasText: "전략 Y" }).first().click();
    await expect(nameInput).toHaveValue("전략 Y");
    await page.getByTestId("workbench-tab-results").click();
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toHaveCount(0);
    await page.getByRole("button", { name: /이전 실행 결과 보기/ }).click();
    await expect(page.getByTestId("backtest-result-header")).toContainText(
      "이전 결과: 기록된 기간·비용만 복원했습니다. 전략 정보가 없어 현재 편집기 전략을 유지합니다.",
    );
    await expect(diagnosis).toBeVisible();
    await expect(diagnosis.getByRole("button", { name: /으로 다시 실행/ })).toHaveCount(0);
    await expect(diagnosis.locator('[data-cause-kind="risk_pct_without_stop_loss"]')).toHaveCount(0);
    await expect(diagnosis).not.toContainText("손절이 꺼져 있어요");

    // 2. 초기 ?run= 로드 직후에도 경고 배너가 즉시 지워지지 않고 유지되는지 검증
    await page.evaluate(() => window.sessionStorage.clear());
    await page.goto(`${gateway}/backtest/backtest?run=job_legacy_zero`, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("backtest-result-header")).toContainText("레거시 무전략 결과");
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toBeVisible();
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toContainText(
      "전략 정보가 없는 이전 실행 결과이므로 현재 편집기 전략을 그대로 유지합니다.",
    );
    await expect(page.getByRole("tab", { name: "자산 곡선", exact: true })).toHaveAttribute("aria-selected", "true");

    // 3. ?id=strat_x&run=job_legacy_zero에서 strat_x 원문이 350ms 늦게 도착해도 경고·결과 펼쳐짐·캡션·완화 제안 숨김 유지
    delayStratXMs = 350;
    const resolvedBeforeRace = stratXYamlResolvedCount;
    await page.evaluate(() => window.sessionStorage.clear());
    await page.goto(`${gateway}/backtest/backtest?id=strat_x&run=job_legacy_zero`, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("backtest-result-header")).toContainText("레거시 무전략 결과");
    await expect.poll(() => stratXYamlResolvedCount).toBeGreaterThan(resolvedBeforeRace);
    await page.waitForTimeout(100);
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toBeVisible();
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toContainText(
      "전략 정보가 없는 이전 실행 결과이므로 현재 편집기 전략을 그대로 유지합니다.",
    );
    await expect(page.getByRole("button", { name: /이전 실행 결과 보기/ })).toHaveCount(0);
    await expect(page.getByTestId("backtest-result-header")).toContainText(
      "이전 결과: 기록된 기간·비용만 복원했습니다. 전략 정보가 없어 현재 편집기 전략을 유지합니다.",
    );
    await expect(page.getByTestId("backtest-zero-trade-diagnosis").getByRole("button", { name: /으로 다시 실행/ })).toHaveCount(0);
    delayStratXMs = 0;

    // 4. !input_settings + strategy_id 404 복원 시 경고 배너와 헤더 캡션 모두 "전략 원문을 열지 못해" 문구로 일치
    await page.evaluate(() => window.sessionStorage.clear());
    await page.goto(`${gateway}/backtest/backtest?run=job_fetch_fail_zero`, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toBeVisible();
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toContainText("전략 원문을 열지 못했습니다");
    await expect(page.getByTestId("backtest-result-header")).toContainText(
      "이전 결과: 전략 원문을 열지 못해 실행 설정은 복원하지 않았습니다. 현재 편집기 전략을 유지합니다.",
    );
    await expect(page.getByTestId("backtest-zero-trade-diagnosis").getByRole("button", { name: /으로 다시 실행/ })).toHaveCount(0);

    // 5. R20-MINOR-1 양방향 확인: 동일 strat_x YAML이 정상 연결된 0거래 결과에서는 완화 제안 버튼이 실제로 노출됨을 확인
    await page.evaluate(() => window.sessionStorage.clear());
    await page.goto(`${gateway}/backtest/backtest?id=strat_x&run=job_linked_zero`, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("backtest-result-header")).toContainText("전략 X");
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toHaveCount(0);
    await expect(page.getByTestId("backtest-zero-trade-diagnosis").getByRole("button", { name: /10 → 8으로 다시 실행/ })).toBeVisible();
  });

  test("?id=5분봉 전략과 ?run= 결과 복원 조합에서 봉 간격 동기화와 수동 재선택 계약을 지킨다", async ({ page }) => {
    const strat5mYaml = `version: "1.2"
metadata:
  name: 5분봉 전략
  description: R21 interval sync regression fixture
  tags: []
strategy:
  id: strat_5m
  category: trend
  builder_mode: stage_builder
  params:
    fast_period:
      type: int
      default: 10
      min: 2
      max: 30
      step: 1
      label: 단기 기간
      runtime_input: true
  indicators:
    - id: sma
      alias: sma_fast
      params: { period: "$fast_period", source: close }
      output: value
  entry:
    logic: AND
    conditions:
      - indicator: sma_fast
        operator: greater_than
        value: 100
  exit:
    logic: OR
    conditions: []
watch_bot:
  signal_timeframe: 5m
`;
    const legacyDailyZeroResult = {
      ...resultFixture,
      run_id: "job_legacy_zero",
      strategy_name: "레거시 일봉 결과",
      interval: "1d",
      trades_count: 0,
      trades: [],
    };
    const fetchFailDailyResult = {
      ...resultFixture,
      run_id: "job_fetch_fail_404",
      strategy_id: "missing_strat",
      strategy_name: "원문 누락 결과",
      interval: "1d",
      trades_count: 0,
      trades: [],
    };
    let delayStrat5mMs = 0;
    let failStrat5mNext = false;
    let strat5mResolvedCount = 0;

    await page.route("**/*", async (route) => {
      const api = new URL(route.request().url()).pathname.replace(/^\/backtest(?=\/api\/)/, "");
      if (!api.startsWith("/api/")) return route.fallback();
      const reply = (json: unknown, status = 200) => route.fulfill({ json, status });
      if (api === "/api/strategies") {
        return reply({
          strategies: [
            {
              id: "strat_5m",
              name: "5분봉 전략",
              params: {
                fast_period: { type: "int", default: 10, min: 2, max: 30, step: 1, label: "단기 기간" },
              },
            },
          ],
        });
      }
      if (api === "/api/strategies/strat_5m/yaml") {
        if (delayStrat5mMs > 0) {
          await new Promise((resolve) => setTimeout(resolve, delayStrat5mMs));
        }
        if (failStrat5mNext) {
          failStrat5mNext = false;
          return reply({ success: false, detail: "temporary unavailable" }, 503);
        }
        strat5mResolvedCount += 1;
        return reply({
          success: true,
          data: { id: "strat_5m", storage_id: "strat_5m", name: "5분봉 전략", yaml: strat5mYaml, template: false, readonly: false },
        });
      }
      if (api === "/api/strategies/missing_strat/yaml") {
        return reply({ success: false, detail: "not found" }, 404);
      }
      if (api === "/api/backtest/jobs") {
        return reply({ success: true, data: [] });
      }
      if (api === "/api/backtest/missing_run_404/status") {
        return reply({ success: false, detail: "job not found" }, 404);
      }
      if (api === "/api/backtest/job_fetch_fail_404/status") {
        return reply({
          success: true,
          data: { job_id: "job_fetch_fail_404", state: "completed", progress: 100, logs: ["job completed"] },
        });
      }
      if (api === "/api/backtest/job_fetch_fail_404/result") {
        return reply({ success: true, data: fetchFailDailyResult });
      }
      if (api === "/api/backtest/job_legacy_zero/status") {
        return reply({
          success: true,
          data: { job_id: "job_legacy_zero", state: "completed", progress: 100, logs: ["job completed"] },
        });
      }
      if (api === "/api/backtest/job_legacy_zero/result") {
        return reply({ success: true, data: legacyDailyZeroResult });
      }
      if (api === "/api/strategy/signal-preview") {
        return reply({
          status: "success",
          candles: [],
          indicators: [],
          signals: [],
          meta: { market: "kr", symbol: "005930", timeframe: "5m", timezone: "Asia/Seoul", bar_count: 0, truncated: false, warnings: [] },
        });
      }
      return route.fallback();
    });

    const periodTrigger = page.locator('[data-popover="period"] > button');

    // 1. ?id=strat_5m&run=missing_run_404 (status 404): 결과 미복원이므로 5분봉으로 정상 동기화
    await page.goto(`${gateway}/backtest/backtest?id=strat_5m&run=missing_run_404`, { waitUntil: "domcontentloaded" });
    await expect(periodTrigger).toContainText("5분봉");
    await periodTrigger.click();
    await expect(page.locator("#backtest-interval")).toHaveValue("5m");
    await page.keyboard.press("Escape");

    // 2. ?id=strat_5m&run=job_fetch_fail_404 (missing_strat 404): fetch_failed는 실행 설정을 복원하지 않으므로 5분봉 유지
    await page.evaluate(() => window.sessionStorage.clear());
    await page.goto(`${gateway}/backtest/backtest?id=strat_5m&run=job_fetch_fail_404`, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toBeVisible();
    await expect(page.getByTestId("backtest-result-header")).toContainText(
      "이전 결과: 전략 원문을 열지 못해 실행 설정은 복원하지 않았습니다. 현재 편집기 전략을 유지합니다.",
    );
    await expect(periodTrigger).toContainText("5분봉");
    await periodTrigger.click();
    await expect(page.locator("#backtest-interval")).toHaveValue("5m");
    await page.keyboard.press("Escape");

    // 3. ?id=strat_5m&run=job_legacy_zero (1d 레거시 결과 먼저 복원, strat_5m 350ms 늦게 도착): 복원된 1d("일봉") 및 경고·캡션·펼침 유지
    delayStrat5mMs = 350;
    const resolvedBeforeLate = strat5mResolvedCount;
    await page.evaluate(() => window.sessionStorage.clear());
    await page.goto(`${gateway}/backtest/backtest?id=strat_5m&run=job_legacy_zero`, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("backtest-result-header")).toContainText("레거시 일봉 결과");
    await expect.poll(() => strat5mResolvedCount).toBeGreaterThan(resolvedBeforeLate);
    await page.waitForTimeout(100);
    await expect(periodTrigger).toContainText("일봉");
    await periodTrigger.click();
    await expect(page.locator("#backtest-interval")).toHaveValue("1d");
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toBeVisible();
    await expect(page.getByTestId("backtest-result-header")).toContainText(
      "이전 결과: 기록된 기간·비용만 복원했습니다. 전략 정보가 없어 현재 편집기 전략을 유지합니다.",
    );
    await expect(page.getByRole("button", { name: /이전 실행 결과 보기/ })).toHaveCount(0);
    delayStrat5mMs = 0;

    // 4. R20 참고: 초기 ?id=strat_5m 조회가 503 실패한 뒤 사용자가 트리에서 직접 strat_5m 선택 시 일반 전환(경고 해제·결과 접힘·5분봉 동기화)
    failStrat5mNext = true;
    await page.evaluate(() => window.sessionStorage.clear());
    await page.goto(`${gateway}/backtest/backtest?id=strat_5m&run=job_legacy_zero`, { waitUntil: "domcontentloaded" });
    await expect(page.getByTestId("backtest-result-header")).toContainText("레거시 일봉 결과");
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toBeVisible();
    await expect(periodTrigger).toContainText("일봉");
    await page.getByTestId("workbench-tab-design").click();
    await page.locator('[aria-label="내 전략 트리"] button.mr-tree-select', { hasText: "5분봉 전략" }).first().click();
    await expect(page.getByLabel("전략 이름")).toHaveValue("5분봉 전략");
    await expect(periodTrigger).toContainText("5분봉");
    await periodTrigger.click();
    await expect(page.locator("#backtest-interval")).toHaveValue("5m");
    await page.keyboard.press("Escape");
    await page.getByTestId("workbench-tab-results").click();
    await expect(page.getByTestId("backtest-restore-strategy-warning")).toHaveCount(0);
    await expect(page.getByRole("button", { name: /이전 실행 결과 보기/ })).toBeVisible();
  });

});
