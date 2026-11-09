import { expect, test } from "../support/n13-offline";
const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:18080";
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const h = (c: string) => c.repeat(64);
const refetch = (state: string, outcome: string | null) => ({ observation_revision: 1, request_id: "req-1", state, queued_at: "2026-10-20T00:00:00Z", started_at: state === "queued" ? null : "2026-10-20T00:00:01Z", last_attempt_at: state === "queued" ? null : "2026-10-20T00:00:01Z", completed_at: outcome ? "2026-10-20T00:00:09Z" : null, next_retry_at: null, result: outcome ? { outcome, reason: null, result_ref: { request_id: "req-1", artifact_sha256: h("c") }, response_sha256: h("d"), provider_document_id: h("f") } : null });
const item = (n: string, status: string, market = "kr", rf: unknown = null) => ({
  id: h(n), revision: 1, observation_revision: 1, market, venue: market === "us" ? "us" : "krx", session: market === "us" ? "regular" : "J", symbol: market === "us" ? "AAPL" : `00${n}930`, period: market === "us" ? "1m" : "D", provider: "p", tr_id: "x", price_basis: "raw",
  date: "2026-10-20", timestamp: market === "us" ? 1760967000 : 1, bucket: "b", status, violation_kinds: ["ohlc_outside_range"], problem_fields: ["high"],
  parsed_ohlcv: { open: 1364, high: 144, low: 1300, close: 1365, volume: 10 }, raw_row_sha256: h("e"), current_raw_row_sha256s: [h("e")], conflict_count: 0,
  first_detected_at: "2026-10-01T00:00:00Z", last_seen_at: "2026-10-20T00:00:00Z", last_checked_at: null, next_check_at: null, canonical_present: false,
  refetch: rf, refetch_is_current: rf !== null, correction: null, resolution: null,
});
const summary = (s: string) => ({ schema_version: 2, revision: 1, approval_revision: 1, checked_at: new Date().toISOString(), unhandled_count: s === "detected_unhandled" ? 2 : 0, approved_excluded_count: s === "approved_excluded" ? 2 : 0, resolved_count: 0, old_unhandled_count: 2, unhandled_gap_count: 2, approved_excluded_gap_count: 0, unknown_gap_count: 0, refetch: { connected: true, worker_active: true, worker_status: "running", last_tick_at: null, last_attempt_at: null, last_completed_at: null, last_failure_at: null, last_failure: null, due_count: 2, queued_count: 0, running_count: 0, delayed_count: 0, failure_count: 0 } });

// 열기 시 상세·이력 조회(운영자 토큰 필요): 상세는 목록과 같은 항목 + 관측 1건, 이력은 비어 있다.
async function detailRoutes(page: import("@playwright/test").Page, itemFor: (n: string) => ReturnType<typeof item>) {
  await page.route(/\/api\/candles\/provider-bad-rows\/[0-9a-f]{64}$/, route => {
    const n = new URL(route.request().url()).pathname.split("/").pop()![0];
    route.fulfill(json({ item: itemFor(n), observation: { raw_row_sha256: h("e"), response_sha256: h("f"), raw_row: [], row_index: 0, source_evidence: { page_index: 0 } }, conflicting_observations: [], decision: null }));
  });
  await page.route(/\/api\/candles\/provider-bad-rows\/[0-9a-f]{64}\/history$/, route => {
    const id = new URL(route.request().url()).pathname.split("/").slice(-2)[0];
    route.fulfill(json({ id, events: [] }));
  });
}

