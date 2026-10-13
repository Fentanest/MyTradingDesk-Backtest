import { expect, test, type Route } from "@playwright/test";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:8080";
const accountRef = "acct_abcdefghijklmnopqrstuvwx";

function fields(rate: string | null, resolution: string, eligible: boolean) {
  return {
    currency: "KRW", applicability_status: "charge", notional_rate: rate,
    calculation_unit: "order", rounding_mode: "down", rounding_increment: "1",
    calculation_order: ["rate", "round"], effective_from: "2026-09-05", effective_to: null,
    source_url: null, verified_at: null, evidence_kind: "user_provided",
    resolution_status: resolution, resolver_eligible: eligible,
  };
}

test("비용 행 수정·행 복원·전체 복원은 sparse patch와 canonical challenge만 쓴다", async ({ page }) => {
  let currentRate: string | null = null;
  let revision = "default-revision";
  let challengeTarget = "";
  let overviewCalls = 0;
  const mutations: Array<{ method: string; path: string; body: Record<string, unknown> }> = [];

  page.on("request", (request) => {
    if (request.url().includes("/api/portfolio/overview")) overviewCalls += 1;
  });
  await page.route("**/api/system/ops/challenges", async (route) => {
    const body = route.request().postDataJSON() as { operation_class: string; scope: { request_id: string } };
    expect(body.operation_class).toBe("pricing_settings_update");
    challengeTarget = body.scope.request_id;
    await route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ challenge_id: "challenge-1", expires_at: "2026-09-05T00:01:00Z", ttl_seconds: 60 }) });
  });
  const handlePricingSettings = async (route: Route) => {
    const request = route.request();
    const url = new URL(request.url());
    if (request.method() === "GET") {
      const brokerDefault = fields("0.00015", "unverified", false);
      const brokerCurrent = currentRate == null ? null : fields(currentRate, "user_asserted", true);
      await route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ status: "success", data: {
        schema_version: 1,
        accounts: [{ broker: "kiwoom", broker_label: "키움증권", account_ref: accountRef }],
        selected_account_ref: accountRef,
        runtime_policy: { broker_projection_ttl_seconds: 30, quote_stale_seconds: 10, quote_future_skew_seconds: 5, projection_throttle_ms: 1000 },
        pricing_revision: revision, writes_locked: false, warnings: [],
        rows: [
          { row_id: "kr.kospi.transaction_tax", owner_array: "market_charges", component_id: "kr_securities_transaction_tax", market: "KR", listing_board: "KOSPI", instrument_type: "stock", side: "sell", default: { ...fields("0.0005", "verified", true), source_url: "https://www.law.go.kr", evidence_kind: "official" }, current: { ...fields("0.0005", "verified", true), source_url: "https://www.law.go.kr", evidence_kind: "official" }, editable: false, evidence_badge: "공식", calculation_badge: "계산 사용" },
          { row_id: "kiwoom.kr.stock.krx", owner_array: "broker_pricing", component_id: "broker_commission", broker: "kiwoom", market: "KR", execution_venue: "KRX", instrument_type: "stock", account_type: "any", side: "any", default: brokerDefault, current: brokerCurrent, editable: true, evidence_badge: "사용자제공", calculation_badge: brokerCurrent ? "계산 사용" : "미검증 · 계산 미사용" },
        ],
      }, warnings: [] }) });
      return;
    }
    const body = request.postDataJSON() as Record<string, unknown>;
    mutations.push({ method: request.method(), path: url.pathname, body });
    const target = url.pathname.endsWith("/overrides") ? "__all__" : url.pathname.split("/").at(-1)!;
    expect(challengeTarget).toBe(`pricing:${accountRef}:${target}`);
    if (request.method() === "PATCH") {
      const patch = body.patch as Record<string, string>;
      expect(Object.keys(patch)).toEqual(["/notional_rate"]);
      currentRate = patch["/notional_rate"];
      revision = `edited-${currentRate}`;
    } else {
      currentRate = null;
      revision = "default-revision";
    }
    await route.fulfill({ status: 200, contentType: "application/json", body: JSON.stringify({ status: "success", data: { account_ref: accountRef, overrides: currentRate ? [{ row_id: "kiwoom.kr.stock.krx", patch: { "/notional_rate": currentRate } }] : [], pricing_revision: revision, request_id: "op-1", deduplicated: false }, warnings: [] }) });
  };
  await page.route("**/api/portfolio/pricing/settings*", handlePricingSettings);
  await page.route("**/api/portfolio/pricing/settings/**", handlePricingSettings);

  await page.goto(`${gateway}/trading/settings`, { waitUntil: "domcontentloaded" });
  await expect(page.getByTestId("pricing-settings-panel")).toBeVisible();
  const taxRow = page.getByTestId("pricing-row-kr.kospi.transaction_tax");
  await expect(taxRow).toContainText("세금 행 읽기 전용");
  await expect(taxRow.locator("input")).toHaveCount(0);

  await page.getByLabel("Operator token").fill("memory-only-token");
  const feeRow = page.getByTestId("pricing-row-kiwoom.kr.stock.krx");
  await feeRow.getByLabel("kiwoom.kr.stock.krx 수정 값").fill("0.0002");
  await feeRow.getByRole("button", { name: "저장" }).click();
  await expect(feeRow).toContainText("0.0002");
  await expect(page.getByTestId("pricing-return-impact")).toContainText("Overview/브로커 조회 없이");

  page.once("dialog", (dialog) => dialog.accept());
  await feeRow.getByRole("button", { name: "행 복원" }).click();
  await expect(feeRow).toContainText("unavailable");

  await feeRow.getByLabel("kiwoom.kr.stock.krx 수정 값").fill("0.00025");
  await feeRow.getByRole("button", { name: "저장" }).click();
  await expect(feeRow).toContainText("0.00025");
  page.once("dialog", (dialog) => dialog.accept());
  await page.getByRole("button", { name: "전체 기본값 복원" }).click();
  await expect(feeRow).toContainText("unavailable");

  expect(mutations.map((item) => item.method)).toEqual(["PATCH", "DELETE", "PATCH", "DELETE"]);
  expect(overviewCalls).toBe(0);
  expect(mutations.every((item) => !JSON.stringify(item.body).includes("account_no"))).toBe(true);
});
