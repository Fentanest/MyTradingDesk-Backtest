import { expect, test, type Page } from "@playwright/test";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:8080";

async function expectNoPageOverflow(page: Page) {
  await expect
    .poll(() =>
      page.evaluate(() => {
        const elements = [
          document.documentElement,
          document.body,
          document.querySelector(".ds-board-content"),
        ].filter((element): element is HTMLElement => element instanceof HTMLElement);
        return Math.max(...elements.map((element) => element.scrollWidth - element.clientWidth));
      }),
    )
    .toBeLessThanOrEqual(1);
}

test.describe("정식 보드 모바일 재설계", () => {
  test.beforeEach(async ({ isMobile }) => {
    test.skip(!isMobile, "모바일 보드 계약은 모바일 프로젝트에서만 검증한다.");
  });

  test("workspace만 basePath 상대 manifest와 설치 아이콘을 노출한다", async ({ page }) => {
    await page.goto(`${gateway}/trading/builder`, { waitUntil: "domcontentloaded" });
    const manifestLink = page.locator('link[rel="manifest"]');
    await expect(manifestLink).toHaveAttribute("href", "/trading/manifest.webmanifest");
    await expect(page.locator('link[rel="apple-touch-icon"]')).toHaveAttribute(
      "href",
      "/trading/apple-touch-icon.png",
    );

    const manifestResponse = await page.request.get(`${gateway}/trading/manifest.webmanifest`);
    expect(manifestResponse.status()).toBe(200);
    const manifest = await manifestResponse.json();
    expect(manifest.start_url).toBe("./builder");
    expect(manifest.display).toBe("standalone");
    expect(manifest.short_name).toBe("MTD");
    expect(manifest.icons).toHaveLength(2);
    expect(await page.evaluate(async () => (await navigator.serviceWorker.getRegistrations()).length)).toBe(0);


  });

  test("지수 워크벤치는 도구를 접고 확대 중 내비와 배경 스크롤을 잠근다", async ({ page }) => {
    await page.goto(`${gateway}/trading/markets/indices`, { waitUntil: "domcontentloaded" });
    await expect(page.locator(".ds-topbar-title")).toHaveText("지수");
    await expect(page.locator(".ds-indices-workbench-grid.has-panel")).toHaveCSS("grid-template-columns", /.+/);
    const chartBox = await page.locator(".ds-indices-chart").boundingBox();
    expect(chartBox?.height).toBe(360);
    const chartBoxView = await page.locator(".ds-indices-chart").boundingBox();
    const panelBox = await page.locator(".ds-indices-side-panel").boundingBox();
    expect(panelBox && chartBoxView && panelBox.y >= chartBoxView.y + chartBoxView.height - 1).toBeTruthy();

    const secondaryTools = page.locator("#indices-secondary-tools");
    await expect(secondaryTools).toBeHidden();
    await page.getByRole("button", { name: "도구", exact: true }).click();
    await expect(secondaryTools).toBeVisible();

    await page.getByRole("button", { name: "확대", exact: true }).click();
    const expanded = page.locator(".ds-indices-chart-shell.is-expanded");
    await expect(expanded).toHaveCSS("position", "fixed");
    await expect(expanded).toHaveCSS("z-index", "140");
    await expect(page.locator("body")).toHaveCSS("overflow", "hidden");
    await expect(page.getByRole("navigation", { name: "전역 주요 화면" })).toBeHidden();

    await page.getByRole("button", { name: "축소", exact: true }).click();
    await expect(page.locator("body")).not.toHaveCSS("overflow", "hidden");
    await expect(page.getByRole("navigation", { name: "전역 주요 화면" })).toBeVisible();
    await expectNoPageOverflow(page);
  });

  test("전역 registry 레일은 6개 화면을 보이고 링크 이동에 시트 히스토리를 만들지 않는다", async ({ page }) => {
    await page.goto(`${gateway}/trading/markets/indices`, {
      waitUntil: "domcontentloaded",
    });
    const nav = page.getByRole("navigation", { name: "전역 주요 화면" });
    await expect(nav.locator("[data-nav-id]")).toHaveCount(6);
    await nav.getByRole("link", { name: "전략 빌더", exact: true }).click();
    await expect(page).toHaveURL(`${gateway}/trading/builder`);
    await page.goBack();
    await expect(page).toHaveURL(`${gateway}/trading/markets/indices`);
    await expect
      .poll(() =>
        page.evaluate(
          () => history.state?.__mytradingdeskSheet as string | undefined,
        ),
      )
      .toBeUndefined();
  });

  for (const [path, title] of [
    ["/trading/builder", "전략 빌더"],
  ] as const) {
    test(`${title} 보드가 registry 레일과 독립 스크롤을 유지한다`, async ({ page }) => {
      await page.goto(`${gateway}${path}`, { waitUntil: "domcontentloaded" });
      await expect(page.locator(".ds-topbar-title")).toHaveText(title);
      await expect(page.getByRole("navigation", { name: "전역 주요 화면" })).toBeVisible();
      await expect(page.locator(".ds-board-shell > .ds-sidebar")).toHaveCount(0);
      await expect(page.locator(".ds-mobile-nav")).toHaveCount(0);
      await expectNoPageOverflow(page);
    });
  }
});
