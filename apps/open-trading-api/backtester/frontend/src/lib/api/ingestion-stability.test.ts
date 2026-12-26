import assert from "node:assert/strict";
import test from "node:test";
import {
  INGESTION_FAILURE_GRACE_MS, initialOwnerStaleStability, initialStablePoll, lastSuccessLabel, observationTransientFailure,
  stablePollFailure, stablePollSuccess, stablePollTick, stablePresentationPerfNow, stabilizeObservationOwners, type StablePollState,
} from "./ingestion-stability";
import type { ObservationFreshness, ObservationView } from "./ingestion-observability";

const view = (over: Partial<Record<"ectl" | "kr_incremental" | "us_incremental" | "us_period_incremental", unknown>> = {}) => {
  const ok = (value: Record<string, unknown> = {}) => ({ status: "ok", value });
  return {
    ectl: ok({ availability: "available", coverage_state: "unavailable", projection_stale: false, degraded_reason: null }),
    kr_incremental: ok(),
    us_incremental: ok(),
    us_period_incremental: ok(),
    ...over,
  } as unknown as ObservationView;
};

test("BT #166 공용 판정: 한 번 실패는 마지막 정상 값을 유지하고 유예 뒤 한 번만 실패로 바꾼다", () => {
  const grace = INGESTION_FAILURE_GRACE_MS;
  let state: StablePollState<string> = initialStablePoll<string>();
  state = stablePollSuccess(state, "정상", 1_000, 100);
  assert.equal(state.failed, false);
  assert.equal(state.lastSuccessAtMs, 1_000);
  assert.equal(state.lastSuccessPerfMs, 100);

  state = stablePollFailure(state, "503", 6_000);
  assert.equal(state.failed, false, "한 번의 실패로 바꾸지 않는다");
  assert.equal(state.data, "정상");
  assert.equal(state.lastSuccessAtMs, 1_000);
  assert.equal(state.lastSuccessPerfMs, 100);
  assert.equal(state.failureSincePerfMs, 6_000);
  assert.equal(state.pendingError, "503");

  state = stablePollTick(state, 6_000 + grace - 1);
  assert.equal(state.failed, false);
  state = stablePollTick(state, 6_000 + grace);
  assert.equal(state.failed, true, "연속 실패가 유예 이상 이어지면 표시");
  assert.equal(state.data, "정상");
  assert.equal(state.lastSuccessAtMs, 1_000);
  assert.equal(stablePollTick(state, 60_000), state, "실패 표시는 다시 바뀌지 않는다");
});

test("BT #166 공용 판정: 간헐 실패는 유예를 시작하지 않고, 회복은 한 번만 정상으로 돌린다", () => {
  let state = stablePollSuccess(initialStablePoll<string>(), "정상", 1_000, 100);
  state = stablePollFailure(state, "503", 2_000);
  state = stablePollSuccess(state, "정상2", 3_000, 300);
  assert.equal(state.failed, false);
  assert.equal(state.failureSincePerfMs, null);
  assert.equal(state.data, "정상2");
  assert.equal(state.lastSuccessAtMs, 3_000);
  assert.equal(state.lastSuccessPerfMs, 300);

  state = stablePollFailure(state, "502", 4_000);
  state = stablePollTick(state, 4_000 + INGESTION_FAILURE_GRACE_MS);
  assert.equal(state.failed, true);
  state = stablePollSuccess(state, "정상3", 5_000, 500);
  assert.equal(state.failed, false);
  assert.equal(state.failureSincePerfMs, null);
  assert.equal(state.pendingError, null);
  assert.equal(state.data, "정상3");
  // 회복 뒤 다시 실패하면 처음부터 새 유예가 필요하다.
  state = stablePollFailure(state, "503", 6_000);
  assert.equal(state.failed, false);
  state = stablePollTick(state, 6_000 + INGESTION_FAILURE_GRACE_MS - 1);
  assert.equal(state.failed, false);
});

test("BT #166 공용 판정: 마지막 정상 값이 없으면 첫 실패를 즉시 알린다", () => {
  const state = stablePollFailure(initialStablePoll<string>(), "503", 1_000);
  assert.equal(state.failed, true);
  assert.equal(state.data, null);
  assert.equal(state.lastSuccessAtMs, null);
  // 수동 비폴링 목록의 graceMs=0 은 단일 실패를 즉시 알린다.
  const manual = stablePollFailure(stablePollSuccess(initialStablePoll<string>(), "목록", 1_000, 100), "오류", 2_000, 0);
  assert.equal(manual.failed, true);
  assert.equal(manual.data, "목록");
});

