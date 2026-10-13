import {
  readSessionCacheEntry as readSharedSessionCacheEntry,
  sessionCacheKey as buildSessionCacheKey,
  writeSessionCacheEntry as writeSharedSessionCacheEntry,
} from "@/generated/frontend-shared/cache/session-cache";
import { ApiError } from "@/lib/api/client";
import type { CommunitySource as MarketCommunitySource } from "@/lib/api/market";
import type {
  OverseasIntradayPoint,
  OverseasOrderbookLevel,
} from "@/lib/api/overseas-market";
import { dailyDateUtcMidnightEpochMilliseconds } from "@/lib/markets/shared/desk-format";

import {
  US_SESSION_TIMEZONE,
  US_SESSION_WINDOW_NOTICE,
  usOrderWindowAt,
  usSessionAt,
} from "./us-session";

export type TrendPoint = {
  timestamp: number;
  price: number;
};

export type TrendPanelTab = "live" | "history";
export type OverseasSidebarFilterMode = "all" | "gainers" | "losers";
export type OverseasSidebarSortMode =
  | "custom"
  | "change"
  | "turnover"
  | "strength";

export type LiveNotice = {
  trId: string;
  symbol: string;
  name: string;
  side: string;
  fillQty: number;
  fillPrice: number;
  fillTime: string;
  orderQty: number;
  isFill: boolean;
  isRejected: boolean;
  isAccepted: boolean;
  orderNo: string;
  receivedAt: number;
};

export type LiveOrderbook = {
  levels: OverseasOrderbookLevel[];
  currentPrice: number;
  bidPrice: number;
  bidQty: number;
  askPrice: number;
  askQty: number;
  totalBidQty: number;
  totalAskQty: number;
  updatedAt: number;
};

export type LiveCommunityState = {
  communities: MarketCommunitySource[] | null;
  companyName: string | null;
  source: "sample" | "live";
  syncedAt: number | null;
  refreshedAt: string | null;
  stale: boolean;
  staleReason: string | null;
  error: string | null;
};

export type CommunityCachePayload = {
  communities: MarketCommunitySource[] | null;
  companyName: string | null;
  refreshedAt: string | null;
  stale: boolean;
  staleReason: string | null;
};

export type UsSessionState = {
  code:
    | "daytime"
    | "premarket"
    | "regular"
    | "after"
    // "after-extended" 는 **더 이상 생성되지 않는다.** KST 로 인코딩된 옛 표에서
    // 애프터가 07:00/09:00 KST 로 쪼개져 있던 잔재인데, ET 로 되돌리면 그냥
    // 애프터(16:00~20:00)의 뒷부분이다. 이 종목을 유니온에 남겨 두는 이유는
    // lib/overseas-stocks.ts 의 세션 파라미터 타입이 같은 문자열 집합을 받기
    // 때문뿐이다 — 새 코드에서 쓰지 말 것.
    | "after-extended"
    | "closed";
  label: string;
  description: string;
  routeHint: string;
  tradable: boolean;
};

export type OrderSide = "buy" | "sell";

export type OrderRoute = "daytime-order" | "order" | "order-resv";

export type UsOrderCapabilities = {
  daytime: boolean;
  general: boolean;
  reservation: boolean;
  reservationBlocked: boolean;
  note: string;
};

export const SELECTED_SYMBOL_STORAGE_KEY = "overseas-stocks:selected-symbol";
export const SIDEBAR_SCROLL_STORAGE_KEY = "overseas-stocks:sidebar-scroll";
export const SIDEBAR_FILTER_STORAGE_KEY = "overseas-stocks:sidebar-filter";
export const SIDEBAR_SORT_STORAGE_KEY = "overseas-stocks:sidebar-sort";
export const SIDEBAR_SEARCH_STORAGE_KEY = "overseas-stocks:sidebar-search";
export const COMMUNITY_REFRESH_MS = 2 * 60_000;
export const TREND_BUCKET_MS = 30_000;
export const MAX_TREND_POINTS = 2_000;
export const OVERSEAS_CHART_ZOOM_LEVELS = [24, 40, 60, 90, 120, 180];

