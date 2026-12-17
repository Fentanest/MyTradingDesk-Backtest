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

async function mock(page: Page, marketError: (market: string) => string, postStatus = "started") {
  let poll = 0;
  for (const pattern of ["**/api/candles/ingestion/summary", "**/api/candles/ingestion/requests?**", "**/api/candles/ingestion/coordinates?**", "**/api/candles/ingestion/expected-coordinates?**"]) {
    await page.route(pattern, route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  }
  await page.route("**/api/system/ops/challenges", route => route.fulfill(json({ challenge_id: "c-1", expires_at: "x", ttl_seconds: 60 }, 201)));
  await page.route("**/api/system/ops/candle-ingestion/collectors/status", route => route.fulfill(json({ paused: false, drained: false, maintenance: false, observed_at: "2026-12-16T01:00:00Z" })));
  await page.route("**/api/system/ops/candle-ingestion/markets/**", route => {
    if (route.request().method() !== "GET") return route.fulfill(json({ status: "success", request_id: "op-1", deduplicated: false, upstream: { status: postStatus } }));
    poll += 1;
    const market = new URL(route.request().url()).pathname.replace(/^.*candle-ingestion\/markets\//, "").split("/")[0];
    const backfill = market === "us"
      ? {
        running: false, mode: "backfill", total: 50, done: 10, errors: 1, current: "us:AAPL:D", periods: ["D"], symbols: 25,
        budget_max: null, budget_left: null, deprecated_call_guard: false, started_at: "2026-12-16T00:50:00Z",
        updated_at: "2026-12-16T00:59:00Z", finished_at: null, truncated: {}, deepen_past_edate_supported: null,
        deepen_note: "", deepen_edate_ignored: {}, deepen_bottomed: {}, deepen_partial_day: [],
        last_error: marketError(market), stopped_because: "",
      }
      : {
        running: false, done: 30, total: 120, errors: 1, current: "krx:005930:D", updated_at: "2026-12-16T00:59:00Z",
        last_error: marketError(market),
        startup_retry_pending: true, startup_retry_attempts: 2, startup_retry_next_at: "2026-12-16T01:05:00Z",
      };
    return route.fulfill(json({
      market,
      observed_at: `2026-12-16T01:00:${String(poll % 60).padStart(2, "0")}Z`,
      backfill,
      update: market === "us"
        ? { running: false, done: 0, total: 0, errors: 0 }
        : { running: false, done: 0, total: 0, errors: 0, last_error: "collector: collectors_paused_or_maintenance" },
    }));
  });
  return () => poll;
}

const readCardText = (page: Page) => page.evaluate(() => {
  const section = document.querySelector('section[aria-label="수동 백필·증분 갱신"]');
  if (!section) return "(panel absent)";
  const card = [...section.querySelectorAll(".ds-card")].find(element => (element.textContent ?? "").includes("백필"));
  return card?.textContent ?? "(card absent)";
});

test("BT #161 실패 사유·재시도 상태·다시 받기 링크를 표시하고 폴링에도 문구가 고정된다", async ({ page }, info) => {
  const polls = await mock(page, market => market === "us"
    ? "credential_unavailable: no_ls_credentials"
    : "krx:005930:D: basis_mismatch: scale mismatch");
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await page.getByLabel("운영자 토큰").fill("t".repeat(40));
  const card = panel(page).locator(".ds-card").filter({ hasText: "백필" }).first();
  await expect(card).toContainText("실패 사유: 기존 봉과 새 공급자 봉의 가격 기준이 달라 저장을 보류했습니다. (원문: krx:005930:D: basis_mismatch: scale mismatch)");
  await expect(card).toContainText("자동 재시도 상태: 대기 · 시도 2회 · 다음 시각 2026-12-16 10:05:00 KST");
  await expect(card).toContainText("다시 받기 필요");
  const link = card.getByRole("link", { name: "다시 받기" });
  expect(await link.getAttribute("href")).toBe("/backtest/markets/candle-reimport?venue=krx&period=D&code=005930");
  const updateCard = panel(page).locator(".ds-card").filter({ hasText: "증분 갱신" }).first();
  await expect(updateCard).toContainText("실패 사유: 수집 일시 정지 또는 점검 중입니다. (원문: collector: collectors_paused_or_maintenance)");
  await expect(updateCard).toContainText("다음 예약 실행에서 다시 시도합니다. 계속 실패하면 수집기 상태를 확인해 주세요.");
  await expect(updateCard).not.toContainText("자동 재시도하지 않습니다");

  if (shotDir) {
    fs.mkdirSync(shotDir, { recursive: true });
    await panel(page).screenshot({ path: `${shotDir}/bt161-panel-before-${info.project.name}.png` });
    await panel(page).scrollIntoViewIfNeeded();
    await page.screenshot({ path: `${shotDir}/bt161-viewport-before-${info.project.name}.png` });
  }
  const samples: string[] = [];
  const pollsAtStart = polls();
  const started = Date.now();
  while (Date.now() - started < 11000) {
    samples.push(await readCardText(page));
    await page.waitForTimeout(500);
  }
  const pollsInWindow = polls() - pollsAtStart;
  if (shotDir) fs.writeFileSync(`${shotDir}/bt161-flicker-samples-${info.project.name}.json`, `${JSON.stringify({ pollsAtStart, pollsInWindow, totalPolls: polls(), samples }, null, 2)}\n`);
  expect(pollsInWindow).toBeGreaterThanOrEqual(2);
  expect(new Set(samples).size, `문구 기록: ${JSON.stringify(samples.slice(0, 4))}`).toBe(1);
  expect(samples.every(sample => sample.includes("실패 사유: 기존 봉과 새 공급자 봉의 가격 기준이 달라 저장을 보류했습니다. (원문: krx:005930:D: basis_mismatch: scale mismatch)"))).toBe(true);
  expect(samples.every(sample => sample.includes("다음 시각 2026-12-16 10:05:00 KST"))).toBe(true);
  if (shotDir) await panel(page).screenshot({ path: `${shotDir}/bt161-panel-after-${info.project.name}.png` });

  await panel(page).getByRole("tab", { name: "미국 주식" }).click();
  const usCard = panel(page).locator(".ds-card").filter({ hasText: "백필" }).first();
  await expect(usCard).toContainText("실패 사유: 수집에 사용할 증권사 인증 정보를 확인하지 못했습니다. (원문: credential_unavailable: no_ls_credentials)");
  await expect(usCard).toContainText("자동 재시도하지 않습니다. 원인을 확인한 뒤 다시 시작해 주세요.");
  await expect(usCard).not.toContainText("자동 재시도 상태");
  await expect(usCard.getByRole("link", { name: "다시 받기" })).toHaveCount(0);
  if (shotDir) await panel(page).screenshot({ path: `${shotDir}/bt161-us-${info.project.name}.png` });
});

test("BT #161 게이트 거절 status 를 이미 실행 중과 다르게 안내한다", async ({ page }) => {
  await mock(page, market => market === "us" ? "credential_unavailable: no_ls_credentials" : "runtime_write: GenerationBusy: parser occupied", "collectors_paused");
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await page.getByLabel("운영자 토큰").fill("t".repeat(40));
  await expect(panel(page)).toBeVisible();
  await panel(page).getByRole("button", { name: "백필 시작" }).click();
  await page.getByRole("button", { name: "확인하고 실행" }).click();
  await expect(panel(page).getByRole("status")).toContainText("수집 일시 정지 또는 점검 중이라 시작하지 않았습니다.");
  await expect(panel(page).getByRole("status")).not.toContainText("이미 실행 중입니다.");
});
