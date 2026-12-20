/**
 * BT #70-B1: 수집 현황·이력 다시 적재 화면이 함께 쓰는 수집기 제어·표시 규칙.
 * 시장 전용 복제 없이 국장·미장 공용으로 쓴다. 15초 신선도 계약(N7-§9-O)은
 * ingestion-observability.ts·n7s9-lrh.ts 가 소유하며 여기서 완화하지 않는다.
 */
import { coordinateStateLabel, type DecodedAutoBasisReimportMaintenance, type ObservationView } from "./ingestion-observability";

export const INGESTION_TIMEFRAMES = ["D", "W", "M", "Y", "1m", "3m", "5m", "10m", "15m", "30m", "60m", "120m", "240m"] as const;
/** 15초 신선도 창(`projection_age_ms + elapsed > 15_000`)보다 충분히 짧아야 한다. */
export const SUMMARY_POLL_INTERVAL_MS = 5_000;
/** N7-§9-O 15초 신선도 창은 완화하지 않고, 남은 TTL 안에서 만료 전 배경 갱신을 예약한다. */
export const EXPECTED_SNAPSHOT_TTL_MS = 15_000;
export const EXPECTED_AUTO_REFRESH_LEAD_MS = 5_000;
export const EXPECTED_AUTO_REFRESH_MIN_MS = 2_000;
export const EXPECTED_AUTO_REFRESH_MAX_MS = 5_000;
export const EXPECTED_AUTO_REFRESH_RETRY_MS = 2_000;
const EXPECTED_AUTO_REFRESH_RETRY_SAFETY_MS = 1_000;
const EXPECTED_AUTO_REFRESH_RETRY_FLOOR_MS = 500;

/**
 * 배경 기대 좌표 갱신 간격(ms). 정상 응답은 남은 TTL에서 5초 여유를 뺀 값으로
 * 만료 전에 갱신하되 2~5초로 클램프한다. 단발 stale·일시 실패·만료 뒤에는
 * 2초를 기다리지 않고 신속 재확인하며, 남은 TTL이 그보다 짧으면 만료 전에
 * 다시 확인하도록 더 짧게 잡는다(최소 500ms).
 */
export function expectedAutoRefreshDelayMs(input: {
  projectionAgeMs: number | null;
  elapsedMs: number;
  retrying: boolean;
}): number {
  const age = input.projectionAgeMs === null ? null : Math.max(0, input.projectionAgeMs);
  const elapsed = Math.max(0, input.elapsedMs);
  const remaining = age === null ? null : EXPECTED_SNAPSHOT_TTL_MS - age - elapsed;
  if (input.retrying) {
    if (remaining === null || remaining <= 0) return EXPECTED_AUTO_REFRESH_RETRY_MS;
    return Math.max(
      EXPECTED_AUTO_REFRESH_RETRY_FLOOR_MS,
      Math.min(EXPECTED_AUTO_REFRESH_RETRY_MS, remaining - EXPECTED_AUTO_REFRESH_RETRY_SAFETY_MS),
    );
  }
  if (remaining === null) return EXPECTED_AUTO_REFRESH_MAX_MS;
  return Math.min(
    EXPECTED_AUTO_REFRESH_MAX_MS,
    Math.max(EXPECTED_AUTO_REFRESH_MIN_MS, remaining - EXPECTED_AUTO_REFRESH_LEAD_MS),
  );
}

/** BT #165: absolute-time maintenance notice. Same input values render the same
 *  string (minute granularity), so 5-second polling does not flicker. */
