import { expect, test } from "../support/n13-offline";
import type { Page } from "@playwright/test";
import fs from "node:fs";
import path from "node:path";

// BT #166: 수집 현황 문구는 배경 갱신 실패(503·502·저하 캐시)로 깜빡이지 않고,
// 정해진 유예 이상 지속될 때만 마지막 성공 시각과 함께 한 번 바뀌며 회복 시 한 번 돌아온다.
const gateway = process.env.WEB_GATEWAY_URL!;
const shotDir = process.env.BT166_SHOT_DIR;
const recordDir = process.env.BT166_RECORD_DIR;
test.use({
  serviceWorkers: "block",
  launchOptions: process.env.BT166_CHROMIUM_EXECUTABLE ? { executablePath: process.env.BT166_CHROMIUM_EXECUTABLE } : {},
});

const json = (body: unknown, status = 200) => ({ status, contentType: "application/json", body: JSON.stringify(body) });
const nowIso = "2026-12-15T01:00:00Z";
const block = (over: Record<string, unknown>) => ({
  authority: "kr_update_checkpoint", scope: "frozen_campaign", unit: "planned_task", market_timezone: "Asia/Seoul",
  availability: "available", reason: null, snapshot_id: "s", observed_at: nowIso, source_updated_at: nowIso,
  target: { target_date: "2026-12-12" }, coverage_state: "reported_incomplete", coverage_complete: false,
  reported_coverage_complete: false, total: 500, processed_count: 480, blocker_count: 0,
  processing_rate_percent: 96, coverage_rate_percent: 90, projection_age_ms: 1, projection_stale: false,
  target_freshness: "not_evaluated", evidence_level: "checkpoint_reported", current_store_verification: "not_performed",
  issue_counts: {}, ...over,
});
const usBlock = (over: Record<string, unknown> = {}) => block({
  authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg",
  market_timezone: "America/New_York", reported_coverage_complete: false, coverage_complete: false,
  coverage_state: "reported_incomplete", stopped_reason: "provider_breaker", ...over,
});
const summaryBody = (degraded = false) => json({
  schema_version: 3,
  ingestion_observability: {
    schema_version: 1, served_at: nowIso,
    ectl: block({
      authority: "ectl_request_ledger", scope: "retained_request_history", unit: "request", market_timezone: null,
      evidence_level: "request_state_reported", coverage_state: "unavailable", coverage_complete: false,
      reported_coverage_complete: null, total: null, processed_count: null, blocker_count: null,
      processing_rate_percent: null, coverage_rate_percent: null, reason: "expected_bucket_evidence_not_projected",
    }),
    kr_incremental: block({
      coverage_state: "reported_complete", coverage_complete: true, reported_coverage_complete: true,
      processed_count: 500, coverage_rate_percent: 100, processing_rate_percent: 100,
      started_at: "2026-12-14T23:00:00Z", finished_at: "2026-12-15T00:00:00Z", execution_settled: true, stopped_reason: null,
      ...(degraded ? { projection_stale: true, degraded_reason: "projection_timeout", projection_age_ms: 20_000 } : {}),
    }),
    us_incremental: usBlock(degraded ? { projection_stale: true, degraded_reason: "projection_timeout", projection_age_ms: 20_000 } : {}),
    us_period_incremental: usBlock(),
  },
});

