/**
 * BT #11 (N15-R1-UI): 저장소 요약 카드·수집 현황 좁은 폭 텍스트 잘림·줄깨짐과
 * 360px 가로 넘침 회귀 시험. 로컬 격리 next start + API mock 전용.
 *
 * - 3열 통계 타일(100.0%·12,773·1,234)이 1440/901/601/360px 전 폭에서 한 줄,
 *   이웃 타일과 겹치지 않는다.
 * - <dt> 라벨(저장 확보율·목표 거래일·진행 상태·평균 속도)이 음절 중간에서
 *   깨지지 않는다.
 * - 문서·main·카드 가로 넘침이 <= 1px 이다(360px 페이지네이션 버튼 줄바꿈 포함).
 */
import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";

test.use({ serviceWorkers: "block", launchOptions: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH ? { executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH } : {} });

const gateway = process.env.WEB_GATEWAY_URL!;
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const now = "2026-12-09T01:00:00Z";

type Block = Record<string, unknown>;
const block = (authority: string, scope: string, unit: string, market_timezone: string | null, extra: Block = {}): Block => ({
  authority, scope, unit, market_timezone, snapshot_id: "s", observed_at: now, source_updated_at: now,
  availability: "available", reason: null, target: { target_date: "2026-12-08" },
  coverage_state: "reported_incomplete", coverage_complete: false, reported_coverage_complete: false,
  total: 500, processed_count: 480, processing_rate_percent: 96, coverage_rate_percent: 90,
  blocker_count: 0, projection_age_ms: 1, projection_stale: false,
  target_freshness: "not_evaluated", evidence_level: "checkpoint_reported", current_store_verification: "not_performed",
  ...extra,
});

// 국내 카드는 완료 기록 + 시작/종료가 있어 「평균 속도」 행까지 렌더된다.
// 미국 카드는 3열 타일이 100.0% / 12,773 / 1,234 가 되는 요약을 만든다.
const summaryBody = () => ({
  schema_version: 3,
  served_at: now,
  ingestion_observability: {
    schema_version: 1,
    served_at: now,
    ectl: { status: "unavailable" },
    kr_incremental: block("kr_update_checkpoint", "frozen_campaign", "planned_task", "Asia/Seoul", {
      coverage_state: "reported_complete", coverage_complete: true, reported_coverage_complete: true,
      total: 136477, processed_count: 136477, processing_rate_percent: 100, coverage_rate_percent: 100,
      blocker_count: 0, issue_counts: {},
      started_at: "2026-12-09T00:00:00Z", finished_at: "2026-12-09T00:30:00Z", stopped_reason: null, execution_settled: true,
    }),
    us_incremental: block("us_update_checkpoint", "frozen_run_with_retained_isolation", "planned_leg", "America/New_York", {
      total: 50000, processed_count: 50000, processing_rate_percent: 100,
      blocker_count: 1234, issue_counts: { ls_missing_outblock: 12773 },
    }),
    us_period_incremental: block("us_update_checkpoint", "frozen_run_with_retained_isolation", "planned_leg", "America/New_York", { issue_counts: {} }),
  },
});