test("BT #166 초기 저하 응답과 유예 초과 저하 응답은 정상 오너·degraded_reason 데이터를 보존한다", () => {
  // 초기 로드에 일시 저하 응답 데이터가 있으면 버리지 않고 바로 노출한다.
  const initial = stablePollFailure(initialStablePoll<{ degraded_reason: string; normal: string }>(), "저하", 5_000, INGESTION_FAILURE_GRACE_MS, { degraded_reason: "projection_timeout", normal: "정상3" });
  assert.equal(initial.failed, false);
  assert.equal(initial.data?.normal, "정상3");
  assert.equal(initial.pendingData?.degraded_reason, "projection_timeout");

  // 기존 정상 데이터가 있으면 유예 중에는 마지막 정상 데이터를, 유예 뒤에는 실패 응답 데이터를 격리 표시한다.
  let state = stablePollSuccess(initialStablePoll<{ degraded_reason: string; normal: string }>(), { degraded_reason: "", normal: "이전" }, 1_000, 100);
  state = stablePollFailure(state, "저하", 5_000, INGESTION_FAILURE_GRACE_MS, { degraded_reason: "projection_timeout", normal: "정상3" });
  assert.equal(state.failed, false);
  assert.equal(state.data?.normal, "이전", "유예 중 마지막 정상 유지");
  assert.equal(state.pendingData?.degraded_reason, "projection_timeout");
  state = stablePollTick(state, 5_000 + INGESTION_FAILURE_GRACE_MS);
  assert.equal(state.failed, true);
  assert.equal(state.data?.normal, "정상3", "유예 초과 시 실패 응답 데이터를 버리지 않는다");
  assert.equal(state.data?.degraded_reason, "projection_timeout");
  assert.equal(state.displayPerfMs, 5_000, "표시 데이터 수신 시각은 유예 도달 시각으로 되감지 않는다");
  assert.equal(state.pendingDataPerfMs, 5_000);
});

test("BT #166 서버 저하 캐시 응답 중 실제 일시 캐시/타임아웃만 실패로 분류한다", () => {
  assert.equal(observationTransientFailure(view()), false, "ectl 기본 coverage unavailable 은 실패가 아니다");
  for (const reason of ["projection_timeout", "projection_unavailable", "projection_busy"]) {
    assert.equal(observationTransientFailure(view({ kr_incremental: { status: "ok", value: { availability: "available", projection_stale: false, degraded_reason: reason } } })), true, reason);
    assert.equal(observationTransientFailure(view({ us_incremental: { status: "ok", value: { availability: "unavailable", projection_stale: true, degraded_reason: null, reason } } })), true, `${reason} unavailable`);
  }
  assert.equal(observationTransientFailure(view({ us_period_incremental: { status: "ok", value: { availability: "available", projection_stale: true, degraded_reason: null } } })), false, "일부 오너 일시 stale은 전역 실패가 아니다");
  assert.equal(observationTransientFailure(view({
    ectl: { status: "ok", value: { availability: "available", projection_stale: true, degraded_reason: null } },
    kr_incremental: { status: "ok", value: { availability: "available", projection_stale: true, degraded_reason: null } },
    us_incremental: { status: "ok", value: { availability: "available", projection_stale: true, degraded_reason: null } },
    us_period_incremental: { status: "ok", value: { availability: "available", projection_stale: true, degraded_reason: null } },
  })), true, "전체 오너가 일시 stale이면 기존 전역 유예를 쓴다");
  // 영구·구조 오류는 전체 응답을 버리지 않고 오너별 격리로 노출한다.
  for (const reason of ["too_large", "checkpoint_io_error", "malformed_checkpoint", "manifest_hash_mismatch", "summary_too_large", "required_checkpoint_field_missing"]) {
    assert.equal(observationTransientFailure(view({ kr_incremental: { status: "ok", value: { availability: "available", projection_stale: true, degraded_reason: reason } } })), false, reason);
  }
  assert.equal(observationTransientFailure(view({ kr_incremental: { status: "protocol_error" } })), false);
  assert.equal(observationTransientFailure(view({ kr_incremental: { status: "unavailable" } })), false);
  assert.equal(observationTransientFailure(view({ kr_incremental: { status: "ok", value: { availability: "absent", projection_stale: true, degraded_reason: null } } })), false);
  assert.equal(observationTransientFailure(view({ kr_incremental: { status: "ok", value: { availability: "unavailable", projection_stale: true, degraded_reason: null, reason: "collection_visibility_unavailable" } } })), false);
  const legacy = { ectl: { status: "unsupported" }, kr_incremental: { status: "unsupported" }, us_incremental: { status: "unsupported" }, us_period_incremental: { status: "unsupported" } } as unknown as ObservationView;
  assert.equal(observationTransientFailure(legacy), false, "이전 스키마 안내는 일시 실패가 아니다");
});

