import type { Page } from "@playwright/test";
import { expect, test } from "../support/n13-offline";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:8080";
const builderUrl = `${gateway}/trading/builder`;

async function prepareTwoConditions(page: Page) {
  await page.goto(builderUrl, { waitUntil: "networkidle" });
  await page.getByRole("button", { name: "새 전략", exact: true }).click();
  await page.getByRole("button", { name: /단순 이동평균/ }).first().click();
  await page.getByRole("tab", { name: /진입 조건/ }).click();
  await page.getByRole("button", { name: "빈 조건 직접 추가" }).click();
  const cards = page.getByRole("listitem", { name: /^조건 \d+$/ });
  await expect(cards).toHaveCount(2);
  const second = cards.nth(1);
  await second.getByLabel("오른쪽 값 종류").selectOption("value");
  await second.getByLabel("오른쪽 숫자 값").fill("777");
  return cards;
}

async function cleanupMobileE2eStrategies(page: Page) {
  await page.goto(builderUrl, { waitUntil: "networkidle" });
  const rows = page
    .getByText(/^Codex Mobile Builder /)
    .locator("xpath=ancestor::div[contains(@class,'relative')][1]");
  while ((await rows.count()) > 0) {
    const before = await rows.count();
    const row = rows.first();
    await row.locator("button").first().click();
    page.once("dialog", (dialog) => dialog.accept());
    await row.getByRole("button", { name: "삭제", exact: true }).click();
    await expect(rows).toHaveCount(before - 1);
  }
}

test.describe("전략 빌더 모바일 터치 재정렬", () => {
  test.beforeEach(async ({ isMobile }) => {
    test.skip(!isMobile, "모바일 빌더 계약은 모바일 프로젝트에서만 검증한다.");
  });

  test("44px 위·아래 버튼이 기존 조건 배열 순서를 바꾼다", async ({ page }) => {
    const cards = await prepareTwoConditions(page);
    const moveUp = page.getByRole("button", { name: "조건 2 위로 이동" });
    const box = await moveUp.boundingBox();
    expect(box?.width).toBeGreaterThanOrEqual(44);
    expect(box?.height).toBeGreaterThanOrEqual(44);
    await moveUp.click();
    await expect(cards.nth(0).getByLabel("오른쪽 값 종류")).toHaveValue("value");
    await expect(cards.nth(0).getByLabel("오른쪽 숫자 값")).toHaveValue("777");

    await page.getByRole("button", { name: "조건 1 아래로 이동" }).click();
    await expect(cards.nth(1).getByLabel("오른쪽 숫자 값")).toHaveValue("777");
  });

  test("재정렬한 조건을 저장하고 새로고침 뒤 같은 순서로 복원한다", async ({ page }) => {
    test.skip(
      process.env.BUILDER_MUTATION_E2E !== "1",
      "명시적인 빌더 저장소 조작 검증에서만 실행한다.",
    );
    const strategyName = `Codex Mobile Builder ${Date.now().toString(36)}`;
    await cleanupMobileE2eStrategies(page);
    try {
      const cards = await prepareTwoConditions(page);
      await page.getByRole("button", { name: "조건 2 위로 이동" }).click();
      await expect(cards.nth(0).getByLabel("오른쪽 숫자 값")).toHaveValue("777");

      await page.getByRole("tab", { name: /전략 정보/ }).click();
      await page.getByLabel("전략 이름 *").fill(strategyName);
      await page.getByRole("button", { name: "저장", exact: true }).click();
      await expect(page.getByText(strategyName, { exact: true }).first()).toBeVisible();

      await page.reload({ waitUntil: "networkidle" });
      const storedRow = page
        .getByText(strategyName, { exact: true })
        .locator("xpath=ancestor::div[contains(@class,'relative')][1]")
        .first();
      await expect(storedRow).toBeVisible();
      await storedRow.getByText(strategyName, { exact: true }).click();
      await page.getByRole("tab", { name: /진입 조건/ }).click();
      const restored = page.getByRole("listitem", { name: /^조건 \d+$/ });
      await expect(restored).toHaveCount(2);
      await expect(restored.nth(0).getByLabel("오른쪽 값 종류")).toHaveValue("value");
      await expect(restored.nth(0).getByLabel("오른쪽 숫자 값")).toHaveValue("777");
    } finally {
      await cleanupMobileE2eStrategies(page);
    }
  });
});
