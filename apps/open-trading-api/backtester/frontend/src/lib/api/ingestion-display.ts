/** 수집 현황 화면의 표시 전용 변환. 내부 식별자를 사람이 읽는 말로 바꾸고 원본 값은 바꾸지 않는다. */
import { statusTimestamp } from "../display";
import type { MarketProgress, TimeframeProgress } from "./timeframe-progress";
import type { ObservationView } from "./ingestion-observability";

/** 거래소·시장 원시 코드를 투자자용 한국어 이름으로 바꾼다. 원시 코드는 노출하지 않는다. */
export function formatVenueDisplay(value: string, market?: string): string {
  const key = value.trim().toLowerCase();
  const labels: Record<string, string> = {
    krx: "국내 · 한국거래소",
    nxt: "국내 · 넥스트레이드",
    unified: "국내 · 통합",
    "index/krx": "국내 · 한국거래소 지수",
    us: "미국 · 정규장",
    regular: "미국 · 정규장",
    premarket: "미국 · 프리마켓",
    after: "미국 · 애프터마켓",
    daytime: "미국 · 주간거래",
    kr: "국내 주식",
  };
  if (Object.hasOwn(labels, key)) return labels[key];
  if (market === "kr") return "국내 · 시장 미확인";
  if (market === "us") return "미국 · 시장 미확인";
  return "시장 미확인";
}

/** 봉 주기 원시 코드를 한국어 이름으로 바꾼다. `Y` 는 연봉으로 통일한다. */
export function formatTimeframeDisplay(value: string): string {
  const upper = value.trim().toUpperCase();
  const labels: Record<string, string> = { D: "일봉", W: "주봉", M: "월봉", Y: "연봉" };
  if (Object.hasOwn(labels, upper)) return labels[upper];
  const minute = /^(\d+)M$/.exec(upper);
  return minute ? `${Number(minute[1])}분봉` : "주기 미확인";
}

/** 1분봉에서 런타임에 조립되는 분봉 주기(3m~240m). 1분봉 원본과 일·주·월·연봉은 제외한다. */
export function isAssembledMinuteTimeframe(value: string): boolean {
  const match = /^(\d+)m$/i.exec(value.trim());
  return !!match && Number(match[1]) > 1;
}

export type CoverageMatrixRow = {
  market: "kr" | "us";
  venue: string;
  timeframe: string;
  venueLabel: string;
  timeframeLabel: string;
  targetCount: number;
  storedCount: number;
  remainingCount: number;
  heldCount: number;
  inProgressCount: number;
  securedPct: number;
  inProgressPct: number;
  heldPct: number;
  oldestDate: string | null;
  newestDate: string | null;
  assembled: boolean;
  assembledUnstored: boolean;
  status: "complete" | "partial" | "held" | "assembled" | "empty";
  owner: "kr_incremental" | "us_incremental" | "us_period_incremental";
};

function ownerForRow(market: "kr" | "us", timeframe: string): CoverageMatrixRow["owner"] {
  if (market === "kr") return "kr_incremental";
  return ["W", "M", "Y"].includes(timeframe.toUpperCase()) ? "us_period_incremental" : "us_incremental";
}

function heldForTimeframe(observations: ObservationView | null | undefined, owner: CoverageMatrixRow["owner"], timeframe: string): number {
  if (!observations) return 0;
  const block = observations[owner];
  if (!block || block.status !== "ok") return 0;
  const byTimeframe = block.value.issue_counts_by_timeframe;
  if (byTimeframe) {
    const match = byTimeframe[timeframe] ?? byTimeframe[timeframe.toUpperCase()] ?? byTimeframe[timeframe.toLowerCase()];
    if (match) return Object.values(match).reduce((sum, count) => sum + (count > 0 ? count : 0), 0);
  }
  return 0;
}

/**
 * 시장×거래소×주기 진행률을 3색 분포(정상 확보 / 진행·대기 / 보류·오류)로 집계한다.
 * 대상이 0이거나 값이 없어도 0으로 나누지 않고 안전한 0%를 돌려준다.
 */