export function readStoredSidebarFilter(): OverseasSidebarFilterMode {
  if (typeof window === "undefined") {
    return "all";
  }
  const stored = window.localStorage.getItem(SIDEBAR_FILTER_STORAGE_KEY);
  return stored === "gainers" || stored === "losers" ? stored : "all";
}

export function readStoredSidebarSort(): OverseasSidebarSortMode {
  if (typeof window === "undefined") {
    return "custom";
  }
  const stored = window.localStorage.getItem(SIDEBAR_SORT_STORAGE_KEY);
  return stored === "change" || stored === "turnover" || stored === "strength"
    ? stored
    : "custom";
}

export function readStoredSidebarSearch() {
  if (typeof window === "undefined") {
    return "";
  }
  return window.localStorage.getItem(SIDEBAR_SEARCH_STORAGE_KEY) ?? "";
}

export function formatUsd(value: number) {
  return new Intl.NumberFormat("en-US", {
    style: "currency",
    currency: "USD",
    maximumFractionDigits: value >= 100 ? 2 : 4,
  }).format(value);
}

// formatPercent / formatNumber는 국장 데스크와 구현이 동일해
// @/lib/markets/shared/desk-format 로 승격, 기존 import 경로 호환을 위해 재수출한다.
export { formatNumber, formatPercent } from "@/lib/markets/shared/desk-format";

export function formatChange(value: number) {
  const sign = value > 0 ? "+" : "";
  return `${sign}${formatUsd(value)}`;
}

export function formatCompactNumber(value: number) {
  return new Intl.NumberFormat("ko-KR", {
    notation: "compact",
    maximumFractionDigits: 1,
  }).format(value);
}

export function formatInteger(value: number) {
  return new Intl.NumberFormat("ko-KR").format(Math.round(value));
}

export function communityCacheKey(symbol: string) {
  return buildSessionCacheKey("overseas-stocks", "community", symbol);
}

export function readCommunityCacheEntry(symbol: string, ttlMs: number) {
  return readSharedSessionCacheEntry<CommunityCachePayload>(
    communityCacheKey(symbol),
    ttlMs,
  );
}

export function writeCommunityCacheEntry(
  symbol: string,
  entry: { syncedAt: number; data: CommunityCachePayload },
) {
  writeSharedSessionCacheEntry(communityCacheKey(symbol), entry);
}

export function formatMarketCap(value: number) {
  if (value >= 1_000_000_000_000) {
    return `${(value / 1_000_000_000_000).toFixed(2)}T`;
  }
  if (value >= 1_000_000_000) {
    return `${(value / 1_000_000_000).toFixed(1)}B`;
  }
  return formatInteger(value);
}

export function changeTone(value: number) {
  if (value > 0) {
    return "text-rose-500";
  }
  if (value < 0) {
    return "text-sky-500";
  }
  return "text-slate-400";
}

export function panelTone(value: number) {
  if (value > 0) {
    return "border-rose-500/30 bg-rose-500/10";
  }
  if (value < 0) {
    return "border-sky-500/30 bg-sky-500/10";
  }
  return "border-slate-700 bg-slate-900/60";
}

export function strengthToneClasses(value: number) {
  if (value >= 120) {
    return "text-rose-300";
  }
  if (value <= 80) {
    return "text-sky-300";
  }
  return "text-slate-200";
}

export function formatStrength(value: number) {
  return `${value.toFixed(1)}%`;
}

export function sideFromCode(code: string): OrderSide {
  return code.includes("01") ? "sell" : "buy";
}

export function noticeTrIdForMode(mode: string) {
  return mode === "prod" ? "H0GSCNI0" : "H0GSCNI9";
}

// newYorkOffsetMinutes / isUsDst 는 삭제했다.
//
// 유일한 용도가 "KST 로 인코딩된 미장 시간표를 계절마다 밀어 주는 것" 이었고,
// 그 분기가 상수 일부에만 걸려 있던 것이 겨울 정규장 1시간 오차의 원인이었다.
// 세션 경계는 이제 us-session.ts 의 ET 표에서만 나오므로 서머타임 분기 자체가
// 불필요하다 — 되살리지 말 것. (게이트웨이 쪽 isNewYorkDST 도 같은 이유로 삭제)