async function mock(page: Page) {
  await page.route("**/api/candles/ingestion/summary", route => route.fulfill(json(summaryBody())));
  // 상세 목록은 경계 오류로 끝낸다. 시험 대상은 요약 카드와 페이지네이션 줄바꿈이며,
  // 상세 표는 error 상태에서도 버튼 행을 그대로 그린다(넘침 측정 대상).
  for (const pattern of ["**/api/candles/ingestion/requests?**", "**/api/candles/ingestion/coordinates?**", "**/api/candles/ingestion/expected-coordinates?**"]) {
    await page.route(pattern, route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  }
}

const cardByHeading = (page: Page, name: string) =>
  page.locator("article.ds-card").filter({ has: page.getByRole("heading", { name, exact: true }) });

// 배포에 따라 basePath(/backtest)가 있거나 없다. 404 면 한 번만 basePath 경로로 재시도한다.
async function gotoStore(page: Page) {
  await page.goto(`${gateway}/markets/candle-store`);
  if (await page.getByRole("heading", { name: "404" }).count()) {
    await page.goto(`${gateway}/backtest/markets/candle-store`);
  }
}

for (const width of [1440, 901, 601, 360]) {
  test(`BT #11 요약 카드·수집 현황 ${width}px 좁은 폭 잘림·넘침 없음`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 1000 });
    await mock(page);
    await gotoStore(page);

    await expect(page.getByRole("heading", { name: "국내 주식", exact: true })).toBeVisible();
    await expect(page.getByRole("heading", { name: "미국 주식", exact: true })).toBeVisible();
    const cards = page.locator("article.ds-card");
    await expect(cards).toHaveCount(4);

    // 1) 문서·main·카드 가로 넘침 <= 1px
    const overflow = await page.evaluate(() => {
      const doc = document.documentElement;
      const main = document.querySelector<HTMLElement>(".ds-backtester-main");
      return { doc: doc.scrollWidth - doc.clientWidth, main: main ? main.scrollWidth - main.clientWidth : 0 };
    });
    expect(overflow.doc, "documentElement 가로 넘침").toBeLessThanOrEqual(1);
    expect(overflow.main, ".ds-backtester-main 가로 넘침").toBeLessThanOrEqual(1);

    const cardOverflow = await cards.evaluateAll(els => els.map(el => el.scrollWidth - el.clientWidth));
    for (const delta of cardOverflow) expect(delta, "카드 가로 넘침").toBeLessThanOrEqual(1);

    // 2) 미국 카드 3열 타일: 100.0% / 12,773 / 1,234 — 전부 한 줄, 같은 행, 겹침 없음
    const tiles = cardByHeading(page, "미국 주식").locator(".ing-obs-tiles .ds-stat-value");
    await expect(tiles).toHaveCount(3);
    const tileMetrics = await tiles.evaluateAll(els => els.map(el => {
      const range = document.createRange();
      range.selectNodeContents(el);
      const lines = new Set([...range.getClientRects()].map(rect => Math.round(rect.top))).size;
      const rect = el.getBoundingClientRect();
      return { text: el.textContent ?? "", lines, top: rect.top, left: rect.left, right: rect.right, height: rect.height };
    }));
    expect(tileMetrics.map(tile => tile.text)).toEqual(["100.0%", "12,773", "1,234"]);
    for (const tile of tileMetrics) {
      expect(tile.lines, `타일 ${tile.text} 줄 수`).toBe(1);
      expect(tile.height, `타일 ${tile.text} 높이`).toBeLessThanOrEqual(28);
    }
    expect(new Set(tileMetrics.map(tile => Math.round(tile.top))).size, "3열 타일이 같은 행").toBe(1);
    for (let i = 1; i < tileMetrics.length; i += 1) {
      expect(tileMetrics[i - 1].right, "이웃 타일 겹침").toBeLessThanOrEqual(tileMetrics[i].left + 0.5);
    }

    // 3) 국내 카드 <dt> 라벨 음절 중간 깨짐 없음(1줄, 높이 <= 26px)
    const krCard = cardByHeading(page, "국내 주식");
    for (const label of ["저장 확보율", "목표 거래일", "진행 상태", "평균 속도"]) {
      const dt = krCard.locator("dt").filter({ hasText: label });
      await expect(dt, label).toHaveCount(1);
      const metric = await dt.evaluate(el => {
        const range = document.createRange();
        range.selectNodeContents(el);
        const lines = new Set([...range.getClientRects()].map(rect => Math.round(rect.top))).size;
        return { lines, height: el.getBoundingClientRect().height };
      });
      expect(metric.lines, `${label} 줄 수`).toBe(1);
      expect(metric.height, `${label} 높이`).toBeLessThanOrEqual(26);
    }

    // 4) 카드 헤더 h3 + 상태 배지: 카드 밖 잘림·같은 행 겹침 없음
    const headers = await cards.evaluateAll(els => els.map(card => {
      const h3 = card.querySelector("h3");
      const badge = card.querySelector(".ds-badge");
      const cardRect = card.getBoundingClientRect();
      const hRect = h3?.getBoundingClientRect();
      const bRect = badge?.getBoundingClientRect();
      return { cardRight: cardRect.right, hRight: hRect?.right ?? 0, hTop: hRect?.top ?? 0, bLeft: bRect?.left ?? 0, bRight: bRect?.right ?? 0, bTop: bRect?.top ?? 0 };
    }));
    for (const header of headers) {
      expect(header.hRight, "h3 카드 밖 잘림").toBeLessThanOrEqual(header.cardRight + 1);
      expect(header.bRight, "배지 카드 밖 잘림").toBeLessThanOrEqual(header.cardRight + 1);
      if (Math.abs(header.hTop - header.bTop) < 2) expect(header.hRight, "h3·배지 겹침").toBeLessThanOrEqual(header.bLeft + 0.5);
    }

    if (info.project.name === "desktop-chromium" && process.env.OBS_SHOT_DIR) {
      await page.evaluate(() => document.documentElement.removeAttribute("data-theme"));
      await page.screenshot({ path: `${process.env.OBS_SHOT_DIR}/bt-b11-cards-${width}.png`, fullPage: true });
    }
  });
}
