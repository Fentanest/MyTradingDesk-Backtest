import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";

const gateway = process.env.WEB_GATEWAY_URL!;
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const now = "2026-11-03T01:00:00Z";
const h = (c: string) => c.repeat(64);
const block = (over: Record<string, unknown>) => ({ authority: "kr_update_checkpoint", scope: "frozen_campaign", unit: "planned_task", market_timezone: "Asia/Seoul", availability: "available", reason: null, snapshot_id: "s", observed_at: now, source_updated_at: now, target: { target_date: "2026-11-02" }, coverage_state: "reported_incomplete", coverage_complete: false, reported_coverage_complete: false, total: 5, processed_count: 3, blocker_count: 0, processing_rate_percent: 60, coverage_rate_percent: 60, projection_age_ms: 1, projection_stale: false, target_freshness: "not_evaluated", evidence_level: "checkpoint_reported", current_store_verification: "not_performed", ...over });
const us = { authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York", issue_counts: {} };
const summary = { schema_version: 3, ingestion_observability: { schema_version: 1, ectl: { status: "unavailable" },
  kr_incremental: block({ issue_counts: { kis_scale_mismatch: 3 } }), us_incremental: block(us), us_period_incremental: block(us) } };
const symbols = ["S0001", "S0002", "S0003"];
const heldRow = (symbol: string) => ({ row_id: `kr-${symbol}`, owner: "kr_incremental", snapshot_campaign_id: "c1", origin_campaign_id: "c0", asset: "equity", market: "kr", venue: "krx", symbol, timeframe: "D", bucket_id: "2026-10-30", execution_state: "settled", coverage_state: "quarantined", was_isolated: true, next_retry_at: null, resolved_at: null, attempts: { ls: 2, kis: 1 }, attempts_scope: "current_persisted_retry_cycle", source: null, source_reason: "not_recorded", last_error_class: "basis_mismatch", last_error_summary: "x", proof_ids: [], proof_validation: "not_performed", tx_id: null, tx_id_reason: "not_recorded_in_checkpoint", issue_kind: "kis_scale_mismatch", last_seen_at: now });
const expectedRow = (symbol: string, eligible: boolean) => ({
  row_id: `row1:${h("1")}`, coordinate_id: `coord1:${symbol === "S0001" ? h("a") : h("c")}`, owner: "kr_incremental", snapshot_campaign_id: "c1",
  identity: { asset: "equity", market: "kr", venue: "krx", symbol, timeframe: "D", bucket_id: "2026-10-30", bucket_kind: "trading_date_scope", listing_exchange: null, market_timezone: "Asia/Seoul" },
  expected: true, expected_reason: null, reported: {},
  ledger: { state: "retry", reason: null, date_entries: [], storage: "absent", ledger_epoch: null, metadata_generation: null, projection_tx_id: null, receipt_binding: "unavailable" },
  evidence: { coverage_state: "incomplete", coverage_complete: false, reason: null, validation: "not_performed", source_mix: null, row_proof_ids: [], calendar_proof_ids: [], tx_ids: [], tx_scope: null, coordinate_snapshot_id: null, observed_at: null },
  request_binding: { state: "none", request_ids: [], reason: null },
  retry: { supported: true, eligible, reason: eligible ? null : "retry_not_eligible", native_owner: "kr_incremental", coordinate_revision: eligible ? `rev1:${h("b")}` : null, not_before: null },
});
const expectedPage = (rows: unknown[]) => ({ schema_version: 1, population: "frozen_expected_coordinates", owner: "kr_incremental", snapshot_campaign_id: "c1", manifest_sha256: h("d"), snapshot_id: "snap-1", snapshot_semantics: "materialized_coordinate_read_set", snapshot_started_at: now, observed_at: now, target: { target_date: "2026-11-02", market_timezone: "Asia/Seoul" }, authority: "frozen_manifest_with_coordinate_evidence", evidence_level: "mixed_coordinate_evidence", projection_age_ms: 1, projection_stale: false, total: rows.length, returned_count: rows.length, next_cursor: null, counts: { certified: 0, incomplete: rows.length, unavailable: 0, conflict: 0 }, rows });
const receipt = (coordinate: string) => ({ schema_version: 1, operator_request_id: "op-1", retry_id: "retry-1", owner: "kr_incremental", coordinate_id: coordinate, coordinate_revision: `rev1:${h("b")}`, state: "queued", reason: null, not_before: null, attempts: { ls: 0, kis: 0 }, attempts_scope: "current_persisted_retry_cycle", request_binding: { state: "none", request_ids: [], reason: null }, deduplicated: false });

type Calls = { expected: string[]; challenges: number; retries: Array<Record<string, string>> };
async function mock(page: Page): Promise<Calls> {
  const calls: Calls = { expected: [], challenges: 0, retries: [] };
  await page.route("**/api/candles/ingestion/summary", route => route.fulfill(json(summary)));
  await page.route("**/api/candles/ingestion/requests?**", route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  await page.route("**/api/candles/ingestion/coordinates?**", route => {
    const q = new URL(route.request().url()).searchParams;
    const rows = q.get("owner") === "kr_incremental" ? symbols.map(heldRow) : [];
    return route.fulfill(json({ schema_version: 1, population: "retained_coordinate_states", owner: q.get("owner"), snapshot_id: "snap", observed_at: now, total: rows.length, returned_count: rows.length, next_cursor: null, rows }));
  });
  await page.route("**/api/candles/ingestion/expected-coordinates?**", route => {
    const q = new URL(route.request().url()).searchParams; const symbol = q.get("symbol");
    if (symbol) calls.expected.push(symbol);
    const rows = symbol === "S0001" ? [expectedRow("S0001", true)] : symbol === "S0002" ? [expectedRow("S0002", false)] : [];
    return route.fulfill(json(expectedPage(rows)));
  });
  await page.route("**/api/system/ops/challenges", route => { calls.challenges++; return route.fulfill(json({ challenge_id: `ch-${calls.challenges}` })); });
  await page.route("**/api/system/ops/candle-ingestion/coordinate-retries", route => { const body = route.request().postDataJSON(); calls.retries.push(body); return route.fulfill(json(receipt(body.coordinate_id))); });
  await page.route("**/api/system/ops/**", route => route.request().method() === "GET" ? route.fulfill(json({ error: { code: "unavailable" } }, 503)) : route.fallback());
  return calls;
}
const panel = (page: Page) => page.locator("#coordinate-issues");

test("BT70-B5 보류 항목 재시도: 무토큰 호출 0회, 단건·일괄 모두 단건 내구 계약 경유", async ({ page }) => {
  const calls = await mock(page);
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(panel(page).locator("tbody tr")).toHaveCount(3);
  await expect(panel(page).getByRole("button", { name: "다시 수집" })).toHaveCount(0);
  await expect(panel(page).getByRole("button", { name: /일괄 재시도/ })).toHaveCount(0);
  expect(calls.challenges + calls.retries.length).toBe(0);
  expect(calls.expected.filter(s => symbols.includes(s))).toEqual([]);

  await page.getByLabel("운영자 토큰").fill("fake-token");
  // 단건: S0001
  await panel(page).locator("tbody tr").nth(0).getByRole("button", { name: "다시 수집" }).click();
  await expect(panel(page).locator("tbody tr").nth(0)).toContainText("접수");
  expect(calls.expected).toContain("S0001");
  expect(calls.challenges).toBe(1);
  expect(calls.retries).toHaveLength(1);
  expect(calls.retries[0]).toMatchObject({ owner: "kr_incremental", snapshot_id: "snap-1", challenge_id: "ch-1", coordinate_revision: `rev1:${h("b")}` });
  expect(calls.retries[0].idempotency_key).toMatch(/^coordinate-retry-/);
  // 일괄: S0001(접수) + S0002(불가 건너뜀)
  await panel(page).getByLabel("S0001 D 선택").check();
  await panel(page).getByLabel("S0002 D 선택").check();
  await panel(page).getByRole("button", { name: "선택 항목 일괄 재시도 (2건)" }).click();
  await expect(panel(page).getByRole("alertdialog")).toContainText("선택한 2건의 보류 항목을 순차 재수집 요청할까요?");
  await panel(page).getByRole("button", { name: "확인하고 실행" }).click();
  await expect(panel(page).getByText("처리 2 / 2 · 접수 1 · 건너뜀 1 · 실패 0")).toBeVisible();
  expect(calls.challenges).toBe(2);
  expect(calls.retries).toHaveLength(2);
  expect(calls.retries[1].idempotency_key).not.toBe(calls.retries[0].idempotency_key);
  await expect(panel(page).locator("tbody tr")).toHaveCount(3);
});
