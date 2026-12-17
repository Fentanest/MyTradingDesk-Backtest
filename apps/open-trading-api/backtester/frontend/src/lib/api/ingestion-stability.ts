/**
 * BT #166: 수집 현황 화면 공용 조회 안정화 규칙(국장·미장 공용).
 * 한 번의 조회 실패(503·502·시간 초과·서버 캐시 지연)로 마지막 정상 표시를
 * 바꾸지 않는다. 실패가 정해진 시간 동안 이어질 때만 한 번 실패 상태로
 * 바꾸고 마지막 성공 시각(절대 시각)을 함께 표시하며, 성공하면 한 번 복귀한다.
 */
import { useCallback, useEffect, useState } from "react";
import { statusTimestamp } from "../display";
import { OBSERVATION_OWNERS, observationBlockStale, observationPresentation, type ObservationFreshness, type ObservationOwner, type ObservationView } from "./ingestion-observability";

/** 하나뿐인 실패 유예 상수. 이보다 짧은 실패는 마지막 정상 표시를 유지한다. */
export const INGESTION_FAILURE_GRACE_MS = 15_000;

export type StablePollState<T> = {
  /** 표시할 데이터. 유예 중에는 마지막 정상 값, 유예 초과 뒤에는 실패 응답 데이터(있으면). */
  data: T | null;
  /** 유예 중 보관한 실패 응답 데이터(400/200 저하 응답 등). */
  pendingData: T | null;
  pendingDataPerfMs: number | null;
  /** 표시용 마지막 완전 성공의 벽시계 시각. */
  lastSuccessAtMs: number | null;
  /** 마지막 완전 성공의 단조 시각. */
  lastSuccessPerfMs: number | null;
  /** 현재 표시 데이터의 수신 단조 시각(신선도 계산). */
  displayPerfMs: number | null;
  /** 실패 시작 단조 시각. 유예 경과 판정은 이 단조 시계만 쓴다. */
  failureSincePerfMs: number | null;
  failed: boolean;
  pendingError: string | null;
};

export function initialStablePoll<T>(): StablePollState<T> {
  return {
    data: null,
    pendingData: null,
    pendingDataPerfMs: null,
    lastSuccessAtMs: null,
    lastSuccessPerfMs: null,
    displayPerfMs: null,
    failureSincePerfMs: null,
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
    pendingData: null,
    pendingDataPerfMs: null,
    lastSuccessAtMs: atMs,
    lastSuccessPerfMs: perfMs,
    displayPerfMs: perfMs,
    failureSincePerfMs: null,
    failed: false,
    pendingError: null,
  };
}

/**
 * 실패 기록. 마지막 정상 값이 없을 때만 즉시 표시하고, 있으면 유예 뒤 한 번만
 * 표시한다. 실패 응답에 화면 데이터가 있으면 유예 초과 시 정상 오너와 실제
 * 저하 사유를 버리지 않고 그 데이터를 격리 표시한다.
 */
export function stablePollFailure<T>(
  state: StablePollState<T>,
  error: string,
  perfAtMs: number,
  graceMs = INGESTION_FAILURE_GRACE_MS,
  nextData?: T | null,
): StablePollState<T> {
  const pendingData = nextData === undefined ? null : nextData;
  // 초기 로드에는 보호할 마지막 정상 값이 없다. 실제 응답 데이터를 바로 노출한다.
  if (state.data === null && pendingData !== null) {
    return {
      ...state,
      data: pendingData,
      pendingData,
      pendingDataPerfMs: perfAtMs,
      displayPerfMs: perfAtMs,
      failureSincePerfMs: null,
      failed: false,
      pendingError: null,
    };
  }
  const failureSincePerfMs = state.failureSincePerfMs ?? perfAtMs;
  const reached = state.data === null || state.failed || perfAtMs - failureSincePerfMs >= graceMs;
  const showNext = reached && pendingData !== null;
  return {
    ...state,
    data: showNext ? pendingData : state.data,
    pendingData,
    pendingDataPerfMs: pendingData !== null ? perfAtMs : null,
    displayPerfMs: showNext ? perfAtMs : state.displayPerfMs,
    failureSincePerfMs,
    failed: reached,
    pendingError: error,
  };
}

