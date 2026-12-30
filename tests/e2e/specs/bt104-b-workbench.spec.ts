import { readFileSync } from "node:fs";
import path from "node:path";
import { expect, test } from "../support/n13-offline";

const gateway = process.env.WEB_GATEWAY_URL!;
const json = (body: unknown) => ({ contentType: "application/json", body: JSON.stringify(body) });
const JOB = "bt-us-benchmark-local";
const base = JSON.parse(readFileSync(path.resolve(__dirname, "../fixtures/bt-us-benchmark/local-result.json"), "utf8"));
const trades = Array.from({ length: 250 }, (_, i) => ({
  ...base.trades[0], direction: i % 2 ? "Sell" : "Buy", time: `2026-10-${String(1 + (i % 28)).padStart(2, "0")}`, price: 200 + i,
}));
const result = {
  ...base, strategy_id: "dup-b", strategy_name: "동명 전략", trades, trades_count: trades.length,
  grid_search: {
    selection_metric: "net_profit_percent", selected_candidate: 1, selected_params: { period: 14 }, candidate_count: 1,
    max_parallelism: 1, cancellation_contract: "x", result_order: "candidate", candidates: [],
  },
};
const strategies = [
  { id: "dup-a", name: "동명 전략", category: "x", params: [{ name: "period", label: "잘못된 라벨" }] },
  { id: "dup-b", name: "동명 전략", category: "x", params: [{ name: "period", label: "올바른 라벨" }] },
];

test("BT104-B: 250건 거래 100건씩 페이지, 동명 전략 라벨, 비교·팩트시트", async ({ page }) => {
  await page.route("**/api/strategies", route => route.fulfill(json({ strategies })));
  await page.route("**/api/strategies/*/yaml", route => route.fulfill({ status: 404, ...json({ success: false }) }));
  await page.route("**/api/symbols/status", route => route.fulfill(json({ total_count: 0, needs_update: false })));
  await page.route(`**/api/backtest/${JOB}/status`, route => route.fulfill(json({ success: true, data: { state: "completed", progress: 100 } })));
  await page.route(`**/api/backtest/${JOB}/result`, route => route.fulfill(json({ success: true, data: result })));
  let compareBody: Record<string, string> | null = null;
  await page.route("**/api/backtest/compare", route => {
    compareBody = route.request().postDataJSON();
    return route.fulfill(json({ success: true, data: { schema_version: 1, assumptions: base.assumptions, left_run_id: base.run_id, right_run_id: "other-run", left_strategy: "a", right_strategy: "b", net_profit_percent_delta: 1.5, max_drawdown_pct_delta: 0.5, sharpe_delta: 0.25, trade_count_delta: 7 } }));
  });
  let factsheetHits = 0;
  await page.route(`**/api/backtest/${base.run_id}/factsheet.pdf`, route => { factsheetHits++; return route.fulfill({ contentType: "application/pdf", body: "%PDF-1.4\n%%EOF\n" }); });
  await page.addInitScript(id => sessionStorage.setItem("backtest:active-job:v1", JSON.stringify({ jobId: id, savedAt: Date.now() })), JOB);
  await page.goto(`${gateway}/backtest/backtest`);

  // grid_search: strategy_id 로 올바른 라벨 선택
  await expect(page.getByTestId("backtest-result-header")).toBeVisible();
  await page.locator("details", { hasText: "최적 설정 탐색 결과" }).locator("> summary").click();
  await expect(page.getByText(/선택 설정 올바른 라벨: 14/)).toBeVisible();
  await expect(page.getByText(/잘못된 라벨/)).toHaveCount(0);

  // 거래 표: 100건만 마운트, 다음 페이지는 101~200건
  await page.getByTestId("workbench-tab-trades").click();
  const section = page.getByTestId("backtest-trades-section");
  const tradesToggle = section.getByRole("button", { name: /거래 내역 \(250건\)/ });
  if ((await tradesToggle.getAttribute("aria-expanded")) !== "true") {
    await tradesToggle.click();
  }
  const rows = section.locator("tbody tr");
  await expect(rows).toHaveCount(100);
  await expect(section.getByText("페이지 1 / 3 (1~100 / 250건)")).toBeVisible();
  await section.getByRole("button", { name: "다음" }).click();
  await expect(rows).toHaveCount(100);
  await expect(section.getByText("페이지 2 / 3 (101~200 / 250건)")).toBeVisible();
  await section.getByRole("button", { name: "다음" }).click();
  await expect(rows).toHaveCount(50);
  await expect(section.getByRole("button", { name: "다음" })).toBeDisabled();

  // 비교 + 팩트시트
  await page.getByTestId("workbench-tab-results").click();
  await page.getByTestId("backtest-advanced-analysis").locator("> summary").click();
  const report = page.getByTestId("backtest-report-panel");
  await report.locator("details.ds-backtest-compare-manual > summary").click();
  await report.getByLabel("비교할 백테스트 실행 번호").fill("other-run");
  await report.getByRole("button", { name: "동일 조건 확인 후 비교" }).click();
  await expect(report.getByText("수익률 차이")).toBeVisible();
  expect(compareBody).toMatchObject({ left_job_id: base.run_id, right_job_id: "other-run" });
  const download = page.waitForEvent("download");
  await page.getByTestId("backtest-kpi-grid").getByRole("button", { name: "PDF" }).click();
  expect((await download).suggestedFilename()).toBe(`${base.run_id}-factsheet.pdf`);
  expect(factsheetHits).toBe(1);
});