/**
 * 세션 라벨 — 판정은 전부 `us-session.ts`(단일 진실원)에 위임한다.
 *
 * 종전 구현은 KST 벽시계 + DST 분기로 짜여 있었고 분기가 상수 일부에만 걸려
 * 있어서 겨울(EST)에 정규장이 ET 08:30 에 열린 것으로 판정됐다. 여기서는 창을
 * 계산하지 않고 코드/라벨/창 표기를 그대로 받아 UI 계약(UsSessionState)에만
 * 맞춘다 — 시간표를 고치려면 us-session.ts 한 곳만 고치면 된다.
 *
 * `tradable`/`routeHint` 는 **세션이 아니라 주문 창**에서 나온다. 둘은 다른
 * 축이다: 세션은 시장 사실(체결이 오는 구간), 주문 창은 브로커 정책이다.
 * 예로 ET 20:00~21:00 은 세션상 주간거래지만 KIS 접수는 아직 열리지 않는다.
 */
export function describeUsSession(date = new Date()): UsSessionState {
  const session = usSessionAt(date);
  const orderWindow = usOrderWindowAt(date);

  if (session.code === "closed") {
    return {
      code: "closed",
      label: "장 마감",
      description: orderWindow.reservation
        ? "예약주문 접수 구간"
        : "예약주문 대기 구간",
      routeHint: "/api/overseas-stock/order/order-resv",
      tradable: false,
    };
  }

  const daytime = session.code === "daytime";
  const tradable = daytime ? orderWindow.daytime : orderWindow.general;
  const description = `ET ${session.etRange} · ${US_SESSION_WINDOW_NOTICE}`;

  return {
    code: session.code,
    label: daytime ? "미국 주간거래" : session.label,
    // 주문 창이 아직 안 열린 세션 구간을 화면에 정직하게 적는다.
    description: tradable ? description : `${description} · 주문 접수 전`,
    routeHint: daytime
      ? "/api/overseas-stock/order/daytime-order"
      : "/api/overseas-stock/order/order",
    tradable,
  };
}

export function describeUsOrderCapabilities(
  date = new Date(),
  // 모의 분기를 없애면서 쓰지 않게 됐다. 호출부가 많아 시그니처는 유지한다.
  _mode: string = "prod",
): UsOrderCapabilities {
  // 창 계산은 usOrderWindowAt 한 곳뿐. 시장 경계(프리/정규/애프터/야간의 끝)는
  // ET 표에서, KIS 운영 시각(예약주문 블랙아웃·주간거래 접수 시작)은 KST 에서
  // 나온다 — 그 분리 근거는 us-session.ts 주석에 있다.
  const { daytime, general, reservation, reservationBlocked } =
    usOrderWindowAt(date);

  let note = "현재 시간 기준으로 가능한 미국 주문 경로를 표시합니다.";
  if (reservationBlocked) {
    note = "16:30~16:45 KST 전후는 시스템 정산으로 예약주문이 제한됩니다.";
  } else if (daytime) {
    note = "미국 주간거래 시간에는 daytime-order를 우선 사용합니다.";
  } else if (general) {
    note =
      "프리마켓·정규장·애프터 구간은 일반 해외주식 주문 경로를 사용합니다.";
  } else if (reservation) {
    note = "미국 정규장 시작 전까지 예약주문 접수가 가능합니다.";
  } else {
    note = "현재는 미국 주문 접수 가능 시간이 아닙니다.";
  }

  // 모의투자 분기는 제거했다. 이 프로젝트는 KIS 모의를 쓰지 않으며, 모의는
  // 프리마켓·애프터·주간거래 일반주문을 지원하지 않아 실전과 주문 경로가
  // 아예 달랐다 — 그 경로가 남아 있으면 실전 주문 판정이 조용히 좁아진다.

  return {
    daytime,
    general,
    reservation,
    reservationBlocked,
    note,
  };
}

export function appendTrendPoint(series: TrendPoint[], nextPoint: TrendPoint) {
  const bucket =
    Math.floor(nextPoint.timestamp / TREND_BUCKET_MS) * TREND_BUCKET_MS;
  const normalized = { timestamp: bucket, price: nextPoint.price };
  if (series.length === 0) {
    return [normalized];
  }
  const last = series[series.length - 1];
  if (last.timestamp === normalized.timestamp) {
    const updated = series.slice();
    updated[updated.length - 1] = normalized;
    return updated;
  }
  const appended = [...series, normalized];
  if (appended.length > MAX_TREND_POINTS) {
    return appended.slice(appended.length - MAX_TREND_POINTS);
  }
  return appended;
}

