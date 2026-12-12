import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";

const gateway = process.env.WEB_GATEWAY_URL!;
const shotDir = process.env.OBS_SHOT_DIR;
const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const now = "2026-11-03T01:00:00Z";
const block = (over: Record<string, unknown>) => ({ authority: "kr_update_checkpoint", scope: "frozen_campaign", unit: "planned_task", market_timezone: "Asia/Seoul", availability: "available", reason: null, snapshot_id: "s", observed_at: now, source_updated_at: now, target: { target_date: "2026-11-02" }, coverage_state: "reported_incomplete", coverage_complete: false, reported_coverage_complete: false, total: 500, processed_count: 480, blocker_count: 0, processing_rate_percent: 96, coverage_rate_percent: 90, projection_age_ms: 1, projection_stale: false, target_freshness: "not_evaluated", evidence_level: "checkpoint_reported", current_store_verification: "not_performed", ...over });
const ectl = { status: "unavailable" };
const summary = (failed = false) => json({ schema_version: 3, ingestion_observability: { schema_version: 1, ectl,
  kr_incremental: block({ issue_counts: { ls_period_unconfirmed: 3, kis_scale_mismatch: 2, generation_busy: 1, other: 1 } }),
  us_incremental: block({ authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York", issue_counts: { ls_missing_outblock: 101 } }),
  us_period_incremental: block({ authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York", issue_counts: {} }) } });
const row = (owner: string, i: number, kind: string | undefined, timeframe = "D", errorClass = "basis_mismatch") => ({ row_id: `${owner}-${i}`, owner, snapshot_campaign_id: "c1", origin_campaign_id: "c0-2026-10-30", asset: "equity", market: owner.startsWith("kr") ? "kr" : "us", venue: owner.startsWith("kr") ? "krx" : "regular", symbol: `S${String(i).padStart(4, "0")}`, timeframe, bucket_id: "2026-10-30", execution_state: "settled", coverage_state: "quarantined", was_isolated: true, next_retry_at: null, resolved_at: null, attempts: { ls: 2, kis: 1 }, attempts_scope: "current_persisted_retry_cycle", source: null, source_reason: "not_recorded", last_error_class: errorClass, last_error_summary: "x", proof_ids: [], proof_validation: "not_performed", tx_id: null, tx_id_reason: "not_recorded_in_checkpoint", ...(kind ? { issue_kind: kind, last_seen_at: now } : {}) });
const kr = [...Array(3)].map((_, i) => row("kr_incremental", i, "ls_period_unconfirmed", "W")).concat([...Array(2)].map((_, i) => row("kr_incremental", 10 + i, "kis_scale_mismatch")), [row("kr_incremental", 20, undefined), row("kr_incremental", 21, "other", "D", "provider_empty")]);

async function mock(page: Page, requests: URL[], opts: { failCoordinates?: boolean } = {}) {
  await page.route("**/api/candles/provider-bad-rows/summary**", route => route.fulfill(json({ error: "n13_fixture_unavailable" }, 503)));
  await page.route("**/api/candles/ingestion/summary", route => route.fulfill(summary()));
  await page.route("**/api/candles/ingestion/expected-coordinates?**", route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  await page.route("**/api/candles/ingestion/requests?**", route => route.fulfill(json({ error: { code: "projection_timeout" } }, 503)));
  await page.route("**/api/candles/ingestion/coordinates?**", route => {
    const url = new URL(route.request().url()); const q = url.searchParams;
    if (q.get("held") !== "true" || (q.get("owner") !== "kr_incremental" && q.get("owner") !== "us_incremental" && q.get("owner") !== "us_period_incremental")) return route.fulfill(json({ error: { code: "projection_busy" } }, 503));
    // 전체 보류 목록(보류 패널이 아닌 아래 「수집 기록」 표)도 같은 경로를 쓴다: held 가 없으면 빈 쪽.
    requests.push(url);
    if (opts.failCoordinates) return route.fulfill(json({ error: { code: "projection_timeout" } }, 503));
    const owner = q.get("owner")!; const kind = q.get("issue_kind"); const tf = q.get("timeframe");
    let all = owner === "us_incremental" ? [...Array(101)].map((_, i) => row(owner, i, "ls_missing_outblock")) : owner === "kr_incremental" ? kr : [];
    if (kind) all = all.filter(r => r.issue_kind === kind);
    if (tf) all = all.filter(r => r.timeframe === tf);
    const start = Number(q.get("cursor") ?? 0); const rows = all.slice(start, start + 100);
    return route.fulfill(json({ schema_version: 1, population: "retained_coordinate_states", owner, snapshot_id: "snap", observed_at: now, total: all.length, returned_count: rows.length, next_cursor: start + 100 < all.length ? String(start + 100) : null, rows }));
  });
}
const panel = (page: Page) => page.locator("#coordinate-issues");

test("OBS-W23 좌표 단위 보류 목록: 칩·필터·2쪽 cursor·구 응답·처리 버튼 없음", async ({ page }, info) => {
  const requests: URL[] = [];
  await mock(page, requests);
  // 국내 상태로 먼저 연 뒤, W1 카드의 미국 OutBlock 배지를 실제로 클릭한다(같은 화면 query 변경).
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(panel(page).getByRole("button", { name: "국내", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect(panel(page).getByText("보류 항목 7건")).toBeVisible();
  await page.getByLabel("시세 데이터 수집 상태").getByRole("link", { name: /LS 증권 응답 누락 101/ }).click();
  await expect(panel(page).getByRole("button", { name: "미국", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect(panel(page).getByRole("button", { name: /LS 증권 응답 누락 101/ })).toHaveAttribute("aria-pressed", "true");
  await expect(panel(page).getByText("보류 항목 101건 · 이번 페이지 100건")).toBeVisible();
  await expect(panel(page).getByText("오류 응답 보관 기능이 있으나")).toBeVisible();
  expect(requests.at(-1)!.searchParams.get("owner")).toBe("us_incremental");
  expect(requests.at(-1)!.searchParams.get("issue_kind")).toBe("ls_missing_outblock");
  await expect(panel(page).locator("tbody tr")).toHaveCount(100);
  await expect(panel(page).locator("tbody tr").first()).toContainText("정규장");
  if (shotDir) { // 카드 배지 클릭 후 목록
    await panel(page).scrollIntoViewIfNeeded(); await page.screenshot({ path: `${shotDir}/${info.project.name}-light.png` });
    await page.evaluate(() => document.documentElement.setAttribute("data-theme", "dark")); await page.screenshot({ path: `${shotDir}/${info.project.name}-dark.png` });
    await page.evaluate(() => document.documentElement.removeAttribute("data-theme"));
  }
  // cursor 다음 페이지: 1행
  await panel(page).getByRole("button", { name: "다음 (20줄씩)" }).click();
  await expect(panel(page).getByText("이번 페이지 1건")).toBeVisible();
  expect(requests.at(-1)!.searchParams.get("cursor")).toBe("100");
  // 주기 필터 전환 → cursor 초기화
  await panel(page).getByLabel("보류 항목 봉 주기").selectOption("W");
  await expect(panel(page).getByText("보류 항목 0건")).toBeVisible();
  expect(requests.at(-1)!.searchParams.has("cursor")).toBe(false);
  await panel(page).getByLabel("보류 항목 봉 주기").selectOption("");
  // 목록 탭을 국내로 바꾼 뒤(URL 도 갱신) 같은 미국 배지를 다시 클릭하면 미국 OutBlock 으로 돌아온다
  await panel(page).getByRole("button", { name: "국내", exact: true }).click();
  await expect(panel(page).getByText("보류 항목 7건")).toBeVisible();
  await page.getByLabel("시세 데이터 수집 상태").getByRole("link", { name: /LS 증권 응답 누락 101/ }).click();
  await expect(panel(page).getByRole("button", { name: "미국", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect(panel(page).getByText("보류 항목 101건 · 이번 페이지 100건")).toBeVisible();
  expect(requests.at(-1)!.searchParams.get("owner")).toBe("us_incremental");
  expect(requests.at(-1)!.searchParams.get("held")).toBe("true");
  expect(requests.at(-1)!.searchParams.get("issue_kind")).toBe("ls_missing_outblock");
  expect(requests.at(-1)!.searchParams.has("cursor")).toBe(false);
  await expect(panel(page).locator("tbody tr")).toHaveCount(100);
  // 국내 탭: OutBlock 칩 없음, 사유별 건수·구 응답 「원인 미확인」
  await panel(page).getByRole("button", { name: "국내", exact: true }).click();
  await expect(panel(page).getByRole("button", { name: "전체 보류 7" })).toBeVisible();
  await expect(panel(page).getByRole("button", { name: /LS 증권 응답 누락/ })).toHaveCount(0);
  await expect(panel(page).getByText("보류 항목 7건")).toBeVisible();
  // 구 응답(issue_kind 없음)은 보관된 오류 종류(basis_mismatch)로 실제 원인을 보인다.
  await expect(panel(page).getByRole("cell", { name: "자료 기준 불일치", exact: true })).toHaveCount(1);
  await expect(panel(page).getByRole("cell", { name: "사유 추가 확인 필요 · 공급 자료 없음" })).toHaveCount(1);
  await panel(page).getByRole("button", { name: /한국투자 가격 기준 불일치 2/ }).click();
  await expect(panel(page).getByText("보류 항목 2건")).toBeVisible();
  expect(requests.at(-1)!.searchParams.get("issue_kind")).toBe("kis_scale_mismatch");
  // 처리 버튼·토큰 입력 없음(패널 안)
  await expect(panel(page).getByText("재수집은 운영자 토큰 입력 후 사용할 수 있습니다.")).toBeVisible();
  await expect(panel(page).locator("input[type=password]")).toHaveCount(0);
  await expect(panel(page).getByRole("button", { name: /다시 수집|재수집|처리$/ })).toHaveCount(0);
});

test("OBS-W23 조회 실패는 오류 표시", async ({ page }) => {
  await mock(page, [], { failCoordinates: true });
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(panel(page).getByRole("alert")).toContainText("조회 시간이 초과되었습니다");
});
