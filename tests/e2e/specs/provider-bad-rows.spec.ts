import { createHash } from "node:crypto";
import { expect, test } from "../support/n13-offline";
const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080";
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const h = (c: string) => c.repeat(64);
const item = (n: string, status = "detected_unhandled") => ({
  id: h(n), revision: 1, observation_revision: 1, market: "kr", venue: "krx", session: "J", symbol: `00${n}930`, period: "D", provider: "kis", tr_id: "x", price_basis: "raw",
  date: "2026-10-20", timestamp: 1, bucket: "2026-10-20", status, violation_kinds: ["ohlc_outside_range"], problem_fields: ["high"],
  parsed_ohlcv: { open: 1364, high: 144, low: 1300, close: 1365, volume: 10 }, raw_row_sha256: h("e"), current_raw_row_sha256s: [h("e")], conflict_count: 0,
  first_detected_at: "2026-10-01T00:00:00Z", last_seen_at: "2026-10-20T00:00:00Z", last_checked_at: null, next_check_at: null, canonical_present: false,
  refetch: null, refetch_is_current: false, correction: null, resolution: null,
});

test("공급자 오류: 미처리→같은 날짜 일괄 예외 처리→취소, 재확인 미연결, 오류 상태", async ({ page }) => {
  let status = "detected_unhandled"; let fail = false;
  const posts: Record<string, any>[] = [];
  const summary = () => ({ schema_version: 2, revision: 1, approval_revision: 1, checked_at: new Date().toISOString(), unhandled_count: status === "detected_unhandled" ? 2 : 0, approved_excluded_count: status === "approved_excluded" ? 2 : 0, resolved_count: 0, old_unhandled_count: 2, unhandled_gap_count: 2, approved_excluded_gap_count: 0, unknown_gap_count: 0, refetch: { connected: false, worker_active: false, worker_status: "not_connected", last_tick_at: null, last_attempt_at: null, last_completed_at: null, last_failure_at: null, last_failure: null, due_count: 2, queued_count: 0, running_count: 0, delayed_count: 0, failure_count: 0 } });
  await page.route("**/api/system/ops/challenges", route => route.fulfill(json({ challenge_id: "c1", ttl_seconds: 60 })));
  await page.route("**/api/system/ops/provider-bad-rows/*", async route => {
    const action = new URL(route.request().url()).pathname.split("/").pop()!;
    const body = route.request().postDataJSON(); posts.push({ action, body });
    expect(route.request().headers().authorization).toBe("Bearer offline-operator");
    expect(body.scope.request_id).toMatch(/^badrow1:[0-9a-f]{64}$/);
    if (action === "refetch") return route.fulfill(json({ error: { code: "refetch_not_connected" }, registered: false }, 501));
    status = action === "approve" ? "approved_excluded" : "detected_unhandled";
    await route.fulfill(json({ status: "success", revision: 2, approval_revision: 2, items: [], request_id: body.scope.request_id }));
  });
  await page.route("**/api/candles/provider-bad-rows/summary**", route => route.fulfill(json(summary())));
  await page.route("**/api/candles/provider-bad-rows/*/neighbors", route => route.fulfill(json({ id: h("1"), before: [{ candle: { ts: 1760000000, open: 1, high: 2, low: 1, close: 2, volume: 3 }, source: "kis", price_basis: "raw" }], after: [] })));
  await page.route("**/api/candles/provider-bad-rows?**", route => fail ? route.fulfill(json({ error: { code: "badrow_state_unavailable" } }, 503)) : route.fulfill(json({ schema_version: 2, revision: 1, approval_revision: 1, total: 2, page: 1, page_size: 50, items: [item("1", status), item("2", status)] })));

  await page.goto(`${gateway}/backtest/provider-bad-rows`);
  await page.getByLabel("공급자 오류 운영자 토큰").fill("offline-operator");
  await expect(page.getByText("고가 144 < 시가 1364/종가 1365").first()).toBeVisible();
  await expect(page.getByText("자동 다시 받기가 서버에 연결되어 있지 않습니다", { exact: false })).toBeVisible();
  await page.getByLabel(/00 ?1930.*선택|001930.*선택/).check();
  await page.getByLabel(/002930.*선택/).check();
  await page.getByLabel("처리 사유").fill("공급자 원문 오류");
  await page.getByRole("button", { name: "다시 받아보기", exact: true }).click();
  await page.getByRole("button", { name: "확인하고 실행" }).click();
  await expect(page.getByText("아직 서버에 연결되지 않았습니다", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "예외 처리", exact: true }).click();
  await expect(page.getByText("이 행은 저장하지 않고 결손으로 확정합니다.")).toBeVisible();
  await page.getByRole("button", { name: "확인하고 실행" }).click();
  await expect(page.getByText("2건 예외 처리 완료")).toBeVisible();
  expect(posts.filter(p => p.action === "approve")[0].body.items).toHaveLength(2);
  await page.getByLabel("처리 상태").selectOption("approved_excluded");
  await page.getByRole("button", { name: "조회", exact: true }).click();
  await expect(page.getByText("제외 확정").first()).toBeVisible();
  await page.getByRole("button", { name: "열기" }).first().click();
  await expect(page.getByText("앞뒤 3봉 비교")).toBeVisible();
  fail = true;
  await page.getByRole("button", { name: "새로고침", exact: true }).click();
  await expect(page.getByRole("alert").filter({ hasText: "빈 목록이 아닙니다" })).toBeVisible();
  await page.setViewportSize({ width: 390, height: 800 });
  await expect(page.getByRole("tab", { name: "국내 주식" })).toBeVisible();
});