export function aggregateCoverageMatrix(
  input: TimeframeProgress | MarketProgress[] | null | undefined,
  observations?: ObservationView | null,
): CoverageMatrixRow[] {
  const markets = Array.isArray(input) ? input : input?.markets ?? [];
  const rows: CoverageMatrixRow[] = [];
  for (const marketBlock of markets) {
    for (const row of marketBlock.rows) {
      const market = marketBlock.market;
      const storedCount = Math.max(0, row.stored_count);
      const baseTarget = row.target_count === null || row.target_count === undefined ? null : Math.max(0, row.target_count);
      const remaining = row.remaining_count === null || row.remaining_count === undefined
        ? (baseTarget === null ? 0 : Math.max(0, baseTarget - storedCount))
        : Math.max(0, row.remaining_count);
      const issueHeld = heldForTimeframe(observations, ownerForRow(market, row.timeframe), row.timeframe);
      const total = baseTarget === null
        ? storedCount + remaining + issueHeld
        : Math.max(baseTarget, storedCount + remaining, storedCount + issueHeld);
      const heldCount = Math.min(issueHeld, total);
      const inProgressCount = Math.max(0, total - storedCount - heldCount);
      const pct = (count: number) => total > 0 ? (count / total) * 100 : 0;
      const assembled = isAssembledMinuteTimeframe(row.timeframe);
      const assembledUnstored = assembled && storedCount === 0;
      const status: CoverageMatrixRow["status"] = assembledUnstored
        ? "assembled"
        : total === 0 ? "empty"
        : heldCount > 0 ? "held"
        : inProgressCount > 0 ? "partial"
        : "complete";
      rows.push({
        market,
        venue: row.venue,
        timeframe: row.timeframe,
        venueLabel: formatVenueDisplay(row.venue, market),
        timeframeLabel: formatTimeframeDisplay(row.timeframe),
        targetCount: baseTarget ?? storedCount + remaining + issueHeld,
        storedCount,
        remainingCount: remaining,
        heldCount,
        inProgressCount,
        securedPct: pct(storedCount),
        inProgressPct: pct(inProgressCount),
        heldPct: pct(heldCount),
        oldestDate: row.oldest_date,
        newestDate: row.newest_date,
        assembled,
        assembledUnstored,
        status,
        owner: ownerForRow(market, row.timeframe),
      });
    }
  }
  return rows;
}

/** 15초 스냅샷 만료 여부와 현재 상태를 보고 재수집 전에 최신 스냅샷을 다시 받아야 하는지 판정한다. */
export function expectedRetryNeedsFreshSnapshot(input: {
  hasSnapshot: boolean;
  expired: boolean;
  untrusted: boolean;
  projectionStale?: boolean | null;
}): boolean {
  return !input.hasSnapshot || input.expired || input.untrusted || input.projectionStale === true;
}

/** 시장별 정기 갱신(증분 업데이트)이 현재 실행 중인지 관측 블록으로 판정한다. */
export function isMarketIncrementalUpdateActive(observations: ObservationView | null | undefined, market: "kr" | "us"): boolean {
  if (!observations) return false;
  const owners = market === "kr" ? ["kr_incremental"] as const : ["us_incremental", "us_period_incremental"] as const;
  return owners.some(owner => {
    const block = observations[owner];
    if (!block || block.status !== "ok") return false;
    const value = block.value;
    return value.availability === "available"
      && value.execution_settled === false
      && value.finished_at === null
      && !value.stopped_reason
      && typeof value.started_at === "string"
      && value.started_at.length > 0;
  });
}

/** 최신 기대 좌표 목록에서 같은 항목(행 ID 우선, 없으면 좌표 ID)을 찾는다. */
export function findFreshExpectedRow<T extends { row_id?: unknown; coordinate_id?: unknown }>(
  rows: readonly T[],
  target: { row_id?: unknown; coordinate_id?: unknown },
): T | null {
  if (target.row_id !== undefined && target.row_id !== null) {
    const byRow = rows.find(row => row.row_id === target.row_id);
    if (byRow) return byRow;
  }
  if (target.coordinate_id !== undefined && target.coordinate_id !== null) {
    return rows.find(row => row.coordinate_id === target.coordinate_id) ?? null;
  }
  return null;
}

/** `kr-equity-2026-11-02-1793617800003` → `국장 11/02 수집`. 읽을 수 없으면 일반 이름을 쓴다. */
export function campaignLabel(id: unknown): string {
  if (typeof id !== "string") return "수집 기록";
  const match = /^(kr|us)[-_][a-z0-9_]+?-(\d{4})-(\d{2})-(\d{2})(?:-|$)/i.exec(id);
  if (!match) return "수집 기록";
  return `${match[1].toLowerCase() === "kr" ? "국장" : "미장"} ${match[3]}/${match[4]} 수집`;
}

/** KST 기준 짧은 시각 `11/02 22:04`. 시각이 없으면 대체 문구. */
export function shortTime(value: unknown, fallback = "기록 없음"): string {
  const full = statusTimestamp(value, "");
  const match = /^\d{4}-(\d{2})-(\d{2}) (\d{2}:\d{2}):\d{2} KST$/.exec(full);
  return match ? `${match[1]}/${match[2]} ${match[3]}` : fallback;
}

