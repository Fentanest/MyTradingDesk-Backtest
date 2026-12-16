/** BT #161: 수동 백필·증분 갱신 실패 사유·자동 재시도 상태·다시 받기 필요 표시(API mock 전용). */
import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";
import fs from "node:fs";

const gateway = process.env.WEB_GATEWAY_URL!;
const shotDir = process.env.BT161_SHOT_DIR;
test.use({
  serviceWorkers: "block",
  launchOptions: process.env.BT161_CHROMIUM_EXECUTABLE ? { executablePath: process.env.BT161_CHROMIUM_EXECUTABLE } : {},
});

const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const panel = (page: Page) => page.getByRole("region", { name: "수동 백필·증분 갱신" });

async function mock(page: Page, marketError: (market: string) => string) {
  let poll = 0;
  for (const pattern of ["**/api/candles/ingestion/summary", "**/api/candles/ingestion/requests?**", "**/api/candles/ingestion/coordinates?**", "**/api/candles/ingestion/expected-coordinates?**"]) {
    await page.route(pattern, route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  }
  await page.route("**/api/system/ops/candle-ingestion/collectors/status", route => route.fulfill(json({ paused: false, drained: false, maintenance: false, observed_at: "2026-12-16T01:00:00Z" })));
  await page.route("**/api/system/ops/candle-ingestion/markets/**", route => {
    if (route.request().method() !== "GET") return route.fulfill(json({ status: "success", upstream: { status: "started" } }));
    poll += 1;
    const market = new URL(route.request().url()).pathname.replace(/^.*candle-ingestion\/markets\//, "").split("/")[0];
    return route.fulfill(json({
      market,
      observed_at: `2026-12-16T01:00:${String(poll % 60).padStart(2, "0")}Z`,
      backfill: {
        running: false, done: 30, total: 120, errors: 1, current: "krx:005930:D", updated_at: "2026-12-16T00:59:00Z",
        last_error: marketError(market),
        startup_retry_pending: true, startup_retry_attempts: 2, startup_retry_next_at: "2026-12-16T01:05:00Z",
      },
      update: { running: false, done: 0, total: 0, errors: 0 },
    }));
  });
  return () => poll;
}

test("BT #161 실패 사유·재시도 상태·다시 받기 링크를 표시하고 폴링에도 문구가 고정된다", async ({ page }, info) => {
  const polls = await mock(page, market => market === "us"
    ? "us:AAPL:D: basis_mismatch: scale mismatch"
    : "krx:005930:D: basis_mismatch: scale mismatch");
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await page.getByLabel("운영자 토큰").fill("t".repeat(40));
  const card = panel(page).locator(".ds-card").filter({ hasText: "백필" }).first();
  await expect(card).toContainText("실패 사유: 기존 봉과 새 공급자 봉의 가격 기준이 달라 저장을 보류했습니다.");
  await expect(card).toContainText("자동 재시도 상태: 대기 · 시도 2회 · 다음 시각 2026-12-16 10:05:00 KST");
  await expect(card).toContainText("다시 받기 필요");
  const link = card.getByRole("link", { name: "다시 받기" });
  expect(await link.getAttribute("href")).toBe("/backtest/markets/candle-reimport?venue=krx&period=D&code=005930");

  if (shotDir) {
    fs.mkdirSync(shotDir, { recursive: true });
    await page.screenshot({ path: `${shotDir}/bt161-before-${info.project.name}.png`, fullPage: true });
  }
  const samples: string[] = [];
  const started = Date.now();
  while (Date.now() - started < 11000) {
    samples.push(await card.innerText());
    await page.waitForTimeout(500);
  }
  if (shotDir) fs.writeFileSync(`${shotDir}/bt161-flicker-samples-${info.project.name}.json`, `${JSON.stringify({ polls: polls(), samples }, null, 2)}\n`);
  expect(polls()).toBeGreaterThanOrEqual(3);
  expect(new Set(samples).size, `문구 기록: ${JSON.stringify(samples.slice(0, 4))}`).toBe(1);
  expect(samples.every(sample => sample.includes("실패 사유: 기존 봉과 새 공급자 봉의 가격 기준이 달라 저장을 보류했습니다."))).toBe(true);
  expect(samples.every(sample => sample.includes("다음 시각 2026-12-16 10:05:00 KST"))).toBe(true);
  if (shotDir) await page.screenshot({ path: `${shotDir}/bt161-after-${info.project.name}.png`, fullPage: true });

  await panel(page).getByRole("tab", { name: "미국 주식" }).click();
  const usCard = panel(page).locator(".ds-card").filter({ hasText: "백필" }).first();
  await expect(usCard).toContainText("실패 사유: 기존 봉과 새 공급자 봉의 가격 기준이 달라 저장을 보류했습니다.");
  await expect(usCard).toContainText("자동 재시도 상태: 대기 · 시도 2회 · 다음 시각 2026-12-16 10:05:00 KST");
  expect(await usCard.getByRole("link", { name: "다시 받기" }).getAttribute("href")).toBe("/backtest/markets/candle-reimport?venue=us&period=D&code=AAPL");

  await panel(page).getByRole("tab", { name: "국내 주식" }).click();
  await expect(panel(page).locator(".ds-card").filter({ hasText: "백필" }).first().getByRole("link", { name: "다시 받기" })).toHaveAttribute("href", "/backtest/markets/candle-reimport?venue=krx&period=D&code=005930");
  if (shotDir) await page.screenshot({ path: `${shotDir}/bt161-us-${info.project.name}.png`, fullPage: true });
});