const hex = (c: string) => c.repeat(64);
const expectedRow = {
  row_id: `row1:${hex("a")}`, coordinate_id: `coord1:${hex("b")}`, owner: "kr_incremental", snapshot_campaign_id: "campaign",
  identity: { asset: "equity_kr", market: "kr", venue: "krx", symbol: "035720", timeframe: "D", bucket_id: "2026-12-12", bucket_kind: "calendar_period", listing_exchange: null, market_timezone: "Asia/Seoul" },
  expected: true, expected_reason: "frozen_manifest", reported: {},
  ledger: { state: "complete", reason: null, date_entries: [], storage: "physical_v2", ledger_epoch: null, metadata_generation: 1, projection_tx_id: null, receipt_binding: "bound" },
  evidence: {
    coverage_state: "unavailable", coverage_complete: false, reason: "verification_scope_too_large", validation: "not_performed",
    source_mix: { unit: "canonical_bucket_row", total: 0, ls: 0, kis: 0, legacy_unattributed: 0, unknown: 0 },
    row_proof_ids: [], calendar_proof_ids: [], tx_ids: [], tx_scope: null, coordinate_snapshot_id: null, observed_at: nowIso,
  },
  request_binding: { state: "none", request_ids: [], reason: null },
  retry: { supported: true, eligible: true, reason: null, native_owner: "kr_incremental", coordinate_revision: `rev1:${hex("c")}`, not_before: null },
};
const expectedPage = (projectionAgeMs = 5_000, projectionStale = false) => {
  const observed = new Date(Date.now() - projectionAgeMs).toISOString();
  return json({
    schema_version: 1, population: "frozen_expected_coordinates", owner: "kr_incremental",
    snapshot_campaign_id: "campaign", manifest_sha256: hex("d"), snapshot_id: "snapshot",
    snapshot_semantics: "materialized_coordinate_read_set", snapshot_started_at: observed, observed_at: observed,
    target: { target_date: "2026-12-12", market_timezone: "Asia/Seoul" },
    authority: "frozen_manifest_with_coordinate_evidence", evidence_level: "mixed_coordinate_evidence",
    projection_age_ms: projectionAgeMs, projection_stale: projectionStale, total: 1, returned_count: 1, next_cursor: null,
    counts: { certified: 0, incomplete: 0, unavailable: 1, conflict: 0 }, rows: [expectedRow],
  });
};
// 운영 실측 파동: 4s → 9s → 11s → 단발 stale 19s → 1s → 8s → 10s.
const ttlWaveSteps = [
  [4_000, false], [9_000, false], [11_000, false], [19_000, true],
  [1_000, false], [8_000, false], [10_000, false],
] as const;
const timeframeProgress = () => json({
  schema_version: 1, observed_at: nowIso, cached: false,
  markets: (["kr", "us"] as const).map(market => ({
    market, target_daily_symbols: 100, target_minute_symbols: 100,
    backfill: { running: false, done: 0, total: 0, errors: 0, progress_percent: 100, started_at: nowIso, updated_at: nowIso, finished_at: nowIso, rate_per_hour: null, eta_seconds: null, eta_status: "idle" },
    rows: [],
  })),
});
const emptyPage = (owner: string) => json({
  schema_version: 1,
  population: owner === "ectl" ? "retained_request_history" : "retained_coordinate_states",
  owner, snapshot_id: "snap", observed_at: nowIso, total: 0, returned_count: 0, next_cursor: null, rows: [],
});

