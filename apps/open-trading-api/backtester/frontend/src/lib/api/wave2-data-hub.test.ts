import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  BadRowBatchError, chunkBadRowSelections, changeBadRowsInChunks, dateFromYearsAgo,
  type Selection,
} from "./provider-bad-rows";
import {
  aggregateCoverageMatrix, expectedRetryNeedsFreshSnapshot, findFreshExpectedRow,
  formatTimeframeDisplay, formatVenueDisplay, isAssembledMinuteTimeframe,
} from "./ingestion-display";
import { decodeIngestionObservability, type ObservationView } from "./ingestion-observability";
import { IngestionObservationCards } from "../../components/markets/IngestionObservationCards";
import { BasisChangePanel } from "../../components/markets/BasisChangePanel";
import { ManualIngestionPanel } from "../../components/markets/ManualIngestionPanel";
import { TimeframeProgressView } from "../../components/markets/TimeframeProgressTable";
import { ProviderBadRowsPanel } from "../../components/markets/ProviderBadRowsPanel";
import type { TimeframeProgress } from "./timeframe-progress";

const h = (n: number, c = "a") => `${c.repeat(64 - n.toString(16).length)}${n.toString(16)}`;
const selection = (n: number): Selection => ({ id: h(n), revision: 1, raw_row_sha256: h(n, "b") });

test("chunkBadRowSelections merges exact duplicates, rejects conflicts, sorts and splits 45 into 20/20/5", () => {
  const items = Array.from({ length: 45 }, (_, i) => selection(45 - i));
  const chunks = chunkBadRowSelections([...items, items[3], items[10]]);
  assert.deepEqual(chunks.map(chunk => chunk.length), [20, 20, 5]);
  const flat = chunks.flat();
  assert.equal(flat.length, 45);
  assert.deepEqual(flat.map(item => item.id), [...flat.map(item => item.id)].sort());
  assert.throws(() => chunkBadRowSelections([items[0], { ...items[0], revision: 2 }]), BadRowBatchError);
  assert.throws(() => chunkBadRowSelections([items[0], { ...items[0], raw_row_sha256: h(1, "c") }]), BadRowBatchError);
  assert.throws(() => chunkBadRowSelections(items, 21), BadRowBatchError);
  assert.deepEqual(chunkBadRowSelections([]), []);
});

test("changeBadRowsInChunks processes 25 items as two sequential challenged chunks with unique keys and progress", async () => {
  const original = globalThis.fetch;
  const calls: { path: string; body: Record<string, unknown> }[] = [];
  let challengeCount = 0;
  globalThis.fetch = async (input, init) => {
    const path = String(input);
    const body = JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>;
    calls.push({ path, body });
    if (path.endsWith("/api/system/ops/challenges")) {
      challengeCount += 1;
      return Response.json({ challenge_id: `challenge-${challengeCount}`, expires_at: "2026-12-20T00:00:00Z", ttl_seconds: 60 });
    }
    return Response.json({ status: "success", revision: 1, approval_revision: 1, items: [], request_id: `req-${challengeCount}` });
  };
  try {
    const progress: Array<{ completedChunks: number; totalChunks: number; processedItems: number; totalItems: number }> = [];
    const results = await changeBadRowsInChunks("approve", "token", Array.from({ length: 25 }, (_, i) => selection(i + 1)), "증권사 원천 이상치 결손 확정", "batch-a", p => progress.push({ ...p }));
    assert.equal(results.length, 2);
    const mutations = calls.filter(call => call.path.endsWith("/api/system/ops/provider-bad-rows/approve"));
    assert.equal(mutations.length, 2);
    assert.deepEqual(mutations.map(call => call.body.idempotency_key), ["batch-a-chunk-1", "batch-a-chunk-2"]);
    assert.equal((mutations[0].body.items as Selection[]).length, 20);
    assert.equal((mutations[1].body.items as Selection[]).length, 5);
    assert.deepEqual(progress.map(p => [p.completedChunks, p.totalChunks, p.processedItems, p.totalItems]), [
      [0, 2, 0, 25],
      [1, 2, 20, 25],
      [2, 2, 25, 25],
    ]);
  } finally { globalThis.fetch = original; }
});