/** 실패 유예가 끝나는 시각에 호출해 실패 상태를 한 번만 켠다. */
export function stablePollTick<T>(
  state: StablePollState<T>,
  perfAtMs: number,
  graceMs = INGESTION_FAILURE_GRACE_MS,
): StablePollState<T> {
  if (state.failureSincePerfMs === null || state.failed) return state;
  if (state.data === null || perfAtMs - state.failureSincePerfMs >= graceMs) {
    const showNext = state.pendingData !== null;
    return {
      ...state,
      failed: true,
      data: showNext ? state.pendingData : state.data,
      displayPerfMs: showNext ? state.pendingDataPerfMs ?? perfAtMs : state.displayPerfMs,
    };
  }
  return state;
}

/** 유예 중에는 실패 시작 시각으로 화면 시계를 고정하되, 이미 만료된 창은 되감지 않는다. */
export function stablePresentationPerfNow(
  receivedAtPerfMs: number | null,
  freezeAtPerfMs: number | null,
  livePerfMs: number,
): number {
  if (freezeAtPerfMs !== null && receivedAtPerfMs !== null) {
    return Math.max(receivedAtPerfMs, freezeAtPerfMs);
  }
  return Math.max(livePerfMs, receivedAtPerfMs ?? 0);
}

export function lastSuccessLabel(lastSuccessAtMs: number | null): string {
  if (lastSuccessAtMs === null) return "마지막 성공 기록 없음";
  return `마지막 성공 ${statusTimestamp(new Date(lastSuccessAtMs).toISOString())}`;
}

const TRANSIENT_FAILURE_REASONS = new Set(["projection_timeout", "projection_unavailable", "projection_busy"]);

function ownerTransientStale(value: Extract<ObservationView[ObservationOwner], { status: "ok" }>["value"]): boolean {
  return value.availability === "available" && value.projection_stale && value.degraded_reason == null;
}

/**
 * 서버가 200으로 돌려준 응답 중 실제 일시 캐시/타임아웃 저하만 전역 실패로 본다.
 * 영구·구조 오류(degraded_reason too_large/checkpoint_io_error/required_checkpoint_field_missing,
 * protocol_error, 이전 스키마 등)는 일시 실패가 아니므로 응답 전체를 버리지 않고
 * 오너별로 격리한다. 일부 오너만 일시 stale이면 정상 200 응답을 받아들이고 해당
 * 오너만 오너별 유예로 안정화한다(전체 오너가 일시 저하/stale일 때만 전역 유예).
 */
export function observationTransientFailure(view: ObservationView): boolean {
  const blocks = OBSERVATION_OWNERS.map(owner => view[owner]);
  if (blocks.some(block => {
    if (block.status !== "ok") return false;
    const value = block.value;
    if (value.degraded_reason && TRANSIENT_FAILURE_REASONS.has(value.degraded_reason)) return true;
    return value.availability === "unavailable" && typeof value.reason === "string" && TRANSIENT_FAILURE_REASONS.has(value.reason);
  })) return true;
  return blocks.every(block => block.status === "ok" && ownerTransientStale(block.value));
}

export type ObservationOwnerPresentation = ReturnType<typeof observationPresentation>;
export type OwnerStaleStability = {
  /** 마지막 비-stale 정상 오너 표시. 일시 stale 유예는 이 표시를 잠시 유지한다. */
  lastNormal: Partial<Record<ObservationOwner, ObservationOwnerPresentation>>;
  /** 직전 정상 표시가 미완료/미확인인 오너의 stale 시작 단조 시각. */
  staleSincePerfMs: Partial<Record<ObservationOwner, number>>;
};
export function initialOwnerStaleStability(): OwnerStaleStability {
  return { lastNormal: {}, staleSincePerfMs: {} };
}