type Controls = { mode: "ok" | "intermittent" | "fail" | "recover" | "wave"; poll: number; timeframeRequests: number; timeframeFailOnce: boolean; timeframeFailOnRequest: number | null; expectedMode: "ok" | "ttl-wave" | "sustained-stale"; expectedRequests: number };
// BT #166 r4: flicker-candle-store-t2.json 실측 톱니파. 오너별 정상 갱신 사이클 때문에
// projection_age_ms가 15초 경계를 넘나드는 동안에도 표시가 토글하지 않아야 한다.
const waveSummaryBody = (poll: number) => {
  const servedAt = "2026-12-17T08:14:10Z";
  // poll1 정상, poll2 ectl·kr stale, poll3 ectl·us_period stale, poll4 이후 정상 복귀.
  const ectlAge = poll === 2 || poll === 3 ? 28_000 : 5_000;
  const krAge = poll === 2 ? 20_000 : 2_000;
  const periodAge = poll === 3 ? 18_000 : 3_000;
  const aged = (age: number) => ({ projection_age_ms: age, projection_stale: age > 15_000 });
  return json({
    schema_version: 3,
    ingestion_observability: {
      schema_version: 1, served_at: servedAt,
      ectl: block({
        authority: "ectl_request_ledger", scope: "retained_request_history", unit: "request", market_timezone: null,
        evidence_level: "request_state_reported", coverage_state: "unavailable", coverage_complete: false,
        reported_coverage_complete: null, total: null, processed_count: null, blocker_count: null,
        processing_rate_percent: null, coverage_rate_percent: null, reason: "expected_bucket_evidence_not_projected",
        source_updated_at: "2026-12-17T08:13:39Z", ...aged(ectlAge),
      }),
      kr_incremental: block({
        coverage_state: "reported_incomplete", coverage_complete: false, reported_coverage_complete: false,
        total: 24_540, processed_count: 4_862, blocker_count: 0, processing_rate_percent: 19.8, coverage_rate_percent: 90,
        started_at: "2026-12-16T11:10:00Z", finished_at: "2026-12-16T17:15:50Z", execution_settled: false,
        stopped_reason: "provider_breaker", source_updated_at: "2026-12-16T17:15:50Z", ...aged(krAge),
      }),
      us_incremental: usBlock({
        total: 99_256, processed_count: 12_407, coverage_state: "reported_incomplete",
        coverage_complete: false, reported_coverage_complete: false, processing_rate_percent: 12.5, coverage_rate_percent: 90,
        degraded_reason: "required_checkpoint_field_missing", stopped_reason: "unknown",
        projection_age_ms: 96_059, projection_stale: true, source_updated_at: "2026-12-17T07:51:56Z",
      }),
      us_period_incremental: usBlock({
        total: 37_221, processed_count: 1_649, coverage_state: "reported_incomplete",
        coverage_complete: false, reported_coverage_complete: false, processing_rate_percent: 4.4, coverage_rate_percent: 90,
        started_at: "2026-12-17T07:52:09Z", finished_at: "2026-12-17T07:52:17Z", execution_settled: false,
        stopped_reason: "update_failed", source_updated_at: "2026-12-17T07:52:16Z", ...aged(periodAge),
      }),
    },
  });
};
async function baseMock(page: Page, controls: Controls) {
  await page.route("**/api/candles/ingestion/summary", route => {
    controls.poll += 1;
    if (controls.mode === "wave") return route.fulfill(waveSummaryBody(controls.poll));
    if (controls.mode === "intermittent" && controls.poll === 2) return route.fulfill(json({ error: { code: "projection_unavailable" } }, 503));
    if (controls.mode === "intermittent" && controls.poll === 3) return route.fulfill(summaryBody(true));
    if (controls.mode === "fail") return route.fulfill(json({ error: { code: "badrow_upstream_unavailable" } }, 502));
    return route.fulfill(summaryBody(false));
  });
  await page.route("**/api/candles/ingestion/expected-coordinates?**", route => {
    controls.expectedRequests += 1;
    if (controls.expectedMode === "ttl-wave") {
      const [age, stale] = ttlWaveSteps[Math.min(controls.expectedRequests - 1, ttlWaveSteps.length - 1)];
      return route.fulfill(expectedPage(age, stale));
    }
    if (controls.expectedMode === "sustained-stale" && controls.expectedRequests > 1) {
      return route.fulfill(expectedPage(19_000, true));
    }
    return route.fulfill(expectedPage());
  });
  await page.route("**/api/candles/ingestion/timeframe-progress", route => {
    controls.timeframeRequests += 1;
    if (controls.timeframeFailOnRequest === controls.timeframeRequests) {
      controls.timeframeFailOnRequest = null;
      return route.fulfill(json({ error: { code: "projection_unavailable" } }, 503));
    }
    if (controls.timeframeFailOnce) {
      controls.timeframeFailOnce = false;
      return route.fulfill(json({ error: { code: "projection_unavailable" } }, 503));
    }
    return route.fulfill(timeframeProgress());
  });
  await page.route("**/api/candles/ingestion/requests?**", route => {
    const q = new URL(route.request().url()).searchParams;
    return route.fulfill(emptyPage(q.get("owner") ?? "ectl"));
  });
  await page.route("**/api/candles/ingestion/coordinates?**", route => {
    const q = new URL(route.request().url()).searchParams;
    return route.fulfill(emptyPage(q.get("owner") ?? "kr_incremental"));
  });
}

const readText = (page: Page) => page.evaluate(() => document.body.innerText);
const normalize = (text: string) => text.split("\n").map(line => line.trim()).filter(Boolean).map(line => line.replace(/\d+([.,:]\d+)*/g, "N")).join("\n");
function saveRecord(name: string, record: unknown) {
  if (!recordDir) return;
  fs.mkdirSync(recordDir, { recursive: true });
  fs.writeFileSync(path.join(recordDir, `${name}.json`), `${JSON.stringify(record, null, 2)}\n`);
}
async function shot(page: Page, name: string) {
  if (!shotDir) return;
  fs.mkdirSync(shotDir, { recursive: true });
  await page.screenshot({ path: path.join(shotDir, `${name}.png`), fullPage: true });
}

