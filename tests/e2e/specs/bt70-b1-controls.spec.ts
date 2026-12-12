import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";

// BT #70-B1: 공용 수집기 제어줄·배경 갱신·주기 필터·실 tx_id·범위 초과 표시. 모든 API 는 fixture 에서 끝난다.
const gateway = process.env.WEB_GATEWAY_URL!;
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const hex = (c: string) => c.repeat(64);
const nowIso = () => new Date().toISOString();

const block = (over: Record<string, unknown>) => ({ authority: "kr_update_checkpoint", scope: "frozen_campaign", unit: "planned_task", market_timezone: "Asia/Seoul", availability: "available", reason: null, snapshot_id: "s", observed_at: nowIso(), source_updated_at: nowIso(), target: { target_date: "2026-11-02" }, coverage_state: "reported_incomplete", coverage_complete: false, reported_coverage_complete: false, total: 500, processed_count: 480, blocker_count: 0, processing_rate_percent: 96, coverage_rate_percent: 90, projection_age_ms: 1, projection_stale: false, target_freshness: "not_evaluated", evidence_level: "checkpoint_reported", current_store_verification: "not_performed", issue_counts: {}, ...over });
const summary = () => json({ schema_version: 3, ingestion_observability: { schema_version: 1, ectl: { status: "unavailable" },
  kr_incremental: block({ stopped_reason: "collectors_paused" }),
  us_incremental: block({ authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York" }),
  us_period_incremental: block({ authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York" }) } });

const expectedRow = (symbol: string, n: string, evidence: Record<string, unknown>) => ({
  row_id: `row1:${hex(n)}`, coordinate_id: `coord1:${hex(n)}`, owner: "kr_incremental", snapshot_campaign_id: "campaign",
  identity: { asset: "equity_kr", market: "kr", venue: "krx", symbol, timeframe: "D", bucket_id: "2026-11-02", bucket_kind: "calendar_period", listing_exchange: null, market_timezone: "Asia/Seoul" },
  expected: true, expected_reason: "frozen_manifest", reported: {},
  ledger: { state: "complete", reason: null, date_entries: [], storage: "physical_v2", ledger_epoch: null, metadata_generation: 1, projection_tx_id: null, receipt_binding: "bound" },
  evidence: { coverage_state: "unavailable", coverage_complete: false, reason: null, validation: "not_performed", source_mix: { unit: "canonical_bucket_row", total: 0, ls: 0, kis: 0, legacy_unattributed: 0, unknown: 0 }, row_proof_ids: [], calendar_proof_ids: [], tx_ids: [], tx_scope: null, coordinate_snapshot_id: null, observed_at: nowIso(), ...evidence },
  request_binding: { state: "none", request_ids: [], reason: null },
  retry: { supported: true, eligible: true, reason: null, native_owner: "kr_incremental", coordinate_revision: `rev1:${hex(n)}`, not_before: null },
});
const complete = { coverage_state: "complete_ls", coverage_complete: true, validation: "verified", row_proof_ids: ["p"], coordinate_snapshot_id: `csnap1:${hex("c")}`, source_mix: { unit: "canonical_bucket_row", total: 1, ls: 1, kis: 0, legacy_unattributed: 0, unknown: 0 }, tx_scope: "canonical_file_image" };

const ingestionRow = { row_id: "r1", owner: "kr_incremental", snapshot_campaign_id: "c1", origin_campaign_id: "c0", asset: "equity", market: "kr", venue: "krx", symbol: "005930", timeframe: "D", bucket_id: "2026-11-02", execution_state: "settled", coverage_state: "complete_ls", was_isolated: false, next_retry_at: null, resolved_at: null, attempts: { ls: 1, kis: 0 }, attempts_scope: "current_persisted_retry_cycle", source: "ls", source_reason: null, last_error_class: null, last_error_summary: null, proof_ids: [], proof_validation: "not_performed", tx_id: "tx-bt70-0001", tx_id_reason: null };

type Counters = { status: number; summary: number; expected: URL[]; resume: Record<string, unknown>[]; challenges: Record<string, unknown>[] };
async function mock(page: Page): Promise<Counters> {
  const c: Counters = { status: 0, summary: 0, expected: [], resume: [], challenges: [] };
  await page.route("**/api/candles/provider-bad-rows/summary**", route => route.fulfill(json({ error: "fixture" }, 503)));
  await page.route("**/api/candles/ingestion/summary", route => { c.summary += 1; return route.fulfill(summary()); });
  await page.route("**/api/candles/ingestion/expected-coordinates?**", async route => {
    const url = new URL(route.request().url()); c.expected.push(url);
    await new Promise(resolve => setTimeout(resolve, 300));
    const narrowed = url.searchParams.get("symbol") === "035720";
    const rows = narrowed ? [expectedRow("035720", "b", complete)] : [expectedRow("035720", "a", { reason: "verification_scope_too_large" }), expectedRow("000660", "b", complete)];
    return route.fulfill(json({ schema_version: 1, population: "frozen_expected_coordinates", owner: "kr_incremental", snapshot_campaign_id: "campaign", manifest_sha256: hex("d"), snapshot_id: "snapshot", snapshot_semantics: "materialized_coordinate_read_set", snapshot_started_at: nowIso(), observed_at: nowIso(), target: { target_date: "2026-11-02", market_timezone: "Asia/Seoul" }, authority: "frozen_manifest_with_coordinate_evidence", evidence_level: "mixed_coordinate_evidence", projection_age_ms: 1, projection_stale: false, total: rows.length, returned_count: rows.length, next_cursor: null, counts: { certified: narrowed ? 1 : 1, incomplete: 0, unavailable: narrowed ? 0 : 1, conflict: 0 }, rows }));
  });
  await page.route("**/api/candles/ingestion/requests?**", route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  await page.route("**/api/candles/ingestion/coordinates?**", route => {
    const q = new URL(route.request().url()).searchParams;
    const rows = q.get("held") === "true" ? [] : [ingestionRow];
    return route.fulfill(json({ schema_version: 1, population: "retained_coordinate_states", owner: q.get("owner"), snapshot_id: "snap", observed_at: nowIso(), total: rows.length, returned_count: rows.length, next_cursor: null, rows }));
  });
  await page.route("**/api/system/ops/candle-ingestion/collectors/status", route => { c.status += 1; return route.fulfill(json({ paused: true, drained: true, maintenance: false, observed_at: nowIso() })); });
  await page.route("**/api/system/ops/challenges", route => { c.challenges.push(route.request().postDataJSON()); return route.fulfill(json({ challenge_id: "fixture-challenge", ttl_seconds: 60 })); });
  await page.route("**/api/system/ops/candle-ingestion/collectors/resume", route => { c.resume.push(route.request().postDataJSON()); return route.fulfill(json({ paused: false, drained: false, maintenance: false, observed_at: nowIso() })); });
  return c;
}

test("BT70-B1 수집 현황: 무토큰 안내·단독 재개·주기 필터·범위 초과·tx_id", async ({ page }) => {
  const c = await mock(page);
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(page.getByText("수집 일시 정지 중 · 운영자 토큰 입력 후 재개 가능")).toBeVisible();
  await expect(page.getByRole("button", { name: "수집 재개" })).toBeDisabled();
  await page.waitForTimeout(1500);
  expect(c.status).toBe(0);

  const timeframe = page.getByLabel("수집 항목 봉 주기");
  for (const value of ["5m", "10m", "60m", "240m"]) await expect(timeframe.locator(`option[value="${value}"]`)).toHaveCount(1);

  await expect(page.getByText("범위 초과 · 미검증")).toBeVisible();
  await expect(page.getByText("넓은 조회 범위로 디스크 대조를 생략했습니다(실제 결손 아님)")).toBeVisible();
  await page.getByRole("button", { name: "이 종목 자료 확인" }).click();
  await expect.poll(() => c.expected.some(url => url.searchParams.get("symbol") === "035720")).toBe(true);
  await expect(page.getByText("범위 초과 · 미검증")).toHaveCount(0);

  await page.getByLabel("관측 원천").selectOption("kr_incremental");
  await page.getByText("수집 자료 0개").click();
  await expect(page.getByText(/저장 처리 번호 tx-bt70-0001/)).toBeVisible();

  await page.getByLabel("운영자 토큰").fill("synthetic-local-token");
  await expect.poll(() => c.status).toBeGreaterThan(0);
  await expect(page.getByText("수집기 정지 완료")).toBeVisible();
  await page.getByRole("button", { name: "수집 재개" }).click();
  await expect(page.getByRole("alertdialog", { name: "수집 재개 확인" })).toContainText("수집을 재개할까요?");
  await page.getByRole("button", { name: "확인하고 재개" }).click();
  await expect.poll(() => c.resume.length).toBe(1);
  expect(c.challenges.at(-1)).toMatchObject({ operation_class: "ingestion_collectors_resume", idempotency_key: c.resume[0].idempotency_key });
  expect(c.resume[0].challenge_id).toBe("fixture-challenge");
});

test("BT70-B1 배경 갱신 동안 표 행·안내 문구가 깜빡이지 않는다", async ({ page }) => {
  const c = await mock(page);
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(page.getByText("범위 초과 · 미검증")).toBeVisible();
  const watch = await page.evaluateHandle(() => {
    const state = { minRows: 99, stale: false };
    const timer = window.setInterval(() => {
      const rows = Array.from(document.querySelectorAll("table.ing-table")).find(t => t.textContent?.includes("저장 자료"))?.querySelectorAll("tbody tr").length ?? 0;
      state.minRows = Math.min(state.minRows, rows);
      if (document.body.textContent?.includes("갱신 지연")) state.stale = true;
    }, 50);
    return { state, timer };
  });
  await expect.poll(() => c.summary, { timeout: 20_000 }).toBeGreaterThanOrEqual(3);
  await expect.poll(() => c.expected.length, { timeout: 20_000 }).toBeGreaterThanOrEqual(2);
  const result = await watch.evaluate(w => { window.clearInterval(w.timer); return w.state; });
  expect(result.minRows).toBe(2);
  expect(result.stale).toBe(false);
});

test("BT70-B1 이력 다시 적재: 공용 제어줄 단독 재개", async ({ page }) => {
  const c = await mock(page);
  await page.route("**/reimport/status", route => route.fulfill(json({ runs: [] })));
  await page.route("**/period-reset/status", route => route.fulfill(json({ runs: [] })));
  await page.goto(`${gateway}/backtest/markets/candle-reimport`);
  await page.getByLabel("재적재 운영자 토큰").fill("synthetic-local-token");
  await expect(page.getByText("수집기 정지 완료")).toBeVisible();
  await page.getByRole("button", { name: "수집 재개" }).click();
  await page.getByRole("button", { name: "확인하고 재개" }).click();
  await expect.poll(() => c.resume.length).toBe(1);
  await expect(page.getByText("수집기 정지 완료")).toBeVisible();
});
