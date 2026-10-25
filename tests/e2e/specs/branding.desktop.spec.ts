/**
 * F-4 deployed branding contract.
 *
 * The one public frontend route verifies the browser-owned
 * title and shell brand. Checking only source strings was rejected because a
 * stale flavor image could still serve the previous product name.
 * Broker feature labels are intentionally outside these app-brand selectors.
 */

import { expect, test } from "@playwright/test";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080";

test.describe("F-4 MyTradingDesk 배포 브랜딩", () => {
  test.beforeEach(async ({ isMobile }) => {
    test.skip(Boolean(isMobile), "desktop과 동일한 metadata라 한 프로젝트에서 검증한다.");
  });

  test("백테스트 프런트의 탭·헤더가 MTD 제품 계열을 사용한다", async ({
    page,
  }) => {
    await page.goto(`${gateway}/backtest/backtest`, {
      waitUntil: "domcontentloaded",
    });
    await expect(page).toHaveTitle("MyTradingDesk Backtest");
    await expect(page.getByText("MyTradingDesk 백테스트", { exact: true })).toHaveCount(2);
    await expect(page.locator("body")).not.toContainText(
      /KIS (?:Backtest|Strategy Builder|Trading Desk|Auto Trading)/,
    );
  });
});