test("BT #166 간헐 실패(503·저하 캐시) 속 배경 갱신 문구는 변하지 않는다", async ({ page }, info) => {
  test.setTimeout(75_000);
  const controls: Controls = { mode: "intermittent", poll: 0, timeframeRequests: 0, timeframeFailOnce: false, timeframeFailOnRequest: null, expectedMode: "ok", expectedRequests: 0 };
  await baseMock(page, controls);
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(page.getByText("수집 완료 기록", { exact: true })).toBeVisible();
  await expect(page.getByText("범위 초과 · 미검증")).toBeVisible();
  await expect.poll(() => controls.timeframeRequests).toBeGreaterThan(0);
  await shot(page, `bt166-intermittent-initial-${info.project.name}`);
  const timeframeRefresh = page.locator('section[aria-label="주기별 수집 진행률"]').getByRole("button", { name: "새로고침", exact: true });
  const started = Date.now();
  const samples: string[] = [];
  let duringShot = false;
  let timeframeFailed = 0;
  let timeframeRecovered = 0;
  while (Date.now() - started < 17_000) {
    const text = await readText(page);
    samples.push(normalize(text));
    if (samples.length === 2) {
      controls.timeframeFailOnce = true;
      timeframeFailed = controls.timeframeRequests;
      await timeframeRefresh.click();
      await expect.poll(() => controls.timeframeRequests).toBeGreaterThan(timeframeFailed);
      await page.waitForTimeout(150);
    }
    if (samples.length === 4) {
      await timeframeRefresh.click();
      await expect.poll(() => controls.timeframeRequests).toBeGreaterThan(timeframeFailed + 1);
      timeframeRecovered = controls.timeframeRequests;
    }
    if (!duringShot && controls.poll >= 2) {
      duringShot = true;
      await page.waitForTimeout(300);
      await shot(page, `bt166-intermittent-during-${info.project.name}`);
    }
    await page.waitForTimeout(500);
  }
  await shot(page, `bt166-intermittent-after-${info.project.name}`);
  expect(controls.poll).toBeGreaterThanOrEqual(4);
  expect(timeframeFailed).toBeGreaterThanOrEqual(1);
  expect(timeframeRecovered).toBeGreaterThan(timeframeFailed);
  const unique = [...new Set(samples)];
  const record = { scenario: "intermittent", project: info.project.name, polls: controls.poll, timeframeRequests: controls.timeframeRequests, samples: samples.length, unique: unique.length, first: samples[0], changedAt: samples.map((sample, index) => sample === samples[0] ? null : index).filter(index => index !== null) };
  saveRecord(`bt166-intermittent-${info.project.name}`, record);
  expect(unique.length, `문구 기록: ${JSON.stringify(record.changedAt)}`).toBe(1);
  expect(samples[0]).toContain("수집 완료 기록");
  expect(samples[0]).toContain("범위 초과 · 미검증");
});

