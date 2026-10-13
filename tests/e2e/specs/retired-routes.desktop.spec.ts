import { expect, test } from "@playwright/test";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:8080";

const redirectedRoutes = [
  "/trading/design-preview",
  "/trading/execute",
  "/trading/realtime",
  "/trading/markets/ops",
] as const;

test.describe("폐기 UI 경로", () => {
  test.beforeEach(async ({ isMobile }) => {
    test.skip(Boolean(isMobile), "데스크톱 계약은 모바일 프로젝트에서 건너뛴다.");
  });

  for (const path of redirectedRoutes) {
    test(`${path}가 기본 빌더로만 이동한다`, async ({ request }) => {
      const response = await request.get(`${gateway}${path}`, {
        maxRedirects: 0,
      });
      expect(response.status()).toBe(307);
      expect(response.headers().location).toBe("/trading/builder");
    });
  }

  test("폐기한 빌더 위키는 404다", async ({ request }) => {
    const response = await request.get(`${gateway}/trading/builder/wiki`);
    expect(response.status()).toBe(404);
  });
});
