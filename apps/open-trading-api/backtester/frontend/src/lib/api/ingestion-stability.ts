/**
 * BT #166: 수집 현황 화면 공용 조회 안정화 규칙(국장·미장 공용).
 * 한 번의 조회 실패(503·502·시간 초과·서버 캐시 지연)로 마지막 정상 표시를
 * 바꾸지 않는다. 실패가 정해진 시간 동안 이어질 때만 한 번 실패 상태로
 * 바꾸고 마지막 성공 시각(절대 시각)을 함께 표시하며, 성공하면 한 번 복귀한다.
 */
import { useCallback, useEffect, useState } from "react";
import { statusTimestamp } from "../display";
import { OBSERVATION_OWNERS, type ObservationView } from "./ingestion-observability";

/** 하나뿐인 실패 유예 상수. 이보다 짧은 실패는 마지막 정상 표시를 유지한다. */
export const INGESTION_FAILURE_GRACE_MS = 15_000;

export type StablePollState<T> = {
  data: T | null;
  lastSuccessAtMs: number | null;
  lastSuccessPerfMs: number | null;
  failureSinceMs: number | null;
  failed: boolean;
  pendingError: string | null;
};

export function initialStablePoll<T>(): StablePollState<T> {
  return {
    data: null,
    lastSuccessAtMs: null,
    lastSuccessPerfMs: null,
    failureSinceMs: null,
    failed: false,
    pendingError: null,
  };
}

/** 성공 응답은 즉시 반영하고, 진행 중이던 실패 상태를 한 번에 해제한다. */
export function stablePollSuccess<T>(
  state: StablePollState<T>,
  data: T,
  atMs: number,
  perfMs: number = atMs,
): StablePollState<T> {
  return {
    ...state,
    data,
    lastSuccessAtMs: atMs,
    lastSuccessPerfMs: perfMs,
    failureSinceMs: null,
    failed: false,
    pendingError: null,
  };
}

/** 실패 기록. 마지막 정상 값이 없을 때만 즉시 표시하고, 있으면 유예 뒤 한 번만 표시한다. */
export function stablePollFailure<T>(
  state: StablePollState<T>,
  error: string,
  atMs: number,
  graceMs = INGESTION_FAILURE_GRACE_MS,
): StablePollState<T> {
  const failureSinceMs = state.failureSinceMs ?? atMs;
  const failed = state.data === null || state.failed || atMs - failureSinceMs >= graceMs;
  return { ...state, failureSinceMs, failed, pendingError: error };
}

/** 실패 유예가 끝나는 시각에 호출해 실패 상태를 한 번만 켠다. */
export function stablePollTick<T>(
  state: StablePollState<T>,
  atMs: number,
  graceMs = INGESTION_FAILURE_GRACE_MS,
): StablePollState<T> {
  if (state.failureSinceMs === null || state.failed) return state;
  if (state.data === null || atMs - state.failureSinceMs >= graceMs) return { ...state, failed: true };
  return state;
}

export function lastSuccessLabel(lastSuccessAtMs: number | null): string {
  if (lastSuccessAtMs === null) return "마지막 성공 기록 없음";
  return `마지막 성공 ${statusTimestamp(new Date(lastSuccessAtMs).toISOString())}`;
}

/** 서버가 200으로 오래된/저하 캐시를 돌려준 경우도 조회 실패로 취급한다. */
export function observationTransientFailure(view: ObservationView): boolean {
  return OBSERVATION_OWNERS.some(owner => {
    const block = view[owner];
    if (block.status === "unsupported" || block.status === "unsupported_version") return false;
    if (block.status !== "ok") return true;
    const value = block.value;
    if (value.degraded_reason) return true;
    if (value.availability === "available" && value.projection_stale) return true;
    return value.availability === "unavailable";
  });
}

/** 여러 패널이 함께 쓰는 배경 조회 안정화 훅. 실패 유예 타이머도 직접 소유한다. */
export function useStablePoll<T>(graceMs = INGESTION_FAILURE_GRACE_MS) {
  const [state, setState] = useState<StablePollState<T>>(() => initialStablePoll<T>());
  const recordSuccess = useCallback((data: T, atMs = Date.now(), perfMs = performance.now()) => {
    setState(previous => stablePollSuccess(previous, data, atMs, perfMs));
  }, []);
  const recordFailure = useCallback((error: string, atMs = Date.now()) => {
    setState(previous => stablePollFailure(previous, error, atMs, graceMs));
  }, [graceMs]);
  const reset = useCallback(() => setState(initialStablePoll<T>()), []);
  useEffect(() => {
    if (state.failed || state.failureSinceMs === null) return;
    const delay = Math.max(0, state.failureSinceMs + graceMs - Date.now());
    const timer = window.setTimeout(() => setState(previous => stablePollTick(previous, Date.now(), graceMs)), delay);
    return () => window.clearTimeout(timer);
  }, [state.failed, state.failureSinceMs, graceMs]);
  return { ...state, recordSuccess, recordFailure, reset };
}