test("changeBadRowsInChunks reports mid-run failure with partial progress and rethrows the HTTP error", async () => {
  const original = globalThis.fetch;
  let mutationCount = 0;
  globalThis.fetch = async (input) => {
    const path = String(input);
    if (path.endsWith("/api/system/ops/challenges")) return Response.json({ challenge_id: "c", expires_at: "2026-12-20T00:00:00Z", ttl_seconds: 60 });
    mutationCount += 1;
    if (mutationCount === 2) return Response.json({ error: { code: "rate_limited" } }, { status: 429 });
    return Response.json({ status: "success", revision: 1, approval_revision: 1, items: [], request_id: "r" });
  };
  try {
    const progress: Array<{ completedChunks: number; processedItems: number; failedChunk?: number }> = [];
    await assert.rejects(
      changeBadRowsInChunks("approve", "token", Array.from({ length: 45 }, (_, i) => selection(i + 1)), "사유", "batch-b", p => progress.push({ ...p })),
      (error: unknown) => (error as { statusCode?: number }).statusCode === 429,
    );
    assert.deepEqual(progress.at(-1), { completedChunks: 1, totalChunks: 3, processedItems: 20, totalItems: 45, failedChunk: 2 });
    assert.throws(() => chunkBadRowSelections([selection(1), { ...selection(1), revision: 9 }]), BadRowBatchError);
  } finally { globalThis.fetch = original; }
});

test("dateFromYearsAgo returns a deterministic UTC cutoff date", () => {
  assert.equal(dateFromYearsAgo(3, new Date("2026-12-20T12:00:00Z")), "2023-12-20");
});

const progressFixture = (): TimeframeProgress => ({
  schema_version: 1,
  observed_at: "2026-12-20T00:00:00Z",
  cached: false,
  markets: [
    {
      market: "kr", target_daily_symbols: 100, target_minute_symbols: 100,
      backfill: { running: false, done: 0, total: 100, errors: 0, progress_percent: 0, started_at: "", updated_at: "", finished_at: null, rate_per_hour: null, eta_seconds: null, eta_status: "idle" },
      rows: [
        { market: "kr", venue: "krx", timeframe: "D", target_count: 100, stored_count: 80, remaining_count: 20, progress_percent: 80, oldest_date: "2000-01-03", newest_date: "2026-12-19" },
        { market: "kr", venue: "krx", timeframe: "3m", target_count: 100, stored_count: 0, remaining_count: 100, progress_percent: 0, oldest_date: null, newest_date: null },
        { market: "kr", venue: "nxt", timeframe: "1m", target_count: 0, stored_count: 0, remaining_count: 0, progress_percent: null, oldest_date: null, newest_date: null },
      ],
    },
    {
      market: "us", target_daily_symbols: 10, target_minute_symbols: 10,
      backfill: { running: true, done: 5, total: 10, errors: 0, progress_percent: 50, started_at: "", updated_at: "", finished_at: null, rate_per_hour: 120, eta_seconds: 5400, eta_status: "running" },
      rows: [
        { market: "us", venue: "us", timeframe: "W", target_count: 10, stored_count: 5, remaining_count: 5, progress_percent: 50, oldest_date: "2011-01-03", newest_date: "2026-12-14" },
      ],
    },
  ],
});

