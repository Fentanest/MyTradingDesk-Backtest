import { expect, test, type Page, type Route } from "@playwright/test";
import path from "node:path";

const gateway = process.env.WEB_GATEWAY_URL ?? "http://127.0.0.1:8080";
const artifactDir = process.env.N13_ARTIFACT_DIR ?? "/tmp/n13-step1-artifacts";
const digest = "a".repeat(64);
const revision = `rev1:${"b".repeat(64)}`;
const coordinate = `coord1:${digest}`;

const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });

function expectedPage(snapshot: string, nextCursor: string | null = "cursor-next") {
  return {
    schema_version: 1, population: "frozen_expected_coordinates", owner: "kr_incremental",
    snapshot_campaign_id: "campaign-1", manifest_sha256: "c".repeat(64), snapshot_id: snapshot,
    snapshot_semantics: "materialized_coordinate_read_set", snapshot_started_at: "2026-09-21T00:00:00Z", observed_at: "2026-09-21T00:00:00Z",
    target: { target_date: "2026-09-21", market_timezone: "Asia/Seoul" }, authority: "frozen_manifest_with_coordinate_evidence", evidence_level: "mixed_coordinate_evidence",
    projection_age_ms: 0, projection_stale: false, total: 1, returned_count: 1, next_cursor: nextCursor,
    counts: { certified: 0, incomplete: 1, unavailable: 0, conflict: 0 },
    rows: [{
      row_id: `row1:${"d".repeat(64)}`, coordinate_id: coordinate, owner: "kr_incremental", snapshot_campaign_id: "campaign-1",
      identity: { asset: "equity_kr", market: "kr", venue: "krx", symbol: "005930", timeframe: "D", bucket_id: "2026-09-21", bucket_kind: "calendar_period", listing_exchange: null, market_timezone: "Asia/Seoul" },
      expected: true, expected_reason: "frozen_manifest",
      reported: { execution_state: "ls_retry_wait", coverage_state: "missing_retryable" },
      ledger: { state: "retry", reason: null, date_entries: [], storage: "physical_v2", ledger_epoch: null, metadata_generation: 1, projection_tx_id: null, receipt_binding: "bound" },
      evidence: { coverage_state: "incomplete", coverage_complete: false, reason: "canonical_bucket_missing", validation: "verified", source_mix: null, row_proof_ids: [], calendar_proof_ids: [], tx_ids: [], tx_scope: "canonical_file_image", coordinate_snapshot_id: null, observed_at: "2026-09-21T00:00:00Z" },
      request_binding: { state: "none", request_ids: [], reason: "native_campaign_has_no_ectl_request" },
      retry: { supported: true, eligible: true, reason: null, native_owner: "kr_incremental", coordinate_revision: revision, not_before: null },
    }],
  };
}

async function installBase(page: Page, expected: (route: Route) => Promise<void>) {
  await page.route("**/api/**", route => route.fulfill(json({ status: "success", data: {} })));
  await page.route("**/api/candles/ingestion/expected-coordinates?*", expected);
  await page.route("**/api/candles/ingestion/observability?*", route => route.fulfill(json({ schema_version: 1, owner: "ectl", total: 0, returned_count: 0, next_cursor: null, rows: [] })));
  await page.route("**/api/system/status", route => route.fulfill(json({ schema_version: 1, status: "ok", checked_at: "2026-09-21T00:00:00Z", config_loaded: true, cache: { hit: false, ttl_seconds: 0 }, readiness: { status: "ok", dependencies: [] }, services: [] })));
}