test("BT #166 지속 실패는 유예 뒤 한 번만 미확인+마지막 성공 시각으로 바뀌고 회복 시 한 번 돌아온다", async ({ page }, info) => {
  test.setTimeout(90_000);
  const controls: Controls = { mode: "fail", poll: 0, timeframeRequests: 0, timeframeFailOnce: false, timeframeFailOnRequest: null, expectedMode: "ok", expectedRequests: 0 };
  await baseMock(page, controls);
  // 첫 성공을 확보한 뒤 다음 폴링부터 지속 실패로 전환한다.
  controls.mode = "ok";
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(page.getByText("수집 완료 기록", { exact: true })).toBeVisible();
  await expect(page.getByText("범위 초과 · 미검증")).toBeVisible();
  await shot(page, `bt166-sustained-normal-${info.project.name}`);
  const normalText = normalize(await readText(page));
  controls.mode = "fail";
  const started = Date.now();
  const samples: { at: number; text: string; raw: string }[] = [];
  let failedAt = -1;
  let recoveredAt = -1;
  let failShot = false;
  let recoverShot = false;
  while (Date.now() - started < 45_000) {
    const raw = await readText(page);
    const text = normalize(raw);
    const at = Date.now() - started;
    samples.push({ at, text, raw });
    if (failedAt < 0 && text.includes("마지막 성공")) {
      failedAt = at;
    } else if (failedAt >= 0 && recoveredAt < 0 && !text.includes("마지막 성공") && controls.poll >= 4) {
      recoveredAt = at;
    }
    if (!failShot && failedAt >= 0) {
      failShot = true;
      await shot(page, `bt166-sustained-failed-${info.project.name}`);
    }
    if (failedAt >= 0 && recoveredAt < 0 && at - failedAt > 5_000) {
      controls.mode = "recover";
    }
    if (recoveredAt >= 0 && at - recoveredAt > 2_500) {
      if (!recoverShot) { recoverShot = true; await shot(page, `bt166-sustained-recovered-${info.project.name}`); }
      break;
    }
    await page.waitForTimeout(500);
  }
  if (!recoverShot) await shot(page, `bt166-sustained-recovered-${info.project.name}`);
  let transitions = 0;
  for (let index = 1; index < samples.length; index += 1) if (samples[index].text !== samples[index - 1].text) transitions += 1;
  const unique = [...new Set(samples.map(sample => sample.text))];
  const failedText = samples.find(sample => sample.text.includes("마지막 성공"))?.raw ?? "";
  const failedNormalized = samples.find(sample => sample.text.includes("마지막 성공"))?.text ?? "";
  const finalText = samples[samples.length - 1]?.text ?? "";
  const record = {
    scenario: "sustained", project: info.project.name, polls: controls.poll, samples: samples.length,
    transitions, unique: unique.length, failedAt, recoveredAt,
    failedLines: failedText.split("\n").filter(line => /미확인|마지막 성공|관측 갱신 실패|일부 자료/.test(line)),
    intervals: samples.map((sample, index) => index === 0 || sample.text === samples[index - 1].text ? null : sample.at).filter(value => value !== null),
  };
  saveRecord(`bt166-sustained-${info.project.name}`, record);
  expect(failedAt).toBeGreaterThanOrEqual(0);
  expect(recoveredAt).toBeGreaterThan(failedAt);
  expect(transitions).toBe(2);
  expect(unique.length).toBe(2);
  expect(samples[0]?.text).toBe(normalText);
  expect(failedText).toContain("수집 상태 미확인");
  expect(failedText).toMatch(/마지막 성공 \d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2} KST/);
  expect(failedNormalized).toContain("수집 상태 미확인");
  expect(finalText).toBe(normalText);
  expect(finalText).not.toContain("마지막 성공");
  expect(finalText).toContain("범위 초과 · 미검증");
});

test("BT #166 timeframe-progress 배경 폴링 단발 503은 수동 클릭 없이 유예 안 자동 재시도로 회복한다", async ({ page }, info) => {
  test.setTimeout(100_000);
  const controls: Controls = { mode: "ok", poll: 0, timeframeRequests: 0, timeframeFailOnce: false, timeframeFailOnRequest: 2, expectedMode: "ok", expectedRequests: 0 };
  await baseMock(page, controls);
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(page.getByText("수집 완료 기록", { exact: true })).toBeVisible();
  await expect.poll(() => controls.timeframeRequests).toBeGreaterThanOrEqual(1);
  const initialText = normalize(await readText(page));
  const started = Date.now();
  const samples: string[] = [];
  let failedRequestSeen = false;
  while (Date.now() - started < 45_000) {
    const text = normalize(await readText(page));
    samples.push(text);
    if (controls.timeframeRequests >= 2) failedRequestSeen = true;
    if (failedRequestSeen && controls.timeframeRequests >= 3) {
      await page.waitForTimeout(1_000);
      samples.push(normalize(await readText(page)));
      break;
    }
    await page.waitForTimeout(500);
  }
  const unique = [...new Set(samples)];
  const record = {
    scenario: "timeframe-background-retry", project: info.project.name, timeframeRequests: controls.timeframeRequests,
    samples: samples.length, unique: unique.length, initial: initialText,
    changedAt: samples.map((sample, index) => sample === samples[0] ? null : index).filter(index => index !== null),
  };
  saveRecord(`bt166-timeframe-retry-${info.project.name}`, record);
  expect(failedRequestSeen, "30초 배경 폴링 단발 503이 응답으로 실제 도착해야 한다").toBe(true);
  expect(controls.timeframeRequests, "수동 클릭 없이 유예 안 자동 재시도가 성공해야 한다").toBeGreaterThanOrEqual(3);
  expect(unique.length, `문구 기록: ${JSON.stringify(record.changedAt)}`).toBe(1);
  expect(samples[0]).toBe(initialText);
});


