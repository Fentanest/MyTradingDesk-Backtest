import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";

// BT #70-B3: 국장·미장 공용 주기별 진행률·최장 깊이·백필 ETA 표. 모든 API 는 fixture 에서 끝난다.
const gateway = process.env.WEB_GATEWAY_URL!;
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const backfill = (over: Record<string, unknown>) => ({ running: false, done: 83, total: 43080, errors: 94, progress_percent: 0.2, started_at: "2026-12-12T00:00:00Z", updated_at: "2026-12-12T00:10:00Z", finished_at: null, rate_per_hour: null, eta_seconds: null, eta_status: "idle", ...over });
const row = (over: Record<string, unknown>) => ({ market: "kr", venue: "krx", timeframe: "D", target_count: 4308, stored_count: 322, remaining_count: 3986, progress_percent: 7.5, oldest_date: "1999-11-04", newest_date: "2026-12-11", ...over });
const payload = () => json({ schema_version: 1, observed_at: new Date().toISOString(), cached: false, markets: [
  { market: "kr", target_daily_symbols: 4308, target_minute_symbols: 4308, backfill: backfill({ eta_status: "paused" }), rows: [row({}), row({ timeframe: "1m", stored_count: 10, progress_percent: 0.2, oldest_date: "2025-03-02" })] },
  { market: "us", target_daily_symbols: 100, target_minute_symbols: 100, backfill: backfill({ running: true, eta_status: "running", eta_seconds: 5400, rate_per_hour: 120, done: 10, total: 110 }), rows: [row({ market: "us", venue: "us", timeframe: "5m", target_count: 100, stored_count: 40, remaining_count: 60, progress_percent: 40, oldest_date: "2024-06-03" })] },
] });

async function mock(page: Page) {
  const c = { progress: 0 };
  await page.route("**/api/candles/provider-bad-rows/summary**", route => route.fulfill(json({ error: "fixture" }, 503)));
  await page.route("**/api/candles/ingestion/summary", route => route.fulfill(json({ error: "fixture" }, 503)));
  await page.route("**/api/candles/ingestion/requests?**", route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  await page.route("**/api/candles/ingestion/expected-coordinates?**", route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  await page.route("**/api/candles/ingestion/timeframe-progress", route => { c.progress += 1; return route.fulfill(payload()); });
  return c;
}

test("BT70-B3 주기별 진행률: 깊이·ETA·백필 바·시장 필터", async ({ page }) => {
  await mock(page);
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  const kr = page.locator('[data-market-block="kr"]');
  const us = page.locator('[data-market-block="us"]');
  await expect(kr.getByText("1999-11-04")).toBeVisible();
  await expect(kr.getByTestId("backfill-kr")).toContainText("남은 시간 일시 정지");
  await expect(us.getByTestId("backfill-us")).toContainText("남은 시간 약 1시간 30분");
  await expect(us.getByText("2024-06-03")).toBeVisible();
  await expect(us.getByText("40.0%")).toBeVisible();

  await page.getByRole("region", { name: "주기별 수집 진행률" }).getByRole("button", { name: "미국 주식" }).click();
  await expect(kr).toHaveCount(0);
  await expect(us).toBeVisible();
  await page.getByRole("region", { name: "주기별 수집 진행률" }).getByRole("button", { name: "국내 주식" }).click();
  await expect(us).toHaveCount(0);
  await expect(kr).toBeVisible();
});

test("BT70-B3 배경 갱신·수동 새로고침 동안 표가 비지 않는다", async ({ page }) => {
  const c = await mock(page);
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(page.locator('[data-market-block="kr"]').getByText("1999-11-04")).toBeVisible();
  await page.evaluate(() => {
    const w = window as unknown as { __b3: { minBlocks: number }; __b3t: number };
    w.__b3 = { minBlocks: 99 };
    w.__b3t = window.setInterval(() => { w.__b3.minBlocks = Math.min(w.__b3.minBlocks, document.querySelectorAll("[data-market-block]").length); }, 20);
  });
  const before = c.progress;
  await page.getByRole("region", { name: "주기별 수집 진행률" }).getByRole("button", { name: "새로고침" }).click();
  await expect.poll(() => c.progress).toBeGreaterThan(before);
  await page.waitForTimeout(500);
  const min = await page.evaluate(() => { const w = window as unknown as { __b3: { minBlocks: number }; __b3t: number }; window.clearInterval(w.__b3t); return w.__b3.minBlocks; });
  expect(min).toBe(2);
});
