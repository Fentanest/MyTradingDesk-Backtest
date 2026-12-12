import { expect, test } from "../support/n13-offline";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080";
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const day = { estimated_seconds: 7000, pct_of_window: 38.9, fits_budget: true, max_symbols_in_budget: 25612 };
const minute = (ok: boolean, conservative: number) => ({ min_seconds: 20000, max_seconds: 30000, min_pct_of_window: 111.1, max_pct_of_window: 166.7, fits_budget_min: ok, fits_budget_max: ok, max_symbols_in_budget_conservative: conservative, max_symbols_in_budget_optimistic: conservative + 800 });
const projection = (market: "kr" | "us", ok: boolean, conservative: number) => ({
  non_sla_estimate: true, market,
  provider_label: market === "kr" ? "KIS 5 req/s 수집 예산(1m 조립)" : "LS g3204·g3203 (키당 1 req/s)",
  effective_daily_symbols: market === "us" ? 12407 : 2400, effective_minute_symbols: market === "us" ? 12407 : 2400,
  active_minute_periods: market === "us" ? ["1m", "3m", "5m", "15m", "30m", "60m", "120m"] : ["1m"],
  daily: { calls_per_symbol: 1, estimated_calls: 12407 }, minute: { min_calls: 1000, max_calls: 13000 },
  by_key_count: [1, 2].map(keys => ({ keys, daily: day, minute: minute(ok, conservative) })),
});

test("용량 추정 카드: 국장·미장 공용 렌더와 미장 예산 초과 경고", async ({ page }) => {
  await page.route("**/api/candles/provider-bad-rows/summary?**", route => route.fulfill(json({ schema_version: 2, unhandled_count: 0, approved_count: 0, resolved_count: 0 })));
  await page.route("**/api/collection-targets/**", async route => {
    const path = new URL(route.request().url()).pathname;
    const market = path.includes("/us") ? "us" : "kr";
    const doc = { mode: "all", symbols: [], version: 1, updated_at: "2026-10-24T00:00:00Z" };
    if (path.endsWith("progress")) return route.fulfill(json({ targets: doc, progress: { symbols: [] } }));
    if (path.endsWith("data")) return route.fulfill(json({ total: 0, items: [], data_observed_at: "2026-10-24T00:00:00Z" }));
    if (path.endsWith("trash")) return route.fulfill(json({ total: 0, items: [] }));
    await route.fulfill(json({
      targets: doc, effective_symbols: [{ code: "005930" }], observed_at: "2026-11-04T00:00:00Z", effective_minute_count: 1,
      minute_supported_periods: market === "us" ? ["1m", "3m", "5m", "15m", "30m", "60m", "120m"] : undefined,
      capacity_projection: market === "kr" ? projection("kr", true, 9850) : projection("us", false, 2845),
    }));
  });
  await page.goto(`${gateway}/backtest/collection-targets`);
  const card = page.getByTestId("capacity-projection");
  await expect(card).toContainText("예산 내");
  await expect(card).toContainText("KIS 5 req/s 수집 예산(1m 조립)");
  await expect(card).toContainText("비 SLA 추정");
  await page.getByRole("tab", { name: "미국 주식", exact: true }).click();
  await expect(card).toContainText("예산 초과");
  await expect(card).toContainText("LS g3204·g3203");
  await expect(card.getByRole("status")).toContainText("2,845종목");
  await expect(card.getByRole("status")).toContainText("지정 목록");
  await expect(card).toContainText("12,407종목");
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(1);
});
