import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

import {
  REIMPORT_FRESHNESS_TTL_MS,
  evaluateReimportFreshness,
  type Collectors,
  type ReimportPollClock,
} from "./candle-reimport";
import { collectorStatusSummary } from "./ingestion-controls";
import {
  BACKFILL_STALE_THRESHOLD_MS,
  decodeTimeframeProgress,
  formatEta,
  isBackfillUpdatedAtStale,
  resolveBackfillDisplay,
  type BackfillSummary,
  type TimeframeProgress,
} from "./timeframe-progress";
import { isMarketIncrementalUpdateActive } from "./ingestion-display";
import { decodeIngestionObservability, type ObservationView } from "./ingestion-observability";
import { IngestionObservationCards } from "../../components/markets/IngestionObservationCards";
import { TimeframeProgressView } from "../../components/markets/TimeframeProgressTable";

const readPanel = (name: string) => fs.readFileSync(new URL(`../../components/markets/${name}`, import.meta.url), "utf8");

// ---------- ING-P2-1: 다시 받기 수집기 상태 미확인 ----------

const collectorsState = (over: Partial<Collectors> = {}): Collectors => ({
  paused: false, drained: false, maintenance: false, observed_at: "2026-12-22T08:27:00Z", ...over,
});

const clock = <T,>(data: T | null, over: Partial<Omit<ReimportPollClock, "data">> = {}): ReimportPollClock & { data: T | null } => ({
  data, failed: false, failureSincePerfMs: null, lastSuccessPerfMs: 90_000, ...over,
});

test("ING-P2-1: 수집기 상태가 정상이면 작업 목록 503 이어도 수집기 상태를 미확인으로 표시하지 않는다", () => {
  const livePerfNow = 100_000;
  const collectorsPoll = { ...clock(collectorsState(), { lastSuccessPerfMs: livePerfNow - 1_000 }), data: collectorsState() };
  const runsPoll = clock<unknown>(null, { failed: true, failureSincePerfMs: livePerfNow - 5_000, lastSuccessPerfMs: null });
  const result = evaluateReimportFreshness({ collectorsPoll, runsPoll, manual: [false, false, false], livePerfNow });
  assert.equal(result.collectorsFresh, true);
  assert.equal(result.runsFresh, false);
  assert.equal(result.readyFresh, false);
  assert.equal(result.ready, false);
  assert.equal(result.initialLoadFailed, false);
  const summary = collectorStatusSummary(collectorsPoll.data, result.collectorsFresh, false, { busy: false });
  assert.equal(summary.label, "수집 허용 중");
  assert.notEqual(summary.label, "수집기 상태 미확인");
});

test("ING-P2-1: 파괴적 유지보수 ready 는 drained·수동 확인·15초 만료·유예 모두 지킨다", () => {
  const livePerfNow = 100_000;
  const drained = collectorsState({ paused: true, drained: true });
  const freshCollectors = { ...clock(drained, { lastSuccessPerfMs: livePerfNow - 1_000 }), data: drained };
  const freshRuns = clock({ history: [], run: null }, { lastSuccessPerfMs: livePerfNow - 1_000 });
  const readyInput = { collectorsPoll: freshCollectors, runsPoll: freshRuns, manual: [true, true, true], livePerfNow };

  const ready = evaluateReimportFreshness(readyInput);
  assert.equal(ready.readyFresh, true);
  assert.equal(ready.ready, true);

  const notDrainedCollectors = { ...clock(collectorsState({ paused: true, drained: false }), { lastSuccessPerfMs: livePerfNow - 1_000 }) };
  notDrainedCollectors.data = collectorsState({ paused: true, drained: false });
  assert.equal(evaluateReimportFreshness({ ...readyInput, collectorsPoll: notDrainedCollectors }).ready, false);

  assert.equal(evaluateReimportFreshness({ ...readyInput, manual: [true, true, false] }).ready, false);

  const expiredCollectors = { ...clock(drained, { lastSuccessPerfMs: livePerfNow - REIMPORT_FRESHNESS_TTL_MS }), data: drained };
  const expired = evaluateReimportFreshness({ ...readyInput, collectorsPoll: expiredCollectors });
  assert.equal(expired.collectorsFresh, false);
  assert.equal(expired.readyFresh, false);
  assert.equal(expired.ready, false);

  const graceCollectors = { ...clock(drained, { lastSuccessPerfMs: livePerfNow - 10_000, failureSincePerfMs: livePerfNow - 1_000 }), data: drained };
  const grace = evaluateReimportFreshness({ ...readyInput, collectorsPoll: graceCollectors });
  assert.equal(grace.collectorsFresh, true);
  assert.equal(grace.collectorsReadyFresh, false);
  assert.equal(grace.readyFresh, false);
  assert.equal(grace.ready, false);

  const expiredRuns = clock({ history: [], run: null }, { lastSuccessPerfMs: livePerfNow - REIMPORT_FRESHNESS_TTL_MS });
  const runsExpired = evaluateReimportFreshness({ ...readyInput, runsPoll: expiredRuns });
  assert.equal(runsExpired.runsFresh, false);
  assert.equal(runsExpired.readyFresh, false);
  assert.equal(runsExpired.ready, false);
});