const observationsFixture = (basisChanges?: unknown): ObservationView => decodeIngestionObservability({
  schema_version: 3,
  ...(basisChanges !== undefined ? { basis_changes: basisChanges } : {}),
  ingestion_observability: {
    schema_version: 1,
    ectl: { status: "unavailable" },
    kr_incremental: {
      market_timezone: "Asia/Seoul", authority: "kr_update_checkpoint", scope: "frozen_campaign", unit: "planned_task",
      snapshot_id: "kr-one", observed_at: "2026-12-20T00:00:00Z", source_updated_at: "2026-12-20T00:00:00Z",
      availability: "available", reason: null, target: { target_date: "2026-12-19" }, coverage_state: "reported_incomplete",
      coverage_complete: false, reported_coverage_complete: false, total: 100, processed_count: 100, processing_rate_percent: 100,
      coverage_rate_percent: 80, blocker_count: 0, projection_age_ms: 1, projection_stale: false,
      target_freshness: "not_evaluated", evidence_level: "checkpoint_reported", current_store_verification: "not_performed",
      issue_counts: { provider_transient: 12, basis_other: 8 },
      issue_counts_by_timeframe: { D: { provider_transient: 10 } },
    },
    us_incremental: {
      market_timezone: "America/New_York", authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg",
      snapshot_id: "us-one", observed_at: "2026-12-20T00:00:00Z", source_updated_at: "2026-12-20T00:00:00Z",
      availability: "available", reason: null, target: { target_date: "2026-12-19" }, coverage_state: "reported_incomplete",
      coverage_complete: false, reported_coverage_complete: false, total: 10, processed_count: 5, processing_rate_percent: 50,
      coverage_rate_percent: 50, blocker_count: 0, projection_age_ms: 1, projection_stale: false,
      target_freshness: "not_evaluated", evidence_level: "checkpoint_reported", current_store_verification: "not_performed",
      issue_counts: { provider_transient: 3 },
    },
  },
});

test("aggregateCoverageMatrix builds 3-color ratios, handles held counts, assembled minutes and zero targets", () => {
  const rows = aggregateCoverageMatrix(progressFixture(), observationsFixture());
  const daily = rows.find(row => row.market === "kr" && row.timeframe === "D")!;
  assert.equal(daily.venueLabel, "국내 · 한국거래소");
  assert.equal(daily.timeframeLabel, "일봉");
  assert.equal(daily.storedCount, 80);
  assert.equal(daily.heldCount, 10);
  assert.equal(daily.inProgressCount, 10);
  assert.ok(Math.abs(daily.securedPct + daily.inProgressPct + daily.heldPct - 100) < 1e-9);
  assert.equal(daily.status, "held");
  const assembled = rows.find(row => row.market === "kr" && row.timeframe === "3m")!;
  assert.equal(assembled.assembled, true);
  assert.equal(assembled.assembledUnstored, true);
  assert.equal(assembled.status, "assembled");
  assert.equal(assembled.timeframeLabel, "3분봉");
  const empty = rows.find(row => row.market === "kr" && row.venue === "nxt")!;
  assert.equal(empty.status, "empty");
  assert.equal(empty.securedPct, 0);
  assert.ok(Number.isFinite(empty.securedPct) && Number.isFinite(empty.inProgressPct) && Number.isFinite(empty.heldPct));
  assert.equal(empty.venueLabel, "국내 · 넥스트레이드");
  const us = rows.find(row => row.market === "us" && row.timeframe === "W")!;
  assert.equal(us.venueLabel, "미국 · 정규장");
  assert.equal(us.timeframeLabel, "주봉");
  assert.equal(us.owner, "us_period_incremental");
  assert.deepEqual(aggregateCoverageMatrix(null), []);
});

test("venue/timeframe display helpers and assembled-minute predicate never expose raw codes", () => {
  assert.equal(formatVenueDisplay("krx"), "국내 · 한국거래소");
  assert.equal(formatVenueDisplay("nxt"), "국내 · 넥스트레이드");
  assert.equal(formatVenueDisplay("us"), "미국 · 정규장");
  assert.equal(formatVenueDisplay("after"), "미국 · 애프터마켓");
  assert.equal(formatVenueDisplay("KRX"), "국내 · 한국거래소");
  assert.equal(formatVenueDisplay("US"), "미국 · 정규장");
  for (const raw of ["KRX", "NXT", "US"]) assert.ok(!formatVenueDisplay(raw).includes(raw));
  assert.equal(formatTimeframeDisplay("D"), "일봉");
  assert.equal(formatTimeframeDisplay("W"), "주봉");
  assert.equal(formatTimeframeDisplay("M"), "월봉");
  assert.equal(formatTimeframeDisplay("Y"), "연봉");
  assert.equal(formatTimeframeDisplay("1m"), "1분봉");
  assert.equal(formatTimeframeDisplay("60m"), "60분봉");
  assert.equal(isAssembledMinuteTimeframe("3m"), true);
  assert.equal(isAssembledMinuteTimeframe("5m"), true);
  assert.equal(isAssembledMinuteTimeframe("60m"), true);
  assert.equal(isAssembledMinuteTimeframe("120m"), true);
  assert.equal(isAssembledMinuteTimeframe("1m"), false);
  assert.equal(isAssembledMinuteTimeframe("D"), false);
});

