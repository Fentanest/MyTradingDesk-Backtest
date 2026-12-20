import assert from "node:assert/strict";
import test from "node:test";
import React from "react";
import fs from "node:fs";
import ts from "typescript";
import { renderToStaticMarkup } from "react-dom/server";
import { IngestionObservationCards } from "../../components/markets/IngestionObservationCards";
import { BasisChangePanel } from "../../components/markets/BasisChangePanel";
import { symbolLookupKey, useSymbolNames } from "../use-symbol-names";
import { ApiError } from "./client";
import { coordinateFailureText, haltStatusLabel, campaignHealth, issueKindLabel, stoppedReasonLabel, observationError, decodeObservationBlock, coordinateStateLabel, decodeIngestionObservability, decodeObservationPage, observationPresentation, ownerDetailGate } from "./ingestion-observability";
import { INGESTION_FAILURE_GRACE_MS, initialStablePoll, observationTransientFailure, stablePollFailure, stablePollSuccess, stablePollTick, stablePresentationPerfNow } from "./ingestion-stability";
import { expectedAutoRefreshDelayMs, expectedEvidencePresentation } from "./ingestion-controls";
import { expectedSnapshotExpired } from "./n7s9-lrh";

const block = (extra = {}) => ({ market_timezone: "Asia/Seoul", authority: "kr_update_checkpoint", scope: "frozen_campaign", unit: "planned_task", snapshot_id: "kr-one", observed_at: "2026-09-04T01:00:00Z", source_updated_at: "2026-09-04T01:00:00Z", availability: "available", reason: null, target: { target_date: "2026-09-04" }, coverage_state: "reported_complete", coverage_complete: true, reported_coverage_complete: true, total: 2, processed_count: 2, processing_rate_percent: 100, coverage_rate_percent: 100, blocker_count: 0, projection_age_ms: 1, projection_stale: false, target_freshness: "not_evaluated", evidence_level: "checkpoint_reported", current_store_verification: "not_performed", ...extra });
const envelope = (kr = block()) => ({ schema_version: 3, ingestion_observability: { schema_version: 1, ectl: block({ authority: "ectl_request_ledger", scope: "retained_request_history", unit: "request", market_timezone: null, evidence_level: "request_state_reported", coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null, coverage_rate_percent: null, reason: "expected_bucket_evidence_not_projected" }), kr_incremental: kr, us_incremental: block({ authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York", reported_coverage_complete: false, coverage_complete: false, coverage_state: "reported_incomplete", retained_unresolved_count: 1 }) } });

test("B45 collection index names render without entering symbol lookup", () => {
  const refs = [
    { market: "kr", code: "001", asset: "index_kr" },
    { market: "kr", code: "301", asset: "index_kr" },
    { market: "us", code: "SPI@SPX", asset: "index_us" },
    { market: "kr", code: "005930", asset: "equity_kr" },
    { market: "us", code: "AAPL", asset: "equity_us" },
    { market: "kr", code: "KR103502G9B2", asset: "bond_security" },
    { market: "kr", code: "@KOSPI200_FRONT", asset: "derivative_kr" },
  ];
  assert.deepEqual(refs.map(symbolLookupKey).filter(Boolean), ["kr:005930", "us:AAPL"]);
  assert.equal(symbolLookupKey({ market: "us", code: "MSFT", asset: "equity" }), "us:MSFT");
  assert.equal(symbolLookupKey({ market: "us", code: "AAPL" }), "us:AAPL");

  function Names() {
    const nameOf = useSymbolNames(refs);
    return React.createElement("ul", null, refs.slice(0, 3).map(({ market, code, asset }) =>
      React.createElement("li", { key: code }, nameOf(market, code, asset))
    ));
  }
  assert.equal(
    renderToStaticMarkup(React.createElement(Names)),
    "<ul><li>코스피 지수</li><li>코스닥 지수</li><li>S&amp;P 500</li></ul>",
  );
});

test("OBS-S1 optional campaign evidence validates counts and times without breaking old responses", () => {
  const evidence = { started_at: "2026-09-04T01:00:00Z", finished_at: null, retry_pending: true, stopped_reason: "collectors_paused", issue_counts: { kis_scale_mismatch: 1 }, issue_counts_by_timeframe: { W: { kis_scale_mismatch: 1 } } };
  const decoded = decodeObservationBlock(block(evidence));
  assert.equal(decoded.status, "ok");
  if (decoded.status === "ok") assert.deepEqual(decoded.value.issue_counts, evidence.issue_counts);
  assert.equal(decodeObservationBlock(block()).status, "ok");
  assert.equal(decodeObservationBlock(block({ ...evidence, issue_counts: null, issue_counts_by_timeframe: null, retry_pending: null })).status, "ok");
  for (const bad of [{ started_at: "2026-09-04T01:00:00" }, { finished_at: 4 }, { retry_pending: "true" }, { stopped_reason: 3 }, { issue_counts: { other: -1 } }, { issue_counts_by_timeframe: { W: { other: "1" } } }]) {
    assert.equal(decodeObservationBlock(block({ ...evidence, ...bad })).status, "protocol_error");
  }
});

test("OBS-S1 coordinate evidence is optional, typed, and forward compatible", () => {
  const row = { row_id: "s1", owner: "us_incremental", snapshot_campaign_id: "now", origin_campaign_id: "old", asset: "equity", market: "us", venue: "regular", symbol: "AAPL", timeframe: "D", bucket_id: "D:2026-09-04", execution_state: "settled", coverage_state: "missing_retryable", was_isolated: true, resolved_at: null, next_retry_at: null, attempts: { ls: 1, kis: 0 }, attempts_scope: "current_persisted_retry_cycle", source: "ls", source_reason: null, proof_ids: [], proof_validation: "not_performed", tx_id: null, tx_id_reason: "not_recorded_in_checkpoint", last_error_class: "provider_response_invalid", last_error_summary: "Typed failure" };
  const page = { schema_version: 1, population: "retained_coordinate_states", owner: "us_incremental", snapshot_id: "s1", observed_at: "2026-09-04T01:00:00Z", total: 1, returned_count: 1, next_cursor: null, rows: [row] };
  assert.equal(decodeObservationPage(page, "us_incremental").rows.length, 1);
  const haltRow = { ...row, issue_kind: "provider_empty", last_error_class: "provider_empty", halt_status: "not_halted" };
  const decoded = decodeObservationPage({ ...page, rows: [haltRow] }, "us_incremental").rows[0];
  assert.equal(coordinateFailureText(decoded), "거래정지 아님 · 증권사 봉 없음");
  assert.equal(coordinateFailureText({ ...row, issue_kind: "ls_missing_outblock" }), "LS 증권 응답 누락");
  assert.equal(coordinateFailureText({ ...row, issue_kind: "basis_other", last_error_class: "basis_mismatch" }), "그 밖의 가격 기준 불일치");
  assert.equal(coordinateFailureText({ issue_kind: "nonpositive_price", last_error_class: "nonpositive_price" }), "0 이하 가격");
  assert.equal(coordinateFailureText({ issue_kind: "other", last_error_class: "credential_unavailable" }), "사유 추가 확인 필요 · 증권사 연결 정보 확인 필요");
  assert.equal(coordinateFailureText({ issue_kind: "other", last_error_class: null }), "—");
  assert.equal(haltStatusLabel("halted"), "거래정지 확인됨");
  assert.equal(haltStatusLabel("liquidation"), "정리매매 · 증권사 봉 없음");
  assert.equal(haltStatusLabel("unverified"), "거래정지 여부 미확인 · 증권사 봉 없음");
  assert.equal(haltStatusLabel("private diagnostic"), null);
  assert.throws(() => decodeObservationPage({ ...page, rows: [{ ...row, halt_status: "private diagnostic" }] }, "us_incremental"), /protocol_error/);
  for (const kind of ["ls_missing_outblock", "future_kind"]) {
    const evidence = { ...row, issue_kind: kind, last_seen_at: "2026-09-04T01:00:00Z" };
    assert.deepEqual(decodeObservationPage({ ...page, rows: [evidence] }, "us_incremental").rows[0], evidence);
  }
  for (const bad of [{ issue_kind: 1 }, { issue_kind: "" }, { last_seen_at: "2026-09-04T01:00:00" }]) {
    assert.throws(() => decodeObservationPage({ ...page, rows: [{ ...row, ...bad }] }, "us_incremental"), /protocol_error/);
  }
});

test("N7S9 additive v3 preserves unavailable ECTL and 100-percent incomplete US", () => {
  const decoded = decodeIngestionObservability(envelope());
  assert.equal(observationPresentation(decoded.ectl).complete, false);
  assert.equal(observationPresentation(decoded.us_incremental).complete, false);
  assert.equal(observationPresentation(decoded.kr_incremental).complete, true);
  assert.equal(observationPresentation(decoded.ectl).coverage, "—");
});
test("KR calendar wait map reaches the status label without changing coverage counts", () => {
  const wait = { krx: { since_target_date: "2026-09-04", open_days: 2 } };
  const decoded = decodeIngestionObservability(envelope(block({ calendar_wait: wait, reason: "calendar_wait_stalled", coverage_state: "blocked", coverage_complete: false, reported_coverage_complete: false, blocker_count: 1 })));
  assert.equal(decoded.kr_incremental.status, "ok");
  assert.equal(observationPresentation(decoded.kr_incremental).label, "달력 확정 대기 2일");
  assert.equal(observationPresentation(decoded.kr_incremental).complete, false);
  const firstDay = decodeIngestionObservability(envelope(block({ calendar_wait: { krx: { since_target_date: "2026-09-04", open_days: 0 } } })));
  assert.equal(observationPresentation(firstDay.kr_incremental).label, "달력 확정 대기 0일");
  assert.equal(observationPresentation(firstDay.kr_incremental).complete, false);
  const invalid = decodeIngestionObservability(envelope(block({ calendar_wait: { krx: { since_target_date: "bad", open_days: -1 } } })));
  assert.equal(invalid.kr_incremental.status, "protocol_error");
});
test("N7S9 missing types, unknown enums and one failed campaign stay isolated", () => {
  for (const extra of [{ coverage_complete: undefined }, { total: -1 }, { coverage_state: "guessed" }, { source_updated_at: "2026-09-04T00:00:00" }]) {
    const decoded = decodeIngestionObservability(envelope(block(extra)));
    assert.equal(decoded.kr_incremental.status, "protocol_error");
    assert.equal(decoded.ectl.status, "ok");
    assert.equal(decoded.us_incremental.status, "ok");
  }
  assert.equal(decodeIngestionObservability(envelope(block({ harmless_extra: true }))).kr_incremental.status, "ok");
  assert.equal(decodeIngestionObservability({ schema_version: 2 }).ectl.status, "unsupported");
  const old = decodeIngestionObservability({ schema_version: 2, queue: { processing_rate_percent: 100 }, coverage: { r1: { rows: 0 } } });
  assert.equal(observationPresentation(old.ectl).processing, "100.0%");
  assert.equal(observationPresentation(old.ectl).complete, false);
  assert.equal(decodeIngestionObservability({ schema_version: 4 }).ectl.status, "unsupported_version");
});
test("N7S9 decoder to shared component suppresses completion for stale, blocked and unknown", () => {
  for (const extra of [{ projection_stale: true }, { degraded_reason: "checkpoint_io_error" }, { blocker_count: 1 }, { reported_coverage_complete: false }, { availability: "invalid" }]) {
    const decoded = decodeIngestionObservability(envelope(block(extra)));
    assert.equal(observationPresentation(decoded.kr_incremental).complete, false);
    const html = renderToStaticMarkup(React.createElement(IngestionObservationCards, { observations: decoded, freshness: { receivedAtMs: performance.now(), readFailed: false } }));
    assert.equal((html.match(/data-coverage-complete="true"/g) ?? []).length, 0);
  }
  const html = renderToStaticMarkup(React.createElement(IngestionObservationCards, { observations: decodeIngestionObservability(envelope()), freshness: { receivedAtMs: performance.now(), readFailed: false } }));
  assert.equal((html.match(/data-coverage-complete="true"/g) ?? []).length, 1);
  assert.match(html, /저장 확보율/);
  assert.match(html, /2026-09-04/);
});

test("retained observations show a Korean degradation reason without claiming completion", () => {
  for (const [reason, label] of [["too_large", "조회 범위 초과"], ["unknown_degradation", "상태 미확인"]]) {
    const decoded = decodeIngestionObservability(envelope(block({ degraded_reason: reason, projection_stale: true })));
    const html = renderToStaticMarkup(React.createElement(IngestionObservationCards, { observations: decoded, freshness: { receivedAtMs: performance.now(), readFailed: false } }));
    assert.ok(html.includes(`갱신 지연 원인: ${label}`));
    assert.match(html, /100\.0%/);
    assert.match(html, /2026-09-04 10:00:00 KST/);
    assert.equal((html.match(/data-coverage-complete="true"/g) ?? []).length, 0);
    assert.ok(!html.includes(reason));
  }
});

test("N7S9 detail decoder rejects missing durable accounting and unknown states", () => {
  const row = { row_id: "r1", request_id: "r1", key: { asset: "equity_kr", market: "krx", symbol: "005930", timeframe: "D" }, state: "failed", durable_rows_written: 0, request_source: "user_registration", source: "ls", attempt: 1, last_timestamp: null, created_at: "2026-09-04T00:00:00Z", updated_at: "2026-09-04T00:00:00Z", last_error_class: "request-specific-class", last_error_summary: "Request processing failed; inspect private diagnostics" };
  const page = { schema_version: 1, population: "retained_request_history", owner: "ectl", snapshot_id: "one", observed_at: "2026-09-04T00:00:00Z", total: 1, returned_count: 1, next_cursor: null, rows: [row] };
  assert.equal(decodeObservationPage(page, "ectl").rows.length, 1);
  for (const changed of [{ ...row, state: "guessed" }, { ...row, durable_rows_written: undefined }]) assert.throws(() => decodeObservationPage({ ...page, rows: [changed] }, "ectl"), /protocol_error/);
  assert.throws(() => decodeObservationPage({ ...page, returned_count: 2 }, "ectl"), /protocol_error/);
});

test("BT #166 actual panel refresh keeps last normal until grace, then shows failure once and recovers", async t => {
  let now = 1_000;
  t.mock.method(performance, "now", () => now);
  const source = fs.readFileSync(new URL("../../components/markets/CandleIngestionPanel.tsx", import.meta.url), "utf8");
  const anchor = "const refresh = useCallback(";
  const start = source.indexOf(anchor) + anchor.length;
  const endMarker = "}, [recordSummarySuccess, recordSummaryFailure]);";
  const end = source.indexOf(endMarker, start) + 1;
  assert.ok(start >= anchor.length && end > start, "actual refresh selected");
  const js = ts.transpile(`const extracted = ${source.slice(start, end)};`, { target: ts.ScriptTarget.ES2022 }).replace(/^const extracted = /, "return ");
  let state = initialStablePoll<ReturnType<typeof decodeIngestionObservability>>();
  let failure = false;
  let degraded = false;
  const recordSuccess = (next: ReturnType<typeof decodeIngestionObservability>) => { state = stablePollSuccess(state, next, now, now); };
  const recordFailure = (message: string, perfAtMs = now, nextData?: ReturnType<typeof decodeIngestionObservability>) => {
    state = stablePollFailure(state, message, perfAtMs, INGESTION_FAILURE_GRACE_MS, nextData);
  };
  const refresh = new Function("getIngestionSummary", "recordSummarySuccess", "recordSummaryFailure", "observationError", "observationTransientFailure", js)(
    async () => {
      if (failure) throw Error("transport outage");
      const payload = envelope();
      return decodeIngestionObservability({
        ...payload,
        ingestion_observability: {
          ...payload.ingestion_observability,
          kr_incremental: block({ degraded_reason: degraded ? "projection_timeout" : null }),
          us_period_incremental: payload.ingestion_observability.us_incremental,
        },
      });
    },
    recordSuccess, recordFailure, observationError, observationTransientFailure,
  ) as (signal?: AbortSignal) => Promise<void>;
  const freshness = () => {
    const withData = state.failed && state.pendingData !== null;
    return {
      receivedAtMs: state.displayPerfMs,
      readFailed: state.failed && !withData,
      pendingFailure: state.failureSincePerfMs !== null && !state.failed,
      failureSincePerfMs: state.failureSincePerfMs,
      failureShown: state.failed,
      lastSuccessAtMs: state.lastSuccessAtMs,
    };
  };
  const green = () => (renderToStaticMarkup(React.createElement(IngestionObservationCards, { observations: state.data, freshness: freshness() })).match(/data-coverage-complete="true"/g) ?? []).length;
  const html = () => renderToStaticMarkup(React.createElement(IngestionObservationCards, { observations: state.data, freshness: freshness() }));
  now = 1_000;
  await refresh();
  assert.equal(green(), 1, "initial");
  const retained = JSON.stringify(state.data);
  failure = true;
  now = 2_000;
  await refresh();
  assert.equal(green(), 1, "single transient failure keeps last normal");
  assert.equal(state.failed, false);
  assert.equal(JSON.stringify(state.data), retained, "counts and original timestamps unchanged");
  assert.equal(state.lastSuccessAtMs, 1_000);
  assert.equal(state.pendingError, "수집 현황을 조회하지 못했습니다. 잠시 후 새로고침해 주세요.");
  failure = false;
  now = 3_000;
  await refresh();
  assert.equal(green(), 1, "intermittent failure recovers without a visible change");
  assert.equal(state.failed, false);
  assert.equal(state.lastSuccessAtMs, 3_000);
  // 지속 실패: 유예 직전까지 정상 표시, 유예 도달 시 한 번만 실패 표시.
  failure = true;
  now = 3_500;
  await refresh();
  state = stablePollTick(state, 18_499);
  assert.equal(state.failed, false);
  assert.equal(green(), 1, "still normal before grace");
  state = stablePollTick(state, 18_500);
  assert.equal(green(), 0, "failure shown after grace");
  const failedHtml = html();
  assert.match(failedHtml, /수집 상태 미확인/);
  assert.match(failedHtml, /마지막 성공 1970-01-01 09:00:03 KST/);
  assert.match(failedHtml, /관측 갱신 실패/);
  const failedState = JSON.stringify(state);
  now = 40_000;
  await refresh();
  state = stablePollTick(state, 40_000);
  assert.equal(JSON.stringify(state), failedState, "sustained failure stays stable");
  failure = false;
  now = 41_000;
  await refresh();
  assert.equal(green(), 1, "recovery returns to normal once");
  assert.equal(state.failed, false);
  assert.equal(state.lastSuccessAtMs, 41_000);
  // 15초 초과 지연 뒤 실패 도착: 이미 만료된 완료 배지를 정상으로 되감지 않는다.
  failure = true;
  now = 58_000;
  await refresh();
  assert.equal(state.failed, false);
  assert.equal(state.failureSincePerfMs, 58_000);
  assert.equal(green(), 0, "delayed failure must not revive expired completion badge");
  assert.match(html(), /화면 자료가 15초 넘게 갱신되지 않았습니다/);
  state = stablePollTick(state, 73_000);
  assert.equal(green(), 0);
  assert.match(html(), /마지막 성공 1970-01-01 09:00:41 KST/);
  assert.match(html(), /관측 갱신 실패/);
  failure = false;
  now = 74_000;
  await refresh();
  assert.equal(green(), 1);
  // 서버가 200 으로 일시 저하 캐시를 돌려줘도 같은 실패 규칙을 따르고, 유예 뒤에는 저하 데이터를 격리 표시한다.
  degraded = true;
  now = 75_000;
  await refresh();
  assert.equal(green(), 1, "single degraded response keeps last normal");
  assert.equal(state.failed, false);
  state = stablePollTick(state, 89_999);
  assert.equal(green(), 1);
  state = stablePollTick(state, 90_000);
  assert.equal(state.failed, true);
  assert.equal(freshness().readFailed, false, "degraded sustained failure keeps normal-owner isolation");
  assert.equal(freshness().failureShown, true);
  const degradedHtml = html();
  assert.match(degradedHtml, /수집 상태 미확인/);
  assert.match(degradedHtml, /마지막 성공 1970-01-01 09:01:14 KST/);
  assert.match(degradedHtml, /화면 갱신 보류: 조회 시간이 초과되었습니다/);
  degraded = false;
  now = 91_000;
  await refresh();
  assert.equal(green(), 1);
  // 시간 경과 신선도 계약은 그대로다(유예가 아닌 정상 수신 뒤 15초 초과, 벽시계 역행 무관).
  const wall = t.mock.method(Date, "now", () => -99_999_999);
  now = 106_001;
  assert.equal(green(), 0, "server age plus monotonic elapsed expires despite wall-clock rollback");
  wall.mock.restore();
  assert.ok(state.data && JSON.stringify(state.data) === retained);
  t.diagnostic("BT166: single failure green=1; grace failure green=0 with last success; delayed failure no revival; degraded grace isolates data; monotonic 15001ms green=0");
});

test("BT #166 permanent degraded_reason stays isolated without discarding normal owners", () => {
  const payload = envelope() as { schema_version: number; ingestion_observability: Record<string, unknown> };
  const us = block({
    authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg",
    market_timezone: "America/New_York", coverage_state: "reported_complete", coverage_complete: true,
    reported_coverage_complete: true, total: 2, processed_count: 2, blocker_count: 0,
  });
  const usPeriod = block({ ...us, authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York" });
  payload.ingestion_observability = {
    ...payload.ingestion_observability,
    kr_incremental: block({
      coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null,
      degraded_reason: "too_large", projection_stale: true,
    }),
    us_incremental: us,
    us_period_incremental: usPeriod,
  };
  const decoded = decodeIngestionObservability({ ...payload, basis_changes: { schema_version: 1, total: 1, truncated: false, items: [{ market: "kr", venue: "krx", symbol: "005930", period: "D", detected_at: "2026-12-15T01:00:00Z", issue_kind: "kis_scale_mismatch", reference_bucket: null, ratio: null, receiving: false }] } });
  assert.equal(observationTransientFailure(decoded), false);
  const html = renderToStaticMarkup(React.createElement(IngestionObservationCards, { observations: decoded, freshness: { receivedAtMs: performance.now(), readFailed: false } }));
  assert.match(html, /화면 갱신 보류: 조회 범위 초과/);
  assert.match(html, /갱신 지연 원인: 조회 범위 초과/);
  assert.match(html, /data-coverage-complete="true"/, "normal owner completion remains exposed");
  assert.equal(decoded.basisChanges?.status, "ok", "basis changes are not discarded with the degraded owner");
});

test("BT #166 initial/reset stale expected snapshot stays expired, untrusted and locked", () => {
  const source = fs.readFileSync(new URL("../../components/markets/CandleIngestionPanel.tsx", import.meta.url), "utf8");
  const start = source.indexOf("  const expectedPendingPerf");
  const endMarker = "  const expectedLocked = expectedUntrusted || expected === null || expectedPoll.failureSincePerfMs !== null;";
  const end = source.indexOf(endMarker, start) + endMarker.length;
  assert.ok(start >= 0 && end > start, "expected guard source selected");
  const js = ts.transpile(`const guards = (() => {\n${source.slice(start, end)}\n  return { expectedAgeExpired, expectedUntrusted, expectedLocked };\n})();`, { target: ts.ScriptTarget.ES2022 }).replace(/^const guards = /, "return ");
  const stalePage = { projection_stale: true, projection_age_ms: 25_000 } as never;
  let state = initialStablePoll<typeof stalePage>();
  state = stablePollFailure(state, "수집 스냅샷을 최신으로 갱신하지 못했습니다. 잠시 후 새로고침해 주세요.", 10_000, INGESTION_FAILURE_GRACE_MS, stalePage);
  assert.equal(state.data, stalePage);
  assert.equal(state.lastSuccessPerfMs, null, "초기·리셋 뒤 stale 응답에는 완전 성공 시각이 없다");
  assert.equal(state.displayPerfMs, 10_000);
  const guards = new Function("expected", "expectedPoll", "clock", "performance", "stablePresentationPerfNow", "expectedSnapshotExpired", "expectedActionError", js)(
    stalePage, state, 0, { now: () => 10_000 }, stablePresentationPerfNow, expectedSnapshotExpired, "",
  ) as { expectedAgeExpired: boolean; expectedUntrusted: boolean; expectedLocked: boolean };
  assert.equal(guards.expectedAgeExpired, true);
  assert.equal(guards.expectedUntrusted, true);
  assert.equal(guards.expectedLocked, true);
});

test("BT #166 실제 패널 경로: TTL 적응형 갱신 중 파동·단발 stale은 깜빡이지 않고 지속 실패는 배너·잠금을 유지한다", () => {
  const source = fs.readFileSync(new URL("../../components/markets/CandleIngestionPanel.tsx", import.meta.url), "utf8");
  assert.match(source, /expectedAutoRefreshDelayMs\(\{/);
  assert.doesNotMatch(source, /EXPECTED_AUTO_REFRESH_INTERVAL_MS/);
  const start = source.indexOf("  const expectedPendingPerf");
  const endMarker = "  const expectedLocked = expectedUntrusted || expected === null || expectedPoll.failureSincePerfMs !== null;";
  const end = source.indexOf(endMarker, start) + endMarker.length;
  assert.ok(start >= 0 && end > start, "expected guard source selected");
  const js = ts.transpile(`const guards = (() => {\n${source.slice(start, end)}\n  return { expectedAgeExpired, expectedUntrusted, expectedLocked };\n})();`, { target: ts.ScriptTarget.ES2022 }).replace(/^const guards = /, "return ");
  type ExpectedPage = { projection_age_ms: number; projection_stale: boolean };
  const makePage = (age: number, stale = false): ExpectedPage => ({ projection_age_ms: age, projection_stale: stale });
  let state = initialStablePoll<ExpectedPage>();
  let now = 0;
  let expectedActionError = "";
  const guardsFor = () => new Function("expected", "expectedPoll", "clock", "performance", "stablePresentationPerfNow", "expectedSnapshotExpired", "expectedActionError", js)(
    state.data, state, 0, { now: () => now }, stablePresentationPerfNow, expectedSnapshotExpired, expectedActionError,
  ) as { expectedAgeExpired: boolean; expectedUntrusted: boolean; expectedLocked: boolean };
  const evidence = { coverage_complete: true, coverage_state: "complete_ls", reason: null, validation: "verified" };
  const visibleText = () => {
    const guard = guardsFor();
    const presentation = expectedEvidencePresentation(evidence, guard.expectedUntrusted);
    return `${presentation.badge}|${presentation.note}|${guard.expectedUntrusted && state.data !== null ? "만료 배너" : ""}`;
  };
  const schedule = () => {
    const guard = guardsFor();
    const elapsedMs = state.displayPerfMs === null ? 0 : Math.max(0, now - state.displayPerfMs);
    const retrying = guard.expectedAgeExpired || state.data?.projection_stale === true || state.failureSincePerfMs !== null || state.failed;
    return expectedAutoRefreshDelayMs({ projectionAgeMs: state.data?.projection_age_ms ?? null, elapsedMs, retrying });
  };

  // 운영 실측 파동: 4s → 9s → 11s → 단발 stale 19s → 1s → 8s → 10s.
  state = stablePollSuccess(initialStablePoll<ExpectedPage>(), makePage(4_000), 0, 0);
  const texts = new Set<string>();
  let staleGraceSamples = 0;
  const sample = () => {
    const guard = guardsFor();
    texts.add(visibleText());
    assert.equal(guard.expectedUntrusted, false, `TTL 파동 중 만료 표시가 떠서는 안 된다 at ${now}ms`);
    if (state.failureSincePerfMs !== null && !state.failed) {
      assert.equal(guard.expectedLocked, true, "유예 중 실패/stale은 버튼을 즉시 잠근다");
      staleGraceSamples += 1;
    }
  };
  for (const [age, stale] of [[9_000, false], [11_000, false], [19_000, true], [1_000, false], [8_000, false], [10_000, false]] as const) {
    const target = now + schedule();
    while (now + 1_000 <= target) {
      now += 1_000;
      state = stablePollTick(state, now, INGESTION_FAILURE_GRACE_MS);
      sample();
    }
    now = target;
    if (stale) state = stablePollFailure(state, "stale", now, INGESTION_FAILURE_GRACE_MS, makePage(age, true));
    else state = stablePollSuccess(state, makePage(age), now, now);
    sample();
  }
  assert.ok(staleGraceSamples >= 1, "단발 stale 유예 구간을 실제로 거쳐야 한다");
  assert.deepEqual([...texts], ["자료 있음|상태 미확인|"], "파동·단발 stale 중 기대 좌표 표시 문구 토글 0건");
  assert.equal(guardsFor().expectedLocked, false, "정상 수신 뒤 잠금 해제");

  // 지속 전송 실패: 단발 실패는 유예 중 잠금만, 15초 도달 뒤에는 만료 배너·미확인·잠금을 유지한다.
  now = 0;
  state = stablePollSuccess(initialStablePoll<ExpectedPage>(), makePage(5_000), 0, 0);
  let nextRequestAt = now + schedule();
  let bannerAt = -1;
  for (let second = 1; second <= 26; second += 1) {
    now = second * 1_000;
    state = stablePollTick(state, now, INGESTION_FAILURE_GRACE_MS);
    if (now >= nextRequestAt) {
      state = stablePollFailure(state, "수집 현황을 조회하지 못했습니다.", now, INGESTION_FAILURE_GRACE_MS);
      nextRequestAt = now + schedule();
    }
    const guard = guardsFor();
    if (now === 5_000) {
      assert.equal(state.failureSincePerfMs, 5_000);
      assert.equal(guard.expectedUntrusted, false, "한 번의 실패는 즉시 만료로 표시하지 않는다");
      assert.equal(guard.expectedLocked, true, "실패 유예 중에도 다시 수집 버튼은 즉시 잠근다");
    }
    if (guard.expectedUntrusted && bannerAt < 0) bannerAt = now;
  }
  assert.equal(bannerAt, 20_000, "유예 중 만료 시계를 되감지 않고 15초 유예 도달 시 만료·실패 표시");
  assert.equal(state.failed, true, "지속 실패는 15초 유예 뒤 실패 상태로 전환");
  assert.equal(guardsFor().expectedUntrusted, true);
  assert.equal(guardsFor().expectedLocked, true);
  assert.equal(visibleText(), "미확인|목록을 새로고침해 주세요|만료 배너");
});

test("N7S9 page producer fields are required with owner-specific nullable errors", () => {
  const coordinate = { row_id: "synthetic-row", owner: "kr_incremental", snapshot_campaign_id: "current", origin_campaign_id: "origin", asset: "equity", market: "kr", venue: "krx", symbol: "069500", timeframe: "D", bucket_id: "D:2026-09-09", execution_state: "settled", coverage_state: "complete_kis", was_isolated: true, resolved_at: null, next_retry_at: null, attempts: { ls: 1, kis: 1 }, attempts_scope: "current_persisted_retry_cycle", source: "kis", source_reason: null, proof_ids: ["one", "two"], proof_validation: "not_performed", tx_id: null, tx_id_reason: "not_recorded_in_checkpoint", last_error_class: null, last_error_summary: null };
  const request = { row_id: "r1", request_id: "r1", key: { asset: "equity_kr", market: "krx", symbol: "005930", timeframe: "D" }, request_source: "user_registration", source: "ls", state: "failed", attempt: 1, durable_rows_written: 0, last_timestamp: null, created_at: "2026-09-04T00:00:00Z", updated_at: "2026-09-04T00:00:00Z", last_error_class: "request-specific-class", last_error_summary: "Request processing failed; inspect private diagnostics" };
  for (const [owner, row] of [["kr_incremental", coordinate], ["ectl", request]] as const) {
    const page = { schema_version: 1, population: owner === "ectl" ? "retained_request_history" : "retained_coordinate_states", owner, snapshot_id: "snapshot", observed_at: "2026-09-09T01:00:00Z", total: 1, returned_count: 1, next_cursor: null, rows: [row] };
    assert.equal(decodeObservationPage(page, owner).rows.length, 1);
    for (const key of Object.keys(row)) {
      const changed: Record<string, unknown> = { ...row };
      delete changed[key];
      assert.throws(() => decodeObservationPage({ ...page, rows: [changed] }, owner), /protocol_error/, `${owner} requires ${key}`);
    }
    assert.throws(() => decodeObservationPage({ ...page, rows: [{ ...row, last_error_summary: 1 }] }, owner), /protocol_error/);
    assert.throws(() => decodeObservationPage({ ...page, rows: [{ ...row, last_error_class: 1 }] }, owner), /protocol_error/);
    assert.throws(() => decodeObservationPage({ ...page, rows: [{ ...row, last_error_class: "unknown-error-enum", last_error_summary: null }] }, owner), /protocol_error/);
    if (owner === "kr_incremental") {
      for (const coverage of ["provider_gap_unhandled", "provider_gap_excluded"]) {
        assert.equal(decodeObservationPage({ ...page, rows: [{ ...row, coverage_state: coverage }] }, owner).rows.length, 1);
        assert.match(coordinateStateLabel(coverage), /증권사 데이터 오류/);
        assert.notEqual(coordinateStateLabel(coverage), coordinateStateLabel("complete_kis"));
      }
      assert.throws(() => decodeObservationPage({ ...page, rows: [{ ...row, last_error_class: "unknown-error-enum", last_error_summary: "Unknown" }] }, owner), /protocol_error/);
      for (const value of ["none", "recovery_conflict", "basis_mismatch", "provider_global", "provider_response_invalid", "provider_transient", "nonpositive_price", "provider_empty", "integrity_rejected", "fallback_unsupported", "retry_exhausted"]) {
        assert.equal(decodeObservationPage({ ...page, rows: [{ ...row, last_error_class: value, last_error_summary: "Campaign recorded a typed failure; inspect private diagnostics" }] }, owner).rows.length, 1);
      }
      assert.equal(decodeObservationPage({ ...page, total: 2, returned_count: 2, rows: [row, { ...row, row_id: "credential-row", last_error_class: "credential_unavailable", last_error_summary: "Campaign recorded a typed failure; inspect private diagnostics" }] }, owner).rows.length, 2);
      assert.equal(decodeObservationPage({ ...page, rows: [{ ...row, source: null, source_reason: "not_recorded" }] }, owner).rows.length, 1);
    }
  }
});

test("KR generation busy summary and coordinate decode together", () => {
  const summary = decodeIngestionObservability(envelope(block({ coverage_state: "reported_incomplete", coverage_complete: false, reported_coverage_complete: false, blocker_count: 1 })));
  assert.equal(summary.kr_incremental.status, "ok");
  const row = { row_id: "synthetic-busy", owner: "kr_incremental", snapshot_campaign_id: "campaign-current", origin_campaign_id: "campaign-current", asset: "equity", market: "kr", venue: "krx", symbol: "000002", timeframe: "D", bucket_id: "D:2026-09-04", execution_state: "settled", coverage_state: "missing_retryable", was_isolated: true, resolved_at: null, next_retry_at: null, attempts: { ls: 0, kis: 0 }, attempts_scope: "current_persisted_retry_cycle", source: null, source_reason: "not_recorded", proof_ids: [], proof_validation: "not_performed", tx_id: null, tx_id_reason: "not_recorded_in_checkpoint", last_error_class: "generation_busy", last_error_summary: "Campaign recorded a typed failure; inspect private diagnostics" };
  const page = { schema_version: 1, population: "retained_coordinate_states", owner: "kr_incremental", snapshot_id: "kr-busy", observed_at: "2026-09-05T07:10:30Z", total: 1, returned_count: 1, next_cursor: null, rows: [row] };
  assert.deepEqual(decodeObservationPage(page, "kr_incremental").rows[0], row);
});

test("KR label unverified hold summary and coordinate decode together", () => {
  const summary = decodeIngestionObservability(envelope(block({ coverage_state: "reported_incomplete", coverage_complete: false, reported_coverage_complete: false, blocker_count: 1 })));
  assert.equal(summary.kr_incremental.status, "ok");
  const row = { row_id: "synthetic-held", owner: "kr_incremental", snapshot_campaign_id: "campaign-current", origin_campaign_id: "campaign-current", asset: "equity", market: "kr", venue: "krx", symbol: "000002", timeframe: "D", bucket_id: "D:2026-09-04", execution_state: "settled", coverage_state: "missing_retryable", was_isolated: true, resolved_at: null, next_retry_at: null, attempts: { ls: 0, kis: 1 }, attempts_scope: "current_persisted_retry_cycle", source: "kis", source_reason: null, proof_ids: [], proof_validation: "not_performed", tx_id: null, tx_id_reason: "not_recorded_in_checkpoint", last_error_class: "label_unverified", last_error_summary: "Campaign recorded a typed failure; inspect private diagnostics" };
  const page = { schema_version: 1, population: "retained_coordinate_states", owner: "kr_incremental", snapshot_id: "kr-held", observed_at: "2026-09-05T07:10:30Z", total: 1, returned_count: 1, next_cursor: null, rows: [row] };
  assert.deepEqual(decodeObservationPage(page, "kr_incremental").rows[0], row);
  assert.equal(coordinateStateLabel(row.last_error_class), "봉 시각 미확인 보류");
});

test("N7S9 all-Failed fixture satisfies contract §2.1 expectations", () => {
  const allFailedStatus = {
    schema_version: 3,
    consumer_store_miss_cohort: {
      total: 2,
      terminal: 2,
      complete: true,
      terminal_complete: true,
      coverage_complete: false,
      coverage_state: "unavailable",
      coverage_rate_percent: null,
      reason: "expected_bucket_evidence_not_projected",
    },
    integrity_recollection_cohort: {
      total: 1,
      terminal: 1,
      complete: true,
      terminal_complete: true,
      coverage_complete: false,
      coverage_state: "unavailable",
      coverage_rate_percent: null,
      reason: "expected_bucket_evidence_not_projected",
    },
    queue: {
      total: 3,
      terminal: 3,
      processing_rate_percent: 100,
    },
    ingestion_observability: {
      schema_version: 1,
      ectl: block({
        authority: "ectl_request_ledger",
        scope: "retained_request_history",
        unit: "request",
        market_timezone: null,
        evidence_level: "request_state_reported",
        coverage_state: "unavailable",
        coverage_complete: false,
        reported_coverage_complete: null,
        coverage_rate_percent: null,
        reason: "expected_bucket_evidence_not_projected",
        terminal_complete: true,
        processing_rate_percent: 100,
      }),
      kr_incremental: block({
        coverage_state: "unavailable",
        coverage_complete: false,
        coverage_rate_percent: null,
      }),
      us_incremental: block({
        authority: "us_update_checkpoint",
        scope: "frozen_run_with_retained_isolation",
        unit: "planned_leg",
        market_timezone: "America/New_York",
        coverage_state: "unavailable",
        coverage_complete: false,
        coverage_rate_percent: null,
      }),
    },
  };
  const decoded = decodeIngestionObservability(allFailedStatus);
  assert.equal(allFailedStatus.consumer_store_miss_cohort.complete, true);
  assert.equal(allFailedStatus.consumer_store_miss_cohort.terminal_complete, true);
  assert.equal(allFailedStatus.consumer_store_miss_cohort.coverage_complete, false);
  assert.equal(allFailedStatus.consumer_store_miss_cohort.coverage_state, "unavailable");
  assert.equal(decoded.ectl.status, "ok");
  const ectlView = observationPresentation(decoded.ectl);
  assert.equal(ectlView.complete, false);
  assert.equal(ectlView.processing, "100.0%");
  assert.equal(ectlView.coverage, "—");
});

test("N15 supply unavailable US retained coordinate decodes without completing coverage", () => {
  const row = { row_id: "synthetic-us", owner: "us_incremental", snapshot_campaign_id: "current", origin_campaign_id: "origin", asset: "equity", market: "us", venue: "regular", symbol: "AAPL", timeframe: "D", bucket_id: "D:2026-09-04", execution_state: "settled", coverage_state: "supply_unavailable", was_isolated: true, resolved_at: null, next_retry_at: null, attempts: { ls: 1, kis: 0 }, attempts_scope: "current_persisted_retry_cycle", source: "ls", source_reason: null, proof_ids: [], proof_validation: "not_performed", tx_id: null, tx_id_reason: "not_recorded_in_checkpoint", last_error_class: "supply_unavailable", last_error_summary: "Campaign recorded a typed failure; inspect private diagnostics" };
  const page = { schema_version: 1, population: "retained_coordinate_states", owner: "us_incremental", snapshot_id: "us-1", observed_at: "2026-09-04T00:00:00Z", total: 1, returned_count: 1, next_cursor: null, rows: [row] };
  assert.deepEqual(decodeObservationPage(page, "us_incremental").rows[0], row);
  for (const code of ["storage_pending", "requires_rebase", "period_reset_receiving", "calendar_projection_unavailable_before_prepare"]) {
    const updated = { ...row, coverage_state: "missing_retryable", last_error_class: code };
    assert.deepEqual(decodeObservationPage({ ...page, rows: [updated] }, "us_incremental").rows[0], updated);
  }
  assert.equal(coordinateStateLabel(row.coverage_state), "공급 자료 없음");
  assert.throws(() => decodeObservationPage({ ...page, rows: [{ ...row, coverage_state: "unknown" }] }, "us_incremental"), /protocol_error/);
  const us = decodeIngestionObservability(envelope()).us_incremental;
  assert.equal(observationPresentation(us).complete, false);
});


test("CAL0i period owner preserves independent US coverage", () => {
  const original = envelope();
  const period = original.ingestion_observability.us_incremental;
  const decoded = decodeIngestionObservability({ ...original, ingestion_observability: { ...original.ingestion_observability, us_period_incremental: period } });
  assert.equal(decoded.us_period_incremental.status, "ok");
  assert.equal(observationPresentation(decoded.us_period_incremental).complete, false);
  assert.equal(decoded.us_incremental.status, "ok");
});

test("C5 target removal is a readable retained coordinate with short retry reasons", () => {
  const row = { row_id: "removed-us", owner: "us_incremental", snapshot_campaign_id: "current", origin_campaign_id: "origin", asset: "equity", market: "us", venue: "regular", symbol: "AAPL", timeframe: "1m", bucket_id: "1m:2026-10-24", execution_state: "settled", coverage_state: "target_removed", was_isolated: false, resolved_at: null, next_retry_at: null, attempts: { ls: 0, kis: 0 }, attempts_scope: "current_persisted_retry_cycle", source: null, source_reason: "not_recorded", proof_ids: [], proof_validation: "not_performed", tx_id: null, tx_id_reason: "not_recorded_in_checkpoint", last_error_class: "target_removed", last_error_summary: "target removed" };
  const page = { schema_version: 1, population: "retained_coordinate_states", owner: "us_incremental", snapshot_id: "us-removed", observed_at: "2026-10-24T00:00:00Z", total: 1, returned_count: 1, next_cursor: null, rows: [row] };
  assert.equal(decodeObservationPage(page, "us_incremental").rows[0].coverage_state, "target_removed");
  assert.equal(coordinateStateLabel("target_removed"), "수집 중단");
  assert.equal(coordinateStateLabel("not_collection_target"), "수집 대상 아님");
  assert.equal(coordinateStateLabel("not_collected"), "저장 데이터 없음");
});

// QA-B-FIX-A 05: provider unavailability is valid data, never completion.
test("provider unavailable remains unavailable, unknown availability is rejected", () => {
  const raw = block({ availability: "unavailable", reason: "projection_unavailable", coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null, total: null, processed_count: null, blocker_count: null, processing_rate_percent: null, coverage_rate_percent: null, projection_age_ms: null, projection_stale: true });
  const decoded = decodeObservationBlock(raw);
  assert.equal(decoded.status, "ok");
  assert.equal(observationPresentation(decoded).label, "자료 미제공");
  assert.equal(observationPresentation(decoded).complete, false);
  assert.equal(decodeObservationBlock({ ...raw, availability: "invented" }).status, "protocol_error");
  assert.equal(coordinateStateLabel("settled"), "처리 종료");
  assert.equal(coordinateStateLabel("unknown_internal_value"), "상태 미확인");
});


test("collector error classes and trash reasons have Korean labels", () => {
  for (const code of ["storage_pending", "requires_rebase", "period_reset_receiving", "calendar_projection_unavailable_before_prepare", "permanent_delete_in_progress", "restore_expired", "saved_coordinate_missing", "invalid_symbol", "empty_symbols", "unknown_market", "수집 대상 종목 삭제 불가"]) {
    assert.notEqual(coordinateStateLabel(code), "상태 미확인", code);
  }
});

test("E-CTL terminal error classes have Korean labels", () => {
  assert.equal(coordinateStateLabel("cap_reached"), "한국투자증권 대기열 한도 도달");
  assert.equal(coordinateStateLabel("checkpoint_io_error"), "수집 기록 읽기 실패");
  assert.equal(coordinateStateLabel("manifest_io_error"), "수집 대상 기록 읽기 실패");
  assert.equal(coordinateStateLabel("summary_too_large"), "조회 범위 초과");
  assert.equal(observationError(new ApiError(503, "unavailable", { error: { code: "invalid_projection" } })), "수집 현황 자료의 형식이 올바르지 않습니다. 잠시 후 새로고침해 주세요. 계속되면 관리자에게 문의해 주세요.");
  for (const code of ["wall_clock_cap", "coverage_unattainable", "finalization_stale", "cap_reached", "period_reset_retired", "ingestion_failed"]) {
    assert.match(coordinateStateLabel(code), /^[가-힣]/);
    assert.notEqual(coordinateStateLabel(code), "상태 미확인");
  }
});

const campaign = (extra = {}) => block({ execution_settled: false, coverage_complete: false, reported_coverage_complete: false, coverage_state: "reported_incomplete", started_at: "2026-09-04T00:00:00Z", finished_at: null, stopped_reason: null, ...extra });
const campaignView = (extra = {}, servedAt: unknown = "2026-09-04T01:00:00Z") => {
  const payload = envelope(campaign(extra));
  return decodeIngestionObservability({ ...payload, served_at: "wrong-root-value", ingestion_observability: { ...payload.ingestion_observability, served_at: servedAt } });
};
const fresh = { receivedAtMs: 1_000, readFailed: false };

test("OBS-W1 nested servedAt, record-age thresholds and monotonic elapsed use the actual decoder", () => {
  for (const [seconds, label] of [[899, "최근 수집 기록 갱신"], [900, "15분 이상 기록 갱신 없음"], [1800, "30분 이상 기록 갱신 없음"]] as const) {
    const view = campaignView({ source_updated_at: new Date(Date.parse("2026-09-04T01:00:00Z") - seconds * 1_000).toISOString() });
    assert.equal(view.servedAt, "2026-09-04T01:00:00Z");
    assert.equal(campaignHealth(view.kr_incremental, view.servedAt, fresh, 1_000).label, label);
    if (seconds === 899) assert.equal(campaignHealth(view.kr_incremental, view.servedAt, fresh, 2_000).label, "15분 이상 기록 갱신 없음");
  }
  assert.equal(campaignView({}, "invalid").kr_incremental.status, "protocol_error");
  assert.equal(campaignView({}, null).servedAt, null);
});

test("OBS-W1 ended, paused, old and failed observations describe records without claiming process liveness", () => {
  const active = campaignView();
  assert.equal(campaignHealth(active.kr_incremental, active.servedAt, fresh, 1_000).label, "최근 수집 기록 갱신");
  for (const extra of [{ finished_at: "2026-09-04T01:00:00Z", execution_settled: true }, { stopped_reason: "collectors_paused" }]) {
    const view = campaignView(extra);
    const health = campaignHealth(view.kr_incremental, view.servedAt, fresh, 1_000);
    assert.equal(health.label, "stopped_reason" in extra ? "수집 일시 정지 중 (마지막 기록)" : "기록상 종료");
    assert.equal(health.warning, false);
    assert.equal(campaignHealth(view.kr_incremental, view.servedAt, { ...fresh, readFailed: true }, 1_000).label, "상태 미확인");
    assert.equal(campaignHealth(view.kr_incremental, view.servedAt, fresh, 16_001).label, "stopped_reason" in extra ? "수집 일시 정지 중 (마지막 기록)" : "상태 미확인");
  }
  const old = decodeIngestionObservability(envelope());
  assert.equal(campaignHealth(old.kr_incremental, active.servedAt, fresh, 1_000).label, "상태 미확인");
  assert.equal(campaignHealth({ status: "protocol_error" }, active.servedAt, fresh, 1_000).label, "상태 미확인");
  const unknown = campaignView({ stopped_reason: "campaign_manifest_unavailable:private-suffix" });
  assert.equal(campaignHealth(unknown.kr_incremental, unknown.servedAt, fresh, 1_000).label, "기록된 중단 사유: 상태 미확인");
});

test("BT #166 r4 정지 캠페인 사유 문구는 fresh/stale 모두 기록된 중단 사유로 같고 stale 안전 필드는 비운다", () => {
  for (const [stopped, label] of [["provider_breaker", "증권사 데이터 오류로 중단"], ["update_failed", "수집 기록상 실패"]] as const) {
    const view = campaignView({ stopped_reason: stopped, finished_at: "2026-09-04T00:30:00Z", processed_count: 2 });
    const normal = campaignHealth(view.kr_incremental, view.servedAt, fresh, 1_000);
    assert.equal(normal.label, `기록된 중단 사유: ${label}`);
    assert.equal(normal.warning, false);
    assert.notEqual(normal.averagePerHour, null);
    const staleAge = campaignHealth(view.kr_incremental, view.servedAt, fresh, 16_001);
    assert.equal(staleAge.label, `기록된 중단 사유: ${label}`);
    assert.equal(staleAge.warning, false);
    assert.equal(staleAge.ageMs, null);
    assert.equal(staleAge.averagePerHour, null);
    const staleView = campaignView({ stopped_reason: stopped, projection_stale: true });
    const staleFlag = campaignHealth(staleView.kr_incremental, staleView.servedAt, fresh, 1_000);
    assert.equal(staleFlag.label, `기록된 중단 사유: ${label}`);
    assert.equal(staleFlag.warning, false);
    assert.equal(staleFlag.ageMs, null);
    assert.equal(staleFlag.averagePerHour, null);
  }
  const paused = campaignView({ stopped_reason: "collectors_paused", projection_stale: true });
  assert.equal(campaignHealth(paused.kr_incremental, paused.servedAt, fresh, 1_000).label, "수집 일시 정지 중 (마지막 기록)");
});

test("OBS-W1 cumulative average freezes at finished_at and omits invalid durations", () => {
  const view = campaignView({ processed_count: 2, finished_at: "2026-09-04T00:30:00Z" });
  assert.equal(campaignHealth(view.kr_incremental, view.servedAt, fresh, 1_000).averagePerHour, 4);
  assert.equal(campaignHealth(view.kr_incremental, view.servedAt, fresh, 10_000).averagePerHour, 4);
  for (const start of [null, "2026-09-04T00:30:00Z", "2026-09-04T02:00:00Z"]) {
    const invalid = campaignView({ started_at: start, finished_at: "2026-09-04T00:30:00Z" });
    assert.equal(campaignHealth(invalid.kr_incremental, invalid.servedAt, fresh, 1_000).averagePerHour, null);
  }
});

test("OBS-W1 cards render held counts, safe Korean labels, owner links and unlinked combined remainder", () => {
  const view = campaignView({ issue_counts: { ls_period_unconfirmed: 8, kis_scale_mismatch: 7, generation_busy: 6, integrity_rejected: 5, other: 4, future_kind: 3, basis_other: 2 }, blocker_count: 1, stopped_reason: "campaign_manifest_unavailable:private-suffix" });
  const html = renderToStaticMarkup(React.createElement(IngestionObservationCards, { observations: view, freshness: { receivedAtMs: performance.now(), readFailed: false } }));
  assert.match(html, /보류<\/div><div class="ds-stat-value"[^>]*>35</); assert.match(html, /범위 차단<\/div><div class="ds-stat-value">1</);
  assert.match(html, /owner=kr_incremental&amp;kind=ls_period_unconfirmed#coordinate-issues/);
  assert.match(html, /owner=kr_incremental&amp;kind=other#coordinate-issues/);
  assert.match(html, /<span[^>]*>그 외 5<\/span>/);
  assert.ok(!html.includes("private-suffix"));
  assert.equal(issueKindLabel("future_kind"), "원인 미확인");
  assert.equal(stoppedReasonLabel("future_stop"), "상태 미확인");
  assert.equal(stoppedReasonLabel("daily_family_pending"), "일봉 계열 처리 보류");
  assert.equal(stoppedReasonLabel("period_lane_pending"), "기간봉 처리 대기");
  assert.equal(stoppedReasonLabel("daily_family_busy_exhausted"), "저장소 점유 지속으로 일봉 계열 처리 중단");
  const old = renderToStaticMarkup(React.createElement(IngestionObservationCards, { observations: decodeIngestionObservability(envelope()), freshness: { receivedAtMs: performance.now(), readFailed: false } }));
  assert.ok(!old.includes("누적 평균")); assert.ok(!old.includes("보류 0"));
});


test("B26 truncated isolated ledger is labelled as a partial aggregate", () => {
  const payload = envelope();
  payload.ingestion_observability.us_incremental = block({
    authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation",
    unit: "planned_leg", market_timezone: "America/New_York",
    coverage_state: "reported_incomplete", reported_coverage_complete: false,
    coverage_complete: false, isolated_truncated: true, isolated_total_count: 128001,
  });
  const decoded = decodeIngestionObservability(payload);
  assert.equal(decoded.us_incremental.status, "ok");
  const html = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: decoded, freshness: { receivedAtMs: performance.now(), readFailed: false },
  }));
  assert.match(html, /128,001건 중 앞부분만 집계/);
  payload.ingestion_observability.us_incremental = block({
    authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation",
    unit: "planned_leg", market_timezone: "America/New_York",
    coverage_state: "reported_incomplete", reported_coverage_complete: false,
    coverage_complete: false, isolated_truncated: true, isolated_total_count: null,
  });
  const unknown = renderToStaticMarkup(React.createElement(IngestionObservationCards, {
    observations: decodeIngestionObservability(payload),
    freshness: { receivedAtMs: performance.now(), readFailed: false },
  }));
  assert.match(unknown, /자동 재시도 대기 총수를 확인할 수 없습니다/);
  assert.ok(!unknown.includes("자동 재시도 대기 0건"));
  assert.equal(decodeObservationBlock(block({ isolated_truncated: "yes" })).status, "protocol_error");
  assert.equal(decodeObservationBlock(block({ isolated_total_count: -1 })).status, "protocol_error");
});

test("BT-FIX-QA excluded membership retains historical totals without a completion badge", () => {
  const v = decodeIngestionObservability(envelope(block({ total: null, processed_count: null, processing_rate_percent: null, coverage_rate_percent: null, coverage_complete: false, coverage_state: "unavailable", blocker_count: null, reason: "collection_targets_filtered", recorded_totals: { total: 100, processed_count: 80, processing_rate_percent: 80 }, excluded_count: 4 })));
  assert.equal(v.kr_incremental.status, "ok");
  const html = renderToStaticMarkup(React.createElement(IngestionObservationCards, { observations: v, freshness: { receivedAtMs: performance.now(), readFailed: false } }));
  assert.match(html, /80.*100/);
  assert.match(html, /당시 전체 범위 누적 기록/);
  assert.equal(observationPresentation(v.kr_incremental).complete, false);
  for (const recorded_totals of [{ total: -1, processed_count: 3, processing_rate_percent: 80 }, { total: 3 }]) assert.equal(decodeObservationBlock(block({ recorded_totals })).status, "protocol_error");
});

test("FRESH-INSTALL detail gate skips only while loading or checkpoint-absent", () => {
  const fresh = { receivedAtMs: performance.now(), readFailed: false };
  const absent = (reason: string, extra = {}) => block({
    availability: "absent", reason, coverage_state: "unavailable", coverage_complete: false,
    reported_coverage_complete: null, total: null, processed_count: null,
    processing_rate_percent: null, coverage_rate_percent: null, blocker_count: null, ...extra,
  });
  // Summary has not arrived yet: do not ask detail endpoints.
  assert.equal(ownerDetailGate(null, fresh, "kr_incremental"), "loading");
  assert.equal(ownerDetailGate(null, { receivedAtMs: null, readFailed: true }, "kr_incremental"), "ready");
  const empty = decodeIngestionObservability(envelope(absent("checkpoint_absent")));
  assert.equal(ownerDetailGate(empty, fresh, "kr_incremental"), "absent");
  const manifestBlock = decodeObservationBlock(absent("manifest_absent", { authority: "us_update_checkpoint", scope: "frozen_run_with_retained_isolation", unit: "planned_leg", market_timezone: "America/New_York" }));
  assert.equal(manifestBlock.status, "ok");
  assert.equal(ownerDetailGate({ ...empty, us_incremental: manifestBlock }, fresh, "us_incremental"), "absent");
  // A failed refresh must show the real error rather than silently suppressing requests.
  assert.equal(ownerDetailGate(empty, { receivedAtMs: performance.now(), readFailed: true }, "kr_incremental"), "ready");
  // Available, invalid, io_error all make the normal request.
  const available = decodeIngestionObservability(envelope());
  assert.equal(ownerDetailGate(available, fresh, "kr_incremental"), "ready");
  const invalid = decodeIngestionObservability(envelope(block({ availability: "invalid", reason: "malformed_checkpoint", coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null, total: null, processed_count: null, processing_rate_percent: null, coverage_rate_percent: null, blocker_count: null })));
  assert.equal(ownerDetailGate(invalid, fresh, "kr_incremental"), "ready");
  const ioError = decodeIngestionObservability(envelope(block({ availability: "io_error", reason: "checkpoint_io_error", coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null, total: null, processed_count: null, processing_rate_percent: null, coverage_rate_percent: null, blocker_count: null })));
  assert.equal(ownerDetailGate(ioError, fresh, "kr_incremental"), "ready");
});

test("BT165 auto_basis_reimport_maintenance decode is additive and rejects malformed values", () => {
  const valid = { phase: "waiting", since: "2026-12-16T03:00:00Z", reason: "auto_basis_reimport", targets: 3, next_window_at: null };
  const decoded = decodeIngestionObservability({ ...envelope(), auto_basis_reimport_maintenance: valid });
  assert.equal(decoded.autoBasisReimportMaintenance?.status, "ok");
  if (decoded.autoBasisReimportMaintenance?.status === "ok") assert.equal(decoded.autoBasisReimportMaintenance.value?.targets, 3);
  const cleared = decodeIngestionObservability({ ...envelope(), auto_basis_reimport_maintenance: null });
  assert.equal(cleared.autoBasisReimportMaintenance?.status, "ok");
  if (cleared.autoBasisReimportMaintenance?.status === "ok") assert.equal(cleared.autoBasisReimportMaintenance.value, null);
  for (const bad of [
    { ...valid, phase: "guessed" },
    { ...valid, since: "bad" },
    { ...valid, reason: "other" },
    { ...valid, targets: -1 },
    { ...valid, next_window_at: "bad" },
    { phase: "waiting", since: "2026-12-16T03:00:00Z", reason: "auto_basis_reimport", targets: 1 },
  ]) {
    assert.equal(decodeIngestionObservability({ ...envelope(), auto_basis_reimport_maintenance: bad }).autoBasisReimportMaintenance?.status, "protocol_error");
  }
});

test("BT150 basis_changes decode is additive and rejects malformed rows", () => {
  const item = { market: "kr", venue: "krx", symbol: "005930", period: "D", detected_at: "2026-12-15T01:00:00Z", issue_kind: "kis_scale_mismatch", reference_bucket: "2026-12-12", ratio: 0.5, receiving: false };
  const payload = { ...envelope(), basis_changes: { schema_version: 1, total: 1, truncated: false, items: [item] } };
  const decoded = decodeIngestionObservability(payload);
  assert.equal(decoded.basisChanges?.status, "ok");
  if (decoded.basisChanges?.status === "ok") assert.equal(decoded.basisChanges.value.items[0].ratio, 0.5);
  assert.equal(decodeIngestionObservability(envelope()).basisChanges, undefined);
  for (const auto_reimport of ["reimporting", "failed", null]) {
    const ok = decodeIngestionObservability({ ...envelope(), basis_changes: { schema_version: 1, total: 1, truncated: false, items: [{ ...item, auto_reimport }] } });
    assert.equal(ok.basisChanges?.status, "ok");
  }
  for (const error of ["basis_reimport_queue_unreadable", null]) {
    const ok = decodeIngestionObservability({ ...envelope(), basis_changes: { schema_version: 1, total: 0, truncated: false, items: [], error } });
    assert.equal(ok.basisChanges?.status, "ok");
    if (error) assert.equal(ok.basisChanges?.status === "ok" && ok.basisChanges.value.error, error);
  }
  for (const bad of [
    { schema_version: 1, total: 1, truncated: false, items: [{ ...item, receiving: "no" }] },
    { schema_version: 1, total: 1, truncated: false, items: [{ ...item, detected_at: "bad" }] },
    { schema_version: 1, total: 0, truncated: false, items: [item] },
    { schema_version: 1, total: 1, truncated: false, items: [{ ...item, auto_reimport: "guessed" }] },
    { schema_version: 1, total: 0, truncated: false, items: [], error: 42 },
  ]) {
    assert.equal(decodeIngestionObservability({ ...envelope(), basis_changes: bad }).basisChanges?.status, "protocol_error");
  }
});

test("BT154 basis panel shows automatic reimport progress, failure link and legacy receiving", () => {
  const base = { market: "us", venue: "us", symbol: "C00", detected_at: "2026-12-15T01:00:00Z", issue_kind: "basis_other", reference_bucket: "2026-09-04", ratio: 0.99, receiving: false };
  const observations = decodeIngestionObservability({
    ...envelope(),
    basis_changes: { schema_version: 1, total: 3, truncated: false, items: [
      { ...base, period: "D", auto_reimport: "reimporting" },
      { ...base, symbol: "C01", period: "D", auto_reimport: "failed" },
      { ...base, market: "kr", venue: "krx", symbol: "005930", period: "M", receiving: true },
    ] },
  });
  const html = renderToStaticMarkup(React.createElement(BasisChangePanel, { observations }));
  assert.match(html, /자동 다시 받는 중/);
  assert.match(html, /자동 다시 받기 실패/);
  assert.match(html, /다시 받는 중/);
  assert.match(html, /\/markets\/candle-reimport\?venue=us&amp;period=D&amp;code=C01/);
  assert.ok(!html.includes("/markets/candle-reimport?venue=us&amp;period=D&amp;code=C00"));
});

test("BT154 basis panel shows queue unreadable error line", () => {
  const observations = decodeIngestionObservability({
    ...envelope(),
    basis_changes: { schema_version: 1, total: 0, truncated: false, items: [], error: "basis_reimport_queue_unreadable" },
  });
  const html = renderToStaticMarkup(React.createElement(BasisChangePanel, { observations }));
  assert.match(html, /자동 다시 받기 큐를 읽지 못했습니다\. 지금은 관리자 다시 받기만 사용할 수 있습니다\./);
});
