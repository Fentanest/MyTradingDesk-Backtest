import assert from "node:assert/strict";
import test from "node:test";
import { INGESTION_TIMEFRAMES, SUMMARY_POLL_INTERVAL_MS, autoBasisReimportMaintenanceText, collectorStatusSummary, expectedAutoRefreshDelayMs, expectedEvidencePresentation, formatKstTimestamp, formatTxIdDisplay, summaryShowsPaused } from "./ingestion-controls";

const idle = { hasToken: true, busy: false };
const evidence = (over: Record<string, unknown> = {}) => ({ coverage_complete: false, coverage_state: "incomplete", reason: null, validation: "not_performed", ...over });

test("주기 필터는 5m~240m(10m 포함) 13종이다", () => {
  assert.equal(INGESTION_TIMEFRAMES.length, 13);
  for (const tf of ["5m", "10m", "60m", "240m"]) assert.ok((INGESTION_TIMEFRAMES as readonly string[]).includes(tf));
});

test("요약 폴링은 15초 신선도 창보다 짧다", () => assert.ok(SUMMARY_POLL_INTERVAL_MS < 15_000));

test("BT #166 기대 좌표 배경 갱신은 남은 15초 TTL에 맞춰 2~5초로 클램프한다", () => {
  const delay = (projectionAgeMs: number, elapsedMs = 0, retrying = false) =>
    expectedAutoRefreshDelayMs({ projectionAgeMs, elapsedMs, retrying });
  assert.equal(delay(0), 5_000);
  assert.equal(delay(5_000), 5_000);
  assert.equal(delay(9_000), 2_000);
  assert.equal(delay(11_000), 2_000);
  assert.equal(delay(14_000), 2_000);
  assert.equal(delay(7_500), 2_500, "남은 TTL - 5초 여유를 그대로 쓴다");
  assert.equal(delay(5_000, 2_000), 3_000, "수신 후 경과를 TTL에서 뺀다");
  assert.ok(delay(0, 0) <= 5_000 && delay(14_000, 0) >= 2_000, "최소 바닥·최대 상한");
});

test("BT #166 단발 stale·일시 실패·만료 뒤에는 신속 재확인하고 만료가 가까우면 더 앞당긴다", () => {
  const retry = (projectionAgeMs: number, elapsedMs = 0) =>
    expectedAutoRefreshDelayMs({ projectionAgeMs, elapsedMs, retrying: true });
  assert.equal(retry(5_000), 2_000);
  assert.equal(retry(11_000), 2_000, "여유가 3초 이상이면 2초 상한");
  assert.equal(retry(11_000, 2_000), 1_000, "남은 TTL 2초면 만료 전에 응답을 받도록 앞당긴다");
  assert.equal(retry(11_000, 3_000), 500, "최소 재확인 바닥");
  assert.equal(retry(19_000), 2_000, "이미 지난 stale 응답도 2초 주기로 재확인");
  assert.equal(expectedAutoRefreshDelayMs({ projectionAgeMs: null, elapsedMs: 0, retrying: true }), 2_000);
});

test("저장 처리 번호는 실값을 보이고, 없으면 사유를 보인다", () => {
  assert.equal(formatTxIdDisplay("tx-123", null), "저장 처리 번호 tx-123");
  assert.equal(formatTxIdDisplay(null, "not_recorded_in_checkpoint"), "저장 처리 번호 미기록 (체크포인트 미기재)");
  assert.equal(formatTxIdDisplay(null, null), "저장 처리 번호 미기록");
});

test("검증 범위 초과는 결손·미확인과 구분해 표시한다", () => {
  const big = expectedEvidencePresentation(evidence({ reason: "verification_scope_too_large" }), false);
  assert.equal(big.badge, "범위 초과 · 미검증");
  assert.match(big.note, /실제 결손 아님/);
  assert.equal(big.scopeTooLarge, true);
  assert.equal(expectedEvidencePresentation(evidence({ coverage_state: "unavailable" }), false).badge, "자료 확인 필요");
  assert.equal(expectedEvidencePresentation(evidence({ reason: "verification_scope_too_large" }), true).badge, "미확인");
  const complete = expectedEvidencePresentation(evidence({ coverage_complete: true, coverage_state: "complete_ls", validation: "verified" }), false);
  assert.equal(complete.badge, "자료 있음");
  assert.equal(complete.tone, "success");
});