// Merge two trend series into a bucket-deduped, time-sorted series. appendTrendPoint
// only dedupes/sorts at the tail, so reducing an OLDER series (e.g. a recorded-trend
// snapshot starting at 01:09) onto a live series that already runs to "now" would
// append those old points AFTER the newest one — corrupting order and accumulating
// duplicates on every re-merge. Bucketing into a Map (current wins conflicts so the
// fresher live price is kept) then sorting keeps the result correct no matter how
// often it is called.
export function mergeTrendSeries(
  currentSeries: TrendPoint[],
  incomingSeries: TrendPoint[],
) {
  const byBucket = new Map<number, number>();
  const collect = (series: TrendPoint[]) => {
    for (const point of series) {
      if (
        !Number.isFinite(point.timestamp) ||
        !Number.isFinite(point.price) ||
        point.price <= 0
      ) {
        continue;
      }
      const bucket =
        Math.floor(point.timestamp / TREND_BUCKET_MS) * TREND_BUCKET_MS;
      byBucket.set(bucket, point.price);
    }
  };
  // Incoming first, then current — current(live) overwrites on bucket conflict.
  collect(incomingSeries);
  collect(currentSeries);
  const merged = [...byBucket.entries()]
    .sort((a, b) => a[0] - b[0])
    .map(([timestamp, price]) => ({ timestamp, price }));
  return merged.length > MAX_TREND_POINTS
    ? merged.slice(merged.length - MAX_TREND_POINTS)
    : merged;
}

// 미장 차트 시간축은 미 동부(ET) 기준으로 표시한다. 서머타임(EDT/EST)은
// America/New_York 타임존이 자동 처리한다. 국장(KST)과 기준이 다르므로 차트
// 라벨에 ET를 명시한다.
export function formatChartTime(timestamp: number) {
  return new Intl.DateTimeFormat("ko-KR", {
    timeZone: US_SESSION_TIMEZONE,
    hour: "2-digit",
    minute: "2-digit",
  }).format(timestamp);
}

/**
 * 상세 차트 x축 라벨. 값은 봉이 실어 온 **현지(ET) 원문 문자열**에서 나온다 —
 * 타임존 변환을 타지 않으므로 서머타임 분기도 없다.
 *
 * 분봉/일봉 구분 기준이 바뀌었다: 종전에는 `time` 이 `"000000"`·`"120000"` 이면
 * 일봉으로 봤는데, 그건 **KIS 경로가 채워 넣던 센티널**이었다. LS 봉의
 * `local_time` 은 실제 ET 벽시계라 00:00(주간거래)·12:00(정규장)이 정상 값이고,
 * 센티널 판정을 그대로 두면 하루 중 그 두 봉만 날짜로 찍혀 축이 깨진다.
 * LS 일봉 계열은 `local_time` 이 **빈 문자열**이므로 "시각이 있으면 분봉"이
 * 그대로 옳은 판정이다.
 */
export function formatDetailChartDate(point: OverseasIntradayPoint) {
  if (point.date.length === 8 && point.time.length >= 4) {
    return `${point.date.slice(4, 6)}.${point.date.slice(6, 8)} ${point.time.slice(0, 2)}:${point.time.slice(2, 4)}`;
  }
  if (point.date.length === 8) {
    return `${point.date.slice(0, 4)}.${point.date.slice(4, 6)}.${point.date.slice(6, 8)}`;
  }
  // 날짜 원문이 없을 때만 epoch 로 떨어진다. 기준은 **ET** 다 — 미장 차트의 축은
  // ET 이고(formatChartTime 과 같은 기준), timestamp 가 참 epoch 로 바뀐 지금
  // Asia/Seoul 로 찍으면 하루가 밀린다.
  return new Intl.DateTimeFormat("ko-KR", {
    timeZone: US_SESSION_TIMEZONE,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  })
    .format(point.timestamp)
    .replace(/\.\s/g, ".")
    .replace(/\.$/, "");
}