export function formatKstTimestamp(iso: string): string {
  const parsed = Date.parse(iso);
  if (!Number.isFinite(parsed)) return iso;
  const kst = new Date(parsed + 9 * 3600_000);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${kst.getUTCFullYear()}-${pad(kst.getUTCMonth() + 1)}-${pad(kst.getUTCDate())} ${pad(kst.getUTCHours())}:${pad(kst.getUTCMinutes())}:${pad(kst.getUTCSeconds())} KST`;
}
export function autoBasisReimportMaintenanceText(
  decoded: DecodedAutoBasisReimportMaintenance | null | undefined,
  nowMs: number,
): { headline: string; detail: string | null } | null {
  if (!decoded) return null;
  if (decoded.status !== "ok") {
    return { headline: "자동 다시 받기 적용 상태를 표시할 수 없습니다. 수집 현황을 새로고침해 주세요.", detail: null };
  }
  if (decoded.value === null) return null;
  const value = decoded.value;
  const since = Date.parse(value.since);
  const minutes = Number.isFinite(since) ? Math.max(0, Math.floor((nowMs - since) / 60_000)) : 0;
  const sinceText = formatKstTimestamp(value.since);
  if (value.phase === "deferred") {
    return {
      headline: `자동 다시 받기 적용 창 대기 중 — ${minutes}분째(${sinceText}), 대상 ${value.targets}건`,
      detail: value.next_window_at ? `다음 창 가능 시각: ${formatKstTimestamp(value.next_window_at)}` : null,
    };
  }
  if (value.phase === "applying") {
    return {
      headline: `자동 다시 받기 적용 중 — ${minutes}분째(${sinceText}), 대상 ${value.targets}건`,
      detail: null,
    };
  }
  return {
    headline: `자동 다시 받기 적용을 위해 새 수집 시작 대기 중 — ${minutes}분째(${sinceText}), 대상 ${value.targets}건`,
    detail: value.next_window_at ? `다음 창 가능 시각: ${formatKstTimestamp(value.next_window_at)}` : null,
  };
}

export type CollectorState = { paused: boolean; drained: boolean };
export type CollectorSummary = { label: string; tone: "up" | "down" | "muted"; canResume: boolean; canDrain: boolean; pausedBanner: string | null };

/** 자동 운영 세션에서는 바로 제어한다. hasToken=false는 구형 호출 호환용으로만 남긴다. */
export function collectorStatusSummary(
  collectors: CollectorState | null,
  fresh: boolean,
  summaryPausedFallback: boolean,
  control: { hasToken?: boolean; busy: boolean },
): CollectorSummary {
  const { hasToken = true, busy } = control;
  const canDrain = hasToken && !busy;
  if (!hasToken) {
    return {
      label: "수집기 상태 미확인", tone: "muted", canResume: false, canDrain,
      pausedBanner: summaryPausedFallback ? "수집 일시 정지 중 · 수집 재개 버튼으로 다시 시작할 수 있습니다" : null,
    };
  }
  if (!fresh || !collectors) return { label: "수집기 상태 미확인", tone: "muted", canResume: false, canDrain, pausedBanner: null };
  const canResume = !busy && (collectors.paused || collectors.drained);
  if (collectors.drained) return { label: "수집기 정지 완료", tone: "down", canResume, canDrain, pausedBanner: null };
  if (collectors.paused) return { label: "수집기 정지 대기", tone: "down", canResume, canDrain, pausedBanner: null };
  return { label: "수집 허용 중", tone: "up", canResume, canDrain, pausedBanner: null };
}

/** 마지막 수집 기록이 수집 일시 정지로 끝났는지(요약 응답 기준). */
export function summaryShowsPaused(status: ObservationView | null): boolean {
  if (!status) return false;
  const auto = status.autoBasisReimportMaintenance;
  if (auto?.status === "ok" && auto.value !== null) return false;
  return (["kr_incremental", "us_incremental", "us_period_incremental"] as const).some(owner => {
    const block = status[owner];
    return block?.status === "ok" && block.value.availability === "available" && block.value.stopped_reason === "collectors_paused";
  });
}

export function formatTxIdDisplay(txId: unknown, txIdReason: unknown): string {
  if (typeof txId === "string" && txId !== "") return `저장 처리 번호 ${txId}`;
  if (txIdReason === "not_recorded_in_checkpoint") return "저장 처리 번호 미기록 (체크포인트 미기재)";
  return txIdReason == null ? "저장 처리 번호 미기록" : `저장 처리 번호 미기록 (${coordinateStateLabel(txIdReason)})`;
}

export type EvidenceView = { coverage_complete: boolean; coverage_state: string; reason: string | null; validation: string };
export type EvidencePresentation = { badge: string; tone: "success" | "muted"; note: string; scopeTooLarge: boolean };

export function expectedEvidencePresentation(evidence: EvidenceView, untrusted: boolean): EvidencePresentation {
  const scopeTooLarge = evidence.reason === "verification_scope_too_large";
  if (untrusted) return { badge: "미확인", tone: "muted", note: "목록을 새로고침해 주세요", scopeTooLarge };
  if (scopeTooLarge) return { badge: "범위 초과 · 미검증", tone: "muted", note: "넓은 조회 범위로 디스크 대조를 생략했습니다(실제 결손 아님). 종목을 좁혀 확인하세요.", scopeTooLarge };
  const note = coordinateStateLabel(evidence.reason ?? evidence.validation);
  if (evidence.coverage_complete) return { badge: "자료 있음", tone: "success", note, scopeTooLarge };
  return { badge: evidence.coverage_state === "unavailable" ? "자료 확인 필요" : coordinateStateLabel(evidence.coverage_state), tone: "muted", note, scopeTooLarge };
}