test("ING-P2-1: 두 채널 모두 초기 실패일 때만 전체 화면 폴백과 미확인 표시로 간다", () => {
  const livePerfNow = 100_000;
  const failedCollectors = clock<Collectors>(null, { failed: true, failureSincePerfMs: livePerfNow - 1_000, lastSuccessPerfMs: null });
  const failedRuns = clock<unknown>(null, { failed: true, failureSincePerfMs: livePerfNow - 1_000, lastSuccessPerfMs: null });
  const result = evaluateReimportFreshness({ collectorsPoll: failedCollectors, runsPoll: failedRuns, manual: [true, true, true], livePerfNow });
  assert.equal(result.initialLoadFailed, true);
  assert.equal(result.collectorsFresh, false);
  assert.equal(collectorStatusSummary(null, result.collectorsFresh, false, { busy: false }).label, "수집기 상태 미확인");

  const runsOnly = evaluateReimportFreshness({
    collectorsPoll: { ...clock(collectorsState(), { lastSuccessPerfMs: livePerfNow - 1_000 }) },
    runsPoll: failedRuns, manual: [false, false, false], livePerfNow,
  });
  assert.equal(runsOnly.initialLoadFailed, false);
});

test("ING-P2-1: CandleReimportPanel 은 수집기·작업 목록 채널을 분리하고 readyFresh 가드를 유지한다", () => {
  const source = readPanel("CandleReimportPanel.tsx");
  assert.ok(!/Promise\.all\(\[[^\]]*getCollectors/.test(source));
  assert.match(source, /evaluateReimportFreshness/);
  assert.match(source, /fresh=\{collectorsFresh\}/);
  assert.ok(source.includes("approvedHash") && source.includes("readyFresh"));
  assert.match(source, /resetCollectorsPoll/);
  assert.match(source, /resetRunsPoll/);
  assert.match(source, /기존 데이터 백업 → 수집 잠시 멈춤 → 새로 받아 검사 → \(확인\) → 교체 → 수집 재개/);
  assert.match(source, /새로 받은 데이터 검사/);
  assert.match(source, /ensureOpsSession/);
  assert.ok(source.includes('import "./markets-redesign.css";'));
});

// ---------- ING-P2-2: 과거 데이터 채우기 KR ETA 고착 ----------

const observedAt = "2026-12-22T08:27:00Z";

const krStaleBackfill = (over: Partial<BackfillSummary> = {}): BackfillSummary => ({
  running: true, done: 969, total: 42999, errors: 0, progress_percent: 2.3,
  started_at: "2026-12-22T01:00:00Z", updated_at: "2026-12-22T01:40:41Z", finished_at: null,
  rate_per_hour: 140, eta_seconds: 1_073_220, eta_status: "running", ...over,
});

const progressOf = (krBackfill: Partial<BackfillSummary>, update?: { running?: boolean }): TimeframeProgress =>
  decodeTimeframeProgress({
    schema_version: 1, observed_at: observedAt, cached: false,
    markets: [
      {
        market: "kr", target_daily_symbols: 4308, target_minute_symbols: 4308,
        backfill: krStaleBackfill(krBackfill),
        ...(update !== undefined ? { update } : {}),
        rows: [{ market: "kr", venue: "krx", timeframe: "D", target_count: 4308, stored_count: 322, remaining_count: 3986, progress_percent: 7.5, oldest_date: "1999-11-04", newest_date: "2026-12-21" }],
      },
      {
        market: "us", target_daily_symbols: 10, target_minute_symbols: 10,
        backfill: krStaleBackfill({ running: false, done: 10, total: 10, updated_at: "", rate_per_hour: null, eta_seconds: null, eta_status: "idle" }),
        rows: [{ market: "us", venue: "us", timeframe: "D", target_count: 10, stored_count: 10, remaining_count: 0, progress_percent: 100, oldest_date: "2011-01-03", newest_date: "2026-12-21" }],
      },
    ],
  });

const observationBlock = (extra: Record<string, unknown> = {}) => ({
  market_timezone: "Asia/Seoul",
  authority: "kr_update_checkpoint",
  scope: "frozen_campaign",
  unit: "planned_task",
  snapshot_id: "kr-one",
  observed_at: observedAt,
  source_updated_at: observedAt,
  availability: "available",
  reason: null,
  target: { target_date: "2026-12-22" },
  coverage_state: "reported_incomplete",
  coverage_complete: false,
  reported_coverage_complete: false,
  total: 100,
  processed_count: 10,
  processing_rate_percent: 10,
  coverage_rate_percent: 40,
  blocker_count: 0,
  projection_age_ms: 1,
  projection_stale: false,
  target_freshness: "not_evaluated",
  evidence_level: "checkpoint_reported",
  current_store_verification: "not_performed",
  ...extra,
});

const observationsOf = (krExtra: Record<string, unknown> = {}): ObservationView => decodeIngestionObservability({
  schema_version: 3,
  basis_changes: { schema_version: 1, total: 0, truncated: false, items: [] },
  ingestion_observability: {
    schema_version: 1,
    ectl: { status: "unavailable" },
    kr_incremental: observationBlock(krExtra),
    us_incremental: observationBlock({
      authority: "us_update_checkpoint",
      scope: "frozen_run_with_retained_isolation",
      unit: "planned_leg",
      market_timezone: "America/New_York",
      snapshot_id: "us-one",
    }),
  },
});

const activeKrUpdate = {
  execution_settled: false,
  started_at: "2026-12-22T08:00:00Z",
  finished_at: null,
  stopped_reason: null,
};

const renderCards = (observations: ObservationView, progress: TimeframeProgress) =>
  renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations, freshness: { receivedAtMs: performance.now(), readFailed: false }, progress,
  }));

