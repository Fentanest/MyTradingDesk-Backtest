import { mkdirSync } from "node:fs";
import path from "node:path";
import { expect, test, type Page } from "@playwright/test";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:8080";
const screenshotRoot = path.resolve(
  process.env.TRACK_F_SCREENSHOT_DIR ?? "test-results/track-f-navigation",
);

const routes = [
  { id: "market-indices", path: "/trading/markets/indices", label: "지수" },
  { id: "market-candle-store", path: "/trading/markets/candle-store", label: "캔들스토어" },
  { id: "system-status", path: "/trading/system/status", label: "시스템 현황" },
  { id: "settings", path: "/trading/settings", label: "수수료·세금 설정" },
  { id: "builder", path: "/trading/builder", label: "전략 빌더" },
  { id: "backtest", path: "/backtest/backtest", label: "백테스터" },
] as const;

async function expectRailOutsideContent(page: Page, isMobile: boolean) {
  const rail = page.getByTestId("global-nav-rail");
  const content = page.getByTestId("global-nav-content");
  const railBox = await rail.boundingBox();
  const contentBox = await content.boundingBox();
  expect(railBox).not.toBeNull();
  expect(contentBox).not.toBeNull();
  if (!railBox || !contentBox) return;

  if (isMobile) {
    expect(railBox.y + railBox.height).toBeLessThanOrEqual(contentBox.y + 1);
  } else {
    expect(railBox.x + railBox.width).toBeLessThanOrEqual(contentBox.x + 1);
  }
  await expect.poll(() => page.evaluate(() =>
    Math.max(
      document.documentElement.scrollWidth - document.documentElement.clientWidth,
      document.body.scrollWidth - document.body.clientWidth,
    ),
  )).toBeLessThanOrEqual(1);
}

test.describe("Track F 전역 네비 레일", () => {
  test.beforeEach(async ({ page }) => {
    await page.route("**/api/portfolio/pricing/settings*", (route) => route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ status: "success", data: { schema_version: 1, accounts: [], runtime_policy: { broker_projection_ttl_seconds: 30, quote_stale_seconds: 10, quote_future_skew_seconds: 5, projection_throttle_ms: 1000 }, pricing_revision: "navigation-fixture", writes_locked: false, warnings: [], rows: [] }, warnings: [] }) }));
    await page.route("**/api/markets/realtime/stream?*", (route) => route.abort());
  });

  for (const route of routes) {
    test(`${route.label} desktop/mobile 라우트가 레일과 비겹침 본문을 렌더한다`, async ({ page, isMobile }, testInfo) => {
      await page.goto(`${gateway}${route.path}`, { waitUntil: "domcontentloaded" });
      const rail = page.getByTestId("global-nav-rail");
      await expect(rail).toBeVisible();
      await expect(page.getByTestId("global-nav-content")).toBeVisible();
      await expect(rail.locator(`[data-nav-id="${route.id}"]`)).toHaveAttribute(
        "aria-current",
        "page",
      );
      if (isMobile) {
        await expect(rail.locator(`[data-nav-id="${route.id}"]`)).toBeInViewport();
      }
      await expectRailOutsideContent(page, Boolean(isMobile));

      mkdirSync(screenshotRoot, { recursive: true });
      await page.screenshot({
        path: path.join(screenshotRoot, `${testInfo.project.name}-${route.id}.png`),
        fullPage: false,
      });
    });
  }

});
