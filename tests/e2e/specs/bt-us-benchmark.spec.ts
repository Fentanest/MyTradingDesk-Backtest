import { readFileSync } from "node:fs";
import path from "node:path";
import { expect, test } from "../support/n13-offline";

// The result is exported by the Rust local-snapshot replay. No job is submitted.
// Default input: tracked fixture (real S&P 500 copy + 22 synthetic points, no secrets),
// SHA256 21f8b3e1c900b9cd4fd1480cf7c0f329344530c6ffa42a9c74e6f0be407cfb95, 3658 bytes.
const resultPath = process.env.BT_US_BENCHMARK_RESULT ?? path.resolve(__dirname, "../fixtures/bt-us-benchmark/local-result.json");
const gateway = process.env.WEB_GATEWAY_URL!;
const before = process.env.BT_US_BENCHMARK_BEFORE === "1";
const json = (body: unknown) => ({ contentType: "application/json", body: JSON.stringify(body) });

test("US benchmark local result: verified curve, legend and USD", async ({ page }, info) => {
  const result = JSON.parse(readFileSync(resultPath, "utf8"));
  expect(Object.keys(result.benchmark_curve)).toHaveLength(22);
  expect(result.benchmark).toMatchObject({ market: "us", id: "spx", currency: "USD", session: "regular" });
  await page.route("**/api/candles/provider-bad-rows/summary?**", route => route.fulfill({ status: 503, ...json({ error: "local_capture_not_available" }) }));
  await page.route("**/api/symbols/status", route => route.fulfill(json({ total_count: 0, needs_update: false })));
  await page.route("**/api/backtest/bt-us-benchmark-local/status", route => route.fulfill(json({ success: true, data: { state: "completed", progress: 100 } })));
  await page.route("**/api/backtest/bt-us-benchmark-local/result", route => route.fulfill(json({ success: true, data: result })));
  await page.addInitScript(() => sessionStorage.setItem("backtest:active-job:v1", JSON.stringify({ jobId: "bt-us-benchmark-local", savedAt: Date.now() })));
  await page.goto(`${gateway}/backtest/backtest`);
  const chart = page.locator(".ds-backtest-equity-chart");
  await expect(chart).toBeVisible();
  await chart.scrollIntoViewIfNeeded();
  const label = page.getByText("S&P 500", { exact: true });
  if (before) {
    await expect(page.getByText("비교 지수 미제공", { exact: true })).toBeVisible();
    await expect(label).toHaveCount(0);
  } else {
    await expect(label.first()).toBeVisible();
    await expect(chart.locator(".recharts-area-curve")).toHaveCount(2);
    await expect(page.getByText("비교 지수 미제공", { exact: true })).toHaveCount(0);
  }
  const box = (await chart.boundingBox())!;
  await page.mouse.move(box.x + box.width * 0.55, box.y + box.height * 0.45);
  const tooltip = page.locator(".ds-backtest-chart-tooltip");
  await expect(tooltip).toContainText("USD");
  if (!before) await expect(tooltip).toContainText("S&P 500");
  // Recharts draws Areas over 1.5 s; capture the complete 22-point curves.
  await page.waitForTimeout(1800);
  await page.screenshot({ path: info.outputPath(before ? "us-benchmark-before.png" : "us-benchmark-after.png"), fullPage: true });
});