const renderTable = (progress: TimeframeProgress, observations: ObservationView | null = null) =>
  renderToStaticMarkup(React.createElement(TimeframeProgressView, { data: progress, filter: "kr", error: null, observations }));

test("ING-P2-2: 실측 KR stale 백필 + 활성 정기 갱신이면 두 화면 모두 정기 갱신 대기 중을 표시한다", () => {
  const observations = observationsOf(activeKrUpdate);
  assert.equal(isMarketIncrementalUpdateActive(observations, "kr"), true);
  const progress = progressOf({});
  const cards = renderCards(observations, progress);
  assert.match(cards, /정기 갱신 대기 중/);
  assert.ok(!cards.includes("298시간"));
  assert.ok(!cards.includes("140건/시간"));
  const table = renderTable(progress, observations);
  assert.match(table, /과거 데이터 채우기 대기 중/);
  assert.match(table, /정기 갱신 대기 중/);
  assert.ok(!table.includes("298시간"));
  assert.ok(!table.includes("140건/시간"));
});

test("ING-P2-2: 활성 정기 갱신이 없고 갱신 시각만 15분 이상 stale 이면 속도 재계산 중을 표시한다", () => {
  const observations = observationsOf({ execution_settled: true, started_at: "2026-12-22T07:00:00Z", finished_at: "2026-12-22T07:30:00Z", stopped_reason: null });
  assert.equal(isMarketIncrementalUpdateActive(observations, "kr"), false);
  const progress = progressOf({});
  const cards = renderCards(observations, progress);
  assert.match(cards, /나머지 받는 중 · 속도 재계산 중/);
  assert.ok(!cards.includes("298시간"));
  assert.ok(!cards.includes("140건/시간"));
  const table = renderTable(progress, observations);
  assert.match(table, /과거 데이터 채우기 실행 중/);
  assert.match(table, /남은 시간 속도 재계산 중/);
  assert.ok(!table.includes("298시간"));
  assert.ok(!table.includes("140건/시간"));
});

test("ING-P2-2: market.update.running=true 이면 최근 갱신 시각이어도 정기 갱신 대기 중으로 덮는다", () => {
  const progress = progressOf({ updated_at: "2026-12-22T08:25:00Z", eta_seconds: 76_020 }, { running: true });
  assert.equal(progress.markets[0].update?.running, true);
  const observations = observationsOf({ execution_settled: true, started_at: "2026-12-22T07:00:00Z", finished_at: "2026-12-22T07:30:00Z", stopped_reason: null });
  const cards = renderCards(observations, progress);
  assert.match(cards, /정기 갱신 대기 중/);
  assert.ok(!cards.includes("약 21시간 7분"));
  assert.ok(!cards.includes("140건/시간"));
  const table = renderTable(progress, observations);
  assert.match(table, /과거 데이터 채우기 대기 중/);
  assert.match(table, /정기 갱신 대기 중/);
  assert.ok(!table.includes("약 21시간 7분"));
  assert.ok(!table.includes("140건/시간"));

  assert.throws(() => decodeTimeframeProgress({
    schema_version: 1, observed_at: observedAt, cached: false,
    markets: [{ market: "kr", target_daily_symbols: null, target_minute_symbols: null, backfill: krStaleBackfill(), rows: [], update: "broken" }],
  }));
  assert.throws(() => decodeTimeframeProgress({
    schema_version: 1, observed_at: observedAt, cached: false,
    markets: [{ market: "kr", target_daily_symbols: null, target_minute_symbols: null, backfill: krStaleBackfill(), rows: [], update: { running: "yes" } }],
  }));
});

