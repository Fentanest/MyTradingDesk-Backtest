import assert from "node:assert/strict";
import test from "node:test";
import {
  INGESTION_FAILURE_GRACE_MS, initialStablePoll, lastSuccessLabel, observationTransientFailure,
  stablePollFailure, stablePollSuccess, stablePollTick, type StablePollState,
} from "./ingestion-stability";
import type { ObservationView } from "./ingestion-observability";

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
  state = stablePollSuccess(state, "정상", 1_000, 10);
  assert.equal(state.failed, false);
  assert.equal(state.lastSuccessAtMs, 1_000);

  state = stablePollFailure(state, "503", 6_000);
  assert.equal(state.failed, false, "한 번의 실패로 바꾸지 않는다");
  assert.equal(state.data, "정상");
  assert.equal(state.lastSuccessAtMs, 1_000);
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
  let state = stablePollSuccess(initialStablePoll<string>(), "정상", 1_000, 10);
  state = stablePollFailure(state, "503", 2_000);
  state = stablePollSuccess(state, "정상2", 3_000, 20);
  assert.equal(state.failed, false);
  assert.equal(state.failureSinceMs, null);
  assert.equal(state.data, "정상2");
  assert.equal(state.lastSuccessAtMs, 3_000);
  assert.equal(state.lastSuccessPerfMs, 20);

  state = stablePollFailure(state, "502", 4_000);
  state = stablePollTick(state, 4_000 + INGESTION_FAILURE_GRACE_MS);
  assert.equal(state.failed, true);
  state = stablePollSuccess(state, "정상3", 5_000, 30);
  assert.equal(state.failed, false);
  assert.equal(state.failureSinceMs, null);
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
});

test("BT #166 서버 저하 캐시 응답을 일시 실패로 분류한다", () => {
  assert.equal(observationTransientFailure(view()), false, "ectl 기본 coverage unavailable 은 실패가 아니다");
  assert.equal(observationTransientFailure(view({ kr_incremental: { status: "ok", value: { availability: "available", projection_stale: true, degraded_reason: null } } })), true);
  assert.equal(observationTransientFailure(view({ us_incremental: { status: "ok", value: { availability: "available", projection_stale: false, degraded_reason: "projection_timeout" } } })), true);
  assert.equal(observationTransientFailure(view({ us_period_incremental: { status: "ok", value: { availability: "unavailable", projection_stale: true, degraded_reason: null } } })), true);
  assert.equal(observationTransientFailure(view({ kr_incremental: { status: "protocol_error" } })), true);
  assert.equal(observationTransientFailure(view({ kr_incremental: { status: "ok", value: { availability: "absent", projection_stale: true, degraded_reason: null } } })), false);
  const legacy = { ectl: { status: "unsupported" }, kr_incremental: { status: "unsupported" }, us_incremental: { status: "unsupported" }, us_period_incremental: { status: "unsupported" } } as unknown as ObservationView;
  assert.equal(observationTransientFailure(legacy), false, "이전 스키마 안내는 일시 실패가 아니다");
});

test("BT #166 마지막 성공 시각은 절대 KST 시각으로 표시한다", () => {
  assert.equal(lastSuccessLabel(Date.parse("2026-12-16T05:04:03Z")), "마지막 성공 2026-12-16 14:04:03 KST");
  assert.equal(lastSuccessLabel(null), "마지막 성공 기록 없음");
});