/** `2026-11-02` → `11/02`. 형식이 다르면 원문. */
export function shortDate(value: unknown, fallback = "—"): string {
  if (typeof value !== "string" || !value) return fallback;
  const match = /^\d{4}-(\d{2})-(\d{2})$/.exec(value);
  return match ? `${match[1]}/${match[2]}` : value;
}

/** 증권사별 시도 횟수를 한 줄로. */
export function attemptsText(attempts: unknown, owner?: unknown): string {
  const a = (attempts ?? {}) as Record<string, unknown>;
  const ls = `LS 증권 ${String(a.ls ?? "—")}회`;
  if ((owner === "us_incremental" || owner === "us_period_incremental") && a.kis === 0) return ls;
  return `${ls} · 한국투자 ${String(a.kis ?? "—")}회`;
}


/** Machine bucket prefixes are redundant beside the period column. */
export function bucketLabel(value: unknown): string {
  return typeof value === "string" ? value.replace(/^(D|W|M|Y):/, "") : "구간 미확인";
}
const usIndexNames = new Map([
  ["SPI@SPX", "S&P 500"],
  ["NAS@IXIC", "NASDAQ Composite"],
  ["DJI@DJI", "Dow Jones Industrial Average"],
]);

export function indexName(asset: unknown, code: string): string {
  if (!String(asset).includes("index")) return "";
  if (asset === "index_us") return usIndexNames.get(code) ?? "지수명 미확인";
  return ({ "001": "코스피 지수", "0001": "코스피 지수", "301": "코스닥 지수", "1001": "코스닥 지수", "101": "코스피200 지수", "2001": "코스피200 지수" } as Record<string,string>)[code] ?? "지수명 미확인";
}

/** Native campaign errors are distinct from historical U10 candidate failures. */
const nativeFailureReasons: Record<string, string> = {
    basis_mismatch: "기존 봉과 새 공급자 봉의 가격 기준이 달라 저장을 보류했습니다.",
    generation_busy: "다른 저장 처리가 진행 중이어서 다음 시도를 기다립니다.",
    storage_pending: "저장소가 점유 중이어서 받은 자료의 저장을 잠시 보류했습니다.",
    provider_transient: "공급자 응답을 받지 못해 다시 수집해야 합니다.",
    provider_response_invalid: "공급자가 필요한 봉 자료를 보내지 않았습니다.",
    provider_empty: "증권사 응답에 수집할 봉이 없었습니다.",
    nonpositive_price: "공급된 봉에 0 이하 가격이 있어 저장하지 않았습니다.",
    supply_unavailable: "증권사가 해당 구간의 봉을 제공하지 않습니다.",
    retry_exhausted: "이번 수집에서 허용된 재시도 횟수를 모두 사용했습니다.",
    provider_global: "증권사 연결 또는 응답 오류로 수집을 중단했습니다.",
    credential_unavailable: "수집에 사용할 증권사 인증 정보를 확인하지 못했습니다.",
    recovery_conflict: "저장 기록이 서로 일치하지 않아 복구를 보류했습니다.",
    fallback_unsupported: "이전 수집 기록에서 보충 조회가 지원되지 않아 해당 봉을 받지 못했습니다.",
    missing_terminal: "이번 수집 시도가 끝났으며 해당 봉을 받지 못했습니다.",
    integrity_rejected: "봉의 가격·거래량이 저장 조건에 맞지 않아 저장하지 않았습니다.",
    label_unverified: "봉의 시각 기준을 확인하지 못해 저장을 보류했습니다.",
    target_removed: "현재 수집 대상에서 빠져 수집을 중단했습니다.",
    boundary_wait_calendar: "공식 거래일·기간 닫힘을 확인할 수 없어 기다립니다.",
    period_missing: "조회한 범위에 필요한 기간봉이 없습니다.",
    collectors_paused_or_maintenance: "수집 일시 정지 또는 점검 중입니다.",
    core_engine_shutting_down: "서버가 종료 중입니다.",
};

export function nativeFailureReason(value: unknown): string {
  if (value === null || value === "") return "기록된 수집 오류가 없습니다.";
  return typeof value !== "string" ? "수집 오류 기록을 확인하지 못했습니다." : nativeFailureReasons[value] ?? "수집을 마치지 못했습니다. 상세 원인은 기록되지 않았습니다.";
}

/** BT #161: failed manual runs also use the #150 reimport link contract. */
export function basisReimportHref(item: { venue: string; period: string; symbol: string }): string {
  const query = new URLSearchParams({ venue: item.venue, period: item.period, code: item.symbol });
  return `/markets/candle-reimport?${query.toString()}`;
}
