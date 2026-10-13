/**
 * F-4 deployed branding contract.
 *
 * One representative route per public frontend verifies the browser-owned
 * title and shell brand. Checking only source strings was rejected because a
 * stale flavor image could still serve the previous product name.
 * Broker feature labels are intentionally outside these app-brand selectors.
 */

import { expect, test } from "@playwright/test";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:8080";

const workspaceRoutes = [
  "/trading/builder",
] as const;

test.describe("F-4 MyTradingDesk 배포 브랜딩", () => {
  test.beforeEach(async ({ isMobile }) => {
    test.skip(Boolean(isMobile), "desktop과 동일한 metadata라 한 프로젝트에서 검증한다.");
  });

  test("전 프런트의 탭·헤더·manifest가 MTD 제품 계열을 사용한다", async ({
    page,
  }) => {
    for (const path of workspaceRoutes) {
      await page.goto(`${gateway}${path}`, { waitUntil: "domcontentloaded" });
      await expect(page).toHaveTitle("MyTradingDesk Workspace");
    }

    const manifestResponse = await page.request.get(
      `${gateway}/trading/manifest.webmanifest`,
    );
    expect(manifestResponse.status()).toBe(200);
    const manifest = await manifestResponse.json();
    expect(manifest).toMatchObject({
      name: "MyTradingDesk Workspace",
      short_name: "MTD",
    });

    await page.goto(`${gateway}/backtest/backtest`, {
      waitUntil: "domcontentloaded",
    });
    await expect(page).toHaveTitle("MyTradingDesk Backtest");
    await expect(page.getByText("MTD Backtest", { exact: true })).toHaveCount(2);
    await expect(page.locator("body")).not.toContainText(
      /KIS (?:Backtest|Strategy Builder|Trading Desk|Auto Trading)/,
    );
  });
});
