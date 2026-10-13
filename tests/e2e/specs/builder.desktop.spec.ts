import { expect, test } from "../support/n13-offline";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:8080";
const builderUrl = `${gateway}/trading/builder`;

test.describe("정식 전략 빌더 보드", () => {
  test.beforeEach(async ({ isMobile }) => {
    test.skip(Boolean(isMobile), "데스크톱 빌더 계약은 모바일 프로젝트에서 건너뛴다.");
  });

  test("BuilderState 편집기·조합 프리미티브·LEAN 링크를 노출한다", async ({ page }) => {
    await page.goto(builderUrl, { waitUntil: "networkidle" });
    await expect(page.locator(".ds-topbar-title")).toHaveText("전략 빌더");
    await expect(page.getByText("조합 프리미티브", { exact: true })).toBeVisible();
    await expect(page.getByText(/지표 163종을 조건과 연산으로 조합/)).toBeVisible();
    await expect(page.getByRole("link", { name: /LEAN 백테스터/ })).toHaveAttribute(
      "href",
      "/backtest",
    );
    await expect(page.getByRole("button", { name: "백테스트 실행" })).toHaveCount(0);
    for (const stage of [
      "지표",
      "진입 조건",
      "트레이딩 스테이지",
      "청산 조건",
      "리스크 관리",
      "전략 정보",
    ]) {
      await expect(page.getByRole("tab", { name: new RegExp(stage) })).toBeVisible();
    }
  });

  test("실제 작업공간에 전략을 저장하고 새로고침 뒤 삭제한다", async ({ page }) => {
    test.skip(
      process.env.BUILDER_MUTATION_E2E !== "1",
      "명시적인 빌더 저장소 조작 검증에서만 실행한다.",
    );
    const strategyName = `Codex Builder E2E ${Date.now().toString(36)}`;

    await page.goto(builderUrl, { waitUntil: "networkidle" });
    await page.getByRole("button", { name: "새 전략", exact: true }).click();
    await page.getByRole("button", { name: /단순 이동평균/ }).first().click();

    await page.getByRole("tab", { name: /진입 조건/ }).click();
    await expect(page.getByLabel("조건 논리 연산자")).toBeVisible();
    await page.getByLabel("조건 논리 연산자").selectOption("OR");
    await page.getByRole("button", { name: "빈 조건 직접 추가" }).click();
    await expect(page.getByRole("listitem", { name: "조건 2" })).toBeVisible();

    await page.getByRole("tab", { name: /전략 정보/ }).click();
    await page.getByLabel("전략 이름 *").fill(strategyName);
    await page.getByRole("button", { name: "저장", exact: true }).click();
    await expect(page.getByText(strategyName, { exact: true }).first()).toBeVisible();

    await page.reload({ waitUntil: "networkidle" });
    const storedName = page.getByText(strategyName, { exact: true }).first();
    await expect(storedName).toBeVisible();
    const storedRow = storedName.locator("xpath=ancestor::div[contains(@class,'relative')][1]");
    await storedRow.locator("button").first().click();
    page.once("dialog", (dialog) => dialog.accept());
    await storedRow.getByRole("button", { name: "삭제", exact: true }).click();
    await expect(page.getByText(strategyName, { exact: true })).toHaveCount(0);
  });
});
