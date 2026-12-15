import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";

const gateway = process.env.WEB_GATEWAY_URL!;
const shotDir = process.env.BT150_SHOT_DIR;
test.use({
  serviceWorkers: "block",
  launchOptions: process.env.BT150_CHROMIUM_EXECUTABLE ? { executablePath: process.env.BT150_CHROMIUM_EXECUTABLE } : {},
});
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const now = "2026-12-15T01:00:00Z";
const block = (over: Record<string, unknown>) => ({
  authority: "kr_update_checkpoint", scope: "frozen_campaign", unit: "planned_task", market_timezone: "Asia/Seoul",
  availability: "available", reason: null, snapshot_id: "s", observed_at: now, source_updated_at: now,
  target: { target_date: "2026-12-12" }, coverage_state: "reported_incomplete", coverage_complete: false,
  reported_coverage_complete: false, total: 500, processed_count: 480, blocker_count: 0,
  processing_rate_percent: 96, coverage_rate_percent: 90, projection_age_ms: 1, projection_stale: false,
  target_freshness: "not_evaluated", evidence_level: "checkpoint_reported", current_store_verification: "not_performed",
  ...over,
});
const uk = { authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York" };
const item = (over: Record<string, unknown>) => ({
  market: "kr", venue: "krx", symbol: "005930", period: "D",
  detected_at: "2026-12-15T01:00:00Z", issue_kind: "kis_scale_mismatch",
  reference_bucket: "2026-12-12", ratio: 0.5, receiving: false, ...over,
});
const summary = (items: unknown[], over: Record<string, unknown> = {}) => json({
  schema_version: 3,
  ingestion_observability: {
    schema_version: 1, ectl: { status: "unavailable" },
    kr_incremental: block({ issue_counts: { kis_scale_mismatch: 2 } }),
    us_incremental: block({ ...uk, issue_counts: { kis_scale_mismatch: 1 } }),
    us_period_incremental: block({ ...uk, issue_counts: {} }),
  },
  basis_changes: { schema_version: 1, total: items.length, truncated: false, items, ...over },
});

async function baseMock(page: Page, summaryRoute: (route: any, index: number) => unknown) {
  let count = 0;
  await page.route("**/api/candles/ingestion/summary", route => {
    count += 1;
    return route.fulfill(summaryRoute(route, count) as any);
  });
  await page.route("**/api/candles/ingestion/coordinates?**", route => {
    const q = new URL(route.request().url()).searchParams;
    return route.fulfill(json({ schema_version: 1, population: "retained_coordinate_states", owner: q.get("owner"), snapshot_id: "snap", observed_at: now, total: 0, returned_count: 0, next_cursor: null, rows: [] }));
  });
  await page.route("**/api/candles/ingestion/requests?**", route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  await page.route("**/api/candles/ingestion/expected-coordinates?**", route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  await page.route("**/api/candles/provider-bad-rows/summary**", route => route.fulfill(json({ error: "fixture_unavailable" }, 503)));
  return () => count;
}
const panel = (page: Page) => page.locator("#basis-changes");

test("BT #150 목록 노출·다시 받기 링크(주기별 family)·다시 받는 중 표시·외 N건", async ({ page }) => {
  const items = [
    item({ auto_reimport: null }),
    item({ symbol: "000660", period: "W", reference_bucket: "2026-W49", ratio: 0.25 }),
    item({ market: "us", venue: "us", symbol: "AAPL", period: "D", detected_at: "2026-12-15T02:00:00Z", receiving: true }),
  ];
  await baseMock(page, () => summary(items, { total: 102, truncated: true }));
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(panel(page).getByRole("heading", { name: "소급 변경 감지 — 다시 받기 필요" })).toBeVisible();
  await expect(panel(page)).toContainText("감지 102건 · 외 99건");
  await expect(panel(page).locator("tbody tr")).toHaveCount(3);
  await expect(panel(page)).toContainText("겹친 봉 2026-12-12 · 새/옛 가격 비율 0.50배");
  await expect(panel(page)).toContainText("다시 받는 중");
  await expect(panel(page).locator("tbody tr").nth(2).getByRole("link", { name: "다시 받기" })).toHaveCount(0);
  const dLink = panel(page).locator("tbody tr").nth(0).getByRole("link", { name: "다시 받기" });
  const wLink = panel(page).locator("tbody tr").nth(1).getByRole("link", { name: "다시 받기" });
  expect(await dLink.getAttribute("href")).toContain("venue=krx");
  expect(await dLink.getAttribute("href")).toContain("period=D");
  expect(await dLink.getAttribute("href")).toContain("code=005930");
  expect(await wLink.getAttribute("href")).toContain("period=W");
  await dLink.click();
  await expect(page).toHaveURL(/\/markets\/candle-reimport\?/);
  await expect(page.getByRole("heading", { name: "이력 다시 적재", exact: true })).toBeVisible();
  await expect(page.getByLabel("재적재 시장")).toHaveValue("kr");
  await expect(page.getByLabel("재적재 거래소")).toHaveValue("krx");
  await expect(page.getByLabel("재적재 봉 주기")).toHaveValue("D");
  await expect(page.getByLabel("재적재 종목 코드")).toHaveValue("005930");
});

test("BT #150 깜빡임 금지: 0.5초 간격 문구 기록·배경 갱신 2회 이상·해소 후 목록 제거", async ({ page }, info) => {
  let cleared = false;
  let variant = 0;
  const stateItems = () => [
    item({ market: "us", venue: "us", symbol: "C00", auto_reimport: "reimporting" }),
    item({ market: "us", venue: "us", symbol: "C01", auto_reimport: "failed" }),
    item({ symbol: "000660", period: "M", auto_reimport: null }),
    item({ market: "us", venue: "us", symbol: "AAPL", receiving: true }),
  ];
  const requests = await baseMock(page, () => {
    variant += 1;
    const items = cleared ? [] : stateItems();
    return summary(items, { total: items.length, truncated: false });
  });
  // 응답 본문을 폴마다 다른 volatile 값으로 보내되 basis_changes 는 동일하게 유지한다.
  await page.unroute("**/api/candles/ingestion/summary");
  let poll = 0;
  await page.route("**/api/candles/ingestion/summary", route => {
    poll += 1;
    const items = cleared ? [] : stateItems();
    return route.fulfill(json({
      schema_version: 3,
      ingestion_observability: {
        schema_version: 1, ectl: { status: "unavailable" },
        kr_incremental: block({
          observed_at: `2026-12-15T01:00:${String(poll % 60).padStart(2, "0")}Z`,
          projection_age_ms: poll,
          issue_counts: { kis_scale_mismatch: items.length },
        }),
        us_incremental: block({ ...uk, projection_age_ms: poll, issue_counts: {} }),
        us_period_incremental: block({ ...uk, projection_age_ms: poll, issue_counts: {} }),
      },
      basis_changes: {
        schema_version: 1, total: items.length, truncated: false, items,
        ...(cleared ? {} : { error: "basis_reimport_queue_unreadable" }),
      },
    }));
  });
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  const rows = panel(page).locator("tbody tr");
  await expect(rows).toHaveCount(4);
  await expect(rows.nth(0)).toContainText("자동 다시 받는 중");
  await expect(rows.nth(0).getByRole("link", { name: "다시 받기" })).toHaveCount(0);
  await expect(rows.nth(1)).toContainText("자동 다시 받기 실패");
  await expect(rows.nth(1).getByRole("link", { name: "다시 받기" })).toHaveCount(1);
  await expect(rows.nth(2).getByRole("link", { name: "다시 받기" })).toHaveCount(1);
  await expect(rows.nth(3)).toContainText("다시 받는 중");
  await expect(rows.nth(3).getByRole("link", { name: "다시 받기" })).toHaveCount(0);
  await expect(panel(page)).toContainText("자동 다시 받기 큐를 읽지 못했습니다. 지금은 관리자 다시 받기만 사용할 수 있습니다.");
  const samples: string[] = [];
  const started = Date.now();
  while (Date.now() - started < 11000) {
    samples.push(await panel(page).innerText());
    if (poll === 1 && shotDir) await page.screenshot({ path: `${shotDir}/bt150-flicker-before-${info.project.name}.png`, fullPage: true });
    await page.waitForTimeout(500);
  }
  expect(poll).toBeGreaterThanOrEqual(3);
  expect(new Set(samples).size, `문구 기록: ${JSON.stringify(samples.slice(0, 4))}`).toBe(1);
  expect(samples.every(sample => sample.includes("자동 다시 받기 큐를 읽지 못했습니다."))).toBe(true);
  if (shotDir) await page.screenshot({ path: `${shotDir}/bt150-flicker-after-${info.project.name}.png`, fullPage: true });
  cleared = true;
  await expect(panel(page)).toContainText("현재 다시 받기 필요한 소급 변경이 없습니다.", { timeout: 8000 });
  await expect(panel(page).locator("tbody tr")).toHaveCount(0);
  if (shotDir) await page.screenshot({ path: `${shotDir}/bt150-cleared-${info.project.name}.png`, fullPage: true });
});
