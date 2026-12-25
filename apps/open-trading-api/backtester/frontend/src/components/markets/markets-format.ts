/** 표시 전용 포맷 도구. 저장 데이터·용량·한국어 조사를 사람이 읽는 형태로만 바꾼다. */

import { ApiError } from "@/lib/api/client";
import { formatCollectionDateLabel } from "@/lib/backtest-time";
import { attachObjectParticle, hasBatchim } from "@/generated/frontend-shared/utils/korean-particles";

export type SearchMatch = { code: string; name: string };

export function formatStorageSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0MB";
  const mb = bytes / (1024 * 1024);
  if (mb >= 1024) return `${(mb / 1024).toFixed(1)}GB`;
  if (mb >= 100) return `${Math.round(mb)}MB`;
  if (mb >= 1) return `${mb.toFixed(1)}MB`;
  return `${Math.max(0.1, mb).toFixed(1)}MB`;
}

/** 받침 유무에 따라 목적격 조사를 붙인다. 예: 삼성전자를 / 005930을 */
export function withObjectParticle(label: string, consonant = "을", vowel = "를"): string {
  const trimmed = label.trim();
  if (!trimmed) return label;
  if (consonant === "을" && vowel === "를") return attachObjectParticle(trimmed);
  return `${trimmed}${hasBatchim(trimmed) ? consonant : vowel}`;
}

export function parseCodeList(value: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const raw of value.split(/[\s,]+/)) {
    const code = raw.trim();
    if (!code) continue;
    const key = code.toUpperCase();
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(key);
  }
  return out;
}

export function formatYears(from: string, to: string): string {
  const a = from.slice(0, 4);
  const b = to.slice(0, 4);
  if (!/^\d{4}$/.test(a) || !/^\d{4}$/.test(b)) return from === to ? from : `${from}~${to}`;
  return a === b ? a : `${a}~${b}`;
}

/** 보관 좌표 구간들의 최소 시작~최대 종료 날짜를 시장 시간대 기준 연도 범위로 표시한다. */
export function formatCoordinateRangeText(
  rows: readonly { timeframe: string; range: { from_ts: number | null; to_ts: number | null } }[],
  market?: string | null,
): string {
  const froms = rows.map(row => row.range.from_ts).filter((value): value is number => typeof value === "number" && Number.isFinite(value));
  const tos = rows.map(row => row.range.to_ts).filter((value): value is number => typeof value === "number" && Number.isFinite(value));
  if (froms.length === 0 || tos.length === 0) return "기간 미확인";
  const representative = rows[0]?.timeframe ?? "D";
  return formatYears(
    formatCollectionDateLabel(Math.min(...froms), representative, market),
    formatCollectionDateLabel(Math.max(...tos), representative, market),
  );
}

/** 종목별 분봉 수집 override 를 읽고, 없으면 설정 기본값으로 폴백한다. */
export function readMinuteOverride(
  overrides: Record<string, boolean> | undefined,
  code: string,
  fallback?: boolean,
): boolean | undefined {
  return overrides && Object.prototype.hasOwnProperty.call(overrides, code) ? overrides[code] : fallback;
}

/** 분봉 수집 override 를 짧은 한국어 표시로 바꾼다. */
export function formatMinuteOverride(value: boolean | undefined): string {
  return value === undefined ? "분봉 설정 확인 중" : value ? "분봉도 받기" : "일봉만";
}

/** 현재 쿼리를 보존하면서 보류·누락 항목 화면의 owner/kind/timeframe 을 갱신한 URL 을 만든다. */
export function coordinateIssuesHref(
  pathname: string,
  currentSearch: string | null | undefined,
  next: { owner: string; kind?: string; timeframe?: string },
): string {
  const query = new URLSearchParams(currentSearch ?? "");
  query.set("owner", next.owner);
  if (next.kind) query.set("kind", next.kind); else query.delete("kind");
  if (next.timeframe) query.set("timeframe", next.timeframe); else query.delete("timeframe");
  return `${pathname}?${query}#coordinate-issues`;
}

/** 커서 페이지 조회가 410(만료)으로 실패했는지 판정한다. */
export function isCursorExpiredError(cause: unknown): boolean {
  return cause instanceof ApiError && cause.statusCode === 410;
}

/**
 * 커서가 만료된 첫 페이지 조회는 첫 페이지(커서 없음)로 한 번만 복구한다.
 * 커서가 없거나 다른 오류면 원래 오류를 그대로 던진다.
 */
export async function loadWithCursorRecovery<T>(
  cursor: string | undefined,
  load: (cursor: string | undefined) => Promise<T>,
  onExpired?: () => void,
): Promise<{ page: T; expired: boolean }> {
  try {
    return { page: await load(cursor), expired: false };
  } catch (cause) {
    if (!cursor || !isCursorExpiredError(cause)) throw cause;
    onExpired?.();
    return { page: await load(undefined), expired: true };
  }
}
