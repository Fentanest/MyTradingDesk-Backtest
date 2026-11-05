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
  const market = page.getByLabel("시장", { exact: true });
  const interval = page.getByLabel("캔들 간격", { exact: true });
  const all = ["1d", "1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m", "1w", "1mo", "1y"];
  const options = () => interval.locator("option").evaluateAll(nodes => nodes.map(node => (node as HTMLOptionElement).value));
  const capture = async (name: string) => {
    await interval.scrollIntoViewIfNeeded();
    await page.screenshot({ path: path.join(process.env.N13_ARTIFACT_DIR ?? "/tmp/n13-step1-artifacts", `${name}.png`) });
  };
  await expect.poll(options).toEqual(all);
  await capture("after-kr");
  await interval.selectOption("60m");
  await market.selectOption("us");
  const session = page.getByLabel("미국 거래 시간대 (미국 동부시간)", { exact: true });
  await expect(session).toHaveValue("regular");
  await expect(interval).toHaveValue("60m");
  await expect.poll(options).toEqual(all);
  await capture("after-us-regular-60m");
  await interval.selectOption("1w");
  await capture("after-us-regular-week");
  await session.selectOption("premarket");
  await expect(interval).toHaveValue("1w");
  await expect(page.getByText(/일·주·월·년봉은 정규장 자료/)).toBeVisible();
  await session.selectOption("regular");
  await interval.selectOption("240m");
  for (const selected of ["premarket", "daytime", "after"]) {
    await session.selectOption(selected);
    await expect(interval).toHaveValue("15m");
    await expect.poll(options).toEqual(all.filter(value => !["60m", "120m", "240m"].includes(value)));
  }
  await capture("after-us-extended");
  await market.selectOption("kr");
  const venue = page.getByLabel("거래소", { exact: true });
  for (const selected of ["krx", "nxt", "unified"]) {
    await venue.selectOption(selected);
    await expect.poll(options).toEqual(all);
  }
  await interval.selectOption("120m");
  await market.selectOption("us"); // remembered after session cannot accept 120m
  await expect(session).toHaveValue("after");
  await expect(interval).toHaveValue("15m");
  await expect(page.getByText("60분 이상 간격은 지원하지 않습니다.", { exact: false })).toHaveCount(0);
});