export function formatRelativeSync(timestamp: number) {
  const diffMs = Date.now() - timestamp;
  if (diffMs < 60_000) {
    return "방금 반영";
  }
  const minutes = Math.max(1, Math.round(diffMs / 60_000));
  return `${minutes}분 전 반영`;
}

/**
 * YYYYMMDD → 일봉 봉의 timestamp(ms) = **그 날짜의 UTC 자정**.
 *
 * LS 일봉 `ts` 규약(`core-engine-rust/src/ls_rest.rs parse_yyyymmdd`)과 **같은
 * 값**이어야 라이브 보정으로 붙는 봉이 서버 봉과 같은 격자에 떨어진다. 종전에는
 * "정오 KST" 였는데, 그건 폐기한 KIS 경로의 어긋난 epoch 와 아귀가 맞던 값이라
 * 참 epoch 계열에 섞으면 마지막 봉만 13시간 과거로 튄다(차트 React key
 * `${timestamp}-${index}` 충돌 + x축 역전).
 */
export function dailyTimestampForYmd(date: string) {
  if (date.length !== 8) {
    return Date.now();
  }
  return dailyDateUtcMidnightEpochMilliseconds(date);
}

export function describeNoticeState(notice: LiveNotice) {
  if (notice.isRejected) {
    return { label: "거부", tone: "text-rose-300" };
  }
  if (notice.isFill) {
    return { label: "체결", tone: "text-emerald-300" };
  }
  if (notice.isAccepted) {
    return { label: "접수", tone: "text-cyan-300" };
  }
  return { label: "통보", tone: "text-slate-300" };
}

export function normalizeOverseasOrderError(error: unknown) {
  if (error instanceof ApiError) {
    const lines = [
      error.payload?.message?.trim() ||
        error.message.trim() ||
        "주문 요청 실행 실패",
    ];
    if (error.payload?.hint?.trim()) {
      lines.push(`안내: ${error.payload.hint.trim()}`);
    }
    if (typeof error.payload?.retryable === "boolean") {
      lines.push(`재시도 가능: ${error.payload.retryable ? "예" : "아니오"}`);
    }
    if (error.payload?.error_code?.trim()) {
      lines.push(`오류 코드: ${error.payload.error_code.trim()}`);
    }
    if (error.payload?.upstream_status?.trim()) {
      lines.push(`Upstream HTTP: ${error.payload.upstream_status.trim()}`);
    }
    if (error.payload?.trace_id?.trim()) {
      lines.push(`추적 ID: ${error.payload.trace_id.trim()}`);
    }
    return lines.join("\n");
  }
  if (typeof error === "object" && error !== null) {
    const payload = error as {
      message?: string;
      hint?: string;
      retryable?: boolean;
      error_code?: string;
      trace_id?: string;
      upstream_status?: string;
    };
    if (payload.message?.trim()) {
      const lines = [payload.message.trim()];
      if (payload.hint?.trim()) {
        lines.push(`안내: ${payload.hint.trim()}`);
      }
      if (typeof payload.retryable === "boolean") {
        lines.push(`재시도 가능: ${payload.retryable ? "예" : "아니오"}`);
      }
      if (payload.error_code?.trim()) {
        lines.push(`오류 코드: ${payload.error_code.trim()}`);
      }
      if (payload.upstream_status?.trim()) {
        lines.push(`Upstream HTTP: ${payload.upstream_status.trim()}`);
      }
      if (payload.trace_id?.trim()) {
        lines.push(`추적 ID: ${payload.trace_id.trim()}`);
      }
      return lines.join("\n");
    }
  }
  if (!(error instanceof Error)) {
    return "주문 요청 실행 실패";
  }
  const message = error.message.trim();
  if (!message || message === "Failed to fetch") {
    return "주문 요청이 서버까지 정상 전달되지 않았습니다. API 게이트웨이 또는 코어 엔진 연결 상태를 확인해 주세요.";
  }
  if (message.includes("generic order request")) {
    return "주문 요청 중 KIS 응답을 기다리다 실패했습니다. 잠시 후 다시 시도해 주세요.";
  }
  if (
    message.includes("Client.Timeout exceeded") ||
    message.includes("context deadline exceeded")
  ) {
    return "KIS 응답 시간이 초과되었습니다. 잠시 후 다시 시도해 주세요.";
  }
  return message;
}