test("수집기 요약: 무토큰·정상·일시정지·재개 가능 조건", () => {
  const none = collectorStatusSummary(null, false, true, { hasToken: false, busy: false });
  assert.equal(none.pausedBanner, "수집 일시 정지 중 · 수집 재개 버튼으로 다시 시작할 수 있습니다");
  assert.equal(none.canResume, false);
  assert.equal(collectorStatusSummary(null, false, false, { hasToken: false, busy: false }).pausedBanner, null);
  assert.equal(collectorStatusSummary({ paused: false, drained: false }, true, false, { busy: false }).canDrain, true);
  const running = collectorStatusSummary({ paused: false, drained: false }, true, false, idle);
  assert.equal(running.label, "수집 허용 중"); assert.equal(running.canResume, false); assert.equal(running.canDrain, true);
  assert.equal(collectorStatusSummary({ paused: true, drained: false }, true, false, idle).canResume, true);
  const drained = collectorStatusSummary({ paused: true, drained: true }, true, false, idle);
  assert.equal(drained.label, "수집기 정지 완료"); assert.equal(drained.canResume, true);
  assert.equal(collectorStatusSummary({ paused: true, drained: true }, false, false, idle).canResume, false);
  assert.equal(collectorStatusSummary({ paused: true, drained: true }, true, false, { hasToken: true, busy: true }).canResume, false);
  assert.equal(collectorStatusSummary({ paused: true, drained: true }, true, false, { hasToken: true, busy: true }).canDrain, false);
});

test("요약에 일시 정지 표식이 없으면 대체 안내를 쓰지 않는다", () => assert.equal(summaryShowsPaused(null), false));

test("BT165 자동 다시 받기 적용 대기 문구는 절대 시각 기반으로 안정적이고 다음 창 시각을 보인다", () => {
  assert.equal(formatKstTimestamp("2026-12-16T03:00:00Z"), "2026-12-16 12:00:00 KST");
  const waiting = { status: "ok" as const, value: { phase: "waiting" as const, since: "2026-12-16T03:00:00Z", reason: "auto_basis_reimport" as const, targets: 2, next_window_at: null } };
  const first = autoBasisReimportMaintenanceText(waiting, Date.parse("2026-12-16T03:04:01Z"));
  const second = autoBasisReimportMaintenanceText(waiting, Date.parse("2026-12-16T03:04:59Z"));
  assert.deepEqual(first, second, "same minute values render identically");
  assert.equal(first?.headline, "자동 다시 받기 적용을 위해 새 수집 시작 대기 중 — 4분째(2026-12-16 12:00:00 KST), 대상 2건");
  const deferred = autoBasisReimportMaintenanceText({ status: "ok", value: { phase: "deferred", since: "2026-12-16T10:30:00Z", reason: "auto_basis_reimport", targets: 2, next_window_at: "2026-12-16T12:00:00Z" } }, Date.parse("2026-12-16T10:35:00Z"));
  assert.equal(deferred?.detail, "다음 창 가능 시각: 2026-12-16 21:00:00 KST");
  const applying = autoBasisReimportMaintenanceText({ status: "ok", value: { phase: "applying", since: "2026-12-16T03:00:00Z", reason: "auto_basis_reimport", targets: 2, next_window_at: null } }, Date.parse("2026-12-16T03:02:00Z"));
  assert.equal(applying?.headline, "자동 다시 받기 적용 중 — 2분째(2026-12-16 12:00:00 KST), 대상 2건");
  assert.match(autoBasisReimportMaintenanceText({ status: "protocol_error" }, 0)?.headline ?? "", /표시할 수 없습니다/);
  assert.equal(autoBasisReimportMaintenanceText({ status: "ok", value: null }, 0), null);
});

test("BT165 자동 유지보수 중에는 paused 요약 배너를 띄우지 않는다", () => {
  type Status = NonNullable<Parameters<typeof summaryShowsPaused>[0]>;
  const block = { status: "ok" as const, value: { stopped_reason: "collectors_paused", availability: "available" } } as unknown as Status["kr_incremental"];
  const base = { kr_incremental: block, us_incremental: block, us_period_incremental: block, ectl: { status: "unavailable" as const } } as unknown as Status;
  assert.equal(summaryShowsPaused({ ...base, autoBasisReimportMaintenance: { status: "ok", value: { phase: "waiting", since: "2026-12-16T03:00:00Z", reason: "auto_basis_reimport", targets: 1, next_window_at: null } } }), false);
  assert.equal(summaryShowsPaused(base), true);
});