test("15-second snapshot refresh helpers decide when to refetch and resolve the fresh row", () => {
  assert.equal(expectedRetryNeedsFreshSnapshot({ hasSnapshot: false, expired: false, untrusted: false }), true);
  assert.equal(expectedRetryNeedsFreshSnapshot({ hasSnapshot: true, expired: true, untrusted: false }), true);
  assert.equal(expectedRetryNeedsFreshSnapshot({ hasSnapshot: true, expired: false, untrusted: true }), true);
  assert.equal(expectedRetryNeedsFreshSnapshot({ hasSnapshot: true, expired: false, untrusted: false, projectionStale: true }), true);
  assert.equal(expectedRetryNeedsFreshSnapshot({ hasSnapshot: true, expired: false, untrusted: false, projectionStale: false }), false);
  const rows = [{ row_id: "row-1", coordinate_id: "coord-1", value: "fresh" }, { row_id: "row-2", coordinate_id: "coord-2", value: "other" }];
  assert.equal(findFreshExpectedRow(rows, { row_id: "row-1", coordinate_id: "coord-x" })?.value, "fresh");
  assert.equal(findFreshExpectedRow(rows, { row_id: "missing", coordinate_id: "coord-2" })?.value, "other");
  assert.equal(findFreshExpectedRow(rows, { row_id: "missing", coordinate_id: "missing" }), null);
});

test("SSR surfaces render investor terminology without raw codes or internal developer terms", () => {
  const observations = observationsFixture();
  const cards = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations,
    freshness: { receivedAtMs: performance.now(), readFailed: false },
    progress: progressFixture(),
    badRows: { status: "ready", kr: 12, us: 7 },
  }));
  for (const raw of ["소급 변경", "격리 이력", "이월 보류", "백필", "딥닝", "WAL", "처리율", "요청 처리 이력", "저장 확보율 48.3%"]) {
    assert.ok(!cards.includes(raw), `cards must not expose ${raw}`);
  }
  assert.match(cards, /정상 확보 \(백테스트 가능\)/);
  assert.match(cards, /현재 수집 진행 중/);
  assert.match(cards, /수집 보류·재시도 대기/);
  assert.match(cards, /차단된 이상치 봉/);
  assert.match(cards, /백테스트 오염 자동 차단됨/);
  assert.match(cards, /120건\/시간/);
  assert.match(cards, /약 1시간 30분/);
  assert.match(cards, /href="\/provider-bad-rows"/);

  const matrix = renderToStaticMarkup(React.createElement(TimeframeProgressView, { data: progressFixture(), filter: "all", error: null, observations }));
  for (const raw of [">KRX<", ">krx<", ">US<", ">NXT<", ">D<", ">W<", ">1m<", ">3m<"]) {
    assert.ok(!matrix.includes(raw), `matrix must not expose raw code ${raw}`);
  }
  assert.match(matrix, /국내 · 한국거래소/);
  assert.match(matrix, /미국 · 정규장/);
  assert.match(matrix, /1분봉에서 자동 계산/);
  assert.match(matrix, /보류 10건/);

  const basis = renderToStaticMarkup(React.createElement(BasisChangePanel, {
    observations: observationsFixture({ schema_version: 1, total: 1, truncated: false, items: [
      { market: "kr", venue: "krx", symbol: "005930", period: "D", detected_at: "2026-12-15T01:00:00Z", issue_kind: "kis_scale_mismatch", reference_bucket: "2026-12-12", ratio: 0.5, receiving: false },
    ] }),
  }));
  assert.ok(!basis.includes("소급 변경"));
  assert.ok(!basis.includes("이 좌표를 쓰는"));
  assert.match(basis, /수정주가 변동 감지/);
  assert.match(basis, /이 종목·주기를 쓰는 백테스트/);
  assert.match(basis, /목록 펼치기/);

  const manual = renderToStaticMarkup(React.createElement(ManualIngestionPanel));
  for (const raw of ["백필", "증분 갱신", "심도 딥닝"]) assert.ok(!manual.includes(raw), `manual panel must not expose ${raw}`);
  assert.match(manual, /과거 데이터 채우기/);
  assert.match(manual, /최신 봉 업데이트/);
  assert.match(fs.readFileSync(new URL("../../components/markets/ManualIngestionPanel.tsx", import.meta.url), "utf8"), /미국 과거 1분봉 기간 넓히기/);
  assert.ok(!/>D</.test(manual) && !/>1m</.test(manual));

  const badRows = renderToStaticMarkup(React.createElement(ProviderBadRowsPanel));
  assert.match(badRows, /백테스트 오염 자동 차단됨/);
  assert.match(badRows, /최근 3년 오류만/);
  assert.match(badRows, /일봉만/);
  assert.match(badRows, /가격 0 이하/);
  assert.match(badRows, /고가·저가 범위 위반/);
  assert.match(badRows, /시각 오류/);
  assert.match(badRows, /거래량 음수/);
  assert.ok(!badRows.includes("FHKST030100"));
  assert.ok(!badRows.includes("price_basis"));
  assert.ok(!badRows.includes("SHA-256"));
});

