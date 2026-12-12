import { expect, test } from "../support/n13-offline";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080";
const json = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });

test("BT98 미장 오류 영향 미리보기 세션·data-market 스코프·잘못된 봉 링크 basePath", async ({ page, isMobile }) => {
  test.skip(Boolean(isMobile), "데스크톱 설정 흐름");
  const summaries: URL[] = [];
  await page.route("**/api/workspace/backtester/stocks", route => route.fulfill(json({ status: "success", data: { entries: [] } })));
  await page.route("**/api/symbols/**", route => {
    const code = new URL(route.request().url()).pathname.split("/").at(-1)!;
    if (code === "status") return route.fulfill(json({ total_count: 6, needs_update: false }));
    if (code === "search") return route.fulfill(json({ items: [{ code: "AAPL", name: "애플", exchange: "nasdaq" }] }));
    return route.fulfill(json({ data: { code, name: code === "AAPL" ? "애플" : code, exchange: "nasdaq" } }));
  });
  await page.route("**/api/backtest/confirmed-end-date**", route => route.fulfill(json({ data: { end_date: "2026-09-03" } })));
  await page.route("**/api/candles/provider-bad-rows/summary**", route => {
    summaries.push(new URL(route.request().url()));
    return route.fulfill(json({ schema_version: 2, unhandled_gap_count: 0, approved_excluded_gap_count: 0 }));
  });
  await page.goto(`${gateway}/backtest/backtest`);
  const workbench = page.locator(".ds-backtest-workbench");
  await expect(workbench).toHaveAttribute("data-market", "kr");
  await page.locator("#backtest-market").selectOption("us");
  await expect(workbench).toHaveAttribute("data-market", "us");
  await page.getByTestId("backtest-quick-stock-AAPL").click();
  await page.getByLabel("캔들 간격", { exact: true }).selectOption("1m");
  await page.locator("input[type=date]").last().fill("2026-09-03"); // 분봉은 종료일을 직접 입력한다
  await expect(page.getByRole("status").filter({ hasText: "증권사 데이터 오류 영향" })).toContainText("미처리 0개");
  const lastSession = async () => { await expect.poll(() => summaries.length).toBeGreaterThan(0); const n = summaries.length; await page.waitForTimeout(600); expect(summaries.length).toBeGreaterThanOrEqual(n); return summaries.at(-1)!.searchParams; };
  const session = page.locator("#backtest-us-session");
  for (const selected of ["premarket", "daytime"]) {
    summaries.length = 0;
    await session.selectOption(selected);
    expect((await lastSession()).get("session")).toBe(selected);
  }
  summaries.length = 0;
  await session.selectOption("");
  const all = await lastSession();
  expect(all.has("session")).toBe(false);
  expect(all.get("market")).toBe("us");
  // 잘못된 봉 처리 링크: basePath(/backtest)가 한 번만 붙은 /backtest/provider-bad-rows 로 이동한다.
  const link = page.getByRole("link", { name: "잘못된 봉 처리" }).last();
  await expect(link).toHaveAttribute("href", /^\/backtest\/provider-bad-rows$/);
});

test("BT98 잘못된 봉 처리 화면은 미장 세션 4종·주간거래 라벨·미장 색 스코프를 가진다", async ({ page }) => {
  await page.route("**/api/candles/provider-bad-rows/summary**", route => route.fulfill({ status: 503, contentType: "application/json", body: JSON.stringify({ error: "fixture_unavailable" }) }));
  await page.route("**/api/candles/provider-bad-rows?**", route => route.fulfill(json({ schema_version: 2, revision: 1, approval_revision: 1, total: 0, page: 1, page_size: 50, items: [] })));
  await page.goto(`${gateway}/backtest/provider-bad-rows`);
  const root = page.locator("[data-market]").filter({ has: page.getByRole("heading", { name: "잘못된 봉 처리" }) }).last();
  await expect(root).toHaveAttribute("data-market", "kr");
  await page.getByRole("tab", { name: /미국/ }).click();
  await expect(root).toHaveAttribute("data-market", "us");
  await page.getByRole("button", { name: "더 보기" }).click();
  const sessions = page.locator("select").filter({ has: page.locator("option", { hasText: "주간거래" }) });
  await expect(sessions.locator("option")).toContainText(["프리마켓", "정규장", "애프터마켓", "주간거래"]);
});