export function formatYmd(value: string) {
  if (value.length !== 8) {
    return value || "--";
  }
  return `${value.slice(0, 4)}-${value.slice(4, 6)}-${value.slice(6, 8)}`;
}

// (currentNewYorkYmd 는 제거했다. 유일한 소비자였던 upsertChartPoint 가 이제
//  "지금 시계"가 아니라 **틱 시각**에서 거래일을 뽑고, 그 판정은 usSessionAt 의
//  tradingDate 가 한다 — ET 20:00 이후 야간이 익일 거래일이라는 규칙이 거기
//  한 곳에만 있어야 한다.)

/** @deprecated ET 판정에는 usSessionAt을 직접 쓴다. 기존 공개 출력은 보존한다. */
export function currentNewYorkDate() {
  const { etDate, etTime } = usSessionAt();
  return new Date(`${etDate}T${etTime}`);
}

/** @deprecated 날짜 계약에는 usSessionAt().etDate를 직접 쓴다. */
export function formatDateParts(date: Date) {
  const year = date.getFullYear();
  const month = `${date.getMonth() + 1}`.padStart(2, "0");
  const day = `${date.getDate()}`.padStart(2, "0");
  return `${year}${month}${day}`;
}

export function recentNewYorkDateRange(days = 7) {
  // usSessionAt이 IANA America/New_York로 계산한 ET 날짜만 취한다. 로캘 문자열을
  // 가짜 로컬 Date로 다시 파싱하지 않으며, 날짜 이동은 UTC 달력 연산이라 DST와
  // 호스트 TZ의 영향을 받지 않는다.
  const end = usSessionAt().etDate;
  const startDate = new Date(`${end}T00:00:00Z`);
  startDate.setUTCDate(startDate.getUTCDate() - Math.max(0, days - 1));
  return {
    start: startDate.toISOString().slice(0, 10).replace(/-/g, ""),
    end: end.replace(/-/g, ""),
  };
}

/** 하루(ms). 일봉 리듬 판정에 쓴다. */
const ONE_DAY_MS = 86_400_000;

/**
 * 최근 구간에서 관측된 **가장 짧은 봉 간격**(ms). 0이면 판정 불가(점 1개 등).
 *
 * 최솟값을 쓰는 이유: 세션 공백(LS 헤더 실측 ET 18:00~20:00 공급 종료, 주말)을
 * 건너뛴 쌍은 간격이 주기보다 크다. 최근 12쌍만 보는 것은 주기 변경 직후 옛
 * 계열이 섞이는 것을 피하기 위해서다.
 */
function smallestRecentGapMs(points: OverseasIntradayPoint[]) {
  let smallest = 0;
  const from = Math.max(1, points.length - 12);
  for (let index = points.length - 1; index >= from; index -= 1) {
    const gap = points[index].timestamp - points[index - 1].timestamp;
    if (gap > 0 && (smallest === 0 || gap < smallest)) {
      smallest = gap;
    }
  }
  return smallest;
}

/**
 * 라이브 체결 한 건. **`tradeVolume`(체결 건당 수량)과 `accVolume`(세션 누적
 * 거래량)은 다른 값이다** — LS 체결 프레임(GSC)에서 각각 `cvolume/trdq` 와
 * `volume/totq` 로 오고, 봉 거래량은 후자의 증분으로만 정확히 구할 수 있다
 * (`ls-market-feed/redisbus.go` tradeFieldAliases).
 */
export interface OverseasLiveTick {
  /** 체결 수신 시각(ms epoch). */
  timestamp: number;
  price: number;
  /** 이 체결 한 건의 수량. */
  tradeVolume: number;
  /** 이 종목의 세션 누적 거래량. 프레임에 없으면 0. */
  accVolume: number;
}

/**
 * 진행 중 봉의 누적 기준점. 없으면 지금 값에서 그 봉이 이미 가진 거래량을 빼서
 * 세운다. `accVolume` 이 기준점보다 작으면(세션 롤오버로 누적이 리셋됐다) 다시
 * 세운다 — 그러지 않으면 거래량이 음수가 된다.
 */
