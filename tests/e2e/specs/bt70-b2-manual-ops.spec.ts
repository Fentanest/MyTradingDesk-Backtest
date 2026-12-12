/**
 * BT #70 B2: 수동 백필·증분 갱신·미장 딥닝 공용 패널. 로컬 격리 next start + API mock 전용.
 * 무토큰 호출 0회, 토큰 후 상태 표시, 확인 대화상자 → 챌린지+POST 계약, 배경 폴링 무깜빡임.
 */
import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";

test.use({ serviceWorkers: "block", launchOptions: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH ? { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH } : {} });

const gateway = process.env.WEB_GATEWAY_URL!;
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const OPS = "**/api/system/ops/candle-ingestion/markets/**";

type Seen = { method: string; path: string; body: Record<string, unknown> | null }[];

async function mock(page: Page, opts: { failStatusAfter?: number } = {}) {
  const seen: Seen = [];
  // 페이지 본래 조회는 이 시험 대상이 아니다: 경계 오류로 끝낸다.
  for (const pattern of ["**/api/candles/ingestion/summary", "**/api/candles/ingestion/requests?**", "**/api/candles/ingestion/coordinates?**", "**/api/candles/ingestion/expected-coordinates?**"]) {
    await page.route(pattern, route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  }
  let statusCalls = 0;
  await page.route("**/api/system/ops/challenges", route => {
    const body = route.request().postDataJSON();
    seen.push({ method: "POST", path: "challenges", body });
    return route.fulfill(json({ challenge_id: "c-1", expires_at: "x", ttl_seconds: 60 }, 201));
  });
  await page.route(OPS, route => {
    const req = route.request();
    const path = new URL(req.url()).pathname.replace(/^.*candle-ingestion\/markets\//, "");
    seen.push({ method: req.method(), path, body: req.method() === "POST" ? req.postDataJSON() : null });
    if (req.method() === "GET") {
      statusCalls += 1;
      if (opts.failStatusAfter && statusCalls > opts.failStatusAfter) return route.fulfill(json({ error: { code: "manual_runs_status_unavailable", resumable: true } }, 503));
      const market = path.split("/")[0];
      return route.fulfill(json({ market, observed_at: "t", backfill: { running: true, done: 30, total: 120, errors: 1, current_key: `${market}:D` }, update: { running: false, done: 0, total: 0, errors: 0 } }));
    }
    return route.fulfill(json({ status: "success", request_id: "op-1", deduplicated: false, upstream: { status: "started" } }));
  });
  return seen;
}

async function gotoStore(page: Page) {
  await page.goto(`${gateway}/backtest/markets/candle-store`);
}

const panel = (page: Page) => page.getByRole("region", { name: "수동 백필·증분 갱신" });

test("BT #70 B2 무토큰은 호출 0회 + 안내, 버튼 비활성", async ({ page }) => {
  const seen = await mock(page);
  await gotoStore(page);
  await expect(panel(page)).toBeVisible();
  await expect(panel(page).getByText("운영자 토큰을 입력하면 수동 백필·증분 갱신 상태를 조회하고 실행할 수 있습니다.")).toBeVisible();
  await expect(panel(page).getByRole("button", { name: "증분 갱신 시작" })).toBeDisabled();
  await page.waitForTimeout(1000);
  expect(seen.length).toBe(0);
});

test("BT #70 B2 토큰 후 국장·미장 상태, 확인 → 챌린지+POST, 미장 딥닝", async ({ page }) => {
  const seen = await mock(page);
  await gotoStore(page);
  await page.getByLabel("운영자 토큰").fill("t".repeat(40));
  await expect(panel(page).getByText("30 / 120 (25%)").first()).toBeVisible();
  await expect(panel(page).getByRole("button", { name: "미장 1분봉 심도 딥닝 시작" })).toHaveCount(0);

  await panel(page).getByRole("button", { name: "증분 갱신 시작" }).click();
  await expect(page.getByRole("alertdialog")).toBeVisible();
  await page.getByRole("button", { name: "취소" }).click();
  expect(seen.filter(s => s.method === "POST").length).toBe(0);
  await panel(page).getByRole("button", { name: "증분 갱신 시작" }).click();
  await page.getByRole("button", { name: "확인하고 실행" }).click();
  await expect(panel(page).getByRole("status")).toContainText("접수");
  const kr = seen.filter(s => s.method === "POST");
  expect(kr[0].body).toMatchObject({ operation_class: "ingestion_manual_update", scope: { asset: "equity_kr" } });
  expect(kr[1].path).toBe("kr/update");
  expect(kr[1].body).toMatchObject({ challenge_id: "c-1", scope: { asset: "equity_kr" } });

  await panel(page).getByRole("tab", { name: "미국 주식" }).click();
  await expect(panel(page).getByText("us:D")).toBeVisible();
  await panel(page).getByRole("button", { name: "미장 1분봉 심도 딥닝 시작" }).click();
  await page.getByRole("button", { name: "확인하고 실행" }).click();
  await expect(panel(page).getByRole("status")).toContainText("심도 딥닝");
  const posts = seen.filter(s => s.method === "POST");
  expect(posts[2].body).toMatchObject({ operation_class: "ingestion_manual_deepen", scope: { asset: "equity_us" } });
  expect(posts[3].path).toBe("us/deepen");
});

test("BT #70 B2 배경 폴링 실패에도 기존 상태·안내가 지워지지 않는다", async ({ page }) => {
  await mock(page, { failStatusAfter: 1 });
  await gotoStore(page);
  await page.getByLabel("운영자 토큰").fill("t".repeat(40));
  await expect(panel(page).getByText("30 / 120 (25%)").first()).toBeVisible();
  await panel(page).getByRole("button", { name: "증분 갱신 시작" }).click();
  await page.getByRole("button", { name: "확인하고 실행" }).click();
  await expect(panel(page).getByRole("status")).toContainText("접수");
  // 다음 폴링(실행 직후 재시작 포함)이 503 이어도 오류는 별도 줄, 상태 카드와 안내는 유지.
  await expect(panel(page).getByRole("alert")).toBeVisible({ timeout: 15000 });
  await expect(panel(page).getByText("30 / 120 (25%)").first()).toBeVisible();
  await expect(panel(page).getByRole("status")).toContainText("접수");
});
