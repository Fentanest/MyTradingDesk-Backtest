import { readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import path from "node:path";
import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";
const gateway = process.env.WEB_GATEWAY_URL!;
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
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
    greeks: { alpha: null, beta: null },
    volatility: { annual_std_dev: 10, annual_variance: 1 },
    benchmark: { information_ratio: null, tracking_error: null, treynor_ratio: null },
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

async function symbols(page: Page) {
  await page.route("**/api/symbols/status", route => route.fulfill(json({ total_count: 1, needs_update: false })));
  await page.route(/\/api\/symbols\/\d{6}$/, route => route.fulfill(json({ code: "005930", name: "삼성전자", exchange: "kospi", exchange_name: "KOSPI" })));
  await page.route("**/api/workspace/backtester/stocks", route => route.request().method() === "GET"
    ? route.fulfill(json({ status: "success", data: { entries: [] } })) : route.abort("blockedbyclient"));
}
test("QA-B 백테스트: 저장된 자본·달러·미제공 지수·미국 검색·기간 검증", async ({ page }, info) => {
  const warnings: string[] = [];
  page.on("console", msg => { if (msg.type() === "warning") warnings.push(msg.text()); });
  await symbols(page);
  await page.route("**/api/strategies", route => route.fulfill(json({ strategies: [{ id: "qa", name: "검사 전략", params: {} }] })));
  // 전략을 고르면 화면이 저장 YAML 을 읽는다: 저장소 기본 템플릿을 그대로 돌려준다.
  const strategyYaml = readFileSync(path.join(__dirname, "../../../apps/open-trading-api/backtester/kis_backtest/file/templates/momentum.kis.yaml"), "utf8");
  await page.route("**/api/strategies/qa/yaml", route => route.fulfill(json({ success: true, data: { id: "qa", storage_id: "qa", name: "검사 전략", yaml: strategyYaml, source_sha256: "0".repeat(64), readonly: false, template: false } })));
  // The form's 300ms advisory check may arrive during the final screenshot.
  await page.route("**/api/backtest/check", route => {
    const request = route.request(), body = request.postDataJSON();
    const sha = (value: string) => createHash("sha256").update(value).digest("hex");
    return route.fulfill(json({ data: { source_hash: sha(body.yaml_content), context_hash: sha(request.postData()!),
      document: { valid: true }, execution: { target: "rust", status: "supported" } } }));
  });
  await page.route("**/api/symbols/search?**", route => {
    const q = new URL(route.request().url()).searchParams.get("q");
    return route.fulfill(q === "ERROR" ? json({ error: "unavailable" }, 503) : json({ items: q === "AAPL" ? [{ code: "AAPL", name: "Apple" }] : [] }));
  });
  await page.addInitScript(() => sessionStorage.setItem("backtest:active-job:v1", JSON.stringify({ jobId: "bt-qa-us", savedAt: Date.now() })));
  await page.route("**/api/backtest/bt-qa-us/status", route => route.fulfill(json({ success: true, data: { state: "completed", progress: 100 } })));
  await page.route("**/api/backtest/bt-qa-us/result", route => route.fulfill(json({ success: true, data: {
    ...resultFixture, run_id: "bt-qa-us", initial_capital: 100000, final_capital: 101000, net_profit: 1000,
    assumptions: { market: "us", session: "regular", venue: "regular", initial_capital: 100000, commission_rate: 0, tax_rate: 0, slippage: 0 },
    metrics: { ...resultFixture.metrics, risk: { ...resultFixture.metrics.risk, sharpe_ratio: null } },
    equity_curve: { "2026-08-31": 100000, "2026-09-01": 100500, "2026-09-02": 101000 },
    trades: [{ symbol: "AAPL", direction: "Buy", quantity: 1, price: 230.25, time: "2026-09-01T14:00:00Z" }],
  } })));
  await page.goto(`${gateway}/backtest/backtest`);
  await expect(page.getByTestId("backtest-result-header")).toBeVisible();
  await expect(page.getByTestId("backtest-kpi-grid").getByText("비교 지수 미제공", { exact: true })).toBeVisible();
  await page.getByTestId("workbench-tab-trades").click();
  await expect(page.getByRole("cell", { name: "230.25 USD", exact: true })).toBeVisible();
  await page.getByTestId("workbench-tab-results").click();
  const chart = page.locator(".ds-backtest-equity-chart");
  await chart.scrollIntoViewIfNeeded();
  const box = await chart.boundingBox();
  await page.mouse.move(box!.x + box!.width / 2, box!.y + box!.height / 2);
  await expect(page.locator(".ds-backtest-chart-tooltip")).toContainText("+0.50%");
  await page.screenshot({ path: info.outputPath("backtest-result-us.png"), fullPage: true });
  await page.locator('[data-popover="settings"] > button').click();
  await page.locator('#backtest-popover-settings .ds-field', { hasText: '초기 자본' }).locator('input').fill("200000");
  await page.keyboard.press("Escape");
  // BT-01 keeps the stored result separate after editing the next run's inputs.
  await expect(page.getByTestId("backtest-result-header")).toHaveCount(0);
  await page.getByRole("button", { name: /^이전 실행 결과 보기/ }).click();
  await chart.scrollIntoViewIfNeeded();
  const after = await chart.boundingBox();
  await page.mouse.move(after!.x + after!.width / 2, after!.y + after!.height / 2);
  await expect(page.locator(".ds-backtest-chart-tooltip")).toContainText("+0.50%");
  await page.locator('[data-popover="stock"] > button').click();
  const market = page.locator("#backtest-market");
  await market.selectOption("us");
  // 엔진 출처 문구는 화면에서 제거됐다 — 시장 전환 뒤에도 옛 문구가 없어야 한다.
  await expect(page.getByText("시장·시간대 전용 엔진", { exact: true })).toHaveCount(0);
  const input = page.getByLabel("종목 검색", { exact: true });
  await input.fill("NONE");
  await expect(page.getByText("검색 결과가 없습니다. 종목명이나 코드를 확인해 주세요.")).toBeVisible();
  await input.fill("ERROR");
  await expect(page.getByText("종목을 검색하지 못했습니다. 잠시 후 다시 시도해 주세요.")).toBeVisible();
  await input.fill("AAPL");
  await expect(page.locator(".ds-backtest-stock-result")).toContainText("AAPL");
  await input.press("Enter");
  await expect(page.locator(".ds-backtest-stock-input .ds-badge").filter({ hasText: "AAPL" })).toBeVisible();
  await page.locator('[data-popover="strategy"] > button').click();
  await page.getByTestId("backtest-strategy-select").selectOption("qa");
  await page.locator('[data-popover="settings"] > button').click();
  await page.locator("#backtest-popover-settings select[required]").selectOption("kis_bankis");
  // 확정 종료일 조회는 오프라인에서 실패하므로(화면이 직접 선택을 안내) 기간을 직접 채운다.
  await page.locator('[data-popover="period"] > button').click();
  await page.locator('#backtest-popover-period input[type="date"]').nth(0).fill("2026-10-01");
  await page.locator('#backtest-popover-period input[type="date"]').nth(1).fill("2026-10-25");
  await expect(page.getByTestId("backtest-run-button")).toBeEnabled();
  await page.locator('#backtest-popover-period input[type="date"]').nth(0).fill("2026-10-25");
  await page.locator('#backtest-popover-period input[type="date"]').nth(1).fill("2026-10-01");
  await expect(page.getByText("시작일은 종료일보다 늦을 수 없습니다.")).toBeVisible();
  await expect(page.getByTestId("backtest-run-button")).toBeDisabled();
  expect(warnings.filter(line => /width\(|height\(/.test(line))).toEqual([]);
  await page.screenshot({ path: info.outputPath("backtest-settings-us.png"), fullPage: true });
});

test("QA-B 수집 대상: 검색 0건 이후 성공·빈 목록 페이지", async ({ page }, info) => {
  await page.route("**/api/collection-targets/**", route => {
    const path = new URL(route.request().url()).pathname;
    if (path.endsWith("/data") || path.endsWith("/trash")) return route.fulfill(json({ total: 0, items: [] }));
    return route.fulfill(json({ targets: { version: 1, mode: "list", symbols: [], updated_at: "2026-10-25T00:00:00Z" }, progress: { symbols: [] } }));
  });
  await page.route("**/api/symbols/search?**", route => route.fulfill(json({ items: new URL(route.request().url()).searchParams.get("q") === "삼성" ? [{ code: "005930", name: "삼성전자" }] : [] })));
  await page.goto(`${gateway}/backtest/collection-targets`);
  await page.getByLabel("수집 종목 검색").fill("NONE");
  await expect(page.getByText("검색 결과가 없습니다. 종목명이나 코드를 확인해 주세요.")).toBeVisible();
  await page.getByLabel("수집 종목 검색").fill("삼성");
  const resultsBox = page.getByRole("listbox", { name: "종목 검색 결과" });
  await expect(resultsBox).toContainText("005930");
  await expect(resultsBox).toContainText("삼성전자");
  await expect(page.getByText("검색 결과가 없습니다. 종목명이나 코드를 확인해 주세요.")).toHaveCount(0);
  await page.screenshot({ path: info.outputPath("collection-targets.png"), fullPage: true });
  await page.getByRole("tab", { name: "저장 공간", exact: true }).click();
  await expect(page.getByText("저장된 데이터가 없어요.", { exact: true })).toBeVisible();
  await expect(page.getByText(/1부터/)).toHaveCount(0);
});

test("QA-B 캔들: unavailable·조회 실패·410 첫 페이지 갱신 안내", async ({ page }, info) => {
  const now = new Date().toISOString();
  const block = { authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York", availability: "unavailable", reason: "projection_unavailable", snapshot_id: null, observed_at: null, source_updated_at: null, target: null, coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null, total: null, processed_count: null, blocker_count: null, processing_rate_percent: null, coverage_rate_percent: null, projection_age_ms: null, projection_stale: true, target_freshness: "not_evaluated", evidence_level: "checkpoint_reported", current_store_verification: "not_performed" };
  await page.route("**/api/candles/ingestion/summary", route => route.fulfill(json({ schema_version: 3, ingestion_observability: { schema_version: 1, ectl: { status: "unavailable" }, kr_incremental: { status: "unavailable" }, us_incremental: block, us_period_incremental: block } })));
  await page.route("**/api/candles/ingestion/expected-coordinates?**", route => route.fulfill(json({ error: { code: "projection_timeout", availability: "unavailable" } }, 503)));
  let firstPages = 0;
  await page.route("**/api/candles/ingestion/requests?**", route => {
    if (new URL(route.request().url()).searchParams.has("cursor")) return route.fulfill(json({ error: { code: "snapshot_expired" } }, 410));
    firstPages++;
    return route.fulfill(json({ schema_version: 1, population: "retained_request_history", owner: "ectl", snapshot_id: "qa", observed_at: now, total: 2, returned_count: 1, next_cursor: "expired", rows: [{ row_id: "qa", request_id: "qa", key: { asset: "equity_kr", market: "krx", symbol: "005930", timeframe: "D" }, state: "completed", durable_rows_written: 1, request_source: "user_registration", source: "ls", attempt: 1, last_timestamp: null, created_at: now, updated_at: now, last_error_class: null, last_error_summary: null }] }));
  });
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await page.locator("details", { hasText: "시장·주기별 상세" }).locator("> summary").click();
  await page.getByRole("tab", { name: "종목별 보관 데이터 확인", exact: true }).click();
  await expect(page.getByText("조회 시간이 초과되었습니다. 잠시 후 새로고침해 주세요.")).toBeVisible();
  await expect(page.getByText("응답 형식 오류")).toHaveCount(0);
  await page.getByRole("tab", { name: "고급: 요청 처리 이력", exact: true }).click();
  await page.getByRole("button", { name: "다음 (20줄씩)", exact: true }).click();
  await expect(page.getByText("목록의 유효기간이 지나 최신 첫 페이지로 갱신했습니다.")).toBeVisible();
  expect(firstPages).toBe(2);
  await page.screenshot({ path: info.outputPath("candle-read-failure.png"), fullPage: true });
});


test("QA-B F1 한국어 진행·오류·파일 검증 사유와 상표", async ({ page }, info) => {
  await symbols(page);
  let failed = false;
  const message = "미국 주식 60분봉: AAPL은 지원하지 않습니다.";
  const progress = "전략 YAML을 확인했습니다: AAPL";
  await page.addInitScript(() => sessionStorage.setItem("backtest:active-job:v1", JSON.stringify({ jobId: "bt-f1", savedAt: Date.now() })));
  await page.route("**/api/backtest/bt-f1/status", route => route.fulfill(json({ success: true, data: { state: failed ? "failed" : "running", progress: 30, logs: [progress], error: failed ? message : undefined } })));
  await page.route("**/api/files/validate", route => route.fulfill(json({ success: true, data: { valid: false, errors: ["전략 YAML: risk.stop_loss 값을 확인하세요."] } })));
  await page.goto(`${gateway}/backtest/backtest`);
  await expect(page.getByText("MTD Backtest", { exact: true })).toHaveCount(2);
  await expect(page.getByText(progress, { exact: true })).toBeVisible();
  await page.screenshot({ path: info.outputPath("f1-korean-progress.png"), fullPage: true });
  failed = true;
  await expect(page.getByTestId("backtest-error-card").getByText(message, { exact: true })).toBeVisible();
  await page.locator('[data-popover="strategy"] > button').click();
  await page.getByLabel("전략 파일 선택").setInputFiles({ name: "invalid.yaml", mimeType: "text/yaml", buffer: Buffer.from("version: 1.2") });
  await expect(page.getByText("전략 YAML: risk.stop_loss 값을 확인하세요.", { exact: true })).toBeVisible();
  await page.screenshot({ path: info.outputPath("f1-korean-errors.png"), fullPage: true });
});