test("BT #166 유예 고정 시계는 실패 시작 시각을 쓰고 이미 15초를 넘긴 창을 되감지 않는다", () => {
  // 1초 수신 후 5초에 실패 시작: 5초로 고정(15초 만료 전).
  assert.equal(stablePresentationPerfNow(1_000, 5_000, 20_000), 5_000);
  // 1초 수신 후 17초에 실패 도착: 17초로 고정(이미 만료). 1초로 되감지 않는다.
  assert.equal(stablePresentationPerfNow(1_000, 17_000, 20_000), 17_000);
  // 유예 중이 아니면 실제 단조 시각.
  assert.equal(stablePresentationPerfNow(1_000, null, 20_000), 20_000);
  assert.equal(stablePresentationPerfNow(null, null, 20_000), 20_000);
});

test("BT #166 마지막 성공 시각은 절대 KST 시각으로 표시한다", () => {
  assert.equal(lastSuccessLabel(Date.parse("2026-12-16T05:04:03Z")), "마지막 성공 2026-12-16 14:04:03 KST");
  assert.equal(lastSuccessLabel(null), "마지막 성공 기록 없음");
});


const ownerBlock = (over: Record<string, unknown> = {}) => ({
  availability: "available", reason: null, coverage_state: "reported_incomplete", coverage_complete: false,
  reported_coverage_complete: false, total: 10, processed_count: 5, blocker_count: 0,
  processing_rate_percent: 50, coverage_rate_percent: 50, projection_age_ms: 1_000, projection_stale: false,
  degraded_reason: null, target: { target_date: "2026-12-12" }, ...over,
});
const observableView = (over: Partial<Record<"ectl" | "kr_incremental" | "us_incremental" | "us_period_incremental", unknown>> = {}) => ({
  ectl: { status: "ok", value: ownerBlock({
    coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null,
    total: null, processed_count: null, blocker_count: null, processing_rate_percent: null, coverage_rate_percent: null,
    reason: "expected_bucket_evidence_not_projected",
  }) },
  kr_incremental: { status: "ok", value: ownerBlock() },
  us_incremental: { status: "ok", value: ownerBlock() },
  us_period_incremental: { status: "ok", value: ownerBlock() },
  ...over,
}) as unknown as ObservationView;