function liveVolumeBaseFor(
  bar: OverseasIntradayPoint,
  accVolume: number,
  tradeVolume: number,
): number | undefined {
  if (!(accVolume > 0)) {
    return bar.liveAccVolumeBase;
  }
  const current = bar.liveAccVolumeBase;
  if (current === undefined || accVolume < current) {
    return Math.max(accVolume - Math.max(bar.volume, tradeVolume), 0);
  }
  return current;
}

/** 기준점이 있으면 누적 증분, 없으면 종전 값을 지킨다(체결량으로 덮지 않는다). */
function barVolumeFrom(
  base: number | undefined,
  accVolume: number,
  fallback: number,
  tradeVolume: number,
): number {
  if (base === undefined || !(accVolume > 0)) {
    // 누적을 못 받은 프레임 — 서버 봉 값을 유지한다. 종전처럼 체결 한 건의
    // 수량으로 max 를 잡으면 봉 거래량의 의미가 "최대 단일 체결"로 바뀐다.
    return Math.max(fallback, 0);
  }
  return Math.max(accVolume - base, fallback, tradeVolume > 0 ? tradeVolume : 0);
}

/**
 * 라이브 체결로 마지막 봉을 보정한다.
 *
 * ── 왜 타임프레임을 인자로 안 받고 계열에서 추론하나 ─────────────────────
 * 호출부(`useOverseasRealtimeQuotes`)는 어떤 주기를 그리는지 모른다. 시그니처를
 * 바꾸면 이 파일 밖을 건드려야 하는데, 계열 자신이 이미 답을 갖고 있다: 분봉만
 * `time` 이 채워지고(LS `local_time` / 일봉류는 빈 문자열), 주기는 최근 봉 간격에
 * 그대로 드러난다.
 *
 * ── 종전 구현이 왜 틀렸나 ───────────────────────────────────────────────
 * 주기와 무관하게 마지막 봉을 "오늘(ET) · 정오 KST" 로 스탬프해 덮어썼다. 그래서
 * (a) 분봉 계열의 마지막 봉이 일봉 의미로 바뀌고, (b) 참 epoch 계열에 섞이면 그
 * 봉만 13시간 과거로 튀어 차트 React key 와 x축이 어긋난다. 종전에는 KIS 경로가
 * 만든 봉들도 같은 어긋난 프레임이라 우연히 이웃해 있었을 뿐이다.
 *
 * ── 격자는 **서버 봉에서 이어 붙인다** ──────────────────────────────────
 * `floor(now / 주기)` 로 epoch 격자에 맞추지 않고 `last.timestamp + n×주기` 로
 * 잇는다. 겨울(EST, UTC-5)에는 120/240분 격자가 epoch 격자와 아귀가 안 맞아
 * 라이브 봉만 최대 한 시간 어긋나기 때문이다. 이 페이지는 차트를 폴링하지 않아
 * 다음 응답이 고쳐 주지 않는다.
 *
 * ── 거래량은 **구간 합**이지 최대 체결이 아니다 ─────────────────────────
 * `tradeVolume`(LS `cvolume/trdq`)은 체결 **한 건**의 수량이다. 그것으로
 * `max()` 를 잡으면 봉 거래량이 "그 구간의 최대 단일 체결"이 되어, 이웃 서버 봉이
 * 4만~16만인데 라이브 봉만 한 자릿수로 찍힌다(실측 재현: 서버 봉 69,000 →
 * 라이브 봉 500, 그 구간 체결 합계는 706). 200ms flush 버퍼가 심볼당 마지막
 * 프레임만 남기므로 `tradeVolume` 을 더해도 과소계상이다. 그래서 기준은
 * **봉 시작 시점 대비 `accVolume`(누적거래량) 증분**이고, 그 기준점을
 * `liveAccVolumeBase` 로 봉에 실어 둔다. 누적을 못 받은 프레임에서는 서버 봉
 * 값을 그대로 지킨다(없는 값을 지어내지 않는다).
 */