test("ING-P2-2: yielded 상태는 디코딩·formatEta·SSR 에서 정기 갱신 대기 중으로 표시된다", () => {
  const progress = progressOf({ eta_status: "yielded" });
  assert.equal(progress.markets[0].backfill.eta_status, "yielded");
  assert.equal(formatEta(1_073_220, "yielded"), "정기 갱신 대기 중");
  assert.equal(formatEta(null, "yielded"), "정기 갱신 대기 중");
  assert.equal(formatEta(5400, "running"), "약 1시간 30분");
  const observations = observationsOf({ execution_settled: true, started_at: "2026-12-22T07:00:00Z", finished_at: "2026-12-22T07:30:00Z", stopped_reason: null });
  const cards = renderCards(observations, progress);
  assert.match(cards, /정기 갱신 대기 중/);
  assert.ok(!cards.includes("298시간"));
  const table = renderTable(progress, observations);
  assert.match(table, /과거 데이터 채우기 대기 중/);
  assert.match(table, /정기 갱신 대기 중/);
  assert.ok(!table.includes("298시간"));
  assert.ok(!table.includes("140건/시간"));
  assert.throws(() => decodeTimeframeProgress({
    schema_version: 1, observed_at: observedAt, cached: false,
    markets: [{ market: "kr", target_daily_symbols: null, target_minute_symbols: null, backfill: krStaleBackfill({ eta_status: "soon" as BackfillSummary["eta_status"] }), rows: [] }],
  }));
});

test("ING-P2-2: 최근 갱신 중인 정상 백필은 기존 ETA 와 처리 속도를 그대로 표시한다", () => {
  const progress = progressOf({ updated_at: "2026-12-22T08:25:00Z", eta_seconds: 76_020 }, { running: false });
  const observations = observationsOf({ execution_settled: true, started_at: "2026-12-22T07:00:00Z", finished_at: "2026-12-22T07:30:00Z", stopped_reason: null });
  const cards = renderCards(observations, progress);
  assert.match(cards, /나머지 받는 중 · 약 21시간 7분/);
  assert.ok(!cards.includes("정기 갱신 대기 중"));
  const table = renderTable(progress, observations);
  assert.match(table, /과거 데이터 채우기 실행 중/);
  assert.match(table, /처리 속도 140건\/시간/);
  assert.match(table, /남은 시간 약 21시간 7분/);
  assert.ok(!table.includes("정기 갱신 대기 중"));
});

test("ING-P2-2: 갱신 시각 14분 59초는 정상, 15분 00초는 속도 재계산 중 경계이다", () => {
  const nowMs = Date.parse(observedAt);
  assert.equal(BACKFILL_STALE_THRESHOLD_MS, 15 * 60_000);
  const updatedAt = (secondsAgo: number) => new Date(nowMs - secondsAgo * 1000).toISOString();
  assert.equal(isBackfillUpdatedAtStale(updatedAt(14 * 60 + 59), nowMs), false);
  assert.equal(isBackfillUpdatedAtStale(updatedAt(15 * 60), nowMs), true);
  assert.equal(isBackfillUpdatedAtStale("", nowMs), false);
  assert.equal(isBackfillUpdatedAtStale(null, nowMs), false);
  assert.equal(isBackfillUpdatedAtStale("not-a-date", nowMs), false);
  assert.equal(isBackfillUpdatedAtStale(updatedAt(15 * 60), Number.NaN), false);

  const base = krStaleBackfill({ updated_at: updatedAt(14 * 60 + 59), eta_seconds: 76_020 });
  const atBoundary = resolveBackfillDisplay(base, { observedAt });
  assert.equal(atBoundary.kind, "normal");
  assert.equal(atBoundary.etaText, "약 21시간 7분");
  assert.equal(atBoundary.showRate, true);
  assert.equal(atBoundary.statusText, "실행 중");

  const stale = resolveBackfillDisplay({ ...base, updated_at: updatedAt(15 * 60) }, { observedAt });
  assert.equal(stale.kind, "stale");
  assert.equal(stale.etaText, "속도 재계산 중");
  assert.equal(stale.summaryText, "나머지 받는 중 · 속도 재계산 중");
  assert.equal(stale.statusText, "실행 중");
  assert.equal(stale.showRate, false);

  const yielded = resolveBackfillDisplay({ ...base, updated_at: updatedAt(15 * 60) }, { observedAt, incrementalUpdateActive: true });
  assert.deepEqual(yielded, {
    kind: "yielded", etaText: "정기 갱신 대기 중", summaryText: "정기 갱신 대기 중", statusText: "대기 중", showRate: false,
  });
});
