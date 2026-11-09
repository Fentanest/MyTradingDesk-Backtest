import { expect, test } from "../support/n13-offline";

test("수집 대상 조회 실패는 내부 오류 대신 한국어 조치를 안내한다", async ({ page }, info) => {
  await page.route("**/api/collection-targets/**", route => {
    expect(route.request().method()).toBe("GET");
    return route.fulfill({ status: 503, contentType: "application/json", body: JSON.stringify({ code: "unreviewed_code", message: "failed at http://private/seed", details: null }) });
  });
  await page.goto("/backtest/collection-targets");
  const notice = "요청을 완료하지 못했습니다. 운영자 런북에 따라 서비스 연결 상태와 최근 오류를 점검해 주세요.";
  await expect(page.getByText(notice, { exact: true })).toBeVisible();
  await expect(page.getByText(/unreviewed_code|http:\/\/private|HTTP 503/)).toHaveCount(0);
  await page.screenshot({ path: info.outputPath("collection-error-ko.png"), fullPage: true });
});