test("공급자 오류: 승인→취소, 다시 받기 진행→최종 상태 자동 반영, 미국 분봉 세션·ET, 오류 상태", async ({ page }) => {
  let status = "detected_unhandled"; let fail = false; let phase = 0; let refetching = false;
  const queries: string[] = []; const posts: { action: string; body: Record<string, any> }[] = [];
  await page.route("**/api/system/ops/challenges", route => route.fulfill(json({ challenge_id: "c1", ttl_seconds: 60 })));
  await page.route("**/api/system/ops/provider-bad-rows/refetch/*", route => route.fulfill(json({ state: "running" })));
  await page.route("**/api/system/ops/provider-bad-rows/*", async route => {
    const action = new URL(route.request().url()).pathname.split("/").pop()!; const body = route.request().postDataJSON(); posts.push({ action, body });
    expect(route.request().headers().authorization).toBe("Bearer offline-operator");
    expect(body.scope.request_id).toMatch(/^badrow1:[0-9a-f]{64}$/);
    if (action === "refetch") refetching = true; else status = action === "approve" ? "approved_excluded" : "detected_unhandled";
    await route.fulfill(json({ status: "success", revision: 2, approval_revision: 2, items: [], request_id: body.scope.request_id }));
  });
  await page.route("**/api/symbols/**search**", route => route.fulfill(json({ items: [{ code: "001930", name: "테스트전자" }, { code: "AAPL", name: "애플" }] })));
  await page.route("**/api/candles/provider-bad-rows/summary**", route => route.fulfill(json(summary(status))));
  await detailRoutes(page, n => n === "3" ? item("3", status, "us") : item(n, status));
  await page.route("**/api/candles/provider-bad-rows/*/neighbors", route => route.fulfill(json({ id: h("1"), before: [{ candle: { ts: 1760000000, open: 1, high: 2, low: 1, close: 2, volume: 3 }, source: "kis", price_basis: "raw" }], after: [] })));
  await page.route("**/api/candles/provider-bad-rows?**", route => {
    const url = new URL(route.request().url()); queries.push(url.search);
    if (fail) return route.fulfill(json({ error: { code: "badrow_state_unavailable" } }, 503));
    if (url.searchParams.get("market") === "us") return route.fulfill(json({ schema_version: 2, revision: 1, approval_revision: 1, total: 1, page: 1, page_size: 50, items: [item("3", "detected_unhandled", "us")] }));
    let rf = null;
    if (refetching) { phase += 1; rf = phase < 2 ? refetch("queued", null) : phase < 3 ? refetch("running", null) : refetch("unconfirmed", "row_absent"); }
    const wanted = url.searchParams.get("status");
    const items = [item("1", status, "kr", rf), item("2", status, "kr", rf)].filter(i => !wanted || i.status === wanted);
    route.fulfill(json({ schema_version: 2, revision: 1, approval_revision: 1, total: items.length, page: 1, page_size: 50, items }));
  });

  await page.goto(`${gateway}/backtest/provider-bad-rows`);
  await page.getByLabel("공급자 오류 운영자 토큰").fill("offline-operator");
  await expect(page.getByText("고가 144가 종가 1,365보다 낮음").first()).toBeVisible();
  await expect(page.getByText("테스트전자").first()).toBeVisible();
  // open a detail, then approve directly: the detail must close with the reload
  await page.getByRole("button", { name: "열기" }).first().click();
  await expect(page.getByText("앞뒤 3봉 비교")).toBeVisible();
  // approve then revoke
  await page.getByLabel(/001930.*선택/).check(); await page.getByLabel(/002930.*선택/).check();
  await page.getByLabel("처리 사유").fill("공급자 원문 오류");
  await page.getByRole("button", { name: "예외 처리", exact: true }).click();
  await expect(page.getByText("이 행은 저장하지 않고 결손으로 확정합니다.")).toBeVisible();
  await page.getByRole("button", { name: "확인하고 실행" }).click();
  await expect(page.getByText("2건 예외 처리 완료")).toBeVisible();
  expect(posts.find(p => p.action === "approve")!.body.items).toHaveLength(2);
  // a successful direct action reloads the list and closes the open detail (no vanished-item notice on this path)
  await expect(page.getByText("앞뒤 3봉 비교")).toBeHidden();
  await expect(page.getByText("열어 둔 항목이 현재 목록에 없습니다", { exact: false })).toHaveCount(0);
  await page.getByLabel("처리 상태").selectOption("approved_excluded");
  await page.getByRole("button", { name: "조회", exact: true }).click();
  await page.getByLabel(/001930.*선택/).check();
  await page.getByLabel("처리 사유").fill("취소");
  await page.getByRole("button", { name: "예외 취소", exact: true }).click();
  await page.getByRole("button", { name: "확인하고 실행" }).click();
  await expect(page.getByText("1건 예외 취소 완료")).toBeVisible();
  expect(posts.some(p => p.action === "revoke")).toBe(true);
  // refetch: queued → running → completed without manual reload
  await page.getByLabel("처리 상태").selectOption("detected_unhandled");
  await page.getByRole("button", { name: "조회", exact: true }).click();
  await page.getByLabel(/001930.*선택/).check();
  await page.getByLabel("처리 사유").fill("재확인");
  await page.getByRole("button", { name: "다시 받아보기", exact: true }).click();
  await page.getByRole("button", { name: "확인하고 실행" }).click();
  await expect(page.getByText("등록됨").first()).toBeVisible({ timeout: 15000 });
  await expect(page.getByText("원문 미출현").first()).toBeVisible({ timeout: 30000 });
  // US minute: session filter is a separate query key and ET is shown with the original label
  await page.getByRole("tab", { name: "미국 주식" }).click();
  await page.getByRole("button", { name: "더 보기" }).click();
  await page.getByLabel("세션").selectOption("regular");
  await page.getByRole("button", { name: "조회", exact: true }).click();
  await expect(page.getByText(/ET\(미국 동부\)/).first()).toBeVisible();
  expect(queries.some(q => q.includes("session=regular") && !q.includes("venue=regular"))).toBe(true);
  await page.getByRole("button", { name: "열기" }).first().click();
  await expect(page.getByText("앞뒤 3봉 비교")).toBeVisible();
  fail = true;
  await page.getByRole("button", { name: "새로고침", exact: true }).click();
  await expect(page.getByRole("alert").filter({ hasText: "빈 목록이 아닙니다" })).toBeVisible();

  // result link keeps the symbol scope when filters are re-applied
  fail = false;
  await page.goto(`${gateway}/backtest/provider-bad-rows?market=us&symbol=AAPL&session=regular`);
  await expect(page.getByLabel("종목 (이름·코드)")).toHaveValue("AAPL");
  await page.getByRole("button", { name: "조회", exact: true }).click();
  await expect.poll(() => queries.at(-1) ?? "").toContain("symbol=AAPL");
});