test("Wave 3 component sources expose no operator token input or password field and never store session secrets", () => {
  const read = (rel: string) => fs.readFileSync(new URL(rel, import.meta.url), "utf8");
  const panels = [
    "../../components/markets/CandleIngestionPanel.tsx",
    "../../components/markets/CollectionTargetsPanel.tsx",
    "../../components/markets/CandleReimportPanel.tsx",
    "../../components/markets/ProviderBadRowsPanel.tsx",
  ];
  for (const rel of panels) {
    const source = read(rel);
    assert.ok(!source.includes('type="password"'), `${rel} must not render a password field`);
    assert.ok(!source.includes("운영자 토큰"), `${rel} must not mention operator token UI`);
    assert.match(source, /ensureOpsSession/, `${rel} bootstraps the automatic ops session`);
    assert.ok(!source.includes("localStorage"), `${rel} must not use localStorage`);
    assert.ok(!source.includes("sessionStorage"), `${rel} must not use sessionStorage`);
    assert.ok(!/"ds-btn"|'ds-btn'/.test(source), `${rel} has no bare ds-btn`);
  }
  assert.ok(!read("../../components/markets/CandleIngestionPanel.tsx").includes("스냅샷 유효기간(15초)이 지나 재수집 버튼이 잠겼습니다"));
  assert.match(read("../../components/markets/CandleIngestionPanel.tsx"), /expectedRetryNeedsFreshSnapshot/);
  assert.match(read("../../components/markets/CandleIngestionPanel.tsx"), /import "\.\/markets-redesign\.css";/);
  assert.match(read("../../components/markets/CollectionTargetsPanel.tsx"), /import "\.\/markets-redesign\.css";/);
  assert.match(read("../../components/markets/CandleReimportPanel.tsx"), /import "\.\/markets-redesign\.css";/);
  assert.match(read("../../components/markets/ProviderBadRowsPanel.tsx"), /import\("\.\/markets-redesign\.css"\)/);
});

test("markets-redesign.css uses only defined design tokens and has mobile single-column stacking", () => {
  const css = fs.readFileSync(new URL("../../components/markets/markets-redesign.css", import.meta.url), "utf8");
  const tokens = fs.readFileSync(new URL("../../generated/frontend-shared/design/tokens.css", import.meta.url), "utf8");
  const defined = new Set([...tokens.matchAll(/(--ds-[a-z0-9-]+)\s*:/g)].map(match => match[1]));
  const used = [...css.matchAll(/var\((--[a-z0-9-]+)/g)].map(match => match[1]);
  assert.ok(used.length > 0);
  for (const token of used) assert.ok(defined.has(token), `undefined CSS token ${token}`);
  assert.match(css, /@media\s*\(max-width:\s*640px\)/);
  assert.match(css, /\.mr-table-scroll\s*\{[^}]*overflow-x:\s*auto/);
  assert.match(css, /grid-template-columns:\s*minmax\(0,\s*1fr\)/);
});