test("BT #166 r4 flicker-candle-store-t2 톱니파 1초 표본에서 토글 줄 0건", async ({ page }, info) => {
  test.setTimeout(70_000);
  const controls: Controls = { mode: "wave", poll: 0, timeframeRequests: 0, timeframeFailOnce: false, timeframeFailOnRequest: null, expectedMode: "ok", expectedRequests: 0 };
  await baseMock(page, controls);
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(page.getByText("기록된 중단 사유: 증권사 데이터 오류로 중단", { exact: true })).toBeVisible();
  await expect(page.getByText("화면 갱신 보류: 이전 수집 기록으로 상세 조회 불가")).toBeVisible();
  await expect.poll(() => controls.poll).toBeGreaterThanOrEqual(1);
  await shot(page, `bt166-wave-initial-${info.project.name}`);
  const normalizeLines = (text: string) => text.split("\n").map(line => line.trim()).filter(Boolean).map(line => line.replace(/\d+([.,:]+\d+)*/g, "N"));
  const started = Date.now();
  const lineSets: Set<string>[] = [];
  const samples: string[] = [];
  let waveRecoveredAt = -1;
  while (Date.now() - started < 25_000) {
    const text = await readText(page);
    const lines = normalizeLines(text);
    samples.push(lines.join("\n"));
    lineSets.push(new Set(lines));
    if (controls.poll >= 4 && waveRecoveredAt < 0) waveRecoveredAt = Date.now() - started;
    if (waveRecoveredAt >= 0 && Date.now() - started - waveRecoveredAt >= 3_000) break;
    await page.waitForTimeout(1_000);
  }
  await shot(page, `bt166-wave-after-${info.project.name}`);
  const allLines = [...new Set(lineSets.flatMap(set => [...set]))];
  const toggling = allLines.flatMap(line => {
    const pattern = lineSets.map(set => set.has(line));
    let changes = 0;
    for (let index = 1; index < pattern.length; index += 1) if (pattern[index] !== pattern[index - 1]) changes += 1;
    return changes >= 2 ? [{ line: line.slice(0, 160), changes, pattern: pattern.map(value => value ? 1 : 0).join("") }] : [];
  });
  const uniqueLineSets = [...new Set(lineSets.map(set => [...set].sort().join("\n")))];
  const record = {
    scenario: "wave", project: info.project.name, polls: controls.poll, samples: samples.length,
    uniqueLineSets: uniqueLineSets.length, toggling, flickerCount: toggling.length,
    changedAt: samples.map((sample, index) => sample === samples[0] ? null : index).filter(index => index !== null),
  };
  saveRecord(`bt166-wave-${info.project.name}`, record);
  expect(controls.poll, "stale→회복 폴링 사이클을 실제로 겪어야 한다").toBeGreaterThanOrEqual(4);
  expect(waveRecoveredAt, "복귀 뒤 표본 종료").toBeGreaterThanOrEqual(0);
  expect(toggling, `토글 줄: ${JSON.stringify(toggling)}`).toEqual([]);
  expect(uniqueLineSets.length, `줄 집합 기록: ${JSON.stringify(record.changedAt)}`).toBe(1);
  expect(samples[0]).toContain("수집 상태 미확인");
  expect(samples[0]).toContain("기록된 중단 사유: 증권사 데이터 오류로 중단");
  expect(samples[0]).toContain("기록된 중단 사유: 수집 기록상 실패");
});