/**
 * 오너별 일시 projection_stale/15초 초과 유예.
 * - 직전 정상 표시가 complete(수집 완료 기록)였던 오너는 절대 연장하지 않는다(N7-§9-O).
 * - 직전 정상 표시가 미완료/미확인이면 stale 시작 시각부터 graceMs 동안만 유지한다.
 * - 초기 로드부터 stale이거나 유예를 초과하면 즉시 지연 표시한다.
 */
export function stabilizeObservationOwners(
  observations: ObservationView | null,
  freshness: ObservationFreshness,
  nowMs: number,
  previous: OwnerStaleStability = initialOwnerStaleStability(),
  graceMs = INGESTION_FAILURE_GRACE_MS,
): { views: Record<ObservationOwner, ObservationOwnerPresentation>; state: OwnerStaleStability; graceExpiryPerfMs: Partial<Record<ObservationOwner, number>> } {
  const active = !freshness.readFailed && freshness.pendingFailure !== true && freshness.failureShown !== true;
  const lastNormal = { ...previous.lastNormal };
  const staleSincePerfMs = { ...previous.staleSincePerfMs };
  const graceExpiryPerfMs: Partial<Record<ObservationOwner, number>> = {};
  const views = {} as Record<ObservationOwner, ObservationOwnerPresentation>;
  for (const owner of OBSERVATION_OWNERS) {
    const block = observations?.[owner] ?? { status: "unavailable" as const };
    const rawView = observationPresentation(block, freshness, nowMs);
    if (!active) {
      views[owner] = rawView;
      continue;
    }
    const stale = observationBlockStale(block, freshness, nowMs);
    const value = block.status === "ok" ? block.value : null;
    const transientStale = value !== null && value.availability === "available" && value.degraded_reason == null && stale;
    if (transientStale) {
      const normal = lastNormal[owner];
      if (normal && normal.complete === false) {
        const since = staleSincePerfMs[owner] ?? nowMs;
        staleSincePerfMs[owner] = since;
        if (nowMs - since > graceMs) {
          views[owner] = rawView;
        } else {
          views[owner] = normal;
          graceExpiryPerfMs[owner] = since + graceMs;
        }
      } else {
        views[owner] = rawView;
        delete staleSincePerfMs[owner];
      }
      continue;
    }
    views[owner] = rawView;
    delete staleSincePerfMs[owner];
    if (block.status !== "ok") {
      delete lastNormal[owner];
    } else if (!stale) {
      lastNormal[owner] = rawView;
    }
  }
  return { views, state: { lastNormal, staleSincePerfMs }, graceExpiryPerfMs };
}

/** 여러 패널이 함께 쓰는 배경 조회 안정화 훅. 실패 유예 타이머도 단조 시계로 소유한다. */
export function useStablePoll<T>(graceMs = INGESTION_FAILURE_GRACE_MS) {
  const [state, setState] = useState<StablePollState<T>>(() => initialStablePoll<T>());
  const recordSuccess = useCallback((data: T, atMs = Date.now(), perfMs = performance.now()) => {
    setState(previous => stablePollSuccess(previous, data, atMs, perfMs));
  }, []);
  const recordFailure = useCallback((error: string, perfAtMs = performance.now(), nextData?: T | null) => {
    setState(previous => stablePollFailure(previous, error, perfAtMs, graceMs, nextData));
  }, [graceMs]);
  const reset = useCallback(() => setState(initialStablePoll<T>()), []);
  useEffect(() => {
    if (state.failed || state.failureSincePerfMs === null) return;
    const delay = Math.max(0, state.failureSincePerfMs + graceMs - performance.now());
    const timer = window.setTimeout(() => setState(previous => stablePollTick(previous, performance.now(), graceMs)), delay);
    return () => window.clearTimeout(timer);
  }, [state.failed, state.failureSincePerfMs, graceMs]);
  return { ...state, recordSuccess, recordFailure, reset };
}
