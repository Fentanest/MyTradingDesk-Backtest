import type { Page } from "@playwright/test";
import { expect, test } from "../support/n13-offline";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080";

async function expectNoPageOverflow(page: Page) {
  await expect
    .poll(() =>
      page.evaluate(() => {
        const elements = [
          document.documentElement,
          document.body,
          document.querySelector(".ds-backtester-main"),
        ].filter((element): element is HTMLElement => element instanceof HTMLElement);
        return Math.max(...elements.map((element) => element.scrollWidth - element.clientWidth));
      }),
    )
    .toBeLessThanOrEqual(1);
}

test.describe("정식 백테스터 모바일 재설계", () => {
  test.beforeEach(async ({ isMobile }) => {
    test.skip(!isMobile, "모바일 백테스터 계약은 모바일 프로젝트에서만 검증한다.");
  });

  test("실행 바를 하단 서비스 탐색 위에 고정한다", async ({ page }) => {
    await page.goto(`${gateway}/backtest/backtest`, { waitUntil: "domcontentloaded" });
    const mobileNav = page.getByRole("navigation", { name: "모바일 주요 탐색" });
    await expect(mobileNav).toBeVisible();
    await expect(mobileNav).toHaveClass(/ds-m-nav/);
    await expect(mobileNav.locator(".ds-m-nav-item")).toHaveText(["전략", "백테스트", "종목", "데이터"]);
    await expect(mobileNav.getByRole("link", { name: "전략", exact: true })).toHaveAttribute("aria-current", "page");
    await mobileNav.getByRole("link", { name: "백테스트", exact: true }).click();
    await expect(mobileNav.getByRole("link", { name: "백테스트", exact: true })).toHaveAttribute("aria-current", "page");
    await expect(page.locator(".ds-backtester-sidebar")).toBeHidden();

    const runBar = page.locator(".ds-backtest-mobile-run-bar");
    await expect(runBar).toBeVisible();
    const runBox = await runBar.boundingBox();
    const navBox = await mobileNav.boundingBox();
    expect(runBox && navBox && runBox.y + runBox.height <= navBox.y).toBeTruthy();

    // BT-P2-F4: page.tsx의 모바일 실행 바는 인라인 설정으로 스크롤한다.
    // 폐기된 설정 열기/dialog 단계를 제거하고 현재 탐색·배치·overflow 계약을 보존한다.
    await expectNoPageOverflow(page);
  });

  test("모바일 분기는 900px, 밀도 분기는 600px 계약을 따른다", async ({ page }) => {
    await page.setViewportSize({ width: 920, height: 839 });
    await page.goto(`${gateway}/backtest/backtest`, { waitUntil: "domcontentloaded" });
    await expect(page.locator(".ds-backtester-sidebar")).toBeVisible();
    await expect(page.getByRole("navigation", { name: "모바일 주요 탐색" })).toBeHidden();

    await page.setViewportSize({ width: 880, height: 839 });
    await expect(page.locator(".ds-backtester-sidebar")).toBeHidden();
    await expect(page.getByRole("navigation", { name: "모바일 주요 탐색" })).toBeVisible();

    await page.setViewportSize({ width: 620, height: 839 });
    await expect(page.locator(".ds-backtest-page-head")).toHaveCSS("flex-direction", "row");
    await page.setViewportSize({ width: 590, height: 839 });
    await expect(page.locator(".ds-backtest-page-head")).toHaveCSS("flex-direction", "column");
  });
});