test.describe("N7S9 전체 기대 좌표와 단일 재시도", () => {
  test("단일 좌표 challenge 뒤 waiting을 폴링해 rejected로 표시하고 15초 stale을 고지한다", async ({ page }, testInfo) => {
    await page.clock.install({ time: new Date("2026-09-21T00:00:00Z") });
    let challengeCount = 0; let retryReads = 0;
    await installBase(page, route => route.fulfill(json(expectedPage("expected1:first"))));
    await page.route("**/api/system/ops/challenges", async route => {
      challengeCount += 1;
      const body = route.request().postDataJSON() as { operation_class: string; scope: Record<string, string> };
      expect(body.operation_class).toBe("ingestion_coordinate_retry");
      expect(body.scope.coordinate_ref).toMatch(/^retry1:[a-f0-9]{64}$/);
      await route.fulfill(json({ challenge_id: "challenge-1", expires_at: "2026-09-21T00:01:00Z", ttl_seconds: 60 }));
    });
    const receipt = (state: "waiting" | "rejected") => ({ schema_version: 1, operator_request_id: "op-1", retry_id: "retry-1", owner: "kr_incremental", coordinate_id: coordinate, coordinate_revision: revision, state, reason: state === "waiting" ? "retry_deadline_pending" : "attempts_exhausted", not_before: state === "waiting" ? "2026-09-21T00:00:01Z" : null, attempts: { ls: 2, kis: 1 }, attempts_scope: "current_persisted_retry_cycle", request_binding: { state: "none", request_ids: [], reason: null }, deduplicated: false });
    await page.route("**/api/system/ops/candle-ingestion/coordinate-retries", route => route.fulfill(json(receipt("waiting"), 202)));
    await page.route("**/api/system/ops/candle-ingestion/coordinate-retries/retry-1", route => { retryReads += 1; return route.fulfill(json(receipt("rejected"))); });

    await page.goto(`${gateway}/trading/markets/candle-store`, { waitUntil: "domcontentloaded" });
    await expect(page.getByRole("heading", { name: "전체 기대 좌표" })).toBeVisible();
    await page.getByLabel("operator 토큰").fill("memory-only-token");
    await page.getByRole("button", { name: "이 좌표 재시도" }).click();
    await expect(page.getByText(/waiting.*retry_deadline_pending/)).toBeVisible();
    await expect(page.getByText(/rejected.*attempts_exhausted/)).toBeVisible({ timeout: 8_000 });
    expect(challengeCount).toBe(1); expect(retryReads).toBeGreaterThan(0);
    await page.clock.fastForward(16_000);
    await expect(page.getByText(/인증 미확인—새 snapshot 필요/)).toBeVisible();
    await expect(page.getByRole("cell", { name: /미확인.*snapshot stale/ })).toBeVisible();
    const retryButton = page.getByRole("button", { name: "이 좌표 재시도" });
    await retryButton.scrollIntoViewIfNeeded();
    await expect(retryButton).toBeInViewport();
    await expect(retryButton).toBeDisabled();
    await page.screenshot({ path: path.join(artifactDir, `${testInfo.project.name}-n7s9-stale-retry.png`), fullPage: true });
  });

  test("cursor 410은 새 snapshot으로 복구하고 네트워크 실패는 표 안에 남긴다", async ({ page }) => {
    let first = true;
    await installBase(page, async route => {
      const url = new URL(route.request().url());
      if (url.searchParams.has("cursor") && first) { first = false; await route.fulfill(json({ error: { code: "snapshot_expired" } }, 410)); return; }
      await route.fulfill(json(expectedPage(first ? "expected1:first" : "expected1:renewed", first ? "cursor-next" : null)));
    });
    await page.goto(`${gateway}/trading/markets/candle-store`, { waitUntil: "domcontentloaded" });
    await page.getByRole("button", { name: "다음 기대 좌표" }).click();
    await expect(page.getByText(/전체 1/)).toBeVisible();
    await page.route("**/api/candles/ingestion/expected-coordinates?*", route => route.abort("failed"));
    await page.getByRole("button", { name: "새 snapshot 읽기" }).click();
    await expect(page.getByText(/Failed to fetch|network/i).first()).toBeVisible();
    await expect(page.getByRole("cell", { name: /미확인.*조회 실패/ })).toBeVisible();
    await expect(page.getByRole("button", { name: "이 좌표 재시도" })).toBeDisabled();
  });
});