test("BT #166 r4 오너별 일시 stale 유예: ectl 10초 stale은 토글 0건, 15초 초과·초기 stale은 즉시 지연", () => {
  const permanent = ownerBlock({
    degraded_reason: "required_checkpoint_field_missing", projection_stale: true, projection_age_ms: 96_059,
  });
  const withEctl = (stale: boolean, age: number) => observableView({
    ectl: { status: "ok", value: ownerBlock({
      coverage_state: "unavailable", coverage_complete: false, reported_coverage_complete: null,
      total: null, processed_count: null, blocker_count: null, processing_rate_percent: null, coverage_rate_percent: null,
      reason: "expected_bucket_evidence_not_projected", projection_stale: stale, projection_age_ms: age,
    }) },
    us_incremental: { status: "ok", value: permanent },
  });
  const labels: string[] = [];
  let state = initialOwnerStaleStability();
  let result = stabilizeObservationOwners(withEctl(false, 5_000), { receivedAtMs: 0, readFailed: false }, 0, state);
  state = result.state;
  labels.push(result.views.ectl.label);
  assert.equal(result.views.ectl.label, "수집 상태 미확인");
  assert.equal(result.views.us_incremental.label, "관측 갱신 지연", "영구 degraded_reason은 즉시 표시한다");
  // t=5s부터 10초간(다음 응답까지) projection_stale/stale age. 새 정상 200 응답은 받아들이되 ectl만 유예한다.
  const staleFreshness: ObservationFreshness = { receivedAtMs: 5_000, readFailed: false };
  result = stabilizeObservationOwners(withEctl(true, 28_000), staleFreshness, 5_000, state);
  state = result.state;
  assert.equal(result.graceExpiryPerfMs.ectl, 20_000);
  for (let t = 5_000; t <= 15_000; t += 1_000) {
    result = stabilizeObservationOwners(withEctl(true, 28_000), staleFreshness, t, state);
    state = result.state;
    labels.push(result.views.ectl.label);
    assert.equal(result.views.ectl.label, "수집 상태 미확인", `t=${t}`);
    assert.equal(result.views.ectl.complete, false);
    assert.equal(result.views.us_incremental.label, "관측 갱신 지연", `영구 오류 즉시 표시 t=${t}`);
  }
  const recovery = stabilizeObservationOwners(withEctl(false, 5_000), { receivedAtMs: 15_000, readFailed: false }, 15_000, state);
  assert.equal(recovery.views.ectl.label, "수집 상태 미확인");
  assert.equal(recovery.state.staleSincePerfMs.ectl, undefined, "회복 시 stale 시작 시각 초기화");
  labels.push(recovery.views.ectl.label);
  assert.equal(new Set(labels).size, 1, "ectl 표시 토글 0건");

  // 15초를 초과해 계속 stale이면 지연으로 전환한다.
  state = initialOwnerStaleStability();
  result = stabilizeObservationOwners(withEctl(false, 5_000), { receivedAtMs: 0, readFailed: false }, 0, state);
  state = result.state;
  result = stabilizeObservationOwners(withEctl(true, 28_000), staleFreshness, 5_000, state);
  state = result.state;
  const atLimit = stabilizeObservationOwners(withEctl(true, 28_000), staleFreshness, 20_000, state);
  assert.equal(atLimit.views.ectl.label, "수집 상태 미확인", "정확히 15초까지 유지");
  const pastGrace = stabilizeObservationOwners(withEctl(true, 28_000), staleFreshness, 20_001, atLimit.state);
  assert.equal(pastGrace.views.ectl.label, "관측 갱신 지연");
  assert.equal(pastGrace.views.ectl.complete, false);

  // 초기 로드부터 stale이면 직전 정상 표시가 없으므로 즉시 지연이다.
  const initial = stabilizeObservationOwners(withEctl(true, 28_000), staleFreshness, 5_000, initialOwnerStaleStability());
  assert.equal(initial.views.ectl.label, "관측 갱신 지연");
  assert.equal(initial.graceExpiryPerfMs.ectl, undefined);
});

test("BT #166 r4 N7-§9-O: 완료 기록 오너는 15초 경계 초과·projection_stale 즉시 연장 없이 지연 전환한다", () => {
  const complete = ownerBlock({
    coverage_state: "reported_complete", coverage_complete: true, reported_coverage_complete: true,
    total: 2, processed_count: 2, blocker_count: 0, processing_rate_percent: 100, coverage_rate_percent: 100,
    projection_age_ms: 0, projection_stale: false,
  });
  const observations = () => observableView({ kr_incremental: { status: "ok", value: complete } });
  const freshness: ObservationFreshness = { receivedAtMs: 1_000, readFailed: false };
  const result = stabilizeObservationOwners(observations(), freshness, 1_000, initialOwnerStaleStability());
  assert.equal(result.views.kr_incremental.complete, true);
  assert.equal(result.views.kr_incremental.label, "수집 완료 기록");
  const atBoundary = stabilizeObservationOwners(observations(), freshness, 16_000, result.state);
  assert.equal(atBoundary.views.kr_incremental.complete, true, "15초 경계 안에서는 완료 표시");
  const pastBoundary = stabilizeObservationOwners(observations(), freshness, 16_001, result.state);
  assert.equal(pastBoundary.views.kr_incremental.complete, false, "1ms 초과 즉시 완료 해제");
  assert.equal(pastBoundary.views.kr_incremental.label, "관측 갱신 지연");
  assert.equal(pastBoundary.graceExpiryPerfMs.kr_incremental, undefined, "완료 오너는 유예를 연장하지 않는다");
  const flagged = stabilizeObservationOwners(
    observableView({ kr_incremental: { status: "ok", value: { ...complete, projection_stale: true } } }),
    freshness, 1_000, result.state,
  );
  assert.equal(flagged.views.kr_incremental.complete, false, "projection_stale 즉시 완료 해제");
  assert.equal(flagged.views.kr_incremental.label, "관측 갱신 지연");
});