test("BT #166 잔여 TTL 적응형 배경 갱신: 운영 projection_age 파동과 단발 stale에서 1초 표본 토글 0줄", async ({ page }, info) => {
  test.setTimeout(70_000);
  const controls: Controls = { mode: "ok", poll: 0, timeframeRequests: 0, timeframeFailOnce: false, timeframeFailOnRequest: null, expectedMode: "ttl-wave", expectedRequests: 0 };
  await baseMock(page, controls);
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(page.getByText("범위 초과 · 미검증")).toBeVisible();
  await expect.poll(() => controls.expectedRequests).toBeGreaterThanOrEqual(1);
  await shot(page, `bt166-expected-ttl-initial-${info.project.name}`);
  const started = Date.now();
  const lineSets: Set<string>[] = [];
  const samples: string[] = [];
  let waveCompleteAt = -1;
  while (Date.now() - started < 35_000) {
    const text = await readText(page);
    const lines = normalize(text).split("\n");
    samples.push(lines.join("\n"));
    lineSets.push(new Set(lines));
    if (controls.expectedRequests >= ttlWaveSteps.length && waveCompleteAt < 0) waveCompleteAt = Date.now() - started;
    if (waveCompleteAt >= 0 && Date.now() - started - waveCompleteAt >= 2_000) break;
    await page.waitForTimeout(1_000);
  }
  await shot(page, `bt166-expected-ttl-after-${info.project.name}`);
  const allLines = [...new Set(lineSets.flatMap(set => [...set]))];
  const toggling = allLines.flatMap(line => {
    const pattern = lineSets.map(set => set.has(line));
    let changes = 0;
    for (let index = 1; index < pattern.length; index += 1) if (pattern[index] !== pattern[index - 1]) changes += 1;
    return changes >= 2 ? [{ line: line.slice(0, 160), changes, pattern: pattern.map(value => value ? 1 : 0).join("") }] : [];
  });
  const uniqueLineSets = [...new Set(lineSets.map(set => [...set].sort().join("\n")))];
  const record = {
    scenario: "expected-ttl-wave", project: info.project.name, expectedRequests: controls.expectedRequests,
    samples: samples.length, uniqueLineSets: uniqueLineSets.length, toggling, flickerCount: toggling.length,
    changedAt: samples.map((sample, index) => sample === samples[0] ? null : index).filter(index => index !== null),
  };
  saveRecord(`bt166-expected-ttl-${info.project.name}`, record);
  expect(controls.expectedRequests, "운영 실측 파동과 단발 stale 응답을 실제로 모두 거쳐야 한다").toBeGreaterThanOrEqual(ttlWaveSteps.length);
  expect(waveCompleteAt, "파동 완료 뒤 표본 종료").toBeGreaterThanOrEqual(0);
  expect(toggling, `토글 줄: ${JSON.stringify(toggling)}`).toEqual([]);
  expect(uniqueLineSets.length, `줄 집합 기록: ${JSON.stringify(record.changedAt)}`).toBe(1);
  expect(samples.every(sample => !sample.includes("스냅샷 유효기간"))).toBe(true);
  expect(samples[0]).toContain("범위 초과 · 미검증");
});

test("BT #166 지속 stale(>15초)에서는 만료 배너와 재수집 버튼 잠금이 유지된다", async ({ page }, info) => {
  test.setTimeout(65_000);
  const controls: Controls = { mode: "ok", poll: 0, timeframeRequests: 0, timeframeFailOnce: false, timeframeFailOnRequest: null, expectedMode: "sustained-stale", expectedRequests: 0 };
  await baseMock(page, controls);
  await page.goto(`${gateway}/backtest/markets/candle-store`);
  await expect(page.getByText("범위 초과 · 미검증")).toBeVisible();
  await expect.poll(() => controls.expectedRequests).toBeGreaterThanOrEqual(1);
  const banner = page.getByText(/스냅샷 유효기간\(15초\)이 지나 재수집 버튼이 잠겼습니다/);
  await expect(banner).toBeVisible({ timeout: 30_000 });
  await expect(page.getByText("목록을 새로고침해 주세요").first()).toBeVisible();
  await expect(page.getByText("미확인", { exact: true }).first()).toBeVisible();
  const retryButton = page.getByRole("button", { name: "다시 수집" }).first();
  await expect(retryButton).toBeVisible();
  await expect(retryButton).toBeDisabled();
  await shot(page, `bt166-expected-sustained-expired-${info.project.name}`);
  await page.waitForTimeout(10_000);
  await expect(banner).toBeVisible();
  await expect(retryButton).toBeDisabled();
  await expect(page.getByText("목록을 새로고침해 주세요").first()).toBeVisible();
  await shot(page, `bt166-expected-sustained-locked-${info.project.name}`);
  const record = {
    scenario: "expected-sustained-stale", project: info.project.name, expectedRequests: controls.expectedRequests,
    bannerVisible: await banner.isVisible(), retryDisabled: await retryButton.isDisabled(),
  };
  saveRecord(`bt166-expected-sustained-${info.project.name}`, record);
  expect(controls.expectedRequests).toBeGreaterThanOrEqual(3);
});