export function upsertChartPoint(
  points: OverseasIntradayPoint[],
  tick: OverseasLiveTick,
) {
  const { timestamp, price } = tick;
  const tradeVolume = Math.max(tick.tradeVolume, 0);
  const accVolume = Math.max(tick.accVolume, 0);
  // 계열이 비어 있으면 주기도 거래일도 모른다 — 틱 하나로 봉을 지어내지 않는다
  // (가짜 데이터 금지: 없으면 빈 상태로 둔다).
  if (!Number.isFinite(timestamp) || !(price > 0) || points.length === 0) {
    return points;
  }
  const last = points[points.length - 1];
  const patchLast = () => {
    // 진행 중인 봉의 거래량은 **봉 시작 이후 누적**이다. 기준점이 없으면
    // (서버 봉을 처음 보정하는 순간) 지금 값에서 그 봉이 이미 갖고 있는 거래량을
    // 빼서 세운다 — 그러면 이 틱에서는 값이 그대로고 이후로만 자란다.
    const base = liveVolumeBaseFor(last, accVolume, tradeVolume);
    const volume = barVolumeFrom(base, accVolume, last.volume, tradeVolume);
    const updated = points.slice();
    updated[updated.length - 1] = {
      ...last,
      high: Math.max(last.high, price),
      low: Math.min(last.low, price),
      close: price,
      volume,
      // 거래대금은 LS 프레임이 봉 단위로 주지 않는다. 봉 거래량 × 현재가는
      // 근사이므로 **줄지 않는 방향으로만** 갱신한다(없는 값을 만들지 않되,
      // 서버가 준 실제 거래대금을 덮어쓰지도 않는다).
      turnover: Math.max(last.turnover, price * volume),
      ...(base === undefined ? {} : { liveAccVolumeBase: base }),
    };
    return updated;
  };
  const openBar = (barTimestamp: number, date: string, time: string) => {
    // 새 봉의 기준점은 "이 체결 직전의 누적"이다 — 이 체결분은 새 봉에 속한다.
    const base = accVolume > 0 ? Math.max(accVolume - tradeVolume, 0) : undefined;
    const volume = base === undefined ? 0 : accVolume - base;
    return [
      ...points,
      {
        timestamp: barTimestamp,
        date,
        time,
        open: price,
        high: price,
        low: price,
        close: price,
        // acc_volume 이 없으면(피드가 그 필드를 못 뽑은 프레임) 봉 거래량을
        // 알 수 없다. 체결 한 건의 수량을 봉 거래량인 척 넣지 않는다 —
        // 이웃 서버 봉이 10^5 대인데 이 봉만 한 자릿수로 찍히는 것이 그 결과였다.
        volume,
        turnover: price * volume,
        ...(base === undefined ? {} : { liveAccVolumeBase: base }),
      },
    ];
  };

  // 분봉 계열: 시각이 실려 있고 간격을 읽을 수 있을 때만.
  const gapMs = smallestRecentGapMs(points);
  if (last.time.length >= 4 && gapMs > 0) {
    const elapsed = timestamp - last.timestamp;
    // 지연·재전송 틱(마지막 봉보다 과거)은 마지막 봉 보정으로 흡수한다.
    if (elapsed < gapMs) {
      return patchLast();
    }
    const barTimestamp = last.timestamp + Math.floor(elapsed / gapMs) * gapMs;
    const et = usSessionAt(new Date(barTimestamp));
    return openBar(
      barTimestamp,
      et.etDate.replace(/-/g, ""),
      et.etTime.replace(/:/g, ""),
    );
  }

  // 일/주/월/년봉 계열. 거래일은 시계가 아니라 **틱 시각**에서 뽑고, ET 20:00 이후
  // 야간 주간거래가 익일 거래일에 속한다는 규칙은 usSessionAt 이 이미 안다
  // (LS `trading_date` 와 같은 기준).
  const session = usSessionAt(new Date(timestamp));
  const tradeDate = session.tradingDate.replace(/-/g, "");
  const dailyCadence = gapMs > 0 && gapMs <= 4 * ONE_DAY_MS;
  // 주/월/년봉이면 새 봉을 열지 않는다 — 진행 중인 버킷의 종가를 갱신하는 것이
  // 맞다. 장이 닫혀 있으면(주말·비거래 구간) 거래일 자체를 단정할 수 없으므로
  // 역시 마지막 봉만 보정한다.
  if (last.date === tradeDate || !dailyCadence || !session.open) {
    return patchLast();
  }
  return openBar(dailyTimestampForYmd(tradeDate), tradeDate, "");
}
