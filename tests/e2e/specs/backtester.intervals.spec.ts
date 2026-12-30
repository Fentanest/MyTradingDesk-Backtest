import path from "node:path";
import { expect, test } from "../support/n13-offline";

// Reuse the installed browser when a local development capture specifies one.
if (process.env.BT_BROWSER_EXECUTABLE) {
  test.use({ launchOptions: { executablePath: process.env.BT_BROWSER_EXECUTABLE } });
}

test("시장·시간대 전환은 지원 간격을 유지하고 미지원 간격만 보정한다", async ({ page, isMobile }) => {
  test.skip(Boolean(isMobile), "1440 라이트 데스크톱 설정 흐름");
  await page.addInitScript(() => window.localStorage.setItem("ds-theme", "light"));
  await page.route("**/api/candles/provider-bad-rows/summary?**", route => route.fulfill({
    status: 503, json: { error: "interval_settings_fixture_unavailable" },
  }));
  await page.goto(`${process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080"}${process.env.BT_INTERVAL_PATH ?? "/backtest/backtest"}`);
  await page.waitForLoadState("networkidle");
  const openStock = async () => {
    if ((await page.locator("#backtest-popover-stock").count()) === 0) {
      await page.locator('[data-popover="stock"] > button').click();
    }
  };
  const openPeriod = async () => {
    if ((await page.locator("#backtest-popover-period").count()) === 0) {
      await page.locator('[data-popover="period"] > button').click();
    }
  };
  const market = page.locator("#backtest-market");
  const interval = page.locator("#backtest-interval");
  const all = ["1d", "1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m", "1w", "1mo", "1y"];
  const options = () => interval.locator("option").evaluateAll(nodes => nodes.map(node => (node as HTMLOptionElement).value));
  const capture = async (name: string) => {
    await openPeriod();
    await interval.scrollIntoViewIfNeeded();
    await page.screenshot({ path: path.join(process.env.N13_ARTIFACT_DIR ?? "/tmp/n13-step1-artifacts", `${name}.png`) });
  };
  await openPeriod();
  await expect.poll(options).toEqual(all);
  await capture("after-kr");
  await interval.selectOption("60m");
  await openStock();
  await market.selectOption("us");
  const session = page.locator("#backtest-us-session");
  await expect(session).toHaveValue("regular");
  await openPeriod();
  await expect(interval).toHaveValue("60m");
  await expect.poll(options).toEqual(all);
  await capture("after-us-regular-60m");
  await interval.selectOption("1w");
  await capture("after-us-regular-week");
  await openStock();
  await session.selectOption("premarket");
  await openPeriod();
  await expect(interval).toHaveValue("1w");
  await expect(page.getByText(/일·주·월·년봉은 정규장 자료/)).toBeVisible();
  await openStock();
  await session.selectOption("regular");
  await openPeriod();
  await interval.selectOption("240m");
  for (const selected of ["premarket", "daytime", "after"]) {
    await openStock();
    await session.selectOption(selected);
    await openPeriod();
    await expect(interval).toHaveValue("240m");
    await expect.poll(options).toEqual(all);
  }
  await capture("after-us-extended");
  await openStock();
  await market.selectOption("kr");
  const venue = page.locator("#backtest-venue");
  for (const selected of ["krx", "nxt", "unified"]) {
    await openStock();
    await venue.selectOption(selected);
    await openPeriod();
    await expect.poll(options).toEqual(all);
  }
  await openPeriod();
  await interval.selectOption("120m");
  await openStock();
  await market.selectOption("us"); // remembered after session supports every period too
  await expect(session).toHaveValue("after");
  await openPeriod();
  await expect(interval).toHaveValue("120m");
  await expect(page.getByText("60분 이상 간격은 지원하지 않습니다.", { exact: false })).toHaveCount(0);
});