test("공급자 오류: 열어 둔 항목이 서버 쪽 변경으로 목록에서 빠지면 무음 갱신이 안내를 보인다", async ({ page }) => {
  let removed = false;
  await page.route("**/api/system/ops/provider-bad-rows/refetch/*", route => route.fulfill(json({ state: "running" })));
  await page.route("**/api/symbols/**search**", route => route.fulfill(json({ items: [] })));
  await page.route("**/api/candles/provider-bad-rows/summary**", route => route.fulfill(json(summary("detected_unhandled"))));
  await detailRoutes(page, n => item(n, "detected_unhandled", "kr", refetch("queued", null)));
  await page.route("**/api/candles/provider-bad-rows/*/neighbors", route => route.fulfill(json({ id: h("1"), before: [], after: [] })));
  // A queued request keeps the 5-second silent polling path active without any button action.
  await page.route("**/api/candles/provider-bad-rows?**", route => {
    const items = removed ? [item("2", "detected_unhandled", "kr", refetch("queued", null))] : [item("1", "detected_unhandled", "kr", refetch("queued", null)), item("2", "detected_unhandled", "kr", refetch("queued", null))];
    route.fulfill(json({ schema_version: 2, revision: 1, approval_revision: 1, total: items.length, page: 1, page_size: 50, items }));
  });
  await page.goto(`${gateway}/backtest/provider-bad-rows`);
  await page.getByLabel("공급자 오류 운영자 토큰").fill("offline-operator");
  await page.getByRole("button", { name: "열기" }).first().click();
  await expect(page.getByText("앞뒤 3봉 비교")).toBeVisible();
  removed = true; // the server resolved/approved the item elsewhere; no UI action here
  await expect(page.getByText("열어 둔 항목이 현재 목록에 없습니다", { exact: false })).toBeVisible({ timeout: 20000 });
  await page.getByRole("button", { name: "닫기" }).click();
  await expect(page.getByText("열어 둔 항목이 현재 목록에 없습니다", { exact: false })).toHaveCount(0);
});
