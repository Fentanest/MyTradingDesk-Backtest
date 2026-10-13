import { decodeChartObservation, type ChartObservation } from "./chart-observation";
import { decodePeriodicCheck, type PeriodicCheck } from "./periodic-check";
import { apiGetIntraday, type IntradayCarrier } from "./intraday-http";
import { decodePersistenceCoverage, type PersistenceCoverage } from "./n7s9-lrh";
import {
  decodeSessionForming,
  SESSION_FORMING_CONTRACT,
  SESSION_FORMING_REQUEST,
  SESSION_FORMING_RENEW_REQUEST,
  sessionFormingCacheUsable,
  sessionFormingNow,
  type SessionForming,
} from "./session-forming";
/**
 * 해외시장 API 경계.
 *
 * N15-D 검수 수리 결론: 서버의 분봉 `truncated_reason`을 버리지 않고 소비자까지
 * 전달한다. 클라이언트가 호출을 늘려 공백을 메우거나 다른 공급자로 자동 폴백하는
 * 안은 기각했고, 불완전 여부와 서버가 증명한 사유를 그대로 보존한다.
 */
import { apiGet, apiGetSharedExecution, type ApiRequestOptions } from "./client";
import {
  getLsRealtimeOrderbook,
  getLsRealtimePrices,
  type CommunityResponse,
  type LsRealtimeQuote as LsRealtimeBusQuote,
} from "./market";
import {
  createOverseasWatchlistEntry,
  DEFAULT_OVERSEAS_WATCHLIST_ENTRIES,
  type OverseasWatchlistEntry,
} from "@/lib/overseas-stocks";
import { formatKstYmd } from "@/lib/markets/shared/desk-format";
import {
  decodeSessionAuthority,
  type AuthorityExchange,
  type SessionAuthority,
} from "./session-authority";

type OverseasKisEnvelope = {
  rt_cd?: string;
  msg1?: string;
  output?: unknown;
  output1?: unknown;
  output2?: unknown;
};

export type OverseasSessionVerification = "verified" | "unverified" | "blocked";

export interface OverseasBrokerSessionPolicy {
  enabled: boolean;
  verification: OverseasSessionVerification;
  note: string;
  suggested_provider?: "kis";
}

export interface OverseasBrokerCapabilities {
  broker: "kis" | "kiwoom" | "ls" | "toss";
  overseas: boolean;
  reservation: boolean;
  session: "daytime" | "pre" | "regular" | "after";
  policy: OverseasBrokerSessionPolicy;
  sessions: Record<string, OverseasBrokerSessionPolicy>;
}

export async function getOverseasBrokerCapabilities(
  session: "daytime" | "pre" | "regular" | "after",
): Promise<OverseasBrokerCapabilities> {
  return apiGet<OverseasBrokerCapabilities>(
    `/api/overseas-stock/capabilities?session=${encodeURIComponent(session)}`,
  );
}

// LS realtime bus 타입/fetcher의 정식 정의는 market.ts에 있다(국장 강타입).
// 미장(US3) SSE/버스 프레임은 code·price 외 필드가 부분적으로만 실릴 수 있고
// (체결강도 strength는 cpower/chdegree — 프레임에 없으면 필드 자체가 빠진다),
// 같은 필드 목록을 공유하되 optionality만 느슨하게 만든 파생 타입을 유지한다.
export type LsRealtimeQuote = Partial<LsRealtimeBusQuote> &
  Pick<LsRealtimeBusQuote, "code" | "price">;

export interface OverseasQuote {
  /** U7 preserves source clock/axis; receive time cannot replace it. */
  quoteFrame?: LsRealtimeQuote;
  symbol: string;
  realtimeKey: string;
  currency: string;
  price: number;
  change: number;
  changePct: number;
  previousClose: number;
  open: number;
  high: number;
  low: number;
  volume: number;
  turnover: number;
  previousDayVolume: number;
  previousDayTurnover: number;
  week52High: number;
  week52Low: number;
  marketCap: number;
  per: number;
  pbr: number;
  eps: number;
  bps: number;
  strength: number;
  tradable: boolean;
  orderStatusText: string;
  industry: string;
  tickSize: number;
}

export interface OverseasIntradayPoint {
  timestamp: number;
  date: string;
  time: string;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
  turnover: number;
  /**
   * **라이브 보정 전용** — 이 봉의 거래량을 세기 시작한 시점의 세션 누적거래량
   * (LS 체결 프레임 `acc_volume`). 서버 봉에는 없고, 실시간 틱이 열거나 보정한
   * 봉에만 붙는다.
   *
   * 왜 필요한가: LS 프레임의 `trade_volume` 은 **체결 건당 수량**이고 누적은
   * 별도 `acc_volume` 이다. 그래서 봉의 거래량을 `max(체결량)` 으로 갱신하면
   * 이웃 서버 봉이 10^5 대인데 라이브 봉만 한 자릿수로 찍힌다. 200ms flush 버퍼가
   * 심볼당 마지막 프레임만 남기므로 `trade_volume` 을 더해도 과소계상된다 —
   * 정확한 값은 **봉 시작 시점 대비 `acc_volume` 증분**뿐이다.
   */
  liveAccVolumeBase?: number;
}

export interface OverseasIntradaySeries {
  syncedAt: number;
  points: OverseasIntradayPoint[];
  /**
   * 이 계열을 그린 데이터 출처 라벨("LS"). 화면이 "무엇을 근거로 그렸는지"를
   * 말하게 하려고 값으로 싣는다 — 종전에는 패널이 "KIS" 를 하드코딩하고 있었고,
   * 소스를 바꾸면 그 문구가 그대로 거짓말이 된다.
   */
  source?: string;
  /**
   * 스테일 캐시·조회 실패·봉 라벨 호환 보정·LS 헤더 장 운영 고지·주기 재집계처럼
   * "그린 그림의 단서"를 한 줄로 이어 붙인 것. 없으면 빈 문자열이 아니라 미정의다
   * (없는 사실을 문장으로 만들지 않는다).
   */
  sourceNote?: string;
  /** 봉이 0인 사유(서버 고지). 실패가 아니라 "정말 없음"일 때만 채워진다. */
  emptyReason?: string;
}

export type OverseasChartTimeframe =
  | "D"
  | "W"
  | "M"
  | "Y"
  | "1m"
  | "3m"
  | "5m"
  | "10m"
  | "15m"
  | "30m"
  | "60m"
  | "120m"
  | "240m";

export interface OverseasBuyableInfo {
  currency: string;
  orderableAmount: number;
  maxOrderQty: number;
  afterHoursOrderableAmount: number;
  afterHoursOrderableQty: number;
  exchangeRate: number;
}

export interface OverseasOrderbookLevel {
  bidPrice: number;
  bidQty: number;
  askPrice: number;
  askQty: number;
}

export interface OverseasOrderbookSnapshot {
  symbol: string;
  realtimeKey: string;
  currentPrice: number;
  open: number;
  high: number;
  low: number;
  previousClose: number;
  totalBidQty: number;
  totalAskQty: number;
  levels: OverseasOrderbookLevel[];
  /**
   * 이 책이 찍힌 **현지(ET) 벽시계** — 소비자가 "이게 어느 세션의 책인가"를
   * 사용자가 고른 탭이 아니라 데이터에서 판정하게 하는 근거다(규칙 12: 세션
   * 라벨 위조 금지). LS 버스가 안 실어 주면 빈 문자열이고, 그때는 세션 이름을
   * 붙이지 않는다.
   */
  localDate?: string;
  localTime?: string;
  /** 스냅샷 수신 시각(ms). 현지 시각을 못 얻었을 때의 차선 근거. */
  recvTs?: number;
}

export interface OverseasHolding {
  symbol: string;
  quantity: number;
  orderableQty: number;
  avgPrice: number;
  currentPrice: number;
  evalAmount: number;
  profitLoss: number;
  profitRate: number;
  exchange: string;
  currency: string;
}

export interface OverseasBalanceSummary {
  holdings: OverseasHolding[];
  totalProfitLoss: number;
  totalProfitRate: number;
  realizedProfitLoss: number;
  totalBuyAmount: number;
}

export interface OverseasPendingOrder {
  orderNo: string;
  originalOrderNo: string;
  symbol: string;
  sideCode: string;
  sideLabel: string;
  exchange: string;
  currency: string;
  orderedQty: number;
  filledQty: number;
  remainingQty: number;
  orderPrice: number;
  filledPrice: number;
  orderTime: string;
  rejectReason: string;
  afterHoursExtended: boolean;
}

export interface OverseasReservedOrder {
  receiptDate: string;
  reservedOrderNo: string;
  orderNo: string;
  symbol: string;
  name: string;
  exchange: string;
  marketName: string;
  sideCode: string;
  sideLabel: string;
  statusCode: string;
  statusLabel: string;
  orderedQty: number;
  filledQty: number;
  orderPrice: number;
  receiptTime: string;
  forwardTime: string;
  cancelYn: string;
  pendingReason: string;
}

export interface OverseasOrderQueryResult<T> {
  supported: boolean;
  orders: T[];
  message?: string;
}

export interface OverseasOrderHistoryRow {
  orderDate: string;
  orderBranchNo: string;
  orderNo: string;
  originalOrderNo: string;
  sideCode: string;
  sideLabel: string;
  reviseCancelCode: string;
  reviseCancelLabel: string;
  symbol: string;
  name: string;
  orderedQty: number;
  orderedPrice: number;
  filledQty: number;
  filledPrice: number;
  filledAmount: number;
  remainingQty: number;
  statusLabel: string;
  rejectReason: string;
  rejectReasonLabel: string;
  orderTime: string;
  marketName: string;
  currency: string;
  exchange: string;
  countryName: string;
  domesticOrderDate: string;
  brokerOrderTime: string;
  afterHoursExtended: boolean;
  splitOrderLabel: string;
}

export interface OverseasSearchInfo {
  symbol: string;
  name: string;
  englishName: string;
  countryName: string;
  marketName: string;
  exchangeCode: string;
  currency: string;
  productTypeCode: string;
  orderUnit: number;
  listedShares: number;
  listingYn: boolean;
  daytimeTradingSupported: boolean;
  fractionalTradingSupported: boolean;
  integerTradingSupported: boolean;
  currentPrice: number;
  lastReceivedAt: string;
}

export interface OverseasSearchInfoResult {
  supported: boolean;
  info: OverseasSearchInfo | null;
  message?: string;
}

export interface OverseasHolidayMarket {
  productTypeCode: string;
  countryCode: string;
  countryName: string;
  marketCode: string;
  marketName: string;
  overseasSettlementDate: string;
  domesticSettlementDate: string;
}

export interface OverseasHolidayCalendarResult {
  supported: boolean;
  markets: OverseasHolidayMarket[];
  message?: string;
}

export interface OverseasHeadlineItem {
  id: string;
  time: string;
  source: string;
  title: string;
  category: string;
}

export interface OverseasOrderHistoryResult {
  supported: boolean;
  orders: OverseasOrderHistoryRow[];
  message?: string;
}

export interface OverseasBreakingNewsResult {
  headlines: OverseasHeadlineItem[];
  message?: string;
}

export async function getOverseasCommunity(
  symbol: string,
  companyName?: string,
  limit = 48,
): Promise<CommunityResponse> {
  const params = new URLSearchParams();
  params.set("limit", `${limit}`);
  if (companyName) {
    params.set("name", companyName);
  }
  return apiGet<CommunityResponse>(
    `/api/overseas-stock/quote/community/${encodeURIComponent(symbol)}?${params.toString()}`,
  );
}

function toNumber(value: unknown) {
  if (typeof value === "number") {
    return Number.isFinite(value) ? value : 0;
  }
  if (typeof value === "string") {
    const parsed = Number(value.replace(/,/g, "").trim());
    return Number.isFinite(parsed) ? parsed : 0;
  }
  return 0;
}

function normalizeOverseasSymbol(value: string) {
  return value.trim().toUpperCase();
}

export function normalizeLsOverseasQuote(
  quote: LsRealtimeQuote | null | undefined,
): OverseasQuote | null {
  if (!quote?.present) {
    return null;
  }
  const symbol = normalizeOverseasSymbol(String(quote.code ?? ""));
  const price = toNumber(quote.price);
  if (!symbol || price <= 0) {
    return null;
  }
  const changePct = toNumber(quote.change_pct);
  const rawChange = toNumber(quote.change);
  const change =
    changePct < 0 && rawChange > 0
      ? -rawChange
      : changePct > 0 && rawChange < 0
        ? Math.abs(rawChange)
        : rawChange;
  const previousClose = price - change;
  return {
    quoteFrame: quote,
    symbol,
    realtimeKey: symbol,
    currency: "USD",
    price,
    change,
    changePct,
    previousClose: previousClose > 0 ? previousClose : 0,
    open: toNumber(quote.open),
    high: toNumber(quote.high),
    low: toNumber(quote.low),
    volume: Math.max(toNumber(quote.acc_volume), toNumber(quote.trade_volume)),
    turnover: toNumber(quote.turnover),
    previousDayVolume: 0,
    previousDayTurnover: 0,
    week52High: 0,
    week52Low: 0,
    marketCap: 0,
    per: 0,
    pbr: 0,
    eps: 0,
    bps: 0,
    // 체결강도 — LS 피드가 미장 체결 프레임에서 뽑은 strength(cpower/chdegree).
    strength: toNumber(quote.strength),
    tradable: true,
    orderStatusText: "",
    industry: "",
    tickSize: 0.01,
  };
}

export async function getOverseasRealtimePrices(
  symbols: string[],
  options?: ApiRequestOptions & { throwOnError?: boolean },
): Promise<Record<string, OverseasQuote>> {
  const codes = [
    ...new Set(symbols.map(normalizeOverseasSymbol).filter(Boolean)),
  ];
  if (codes.length === 0) {
    return {};
  }
  try {
    const response = await getLsRealtimePrices(codes, undefined, options);
    return (response.quotes ?? []).reduce<Record<string, OverseasQuote>>(
      (accumulator, item) => {
        const quote = normalizeLsOverseasQuote(item);
        if (quote) {
          accumulator[quote.symbol] = quote;
        }
        return accumulator;
      },
      {},
    );
  } catch (error) {
    if (options?.signal?.aborted || options?.throwOnError) throw error;
    return {};
  }
}

export interface OverseasQuoteDetail {
  source: "ls" | string;
  tr: "g3101" | string;
  symbol: string;
  exchange_code: "81" | "82" | string;
  fields: {
    name?: string | null;
    industry?: string | null;
    currency?: string | null;
    price?: number | null;
    open?: number | null;
    high?: number | null;
    low?: number | null;
    volume?: number | null;
    turnover?: number | null;
    w52_high?: number | null;
    w52_low?: number | null;
    per?: number | null;
    eps?: number | null;
    market_cap?: number | null;
    market_cap_status?: "unsupported" | "unavailable" | "live" | string;
    market_cap_reason?: string | null;
  };
  stale?: boolean;
  stale_reason?: string;
  unavailable?: boolean;
  unavailable_reason?: string;
}

/** LS g3101 종목 hero 상세. generated KIS price-detail은 소비하지 않는다. */
export async function getOverseasQuoteDetail(
  symbol: string,
  exchange: string,
  options?: ApiRequestOptions,
): Promise<OverseasQuoteDetail> {
  const code = normalizeOverseasSymbol(symbol);
  return apiGet<OverseasQuoteDetail>(
    `/api/overseas-stock/quote/ls-detail/${encodeURIComponent(code)}?exchange=${encodeURIComponent(exchange)}`,
    options,
  );
}

/* ── 삭제된 KIS 차트 경로 ────────────────────────────────────────────────
 * `toKstTimestamp` / `parseOverseasChartPoint` / `aggregateOverseasYearly` /
 * `getOverseasDailySeries` / `getOverseasMinuteSeries` 는 **전부 제거됐다.**
 *
 * 지운 이유는 "KIS 를 걷어낸다"가 아니라 **값이 틀렸기 때문**이다.
 * `toKstTimestamp` 는 KIS `xhms`(현지=ET 벽시계)를 `+09:00` 으로 해석해 시각도
 * 날짜도 어긋난 epoch 를 만들었다(실측: `xymd=20260806 xhms=210300` ↔
 * `kymd=20260807 khms=100300` — 참값보다 13~14시간 이르다). 그 값이 좌측 추세
 * 카드/사이드바 스파크라인의 x축(ET 포맷)으로 다시 들어가 13시간 밀려 있었다.
 *
 * 대체 경로는 아래 `getOverseasChartSeries`(LS `g3203`/`g3204`)이며, 그쪽에는
 * 타임존 계산이 **한 줄도 없다** — 서버가 참 epoch(`ts`)와 현지 원문
 * (`local_date`/`local_time`)을 둘 다 실어 준다.
 */

/* ── LS 해외 차트 (게이트웨이 `/api/markets/overseas/candles/:symbol`) ────
 * 미장 **시세계 차트의 유일한 소스**다. 신규 데스크(`desk/live/us.ts`)와 구 미장
 * 페이지(`OverseasStocksPage`)가 같은 함수를 쓴다.
 *
 * ── 종전 주석("구 데스크 계열 13곳이 아직 KIS 경로를 쓴다")의 정정 ──────
 * 그 13 은 `OverseasStocksPage` 트리가 소비하는 이 파일의 fetcher 개수였는데,
 * 그중 3 개는 그때도 KIS 가 아니었다: `getOverseasRealtimePrices`(LS 실시간 버스),
 * `getOverseasOrderbookSnapshot`(LS 실시간 버스), `getOverseasCommunity`(게이트웨이
 * 자체 stocktwits/reddit). 실제 KIS 는 10 이었고, 이번에 차트 2 개
 * (`getOverseasChartSeries` / `getOverseasMinuteSeries`)가 LS 로 옮겨 **7** 이 됐다.
 * 남은 7 은 계좌 5(잔고·매수가능·미체결·예약·체결내역) + LS 에 원천이 없는 2
 * (해외 휴장 캘린더 `countries-holiday`, 속보 `brknews-title`)와 종목 기본정보
 * `search-info`(주간거래 지원 여부 `dtm_tr_psbl_yn` 가 LS 에 없다 — 주문 판정
 * 입력이라 유지)다. 즉 **미장 시세계에서 KIS 는 이번 라운드로 끝난다.**
 *
 * 이 경로가 필요한 이유:
 *  1. LS 는 봉에 **현지(ET) 벽시계 원문**(`local_date`/`local_time`)과 참 epoch(`ts`)를
 *     함께 싣는다. 폐기한 KIS 경로의 `toKstTimestamp()` 는 KIS `xhms`(현지=ET)를
 *     `+09:00` 으로 붙여 13/14시간 어긋났는데(실측: `xymd=20260806 xhms=210300` ↔
 *     `kymd=20260807 khms=100300`), 이 경로에는 그 계산 자체가 없다.
 *  2. 세션(주간거래/프리/정규/애프터)이 봉 단위로 갈린다 — KIS 분봉 TR 에는 세션
 *     파라미터도 세션 필드도 없다.
 *  3. LS 주간거래 구간이 KIS BAQ 보다 한 시간 넓다(실측 ET 20:00~ vs 21:00~).
 *
 * ── 봉 라벨 규약은 **응답이 스스로 말한다** ─────────────────────────────
 * LS g3203 원문 라벨은 구간의 **끝**이지만, 그 보정은 코어엔진
 * (`relabel_minute_bars_to_interval_start`)이 이미 하고 응답 최상위
 * `bar_labeling` 이 결과를 선언한다. 이 파일은 그 선언만 읽고 **자체 보정을
 * 하지 않는다** — 두 계층이 각자 보정하면 봉이 두 주기 밀린다. 구 서버
 * (`bar_labeling` 미제공 → 게이트웨이가 `"unknown"`)일 때만 호환 분기가 돌고,
 * 그 사실은 `labelingNote` 로 화면까지 나간다.
 *
 * 호출량(규칙 7): 게이트웨이가 분봉 30초/일봉 5분 캐시 + 코어엔진이 45초/600초
 * single-flight 캐시를 이미 갖고 있다. 세션 필터는 **넘기지 않는다** — 세션마다
 * 게이트웨이 캐시 엔트리가 갈려 탭당 1홉이 되기 때문이다(§세션 필터는 소비자 몫).
 */

/** 게이트웨이 봉 한 줄의 원문. 필드명은 `handlers/market_overseas_chart.go` 계약. */
interface OverseasLsChartRawBar {
  /**
   * 봉 라벨 시각(초 epoch). **이 값이 시작인지 끝인지는 응답 최상위
   * `bar_labeling` 이 말해 준다** — 여기서 추측하지 않는다(아래 디코더 주석).
   */
  ts?: number;
  /** 구간 끝(초 epoch). 코어엔진이 분봉에만 싣는다(일봉 계열은 필드 자체가 없다). */
  ts_end?: number;
  local_date?: string;
  local_time?: string;
  local_date_end?: string;
  local_time_end?: string;
  trading_date?: string;
  session?: string;
  o?: number;
  h?: number;
  l?: number;
  c?: number;
  v?: number;
  amount?: number;
  /** 이 행만의 provenance. typed quote 보정은 `quote_seed`. */
  origin?: string;
  finality?: "forming" | "final";
  capture_coverage?: "complete" | "partial";
}

/** 서버가 판정한 "지금" 세션(코어엔진 `us_session::at` → 게이트웨이 통과). */
interface OverseasLsChartRawNowSession {
  code?: string;
  label?: string;
  open?: boolean;
  et_date?: string;
  et_time?: string;
  trading_date?: string;
}

/** 주간거래 창의 출처(코어엔진 `daytime_window_source`). */
interface OverseasLsChartRawDaytimeSource {
  start_local?: string;
  basis?: string;
  ls_s_time?: string;
  confirmed_by_ls_header?: boolean;
  note?: string;
}

interface OverseasLsChartRawResponse extends IntradayCarrier {
  persistence_coverage?: unknown;
  symbol?: string;
  exchange?: string;
  exchcd?: string;
  period?: string;
  timezone?: string;
  session?: string;
  session_note?: string;
  session_counts?: Record<string, number>;
  session_exact?: boolean;
  /** 봉 라벨 규약 — "interval_start" | "interval_end" | "unknown". */
  bar_labeling?: string;
  bar_labeling_note?: string;
  /** LS OutBlock 헤더 장 운영 구간(현지 ET)과 애프터 공급 종료 고지. */
  market_open_local?: string;
  market_close_local?: string;
  market_hours_note?: string;
  daytime_window_source?: OverseasLsChartRawDaytimeSource;
  now_session?: OverseasLsChartRawNowSession;
  total_count?: number;
  truncated?: boolean;
  truncated_reason?: string;
  stale?: boolean;
  error?: string;
  empty_reason?: string;
  /**
   * **과거는 스토어에서 나왔는데 오늘 봉 LS 조회만 실패**했을 때의 사유.
   *
   * 최상위 `error`(전체 실패)와 다른 사실이다. 코어엔진은 이때 200 + 과거 봉 +
   * 이 필드로 응답하고 `error`/`stale` 은 null/false 다. 게이트웨이 주석이
   * "이 값을 삼키면 화면은 오늘 봉이 없는 차트를 정상으로 읽고 조용히 어제까지만
   * 그린다(CLAUDE.md 11 조용한 폴백 금지)"라고 적어 두었는데, 정작 프론트에
   * 필드가 없어 그대로 버려지고 있었다.
   */
  live_error?: string;
  /** 스토어가 실제로 덮은 현지(ET) 날짜 구간. 스토어를 안 썼으면 빈 객체다. */
  store_coverage?: { from?: string; to?: string; note?: string };
  /** 게이트웨이가 정규화한 출처 분류. `kind`: store|store+ls|ls|empty|unknown. */
  provenance?: { kind?: string; reported?: boolean; source?: string };
  /** 이 응답에서 스토어/LS 가 각각 몇 행을 냈는가(코어엔진이 보고했을 때만). */
  store_rows?: number;
  live_rows?: number;
  current_bar_state?: "present" | "not_expected" | "missing_retryable" | "seeded";
  current_bar_ts?: number | null;
  expected_bucket?: string | null;
  state_as_of?: string | null;
  retry_at?: string | null;
  current_bar_source?: string | null;
  trading_date?: string | null;
  expected_source_axis?: "official_regular" | string | null;
  live_leg_outcome?: "bars" | "no_row" | "skipped" | "error" | null;
  live_leg_rows?: number | null;
  skipped_reason?: string | null;
  provider_error_class?: string | null;
  provider_error_message?: string | null;
  current_bar_finality?: "forming" | "provisional" | "final" | null;
  provider_finality?: "forming" | "provisional" | "final" | "unknown" | null;
  provider_captured_at?: string | null;
  period_seed?: {
    schema_version?: number;
    period?: "W" | "M" | "Y" | string;
    state?: "unsupported_period_seed" | string;
    reason?: string | null;
    source?: string | null;
    provider_finality?: "forming" | "provisional" | "final" | "unknown";
  } | null;
  current_bar_capture_coverage?: "complete" | "partial" | null;
  /** 게이트웨이 캐시의 절대 만료 epoch 초와 그 시점의 잔여 TTL. */
  cache?: { expires_at?: number; client_ttl_sec?: number };
  desk_chart?: unknown;
  /** N15-R3-2 D forming envelope (only for an opted-in D request). */
  session_forming?: unknown;
  candles?: OverseasLsChartRawBar[];
}

/**
 * 봉 라벨 규약. 서버가 스스로 밝힌 값만 신뢰하고, 못 밝히면 `"unknown"` 이다.
 *
 * `"interval_start"` : 코어엔진이 LS 원문(구간 끝 라벨)을 이미 시작으로 되돌렸다.
 *                      → 클라이언트는 **한 번도 더 빼지 않는다.**
 * `"interval_end"`   : 라벨이 구간 끝이다(구 코어엔진). → 한 주기 되돌린다.
 * `"unknown"`        : 게이트웨이가 구 코어엔진을 만났을 때 넣는 값이다
 *                      (`market_overseas_chart.go`). 구 코어엔진 = 끝 라벨이므로
 *                      `"interval_end"` 와 같이 다루되 **그 사실을 note 로 낸다.**
 */
export type OverseasBarLabeling = "interval_start" | "interval_end" | "unknown";

function normalizeBarLabeling(raw: string | undefined): OverseasBarLabeling {
  const value = `${raw ?? ""}`.trim();
  if (value === "interval_start") return "interval_start";
  if (value === "interval_end") return "interval_end";
  return "unknown";
}

export interface OverseasLsChartBar {
  /**
   * 구간 **시작** 시각(초 epoch). 차트 x축·세션 판정에 쓰는 것은 항상 이쪽이다.
   *
   * **보정은 서버가 한다.** 코어엔진 `ls_overseas_chart.rs`
   * `relabel_minute_bars_to_interval_start()` 가 LS 원문(구간 **끝** 라벨)을 한
   * 주기 되돌려 보내고, 응답 최상위 `bar_labeling:"interval_start"` 로 그 사실을
   * 스스로 밝힌다. 게이트웨이는 통과만 시킨다. 그러므로 여기서는 **다시 빼지
   * 않는다** — 두 번 빼면 모든 분봉이 한 주기 앞으로 밀려, 개장 물량 봉이
   * 프리마켓 탭으로 넘어가고 애프터 첫 봉이 정규장 종가가 된다(실측 재현).
   *
   * 구 서버(`bar_labeling` 이 `interval_start` 가 아님)일 때만 한 주기 되돌리는
   * 호환 분기가 있고, 그때는 그 사실이 `labelingNote` 로 화면까지 나간다.
   *
   * 시작 라벨이어야 하는 이유(원 근거는 그대로 유효하다):
   *  · KIS 경로와의 3분 어긋남 해소 — 실측 대조에서 `LS[t] ≡ KIS(BAQ)[t+180]` 이었다
   *    (겹침 86봉 중 종가 83, 거래량 80 일치. 오프셋 0 으로 맞추면 8/83).
   *  · 세션 경계 — 시작 라벨로 봐야 개장 물량(실측 108,233)이 09:30 정규장 봉에,
   *    마감 크로스(161,407)가 15:57 정규장 봉에 떨어진다.
   *  · `live/chart-bar.ts planLiveBar` 가 `cur.time + n×버킷` 으로 진행 중 봉을
   *    판정한다 — **시작 라벨 전제**다.
   */
  startTs: number;
  /**
   * 구간 **끝** 시각(초 epoch) = LS 원문 라벨. 서버가 `ts_end` 로 함께 실어 준다.
   * 없으면(일봉 계열·구 서버) `startTs + periodSeconds`, 주기가 없으면 `startTs`.
   * 자체 계산으로 규약을 주장하지 않기 위해 서버 값이 있으면 그쪽이 우선이다.
   */
  endTs: number;
  /** 라벨 시각의 현지(ET) 날짜 YYYYMMDD. 일봉류는 거래일. */
  localDate: string;
  /**
   * 라벨 시각의 현지(ET) HHMMSS 원문. 일봉류는 빈 문자열.
   *
   * ⚠ 이 값의 의미는 `barLabeling` 에 딸려 있다(신 서버=구간 시작, 구 서버=구간 끝).
   * 시각 눈금이 필요한 소비자는 **`startTs` 에서 ET 벽시계를 뽑는 편이 안전하다** —
   * `live/us.ts fetchIntraday` 가 그렇게 한다(차트 x축과 같은 값이 보장된다).
   */
  localTime: string;
  /** 구간 끝의 현지(ET) HHMMSS. 서버가 분봉에만 싣는다(없으면 빈 문자열). */
  localTimeEnd: string;
  /** 거래일 YYYY-MM-DD. 야간 주간거래(ET 20:00~)는 익일 거래일이다. */
  tradingDate: string;
  /**
   * 서버가 붙인 세션 라벨. 신 서버는 **구간 시작 기준**으로 재판정해 보내므로
   * `usSessionOfBar(startTs)` 와 일치한다. 구 서버는 라벨 시각(=끝) 기준이라
   * 경계에서 한 봉씩 어긋난다 — 그래서 소비자는 `startTs` 로 다시 판정하고
   * 이 값은 대조용으로만 남긴다(서버/클라이언트 판정이 갈리면 바로 보인다).
   */
  serverSession: string;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
  amount: number;
  origin?: string;
  finality?: "forming" | "final";
  captureCoverage?: "complete" | "partial";
}

export interface OverseasLsChartSeries extends IntradayCarrier {
  persistenceCoverage: PersistenceCoverage;
  symbol: string;
  exchange: string;
  exchcd: string;
  /** 정규화된 주기("3m" / "D" / "W" / "M" / "Y"). */
  period: string;
  /** 봉 하나의 길이(초). 일/주/월/년봉은 0 — 달력 단위라 초로 환산하지 않는다. */
  periodSeconds: number;
  minute: boolean;
  /** 오름차순. */
  bars: OverseasLsChartBar[];
  /** 서버가 센 세션별 봉 수(신 서버는 구간 시작 기준이라 클라이언트 판정과 같다). */
  sessionCounts: Record<string, number>;
  sessionNote: string;
  sessionExact: boolean;
  /** 서버가 밝힌 봉 라벨 규약. `unknown` 이면 구 서버라 호환 보정이 걸려 있다. */
  barLabeling: OverseasBarLabeling;
  /** 서버가 실어 준 라벨 규약 설명(대조용, 화면에는 안 띄운다). */
  barLabelingNote: string;
  /**
   * 클라이언트가 호환 보정을 걸었다는 고지. 신 서버(`interval_start`)면 빈 문자열.
   * 없는 사실을 만들지 않기 위해, 보정이 걸린 경우에만 문장이 생긴다.
   */
  labelingNote: string;
  /**
   * LS OutBlock 헤더 장 운영 구간 고지. 애프터 창(~ET 20:00)보다 공급이 일찍
   * 끊기는 사실(실측 e_time=180000)이 여기 실려 온다 — **화면이 이걸 말하지
   * 않으면 사용자가 18:00~20:00 공백을 결측/피드 장애로 읽는다.**
   */
  marketHoursNote: string;
  /** 주간거래 창(ET 20:00~)의 출처. LS 헤더 s_time 이 확인해 줬는지 여부 포함. */
  daytimeWindowSource: OverseasLsChartRawDaytimeSource | null;
  /**
   * 서버가 같은 판정기로 찍은 "지금" 세션.
   *
   * 화면의 라이브 세션 점은 이 값이 아니라 브라우저 시계(`usSessionAt`)로 계속
   * 계산한다 — 의도적이다: (a) 두 구현이 같은 계약본
   * `contracts/us-session-contract.json` 에 묶여 테스트로 강제되고, (b) 시계는
   * 30초 티커 하나라 HTTP 0홉인데 이 값은 차트 폴(60초, 게이트웨이 30초 캐시)에
   * 얹혀 오므로 차트 도메인이 죽으면 같이 죽는다. 이 필드는 두 판정기가 갈렸는지
   * 대조하는 용도로 싣는다(값을 버리지 않는다).
   */
  nowSession: OverseasLsChartRawNowSession | null;
  timezone: string;
  totalCount: number;
  truncated: boolean;
  /** 요청 범위가 불완전한 정확한 서버 사유. */
  truncatedReason: string;
  stale: boolean;
  /** 조회 실패 사유. 비어 있지 않으면 "데이터 없음"이 아니라 "가져오다 실패"다. */
  error: string;
  /**
   * **오늘 봉만** 실패했을 때의 사유(과거 봉은 정상). `error` 와 다른 사실이라
   * 별도 필드로 둔다 — 이걸 안 읽으면 오늘 봉이 통째로 빠진 차트가 아무 고지 없이
   * 정상 차트로 렌더된다.
   */
  liveError: string;
  /** 봉이 0인 사유. */
  emptyReason: string;
  /** 스토어가 덮은 현지(ET) 날짜 구간. 스토어를 안 썼으면 null. */
  storeCoverage: { from: string; to: string; note: string } | null;
  /** 출처 분류(게이트웨이 `provenance.kind`). store|store+ls|ls|empty|unknown. */
  provenanceKind: string;
  /** 스토어/LS 레그별 행수. 코어엔진이 보고하지 않았으면 null 이다(0 과 다르다). */
  storeRows: number | null;
  liveRows: number | null;
  currentBarState: "present" | "not_expected" | "missing_retryable" | "seeded";
  currentBarTs: number | null;
  expectedBucket: string | null;
  stateAsOf: string | null;
  retryAt: string | null;
  currentBarSource: string | null;
  tradingDate: string | null;
  expectedSourceAxis: string | null;
  liveLegOutcome: "bars" | "no_row" | "skipped" | "error";
  liveLegRows: number;
  skippedReason: string | null;
  providerErrorClass: string | null;
  providerErrorMessage: string | null;
  currentBarFinality: "forming" | "provisional" | "final" | null;
  /** Provider correction proof; never derived from currentBarFinality. */
  providerFinality?: "forming" | "provisional" | "final" | "unknown";
  providerCapturedAt?: string | null;
  periodSeed?: {
    schemaVersion: number;
    period: string;
    state: string;
    reason: string | null;
    source: string | null;
    providerFinality: "forming" | "provisional" | "final" | "unknown";
  } | null;
  currentBarCaptureCoverage?: "complete" | "partial" | null;
  /** 중첩 캐시가 연장할 수 없는 서버 절대 만료(ms). */
  cacheExpiresAt: number | null;
  syncedAt: number;
  /** N15 all-session capability; null means old/invalid/mismatched server. */
  deskChart: OverseasDeskChart | null;
  deskChartReason: DeskChartReason;
  /**
   * N15-R3-2 server-owned D forming envelope. null = not requested (W/M/Y,
   * minutes, legacy callers). Never assembled from a browser clock or tick.
   */
  sessionForming: SessionForming | null;
}

export type DeskChartReason =
  | "verified_aggregate"
  | "verified_prefix"
  | "verified_native"
  | "verified_no_trade"
  | "evidence_unavailable"
  | "source_incomplete"
  | "price_basis_unverified"
  | "source_conflict"
  | "native_unverified"
  | "calendar_unavailable"
  | "calendar_unknown"
  | "generation_changed"
  | "desk_chart_missing"
  | "desk_chart_invalid"
  | "request_mismatch"
  | "authority_expired"
  | "calendar_closed"
  | "outside_session_window"
  | "attribution_unconfirmed"
  | "historical_request"
  | "no_observations"
  | "raw_source_observation"
  | "store_failure"
  | "retired_fenced"
  | "authority_unverified"
  | "receipt_missing"
  | "evidence_conflict"
  | "no_trade_proof_unavailable"
  | "source_generation_mismatch"
  | "evidence_generation_unavailable"
  | "evidence_generation_mismatch"
  | "finality_unproven";

export type OverseasDeskObservedRow = {
  baseIndex: number;
  rowContentGeneration: string;
  ts: number;
  tsEnd: number | null;
  marketSession: "daytime" | "premarket" | "regular" | "after" | null;
  attribution: "confirmed" | "unconfirmed";
  reason: DeskChartReason;
  nativeVerified: boolean;
  priceBasis: string | null;
};

export type OverseasDeskMinuteRow = {
  ts: number;
  tsEnd: number | null;
  tradingDate: string | null;
  marketSession: OverseasDeskObservedRow["marketSession"];
  attribution: "confirmed" | "unconfirmed";
  kind: "own_minute" | "native";
  state: "final" | "forming" | "no_trade" | "unavailable" | "conflict";
  reason: DeskChartReason;
  priceBasis: string | null;
  open: number | null;
  high: number | null;
  low: number | null;
  close: number | null;
  volume: number | null;
  dataAsOf: number | null;
  requiredCount: number | null;
  verifiedTradeCount: number | null;
  verifiedNoTradeCount: number | null;
  sourceGeneration: string | null;
  evidenceGeneration: string | null;
  origin: string | null;
  receiptAtoms?: Array<{
    ts: number;
    ownerId: string;
    flushSeq: number;
    origin: string;
    state: "receipt_backed" | "receipt_backed_generated";
  }>;
};

export type OverseasDeskChart = {
  apiObservation?: ChartObservation | null;
  /** UC-4: verdict of a `validation=periodic` request (absent otherwise). */
  periodicCheck?: PeriodicCheck | null;
  schemaVersion: 1;
  state: "available" | "unavailable" | "stale";
  reason: DeskChartReason;
  symbol: string;
  exchange: AuthorityExchange;
  period: string;
  requestGeneration: string;
  contentGeneration: string | null;
  asOf: number;
  validUntil: number | null;
  retryAt: number | null;
  authority: SessionAuthority;
  dispatch: "own" | "native";
  generations: {
    calendar: string | null;
    slot: string | null;
    source: string | null;
    evidence: string | null;
    policy: string | null;
  };
  rows: OverseasDeskMinuteRow[];
  range: {
    fromTs: number;
    toTs: number;
    observedToTs: number;
    tradingDates: string[];
  } | null;
  windows: Array<{
    tradingDate: string;
    session: "daytime" | "premarket" | "regular" | "after";
    sessionStartTs: number;
    endTs: number;
    calendarGeneration: string;
    slotGeneration: string;
  }> | null;
  observedRows: OverseasDeskObservedRow[];
  supplyWindows: Array<{
    id: string;
    tradingDate: string;
    startTs: number;
    endTsExclusive: number;
    state: "supply_unavailable";
    reason: string;
    expectedSlots: number;
    policyRevision: string;
    evidenceSha256: string;
  }>;
  confirmedSessionCounts: Record<string, number>;
  unconfirmedCount: number;
  forming: OverseasDeskFormingBinding | null;
};

export function supplyWindowReasonLabel(reason: string): string {
  switch (reason) {
    case "g3203_preserved_sample_daytime_supply_gap":
      return "주간거래 종료 뒤 미관측";
    case "g3203_preserved_sample_after_supply_gap":
      return "애프터 공급 종료 뒤 미관측";
    default:
      return "미관측(사유 미확인)";
  }
}

export type OverseasDeskFormingBinding = {
  rowIndex: number;
  ts: number;
  tsEnd: number;
  tradingDate: string;
  session: "daytime" | "premarket" | "regular" | "after";
  sessionStartTs: number;
  priceBasis: string;
  requestGeneration: string;
  contentGeneration: string;
  calendarGeneration: string;
  slotGeneration: string;
  sourceGeneration: string;
  evidenceGeneration: string;
  dataAsOf: number;
  validUntil: number;
};

const DESK_CHART_REASONS = new Set<DeskChartReason>([
  "verified_aggregate", "verified_prefix", "verified_native", "verified_no_trade",
  "evidence_unavailable", "source_incomplete", "price_basis_unverified", "source_conflict",
  "native_unverified", "calendar_unavailable", "calendar_unknown", "generation_changed",
  "desk_chart_missing", "desk_chart_invalid", "request_mismatch", "authority_expired",
  "calendar_closed", "outside_session_window", "attribution_unconfirmed", "historical_request",
  "no_observations", "raw_source_observation",
  "store_failure", "retired_fenced", "authority_unverified", "receipt_missing", "evidence_conflict",
  "no_trade_proof_unavailable", "source_generation_mismatch", "evidence_generation_unavailable",
  "evidence_generation_mismatch", "finality_unproven",
]);

export function decodeDeskChart(
  raw: unknown,
  bars: OverseasLsChartBar[],
  expected: {
    symbol: string;
    exchange?: string;
    period: string;
    days?: number;
    limit?: number;
    to?: string;
    includeToday?: boolean;
  },
): { chart: OverseasDeskChart | null; reason: DeskChartReason } {
  if (raw == null) return { chart: null, reason: "desk_chart_missing" };
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
    return { chart: null, reason: "desk_chart_invalid" };
  }
  const v = raw as Record<string, unknown>;
  const integer = (value: unknown): value is number =>
    typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
  const hash = (value: unknown): value is string =>
    typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
  const reason = (value: unknown): value is DeskChartReason =>
    typeof value === "string" && DESK_CHART_REASONS.has(value as DeskChartReason);
  const session = (value: unknown): value is OverseasDeskObservedRow["marketSession"] =>
    value === null || value === "daytime" || value === "premarket" || value === "regular" || value === "after";
  const request = v.request as Record<string, unknown> | undefined;
  const exchange = expected.exchange as AuthorityExchange | undefined;
  if (
    v.schema_version !== 1 ||
    v.view !== "desk_all_sessions_v1" ||
    (v.state !== "available" && v.state !== "unavailable" && v.state !== "stale") ||
    !reason(v.reason) ||
    !hash(v.request_generation) ||
    !(v.content_generation === null || hash(v.content_generation)) ||
    !integer(v.as_of) ||
    !(v.valid_until === null || integer(v.valid_until)) ||
    !(v.retry_at === null || integer(v.retry_at)) ||
    (v.dispatch !== "own" && v.dispatch !== "native") ||
    !exchange ||
    !request ||
    request.symbol !== expected.symbol ||
    request.exchange !== exchange ||
    request.period !== expected.period ||
    request.session !== "all" ||
    request.view !== "desk_all_sessions_v1" ||
    request.days !== (expected.days ?? null) ||
    request.to !== (expected.to ?? null) ||
    request.limit !== (expected.limit ?? (overseasLsChartPeriodSeconds(expected.period) > 0 ? 3000 : 20000)) ||
    request.include_today !== (expected.includeToday ?? true) ||
    !Array.isArray(v.rows) ||
    !Array.isArray(v.observed_rows)
  ) {
    return { chart: null, reason: request ? "request_mismatch" : "desk_chart_invalid" };
  }
  const authority = decodeSessionAuthority(v.authority, exchange);
  const rawGenerations = v.generations;
  if (
    !authority ||
    (v.state !== "available" && v.forming !== null) ||
    !rawGenerations || typeof rawGenerations !== "object" || Array.isArray(rawGenerations)
  ) {
    return { chart: null, reason: "desk_chart_invalid" };
  }
  const generations = rawGenerations as Record<string, unknown>;
  const nullableHash = (value: unknown) => value === null || hash(value);
  const nullableGeneration = (value: unknown) => value === null || typeof value === "string" && value.length > 0;
  if (
    !nullableHash(generations.calendar) || !nullableHash(generations.slot) ||
    !nullableGeneration(generations.source) || !nullableGeneration(generations.evidence) ||
    !nullableGeneration(generations.policy)
  ) return { chart: null, reason: "desk_chart_invalid" };
  const validDate = (value: unknown): value is string => {
    if (typeof value !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
    const parsed = new Date(`${value}T00:00:00Z`);
    return Number.isFinite(parsed.getTime()) && parsed.toISOString().slice(0, 10) === value;
  };
  let range: OverseasDeskChart["range"] = null;
  if (v.range !== null) {
    if (!v.range || typeof v.range !== "object" || Array.isArray(v.range)) return { chart: null, reason: "desk_chart_invalid" };
    const rawRange = v.range as Record<string, unknown>;
    if (
      !integer(rawRange.from_ts) || !integer(rawRange.to_ts) || rawRange.to_ts <= rawRange.from_ts ||
      !integer(rawRange.observed_to_ts) || rawRange.observed_to_ts < rawRange.from_ts || rawRange.observed_to_ts > rawRange.to_ts ||
      !Array.isArray(rawRange.trading_dates) || !rawRange.trading_dates.every(validDate)
    ) return { chart: null, reason: "desk_chart_invalid" };
    const tradingDates = rawRange.trading_dates as string[];
    if (new Set(tradingDates).size !== tradingDates.length || [...tradingDates].sort().some((date, index) => date !== tradingDates[index])) {
      return { chart: null, reason: "desk_chart_invalid" };
    }
    range = { fromTs: rawRange.from_ts, toTs: rawRange.to_ts, observedToTs: rawRange.observed_to_ts, tradingDates };
  }
  let windows: OverseasDeskChart["windows"] = null;
  if (v.windows !== null) {
    if (!Array.isArray(v.windows)) return { chart: null, reason: "desk_chart_invalid" };
    windows = [];
    for (const rawWindow of v.windows) {
      if (!rawWindow || typeof rawWindow !== "object" || Array.isArray(rawWindow)) return { chart: null, reason: "desk_chart_invalid" };
      const window = rawWindow as Record<string, unknown>;
      if (
        !validDate(window.trading_date) ||
        !(window.session === "daytime" || window.session === "premarket" || window.session === "regular" || window.session === "after") ||
        !integer(window.session_start_ts) || !integer(window.end_ts) || window.end_ts <= window.session_start_ts ||
        !hash(window.calendar_generation) || !hash(window.slot_generation)
      ) return { chart: null, reason: "desk_chart_invalid" };
      windows.push({
        tradingDate: window.trading_date,
        session: window.session,
        sessionStartTs: window.session_start_ts,
        endTs: window.end_ts,
        calendarGeneration: window.calendar_generation,
        slotGeneration: window.slot_generation,
      });
    }
  }
  const seen = new Set<number>();
  const projectedRows: OverseasDeskMinuteRow[] = [];
  for (const rawRow of v.rows) {
    if (!rawRow || typeof rawRow !== "object" || Array.isArray(rawRow)) return { chart: null, reason: "desk_chart_invalid" };
    const row = rawRow as Record<string, unknown>;
    const scalar = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);
    const nullableInteger = (value: unknown) => value === null || integer(value);
    const nullableString = (value: unknown) => value === null || typeof value === "string";
    const priceBearing = row.state === "final" || row.state === "forming";
    if (
      !integer(row.ts) || !(row.ts_end === null || integer(row.ts_end) && row.ts_end > row.ts) ||
      !(row.trading_date === null || validDate(row.trading_date)) || !session(row.market_session) ||
      (row.attribution !== "confirmed" && row.attribution !== "unconfirmed") ||
      (row.kind !== "own_minute" && row.kind !== "native") ||
      !(row.state === "final" || row.state === "forming" || row.state === "no_trade" || row.state === "unavailable" || row.state === "conflict") ||
      !reason(row.reason) || !(row.price_basis === null || typeof row.price_basis === "string") ||
      !nullableInteger(row.data_as_of) || !nullableInteger(row.required_count) ||
      !nullableInteger(row.verified_trade_count) || !nullableInteger(row.verified_no_trade_count) ||
      !nullableString(row.source_generation) || !nullableString(row.evidence_generation) || !nullableString(row.origin)
    ) return { chart: null, reason: "desk_chart_invalid" };
    const values = [row.o, row.h, row.l, row.c, row.v];
    const receiptAtoms: OverseasDeskMinuteRow["receiptAtoms"] = [];
    if (row.receipt_atoms !== undefined) {
      if (!Array.isArray(row.receipt_atoms)) return { chart: null, reason: "desk_chart_invalid" };
      for (const rawAtom of row.receipt_atoms) {
        if (!rawAtom || typeof rawAtom !== "object" || Array.isArray(rawAtom)) return { chart: null, reason: "desk_chart_invalid" };
        const atom = rawAtom as Record<string, unknown>;
        if (
          !integer(atom.ts) || typeof atom.owner_id !== "string" || !atom.owner_id ||
          !integer(atom.flush_seq) || atom.flush_seq === 0 || typeof atom.origin !== "string" || !atom.origin ||
          (atom.state !== "receipt_backed" && atom.state !== "receipt_backed_generated")
        ) return { chart: null, reason: "desk_chart_invalid" };
        receiptAtoms.push({
          ts: atom.ts,
          ownerId: atom.owner_id,
          flushSeq: atom.flush_seq,
          origin: atom.origin,
          state: atom.state,
        });
      }
    }
    if (priceBearing) {
      if (!values.every(scalar) || (row.o as number) <= 0 || (row.h as number) <= 0 || (row.l as number) <= 0 || (row.c as number) <= 0 ||
        (row.v as number) < 0 || (row.l as number) > Math.min(row.o as number, row.c as number) ||
        (row.h as number) < Math.max(row.o as number, row.c as number) ||
        typeof row.price_basis !== "string" || !row.price_basis || row.price_basis === "unknown") {
        return { chart: null, reason: "desk_chart_invalid" };
      }
    } else if (values.some(value => value !== null)) {
      return { chart: null, reason: "desk_chart_invalid" };
    }
    projectedRows.push({
      ts: row.ts,
      tsEnd: row.ts_end,
      tradingDate: row.trading_date,
      marketSession: row.market_session,
      attribution: row.attribution,
      kind: row.kind,
      state: row.state,
      reason: row.reason,
      priceBasis: row.price_basis,
      open: row.o as number | null,
      high: row.h as number | null,
      low: row.l as number | null,
      close: row.c as number | null,
      volume: row.v as number | null,
      dataAsOf: row.data_as_of,
      requiredCount: row.required_count,
      verifiedTradeCount: row.verified_trade_count,
      verifiedNoTradeCount: row.verified_no_trade_count,
      sourceGeneration: row.source_generation,
      evidenceGeneration: row.evidence_generation,
      origin: row.origin,
      receiptAtoms,
    });
  }
  const observedRows: OverseasDeskObservedRow[] = [];
  for (const rawRow of v.observed_rows) {
    if (!rawRow || typeof rawRow !== "object" || Array.isArray(rawRow)) {
      return { chart: null, reason: "desk_chart_invalid" };
    }
    const row = rawRow as Record<string, unknown>;
    const index = row.base_index;
    if (
      !integer(index) || index >= bars.length || seen.has(index) ||
      !hash(row.row_content_generation) || row.ts !== bars[index].startTs ||
      !(row.ts_end === null || integer(row.ts_end)) || row.ts_end !== bars[index].endTs ||
      !session(row.market_session) ||
      (row.attribution !== "confirmed" && row.attribution !== "unconfirmed") ||
      !reason(row.reason) || typeof row.native_verified !== "boolean" ||
      !(row.price_basis === null || typeof row.price_basis === "string")
    ) {
      return { chart: null, reason: "desk_chart_invalid" };
    }
    seen.add(index);
    observedRows.push({
      baseIndex: index,
      rowContentGeneration: row.row_content_generation,
      ts: row.ts,
      tsEnd: row.ts_end,
      marketSession: row.market_session,
      attribution: row.attribution,
      reason: row.reason,
      nativeVerified: row.native_verified,
      priceBasis: row.price_basis,
    });
  }
  const supplyWindows: OverseasDeskChart["supplyWindows"] = [];
  if (v.supply_windows !== undefined) {
    if (!Array.isArray(v.supply_windows)) return { chart: null, reason: "desk_chart_invalid" };
    for (const rawWindow of v.supply_windows) {
      if (!rawWindow || typeof rawWindow !== "object" || Array.isArray(rawWindow)) {
        return { chart: null, reason: "desk_chart_invalid" };
      }
      const window = rawWindow as Record<string, unknown>;
      if (
        typeof window.id !== "string" || !window.id || !validDate(window.trading_date) ||
        !integer(window.start_ts) || !integer(window.end_ts_exclusive) || window.end_ts_exclusive <= window.start_ts ||
        window.state !== "supply_unavailable" ||
        (window.reason !== "g3203_preserved_sample_after_supply_gap" &&
          window.reason !== "g3203_preserved_sample_daytime_supply_gap") ||
        !integer(window.expected_slots) || window.expected_slots !== (window.end_ts_exclusive - window.start_ts) / 60 ||
        typeof window.policy_revision !== "string" || !window.policy_revision ||
        generations.policy !== window.policy_revision || !hash(window.evidence_sha256) ||
        observedRows.some(row => (window.start_ts as number) <= row.ts && row.ts < (window.end_ts_exclusive as number))
      ) return { chart: null, reason: "desk_chart_invalid" };
      supplyWindows.push({
        id: window.id,
        tradingDate: window.trading_date,
        startTs: window.start_ts,
        endTsExclusive: window.end_ts_exclusive,
        state: "supply_unavailable",
        reason: window.reason,
        expectedSlots: window.expected_slots,
        policyRevision: window.policy_revision,
        evidenceSha256: window.evidence_sha256,
      });
    }
  }
  const counts: Record<string, number> = {};
  if (!v.confirmed_session_counts || typeof v.confirmed_session_counts !== "object" || Array.isArray(v.confirmed_session_counts)) {
    return { chart: null, reason: "desk_chart_invalid" };
  }
  for (const [key, value] of Object.entries(v.confirmed_session_counts as Record<string, unknown>)) {
    if (!(key === "daytime" || key === "premarket" || key === "regular" || key === "after") || !integer(value)) {
      return { chart: null, reason: "desk_chart_invalid" };
    }
    counts[key] = value;
  }
  if (!integer(v.unconfirmed_count) || v.unconfirmed_count !== observedRows.filter(row => row.attribution === "unconfirmed").length) {
    return { chart: null, reason: "desk_chart_invalid" };
  }
  let forming: OverseasDeskFormingBinding | null = null;
  if (v.forming !== null) {
    if (!v.forming || typeof v.forming !== "object" || Array.isArray(v.forming) || !v.content_generation) {
      return { chart: null, reason: "desk_chart_invalid" };
    }
    const f = v.forming as Record<string, unknown>;
    const formingSession = f.session;
    const basis = f.price_basis;
    const rowIndex = f.row_index;
    const projected = integer(rowIndex) ? (v.rows as unknown[])[rowIndex] : null;
    const row = projected && typeof projected === "object" && !Array.isArray(projected)
      ? projected as Record<string, unknown>
      : null;
    if (
      !integer(rowIndex) || !integer(f.ts) || !integer(f.ts_end) || f.ts_end <= f.ts ||
      !validDate(f.trading_date) ||
      !(formingSession === "daytime" || formingSession === "premarket" || formingSession === "regular" || formingSession === "after") ||
      !integer(f.session_start_ts) || f.session_start_ts > f.ts ||
      typeof basis !== "string" || !basis.trim() || basis === "unknown" ||
      f.request_generation !== v.request_generation || f.content_generation !== v.content_generation ||
      !hash(f.calendar_generation) || !hash(f.slot_generation) ||
      typeof f.source_generation !== "string" || !f.source_generation ||
      typeof f.evidence_generation !== "string" || !f.evidence_generation ||
      !integer(f.data_as_of) || f.data_as_of < f.ts || f.data_as_of > v.as_of ||
      !integer(f.valid_until) || f.valid_until <= v.as_of || f.valid_until !== v.valid_until ||
      !row || row.state !== "forming" || row.ts !== f.ts || row.ts_end !== f.ts_end ||
      row.trading_date !== f.trading_date || row.market_session !== f.session ||
      row.price_basis !== f.price_basis
    ) {
      return { chart: null, reason: "desk_chart_invalid" };
    }
    forming = {
      rowIndex,
      ts: f.ts,
      tsEnd: f.ts_end,
      tradingDate: f.trading_date,
      session: formingSession,
      sessionStartTs: f.session_start_ts,
      priceBasis: basis,
      requestGeneration: f.request_generation as string,
      contentGeneration: f.content_generation as string,
      calendarGeneration: f.calendar_generation as string,
      slotGeneration: f.slot_generation as string,
      sourceGeneration: f.source_generation,
      evidenceGeneration: f.evidence_generation,
      dataAsOf: f.data_as_of,
      validUntil: f.valid_until,
    };
  }
  return {
    reason: v.reason,
    chart: {
      schemaVersion: 1,
      state: v.state,
      reason: v.reason,
      symbol: expected.symbol,
      exchange,
      period: expected.period,
      requestGeneration: v.request_generation,
      apiObservation: decodeChartObservation(v.api_observation),
      periodicCheck: decodePeriodicCheck(v.periodic_check),
      contentGeneration: v.content_generation,
      asOf: v.as_of,
      validUntil: v.valid_until,
      retryAt: v.retry_at,
      authority,
      dispatch: v.dispatch,
      generations: {
        calendar: generations.calendar as string | null,
        slot: generations.slot as string | null,
        source: generations.source as string | null,
        evidence: generations.evidence as string | null,
        policy: generations.policy as string | null,
      },
      rows: projectedRows,
      range,
      windows,
      observedRows,
      supplyWindows,
      confirmedSessionCounts: counts,
      unconfirmedCount: v.unconfirmed_count,
      forming,
    },
  };
}

/**
 * 데스크 기간 id → 게이트웨이 `period`. 데스크 `DESK_TIMEFRAMES`(1~240분 + D/W/M/Y)가
 * 서버 `normalizeOverseasChartPeriod` 와 **어휘가 같아** 변환이 사실상 항등이다 —
 * 여기서는 범위 밖 값만 안전한 기본으로 접는다.
 *
 * 분봉은 소문자 `m`, 일봉 계열은 대문자다 — **케이스가 곧 구분자**라 `1M` 은 월봉,
 * `1m` 은 1분봉이다. 종전에는 `1M`/`1W`/`1Y` 같은 서버 별칭이 전부 마지막 `"D"` 로
 * 접혀, 서버가 받는 값과 여기서 보내는 값의 어휘가 실제로는 같지 않았다.
 */
const OVERSEAS_LS_PERIOD_ALIASES: Record<string, string> = {
  D: "D",
  "1D": "D",
  W: "W",
  "1W": "W",
  M: "M",
  "1M": "M",
  "1MO": "M",
  Y: "Y",
  "1Y": "Y",
};

export function overseasLsChartPeriod(timeframe: string): string {
  const trimmed = timeframe.trim();
  // 소문자 `m` 분봉을 **먼저** 가른다. 여기서 걸러야 `1m` 이 아래 `1M` 별칭(월봉)에
  // 잡히지 않는다.
  const minute = /^(\d+)m$/.exec(trimmed);
  if (minute) {
    const n = Number(minute[1]);
    return n >= 1 && n <= 240 ? `${n}m` : "1m";
  }
  return OVERSEAS_LS_PERIOD_ALIASES[trimmed.toUpperCase()] ?? "D";
}

/** 분봉이면 봉 길이(초), 일봉류면 0. */
export function overseasLsChartPeriodSeconds(period: string): number {
  const minute = /^(\d+)m$/.exec(period);
  return minute ? Number(minute[1]) * 60 : 0;
}

/* ── 응답 공유 캐시 (규칙 7) ────────────────────────────────────────────
 * LS REST 는 **계정 전역 1.1초 직렬 게이트**(`ls_rest.rs` pace)를 지나고 백필·
 * 일봉 업데이터·수급·라이브 평가가 같은 예산을 나눠 쓴다. 그래서 같은
 * (종목·주기) 조회가 브라우저에서 여러 번 나가지 않게 **프라미스**를 캐싱한다.
 *
 * 값이 아니라 프라미스를 캐싱하는 것이 핵심이다 — 콜드 응답이 최악 3.3초
 * (분봉 3페이지 × 1.1초)라 그 사이 들어온 두 번째 소비자가 없으면 같은 요청이
 * 두 벌 나간다. 실패한 프라미스는 즉시 버려 다음 시도가 다시 나가게 한다.
 *
 * 여기(공용 fetcher)에 두는 이유: 신규 데스크(`desk/live/us.ts`)는 자체 캐시가
 * 있지만 구 미장 페이지에는 **클라이언트 캐시가 하나도 없었다**. 캐시를 페이지
 * 쪽에 또 만들면 두 화면이 각자 홉을 쓰므로, 두 소비자가 실제로 공유하는 이
 * 지점에 둔다. TTL 은 게이트웨이 캐시(분봉 30초/일봉 5분)보다 조금 길게 잡아
 * 폴마다 최대 1홉이 되게 한다.
 */
type OverseasLsChartCacheEntry = {
  /** null 은 single-flight 진행 중. 완료 뒤 서버 절대 만료로 치환한다. */
  expiresAt: number | null;
  promise: Promise<OverseasLsChartSeries>;
  /** N15-R3-2: the resolved F; reuse is gated on its MONOTONIC deadline. */
  forming?: SessionForming | null;
};
const overseasLsChartCache = new Map<string, OverseasLsChartCacheEntry>();
const OVERSEAS_LS_CHART_MINUTE_TTL_MS = 45_000;
const OVERSEAS_LS_CHART_DAILY_TTL_MS = 300_000;
/** 종목·주기 조합이 늘어도 맵이 무한히 자라지 않게 한다. */
const OVERSEAS_LS_CHART_CACHE_MAX = 32;

/**
 * 한 계층의 로컬 TTL이 응답을 받은 시점부터 다시 시작하지 않게 절대 만료를
 * 계산한다. 서버 만료와 D 현재 봉의 `retry_at`도 상한으로 삼아 개장 및
 * 16:00/20:00 ET 권위 전환 경계를 넘기지 않는다. `requestedAt` 기준인 이유는
 * 느린 응답 자체가 TTL을 연장하는 것을 막기 위해서다.
 */
export function overseasChartExpiresAt(
  series: Pick<
    OverseasLsChartSeries,
    "cacheExpiresAt" | "currentBarState" | "retryAt" | "period" | "currentBarFinality"
  >,
  requestedAt: number,
  localTtl: number,
): number {
  const caps = [requestedAt + localTtl];
  if (series.cacheExpiresAt != null && Number.isFinite(series.cacheExpiresAt)) {
    caps.push(series.cacheExpiresAt);
  }
  const authorityBoundary =
    series.currentBarState === "not_expected" ||
    (series.period === "D" &&
      (series.currentBarFinality === "forming" || series.currentBarFinality === "provisional"));
  if (authorityBoundary && series.retryAt) {
    const retryAt = Date.parse(series.retryAt);
    if (Number.isFinite(retryAt)) caps.push(retryAt);
  }
  return Math.min(...caps);
}

export async function getOverseasLsChart(args: {
  symbol: string;
  /** NAS/NYS/AMS. 서버가 81/82 로 접는다(별칭마다 캐시가 갈리지 않게 서버에서 1회). */
  exchange?: string;
  /** 데스크 기간 id 또는 서버 주기 문자열. */
  period: string;
  /** 분봉은 최근 거래일 수(기본 1, 상한 5), 일봉류는 며칠 전까지(기본 1200). */
  days?: number;
  limit?: number;
  to?: string;
  includeToday?: boolean;
  view?: "desk_all_sessions_v1";
  /** N15-R3-2: opt a D request into the server forming envelope. */
  forming?: boolean;
  /**
   * UC-4: renew an expired D forming lifetime from the server's last
   * observation of the same identity (no provider call). Bypasses caches.
   */
  formingRenew?: boolean;
  validation?: "reconnect" | "session_transition" | "periodic";
}, options?: ApiRequestOptions): Promise<OverseasLsChartSeries> {
  const period = overseasLsChartPeriod(args.period);
  // 캐시 키에 days/limit 를 넣는다 — 같은 (종목·주기)라도 조회 폭이 다르면 다른
  // 응답이다. 두 소비자가 같은 폭을 쓰면 자동으로 같은 엔트리를 공유한다.
  const key = [
    normalizeOverseasSymbol(args.symbol),
    args.exchange ?? "",
    period,
    args.days ?? "",
    args.limit ?? "",
    args.to ?? "",
    args.includeToday == null ? "" : args.includeToday ? "t1" : "t0",
    args.view ?? "legacy",
    // Contract version in the key: rollback/roll-forward never reuses F.
    args.forming && period === "D" ? `forming:${SESSION_FORMING_CONTRACT}` : "",
  ].join("|");
  const localTtl =
    overseasLsChartPeriodSeconds(period) > 0
      ? OVERSEAS_LS_CHART_MINUTE_TTL_MS
      : OVERSEAS_LS_CHART_DAILY_TTL_MS;
  const now = Date.now();
  const cached = overseasLsChartCache.get(key);
  if (
    !args.validation && !args.formingRenew && cached &&
    (cached.expiresAt == null || now < cached.expiresAt) &&
    sessionFormingCacheUsable(cached.forming)
  ) {
    return cached.promise;
  }
  // An expired F entry is purged, never re-served (even after a wall-clock rewind).
  if (cached && !sessionFormingCacheUsable(cached.forming)) overseasLsChartCache.delete(key);
  const restorePrior = () => {
    if (overseasLsChartCache.get(key)?.promise !== promise) return;
    if (cached && sessionFormingCacheUsable(cached.forming)) overseasLsChartCache.set(key, cached);
    else overseasLsChartCache.delete(key);
  };
  const promise = fetchOverseasLsChart(args, options)
    .then((series) => {
      // **오늘 봉만 실패한 응답은 붙잡아 두지 않는다.** 그대로 45초/300초를 물고
      // 있으면 오늘 봉이 빠진 반쪽 차트가 그 시간만큼 굳는다(게이트웨이도 같은
      // 이유로 이 경우 TTL 을 5분으로 줄인다). 실패한 프라미스를 즉시 버리는 것과
      // 같은 규율이다.
      const check = series.deskChart?.periodicCheck;
      const periodicFailed = args.validation === "periodic" && (
        overseasLsChartPeriodSeconds(period) > 0
          ? !check || ["skipped", "prefix_not_connected", "error"].includes(check.state)
          : ["chart_validation_budget_exhausted", "api_error", "pagination_incomplete",
              "parsing_failed", "session_start_not_reached"].includes(series.sessionForming?.reason ?? "")
      );
      if (series.liveError || series.currentBarState === "missing_retryable" || periodicFailed) {
        restorePrior();
      } else {
        const entry = overseasLsChartCache.get(key);
        if (entry?.promise === promise) {
          entry.expiresAt = overseasChartExpiresAt(series, now, localTtl);
          entry.forming = series.sessionForming;
        }
      }
      return series;
    })
    .catch((error) => {
      restorePrior();
      throw error;
    });
  overseasLsChartCache.set(key, { expiresAt: null, promise });
  if (overseasLsChartCache.size > OVERSEAS_LS_CHART_CACHE_MAX) {
    // Map 은 삽입 순서를 보존한다 — 가장 오래된 항목부터 버린다.
    const oldest = overseasLsChartCache.keys().next();
    if (!oldest.done && oldest.value !== key) {
      overseasLsChartCache.delete(oldest.value);
    }
  }
  return promise;
}

async function fetchOverseasLsChart(args: {
  symbol: string;
  exchange?: string;
  period: string;
  days?: number;
  limit?: number;
  to?: string;
  includeToday?: boolean;
  view?: "desk_all_sessions_v1";
  forming?: boolean;
  formingRenew?: boolean;
  validation?: "reconnect" | "session_transition" | "periodic";
}, options?: ApiRequestOptions): Promise<OverseasLsChartSeries> {
  const symbol = normalizeOverseasSymbol(args.symbol);
  const period = overseasLsChartPeriod(args.period);
  const periodSeconds = overseasLsChartPeriodSeconds(period);
  const params = new URLSearchParams({ period });
  if (args.exchange) {
    params.set("exchange", args.exchange);
  }
  if (args.days && args.days > 0) {
    params.set("days", String(args.days));
  }
  if (args.limit && args.limit > 0) {
    params.set("limit", String(args.limit));
  }
  if (args.to) {
    params.set("to", args.to);
  }
  if (args.includeToday != null) {
    params.set("include_today", args.includeToday ? "true" : "false");
  }
  if (args.view) {
    params.set("view", args.view);
    params.set("session", "all");
  }
  if (args.validation) params.set("validation", args.validation);
  const formingRequested = args.forming === true && period === "D" && !args.view;
  if (formingRequested) {
    // UC-4 renewal never carries a validation intent (it spends no budget).
    params.set(
      "forming",
      args.formingRenew && !args.validation ? SESSION_FORMING_RENEW_REQUEST : SESSION_FORMING_REQUEST,
    );
  }
  // Monotonic request start: the whole duration is subtracted from the F lifetime.
  const requestStartMono = sessionFormingNow();
  const response = await apiGetIntraday<OverseasLsChartRawResponse>(
    `/api/markets/overseas/candles/${encodeURIComponent(symbol)}?${params.toString()}`,
    {symbol,market:"US",source_period:period},
    options,
  );
  // 봉 라벨 규약은 **서버가 선언한 값**으로만 정한다. 여기서 "LS 는 끝 라벨이니
  // 한 주기 빼자"고 다시 계산하면, 이미 코어엔진이 되돌려 놓은 값을 한 번 더 빼서
  // 전 분봉이 한 주기 앞으로 밀린다(개장 물량이 프리마켓 탭으로, 애프터 첫 봉이
  // 정규장 종가로 — 실측 재현). 규약 변환 지점은 코어엔진 한 곳뿐이다.
  const barLabeling = normalizeBarLabeling(response?.bar_labeling);
  // 구 서버 호환: 분봉인데 서버가 시작 라벨을 주장하지 않으면 그때만 되돌린다.
  const shiftBack = periodSeconds > 0 && barLabeling !== "interval_start";
  const labelingNote = !shiftBack
    ? ""
    : barLabeling === "interval_end"
      ? "구 서버(구간 끝 라벨) — 클라이언트가 한 주기 되돌려 그림"
      : "서버가 봉 라벨 규약(bar_labeling)을 밝히지 않음 — 구 서버로 보고 한 주기 되돌림";
  const bars: OverseasLsChartBar[] = [];
  for (const raw of response?.candles ?? []) {
    const labelTs = toNumber(raw.ts);
    const close = toNumber(raw.c);
    // 시각이 없거나 종가가 0 인 행은 버린다 — 값을 지어내 메우지 않는다.
    if (!(labelTs > 0) || !(close > 0)) {
      continue;
    }
    const startTs = shiftBack ? labelTs - periodSeconds : labelTs;
    // 구간 끝은 서버가 실어 준 `ts_end` 가 1순위다(자체 계산으로 규약을 주장하지
    // 않는다). 없으면 주기로 채우고, 일봉 계열(주기 0)은 시작과 같다.
    const rawEndTs = toNumber(raw.ts_end);
    const endTs =
      rawEndTs > 0 ? rawEndTs : periodSeconds > 0 ? startTs + periodSeconds : startTs;
    const open = toNumber(raw.o);
    const high = toNumber(raw.h);
    const low = toNumber(raw.l);
    bars.push({
      startTs,
      endTs,
      localDate: String(raw.local_date ?? ""),
      localTime: String(raw.local_time ?? ""),
      localTimeEnd: String(raw.local_time_end ?? ""),
      tradingDate: String(raw.trading_date ?? ""),
      serverSession: String(raw.session ?? ""),
      open: open > 0 ? open : close,
      high: high > 0 ? high : close,
      low: low > 0 ? low : close,
      close,
      volume: toNumber(raw.v),
      amount: toNumber(raw.amount),
      origin: String(raw.origin ?? ""),
      finality: raw.finality === "forming" ? "forming" : raw.finality === "final" ? "final" : undefined,
      captureCoverage:
        raw.capture_coverage === "complete" || raw.capture_coverage === "partial"
          ? raw.capture_coverage
          : undefined,
    });
  }
  bars.sort((left, right) => left.startTs - right.startTs);
  const decodedDesk = decodeDeskChart(response?.desk_chart, bars, {
    symbol,
    exchange: args.exchange,
    period,
    days: args.days,
    limit: args.limit,
    to: args.to,
    includeToday: args.includeToday,
  });
  return {
    symbol: String(response?.symbol ?? symbol),
    exchange: String(response?.exchange ?? args.exchange ?? ""),
    exchcd: String(response?.exchcd ?? ""),
    period: String(response?.period ?? period),
    periodSeconds,
    persistenceCoverage: decodePersistenceCoverage(response?.persistence_coverage, {
      asset: "equity_us", market: "us", venue: "regular", symbol, timeframe: period,
      market_timezone: "America/New_York",
    }),
    minute: periodSeconds > 0,
    bars,
    sessionCounts: response?.session_counts ?? {},
    sessionNote: String(response?.session_note ?? ""),
    sessionExact: response?.session_exact === true,
    barLabeling,
    barLabelingNote: String(response?.bar_labeling_note ?? ""),
    labelingNote,
    marketHoursNote: String(response?.market_hours_note ?? ""),
    daytimeWindowSource: response?.daytime_window_source ?? null,
    nowSession: response?.now_session ?? null,
    timezone: String(response?.timezone ?? ""),
    totalCount: toNumber(response?.total_count),
    truncated: response?.truncated === true,
    truncatedReason: String(response?.truncated_reason ?? ""),
    stale: response?.stale === true,
    error: String(response?.error ?? ""),
    liveError: String(response?.live_error ?? ""),
    emptyReason: String(response?.empty_reason ?? ""),
    // 게이트웨이는 스토어를 안 썼을 때 **빈 객체**를 보낸다(null 이 아니다).
    // `from` 이 비어 있으면 커버리지가 없다는 뜻이므로 null 로 접는다.
    storeCoverage: response?.store_coverage?.from
      ? {
          from: String(response.store_coverage.from ?? ""),
          to: String(response.store_coverage.to ?? ""),
          note: String(response.store_coverage.note ?? ""),
        }
      : null,
    provenanceKind: String(response?.provenance?.kind ?? ""),
    // 코어엔진이 보고하지 않으면 키 자체가 없다 — 0 으로 채우면 "스토어가 비었다"는
    // 거짓 근거가 된다(게이트웨이 `provenance.reported` 주석과 같은 규율).
    storeRows:
      typeof response?.store_rows === "number" ? response.store_rows : null,
    liveRows: typeof response?.live_rows === "number" ? response.live_rows : null,
    currentBarState:
      response?.current_bar_state === "present" ||
      response?.current_bar_state === "not_expected" ||
      response?.current_bar_state === "seeded"
        ? response.current_bar_state
        : "missing_retryable",
    currentBarTs:
      typeof response?.current_bar_ts === "number" ? response.current_bar_ts : null,
    expectedBucket: response?.expected_bucket == null ? null : String(response.expected_bucket),
    stateAsOf: response?.state_as_of == null ? null : String(response.state_as_of),
    retryAt: response?.retry_at == null ? null : String(response.retry_at),
    currentBarSource:
      response?.current_bar_source == null ? null : String(response.current_bar_source),
    tradingDate: response?.trading_date == null ? null : String(response.trading_date),
    expectedSourceAxis:
      response?.expected_source_axis == null ? null : String(response.expected_source_axis),
    liveLegOutcome:
      response?.live_leg_outcome === "bars" ||
      response?.live_leg_outcome === "no_row" ||
      response?.live_leg_outcome === "skipped" ||
      response?.live_leg_outcome === "error"
        ? response.live_leg_outcome
        : "error",
    liveLegRows:
      typeof response?.live_leg_rows === "number" ? response.live_leg_rows : 0,
    skippedReason:
      response?.skipped_reason == null ? null : String(response.skipped_reason),
    providerErrorClass:
      response?.provider_error_class == null ? null : String(response.provider_error_class),
    providerErrorMessage:
      response?.provider_error_message == null ? null : String(response.provider_error_message),
    currentBarFinality:
      response?.current_bar_finality === "forming" ||
      response?.current_bar_finality === "provisional" ||
      response?.current_bar_finality === "final"
        ? response.current_bar_finality
        : null,
    providerFinality:
      response?.provider_finality === "forming" ||
      response?.provider_finality === "provisional" ||
      response?.provider_finality === "final" ||
      response?.provider_finality === "unknown"
        ? response.provider_finality
        : "unknown",
    providerCapturedAt:
      response?.provider_captured_at == null ? null : String(response.provider_captured_at),
    periodSeed:
      response?.period_seed && typeof response.period_seed === "object"
        ? {
            schemaVersion: Number(response.period_seed.schema_version ?? 0),
            period: String(response.period_seed.period ?? ""),
            state: String(response.period_seed.state ?? ""),
            reason: response.period_seed.reason == null ? null : String(response.period_seed.reason),
            source: response.period_seed.source == null ? null : String(response.period_seed.source),
            providerFinality:
              response.period_seed.provider_finality === "forming" ||
              response.period_seed.provider_finality === "provisional" ||
              response.period_seed.provider_finality === "final" ||
              response.period_seed.provider_finality === "unknown"
                ? response.period_seed.provider_finality
                : "unknown",
          }
        : null,
    currentBarCaptureCoverage:
      response?.current_bar_capture_coverage === "complete" ||
      response?.current_bar_capture_coverage === "partial"
        ? response.current_bar_capture_coverage
        : null,
    cacheExpiresAt:
      typeof response?.cache?.expires_at === "number" && response.cache.expires_at > 0
        ? response.cache.expires_at * 1000
        : null,
    syncedAt: Date.now(),
    intradayEvidence: response.intradayEvidence,
    deskChart: decodedDesk.chart,
    deskChartReason: decodedDesk.reason,
    sessionForming: decodeSessionForming(response?.session_forming, {
      requested: formingRequested,
      symbol,
      requestStartMono,
      receivedMono: sessionFormingNow(),
    }),
  };
}

/* ── 구 미장 페이지 상세 차트 어댑터 ────────────────────────────────────
 * 화면 계약(`OverseasIntradaySeries`)은 **그대로 두고** 소스만 KIS → LS 로
 * 바꾼다. 소비자(캔들/거래량/RSI 패널, 기술지표 10종, 줌, 모바일 패널)는 한 줄도
 * 바뀌지 않는다 — 경계는 이 어댑터 하나다.
 *
 * ── 눈에 보이는 이동이 생긴다(의도된 것) ────────────────────────────────
 * KIS 분봉 라벨은 구간의 **끝**, LS(코어엔진 정규화 후)는 구간의 **시작**이다.
 * 그래서 같은 3분봉이 종전보다 한 주기 왼쪽에 찍힌다. 이쪽이 옳은 방향인 근거:
 *  · 실측 대조에서 `LS[t] ≡ KIS(BAQ)[t+180]` 이었다(겹침 86봉 중 종가 83 일치).
 *  · 시작 라벨로 봐야 개장 물량(실측 108,233)이 09:30 정규장 **첫** 봉에,
 *    마감 크로스(161,407)가 15:57 정규장 **마지막** 봉에 떨어진다.
 * 규약 변환 지점은 코어엔진 한 곳뿐이고, 이 파일은 응답의 `bar_labeling` 선언을
 * 읽기만 한다(위 `getOverseasLsChart` 주석).
 *
 * ── 세션(규칙 11/13) ────────────────────────────────────────────────────
 * 구 페이지에는 세션 탭이 없다. 그래서 **세션 필터를 걸지 않고 전 세션 통짜**로
 * 그린다. 그것이 규칙 13 준수다 — 프리/애프터 구간이 세션 전환 때문에 사라지지
 * 않는다. 거래소도 세션-aware 코드(BAQ/BAY/BAA)가 아니라 종목 상장 거래소
 * (NAS/NYS/AMS) 고정이다: 세션이 바뀔 때마다 EXCD 가 갈리면 (a) 재조회가 걸려
 * 이미 그려진 주간거래 봉이 사라지고(규칙 13 위반), (b) BAQ 는 서버
 * `normalize_exchcd` 에서 미매칭 → 82(나스닥)로 접혀 AMEX 종목이 주간거래
 * 구간에만 다른 캐시 키를 만든다.
 */

/** LS 봉 → 구 페이지 계약. **시각 계산이 한 줄도 없다**(서버가 이미 준다). */
export function lsChartToIntradayPoints(
  bars: OverseasLsChartBar[],
): OverseasIntradayPoint[] {
  return bars.map((bar) => ({
    // `startTs` 는 구간 **시작** 초 epoch(서버가 `bar_labeling` 으로 선언한 규약).
    timestamp: bar.startTs * 1000,
    date: bar.localDate,
    // 일봉 계열은 빈 문자열이다 — `formatDetailChartDate` 가 그걸 보고 날짜만
    // 찍는다. 종전 KIS 경로가 "120000" 센티널로 하던 역할을 사실 그대로 대신한다.
    time: bar.localTime,
    open: bar.open,
    high: bar.high,
    low: bar.low,
    close: bar.close,
    volume: bar.volume,
    turnover: bar.amount,
  }));
}

export async function getOverseasChartSeries(args: {
  symbol: string;
  /**
   * 종목 상장 거래소 `NAS`/`NYS`/`AMS`. **세션-aware 코드(BAQ/BAY/BAA)를 넘기지
   * 말 것** — 위 섹션 주석의 (a)(b) 두 가지가 그대로 재발한다.
   */
  exchange: string;
  timeframe: OverseasChartTimeframe;
}): Promise<OverseasIntradaySeries | null> {
  const period = overseasLsChartPeriod(args.timeframe);
  const minute = overseasLsChartPeriodSeconds(period) > 0;
  let series: OverseasLsChartSeries;
  try {
    series = await getOverseasLsChart({
      symbol: args.symbol,
      exchange: args.exchange,
      period,
      // **조회 폭을 싣지 않는다 — 어느 주기에서도.**
      //
      // `days` 미지정 = "요청자가 폭을 지정하지 않았다"이고, 그 뜻은 이제 한 곳
      // (코어엔진)에만 있다. 프론트가 숫자를 고르면 그 숫자가 곧 깊이 상한이 된다.
      //
      // · 분봉: 종전부터 미지정. 코어엔진 `default_minute_days` 가 주기별로 잡는다
      //   (1/3/5분 1일 … 60분 20일, 120분 40일, 240분 90일). 종전에 여기서
      //   `days: 1` 을 하드코딩해 240분봉이 **6봉**으로 붕괴했다(실측).
      // · 일봉 계열(D/W/M/Y): 미지정이면 코어엔진이 (a) **스토어를 전량** 읽고
      //   (`daily_windows` 의 `store_floor = None`), (b) 스토어 미스일 때만
      //   `daily_default_back` 으로 LS 를 친다(D 1,448 / W 3,500 / M 15,200 /
      //   Y 20,000일). 종전에 여기서 W 3500·M 7300·Y 14600 을 실어 보낸 것이
      //   그 규약을 막고 **디스크 읽기에도 창을 걸었다** — 실측 `us/W/AAPL.csv`
      //   821행(2011-01-07~) 중 3,500일 하한(2017-01-09)을 넘긴 504행만 화면에
      //   나가고 317행(약 6년)이 탈락했다. 응답은 `store_coverage.from=20110107`
      //   이라고 말하면서 `count=504` 를 주는 자기모순 상태였다.
      //
      // LS 콜은 늘지 않는다: `daily_max_pages(period, None)` 이 D 2장 / W·M·Y
      // 1장으로, 폭을 명시했을 때와 같다.
    });
  } catch {
    // 네트워크/HTTP 실패. 호출부가 "가져오지 못했습니다"를 띄운다.
    return null;
  }

  const notes: string[] = [];
  if (series.stale) notes.push("스테일 캐시 응답");
  if (series.error) notes.push(series.error);
  // 일봉은 **오늘 봉만 실패**한 경우다. 분봉은 과거 provider가 요청 범위를 확보하지
  // 못한 경우도 같은 호환 필드로 오므로 "오늘"이라고 좁혀 말하지 않는다.
  if (series.liveError) {
    notes.push(
      series.minute
        ? `분봉 LS 조회 실패: ${series.liveError}`
        : `오늘 봉 조회 실패: ${series.liveError}`,
    );
  }
  // 페이지 상한 또는 완료 거래일 공백으로 요청 범위가 불완전하다. 서버의 정확한
  // 사유를 우선하고, 구 서버처럼 사유가 없을 때만 호환 문구를 쓴다.
  if (series.truncated) {
    notes.push(series.truncatedReason || "페이지 상한에 걸려 앞 구간이 잘렸습니다");
  }
  if (series.labelingNote) notes.push(series.labelingNote);
  // LS 헤더 `e_time` 은 실측 ET 18:00 인데 애프터 창은 20:00 까지다. 이 페이지는
  // 하루치를 통짜로 그리므로 그 공백이 실제로 보인다 — 사유를 안 적으면 사용자가
  // 결측/피드 장애로 읽는다. 일봉 계열에는 그런 공백이 없어 붙이지 않는다.
  if (minute && series.marketHoursNote) notes.push(series.marketHoursNote);

  const points = lsChartToIntradayPoints(series.bars);
  const emptyReason = series.emptyReason;

  // 조회 자체가 실패한 것이면 "데이터 없음"이 아니다 — 호출부가 오류로 다루게
  // null 을 돌려 준다. 봉이 0이지만 실패가 아니면(휴장 등) 빈 계열 + 사유다.
  if (points.length === 0 && series.error) {
    return null;
  }

  return {
    syncedAt: series.syncedAt,
    points,
    source: "LS",
    ...(notes.length > 0 ? { sourceNote: notes.join(" · ") } : {}),
    ...(emptyReason ? { emptyReason } : {}),
  };
}

/* ── 미장 세션별 당일 추세(트렌드 레코더) ───────────────────────────────
 * `lib/api/trend-recorder.ts` 의 `RecordedTrendSession` 은 국장 3세션
 * (integrated/regular/nxt)만 정의한다. 미장 세션 토큰(daytime/premarket/after)은
 * 그 유니온에 없고, 게이트웨이는 **미장 요청에 한해** 다른 어휘를 받는다
 * (`normalizeTrendSession` 이 `ussession.Parse` 로 흡수 — 저장 경로도
 *  `.../{symbol}/sessions/{session}/{date}.json` 로 갈린다).
 * 두 어휘를 한 유니온에 섞으면 국장 호출부에서 미장 토큰이 통과해 버리므로
 * 미장 전용 클라이언트를 여기 따로 둔다.
 */
export type OverseasTrendSession = "daytime" | "premarket" | "regular" | "after";

export interface OverseasTrendTodaySeries {
  symbol: string;
  points: { timestamp: number; price: number }[];
}

export interface OverseasTrendToday {
  /** 서버가 정한 거래일(YYYY-MM-DD). 클라이언트 시계로 자정을 판정하지 않는다. */
  date: string;
  session: string;
  series: OverseasTrendTodaySeries[];
}

export async function getOverseasTrendToday(args: {
  /** 생략하면 세션 미분리 레거시 계열(구 데스크가 읽는 그 파일). */
  session?: OverseasTrendSession;
  symbols: string[];
  /** 종목당 최근 N점. 생략하면 전량(종목당 최대 2000점 — 미장 전량이 1.2MB 였다). */
  points?: number;
}): Promise<OverseasTrendToday> {
  const symbols = [
    ...new Set(args.symbols.map(normalizeOverseasSymbol).filter(Boolean)),
  ];
  const params = new URLSearchParams({ market: "overseas" });
  if (args.session) {
    params.set("session", args.session);
  }
  if (symbols.length > 0) {
    params.set("symbols", symbols.join(","));
  }
  if (args.points && args.points > 0) {
    params.set("points", String(args.points));
  }
  const response = await apiGet<{
    data?: {
      date?: string;
      session?: string;
      series?: { symbol?: string; points?: { timestamp?: number; price?: number }[] }[];
    };
  }>(`/api/markets/trends/today?${params.toString()}`);
  const data = response?.data;
  return {
    date: String(data?.date ?? ""),
    session: String(data?.session ?? ""),
    series: (data?.series ?? []).map((item) => ({
      symbol: normalizeOverseasSymbol(String(item.symbol ?? "")),
      points: (item.points ?? []).map((point) => ({
        timestamp: toNumber(point.timestamp),
        price: toNumber(point.price),
      })),
    })),
  };
}

export async function getOverseasBuyableInfo(
  symbol: string,
  orderExchange: string,
  orderPrice: number,
  mode?: string,
  session?: "daytime" | "pre" | "regular" | "after",
): Promise<OverseasBuyableInfo | null> {
  const params = new URLSearchParams({
    ITEM_CD: symbol,
    OVRS_EXCG_CD: orderExchange,
    OVRS_ORD_UNPR: orderPrice.toFixed(4),
  });
  if (mode) {
    params.set("mode", mode);
  }
  if (session) {
    params.set("session", session);
  }
  const response = await apiGet<OverseasKisEnvelope>(
    `/api/overseas-stock/account/inquire-psamount?${params.toString()}`,
  );
  if (response?.rt_cd !== "0" || !response?.output) {
    return null;
  }
  const output = response.output as Record<string, unknown>;
  return {
    currency: String(output.tr_crcy_cd ?? "USD"),
    orderableAmount: toNumber(output.ovrs_ord_psbl_amt),
    maxOrderQty: toNumber(output.max_ord_psbl_qty || output.ord_psbl_qty),
    afterHoursOrderableAmount: toNumber(output.echm_af_ord_psbl_amt),
    afterHoursOrderableQty: toNumber(output.echm_af_ord_psbl_qty),
    exchangeRate: toNumber(output.exrt),
  };
}

export async function getOverseasOrderbookSnapshot(
  symbol: string,
  mode?: string,
  exchange = "NAS",
  options?: ApiRequestOptions,
): Promise<OverseasOrderbookSnapshot | null> {
  void mode;
  void exchange;
  const normalizedSymbol = normalizeOverseasSymbol(symbol);
  try {
    const response = await getLsRealtimeOrderbook([normalizedSymbol], undefined, options);
    const snapshot = (response.orderbooks ?? []).find(
      (item) =>
        normalizeOverseasSymbol(item.stock_code ?? "") === normalizedSymbol,
    );
    if (!snapshot?.present) {
      return null;
    }
    const askPrices = snapshot.ask_prices ?? [];
    const askVolumes = snapshot.ask_volumes ?? [];
    const bidPrices = snapshot.bid_prices ?? [];
    const bidVolumes = snapshot.bid_volumes ?? [];
    const levels: OverseasOrderbookLevel[] = Array.from(
      { length: 10 },
      (_, index) => ({
        bidPrice: toNumber(bidPrices[index]),
        bidQty: toNumber(bidVolumes[index]),
        askPrice: toNumber(askPrices[index]),
        askQty: toNumber(askVolumes[index]),
      }),
    ).filter((level) => level.bidPrice > 0 || level.askPrice > 0);

    // 현지 벽시계는 **미장 존일 때만** 옮긴다. `tz` 가 없거나 서울이면 이 값으로
    // ET 세션을 판정할 수 없으므로 빈 값으로 남긴다(추측해서 라벨을 만들지 않는다).
    const etClock = snapshot.tz === "America/New_York";
    return {
      symbol: normalizedSymbol,
      realtimeKey: normalizedSymbol,
      currentPrice: 0,
      open: 0,
      high: 0,
      low: 0,
      previousClose: 0,
      totalBidQty: toNumber(snapshot.total_bid_volume),
      totalAskQty: toNumber(snapshot.total_ask_volume),
      levels,
      localDate: etClock ? String(snapshot.date ?? "") : "",
      localTime: etClock ? String(snapshot.hotime ?? "") : "",
      recvTs: toNumber(snapshot.recv_ts),
    };
  } catch (error) {
    if (options?.signal?.aborted) throw error;
    return null;
  }
}

export async function getOverseasBalanceSummary(
  orderExchange: string,
  currency = "USD",
  mode?: string,
  session?: string,
): Promise<OverseasBalanceSummary | null> {
  const params = new URLSearchParams({
    OVRS_EXCG_CD: orderExchange,
    TR_CRCY_CD: currency,
  });
  if (mode) {
    params.set("mode", mode);
  }
  if (session) {
    params.set("session", session);
  }
  const response = await apiGetSharedExecution<OverseasKisEnvelope>(
    `/api/overseas-stock/account/inquire-balance?${params.toString()}`,
    8_000,
  );
  if (response?.rt_cd !== "0") {
    return null;
  }
  const output1 = Array.isArray(response?.output1) ? response.output1 : [];
  const output2 = (response?.output2 ?? {}) as Record<string, unknown>;
  return {
    holdings: output1.map((item: Record<string, unknown>) => ({
      symbol: String(item.ovrs_pdno ?? ""),
      quantity: toNumber(item.ovrs_cblc_qty),
      orderableQty: toNumber(item.ord_psbl_qty),
      avgPrice: toNumber(item.pchs_avg_pric),
      currentPrice: toNumber(item.now_pric2),
      evalAmount: toNumber(item.ovrs_stck_evlu_amt),
      profitLoss: toNumber(item.frcr_evlu_pfls_amt),
      profitRate: toNumber(item.evlu_pfls_rt),
      exchange: String(item.ovrs_excg_cd ?? orderExchange),
      currency: String(item.tr_crcy_cd ?? currency),
    })),
    totalProfitLoss: toNumber(output2.tot_evlu_pfls_amt),
    totalProfitRate: toNumber(output2.tot_pftrt),
    realizedProfitLoss: toNumber(
      output2.ovrs_rlzt_pfls_amt2 || output2.ovrs_rlzt_pfls_amt,
    ),
    totalBuyAmount: toNumber(
      output2.frcr_buy_amt_smtl2 || output2.frcr_buy_amt_smtl1,
    ),
  };
}

function formatTodayYmd() {
  return formatKstYmd();
}

function isModeUnsupportedMessage(message: string) {
  return message.includes("모의투자 TR 이 아닙니다");
}

// KIS 리스트형 엔드포인트 공통 패턴: try/catch + output 배열 row-map + supported
// 플래그 봉투. 실패 시 모의투자 미지원 TR 메시지면 supported=false 로 강등한다.
// (단일 output 객체를 다루거나 성공 시 rt_cd 를 별도 처리하는 엔드포인트
//  — getOverseasSearchInfo — 는 이 헬퍼를 쓰지 않는다.)
async function fetchKisListEnvelope<Row>(
  path: string,
  params: URLSearchParams,
  errorFallback: string,
  mapRow: (item: Record<string, unknown>) => Row,
  sharedExecutionRead = false,
): Promise<{ supported: boolean; rows: Row[]; message: string }> {
  try {
    const requestPath = `${path}?${params.toString()}`;
    const response = sharedExecutionRead
      ? await apiGetSharedExecution<OverseasKisEnvelope>(requestPath, 8_000)
      : await apiGet<OverseasKisEnvelope>(requestPath);
    const output = Array.isArray(response?.output) ? response.output : [];
    return {
      supported: true,
      rows: output.map((item: Record<string, unknown>) => mapRow(item)),
      message: String(response?.msg1 ?? ""),
    };
  } catch (error) {
    const message = error instanceof Error ? error.message : errorFallback;
    return {
      supported: !isModeUnsupportedMessage(message),
      rows: [],
      message,
    };
  }
}

export async function getOverseasSearchInfo(
  productTypeCode: string,
  symbol: string,
  mode?: string,
): Promise<OverseasSearchInfoResult> {
  const params = new URLSearchParams({
    PRDT_TYPE_CD: productTypeCode,
    PDNO: symbol,
  });
  if (mode) {
    params.set("mode", mode);
  }
  try {
    const response = await apiGet<OverseasKisEnvelope>(
      `/api/overseas-stock/quote/search-info?${params.toString()}`,
    );
    const output = (response?.output ?? null) as Record<string, unknown> | null;
    if (response?.rt_cd !== "0" || !output) {
      return {
        supported: true,
        info: null,
        message: String(
          response?.msg1 ?? "해외 상품 기본정보를 불러오지 못했습니다.",
        ),
      };
    }
    return {
      supported: true,
      info: {
        symbol,
        name: String(output.prdt_name ?? ""),
        englishName: String(output.prdt_eng_name ?? ""),
        countryName: String(output.natn_name ?? ""),
        marketName: String(output.tr_mket_name ?? ""),
        exchangeCode: String(output.ovrs_excg_cd ?? ""),
        currency: String(output.tr_crcy_cd ?? "USD"),
        productTypeCode: String(
          output.prdt_type_cd_2 ?? output.std_pdno ?? productTypeCode,
        ),
        orderUnit: toNumber(output.buy_unit_qty || output.sll_unit_qty),
        listedShares: toNumber(output.lstg_stck_num),
        listingYn: String(output.lstg_yn ?? "").toUpperCase() === "Y",
        daytimeTradingSupported:
          String(output.dtm_tr_psbl_yn ?? "").toUpperCase() === "Y",
        fractionalTradingSupported:
          String(output.mint_dcpt_trad_psbl_yn ?? "").toUpperCase() === "Y",
        integerTradingSupported:
          String(output.mint_fnum_trad_psbl_yn ?? "").toUpperCase() === "Y",
        currentPrice: toNumber(output.ovrs_now_pric1),
        lastReceivedAt: String(output.last_rcvg_dtime ?? ""),
      },
      message: String(response?.msg1 ?? ""),
    };
  } catch (error) {
    const message =
      error instanceof Error ? error.message : "해외 상품 기본정보 조회 오류";
    return {
      supported: !isModeUnsupportedMessage(message),
      info: null,
      message,
    };
  }
}

interface LsOverseasSymbolSearchItem {
  symbol?: string;
  code?: string;
  name?: string;
  korean_name?: string;
  english_name?: string;
  exchange?: string;
  sector?: string;
  industry?: string;
}

interface LsOverseasSymbolSearchResponse {
  items?: LsOverseasSymbolSearchItem[];
}

function rankOverseasSearchCandidate(
  entry: OverseasWatchlistEntry,
  keyword: string,
) {
  const lowerKeyword = keyword.toLowerCase();
  const symbol = entry.symbol.toLowerCase();
  const name = entry.name.toLowerCase();
  if (symbol === lowerKeyword) {
    return 0;
  }
  if (name === lowerKeyword) {
    return 1;
  }
  if (symbol.startsWith(lowerKeyword)) {
    return 2;
  }
  if (name.startsWith(lowerKeyword)) {
    return 3;
  }
  if (symbol.includes(lowerKeyword)) {
    return 4;
  }
  if (name.includes(lowerKeyword)) {
    return 5;
  }
  return 6;
}

export async function searchOverseasWatchlistEntries(
  query: string,
  mode?: string,
): Promise<OverseasWatchlistEntry[]> {
  const keyword = query.trim();
  const lowerKeyword = keyword.toLowerCase();
  const deduped = new Map<string, OverseasWatchlistEntry>();

  const addEntry = (entry: OverseasWatchlistEntry | null | undefined) => {
    if (!entry) {
      return;
    }
    deduped.set(entry.symbol, entry);
  };

  if (keyword) {
    try {
      const params = new URLSearchParams({
        q: keyword,
        limit: "30",
        exchange: "all",
      });
      if (mode) {
        params.set("mode", mode);
      }
      const response = await apiGet<LsOverseasSymbolSearchResponse>(
        `/api/symbols/overseas/search?${params.toString()}`,
      );
      for (const item of response.items ?? []) {
        const symbol = item.symbol ?? item.code ?? "";
        if (!symbol.trim()) {
          continue;
        }
        addEntry(
          createOverseasWatchlistEntry({
            symbol,
            name: item.name || item.korean_name || item.english_name || symbol,
            exchange: item.exchange,
            sector: item.sector || item.industry,
          }),
        );
      }
    } catch {
      // Keep the local seed universe usable when LS is temporarily unavailable.
    }
  }

  const curatedMatches = DEFAULT_OVERSEAS_WATCHLIST_ENTRIES.filter((entry) => {
    if (!keyword) {
      return true;
    }
    return (
      entry.symbol.toLowerCase().includes(lowerKeyword) ||
      entry.name.toLowerCase().includes(lowerKeyword) ||
      entry.sector.toLowerCase().includes(lowerKeyword)
    );
  });
  for (const entry of curatedMatches) {
    addEntry(entry);
  }

  return [...deduped.values()].sort((left, right) => {
    const scoreDiff =
      rankOverseasSearchCandidate(left, keyword) -
      rankOverseasSearchCandidate(right, keyword);
    if (scoreDiff !== 0) {
      return scoreDiff;
    }
    return left.symbol.localeCompare(right.symbol, "en");
  });
}

export async function getOverseasHolidayCalendar(
  tradeDateYmd: string,
  mode?: string,
): Promise<OverseasHolidayCalendarResult> {
  const params = new URLSearchParams({
    TRAD_DT: tradeDateYmd,
  });
  if (mode) {
    params.set("mode", mode);
  }
  const { supported, rows, message } = await fetchKisListEnvelope(
    "/api/overseas-stock/quote/countries-holiday",
    params,
    "해외 결제일자 조회 오류",
    (item): OverseasHolidayMarket => ({
      productTypeCode: String(item.prdt_type_cd ?? ""),
      countryCode: String(item.natn_eng_abrv_cd ?? ""),
      countryName: String(item.tr_natn_name ?? ""),
      marketCode: String(item.tr_mket_cd ?? ""),
      marketName: String(item.tr_mket_name ?? ""),
      overseasSettlementDate: String(item.acpl_sttl_dt ?? ""),
      domesticSettlementDate: String(item.dmst_sttl_dt ?? ""),
    }),
  );
  return { supported, markets: rows, message };
}

export async function getOverseasBreakingNews(
  mode?: string,
): Promise<OverseasBreakingNewsResult> {
  const params = new URLSearchParams({
    FID_NEWS_OFER_ENTP_CODE: "0",
    FID_COND_SCR_DIV_CODE: "11801",
  });
  if (mode) {
    params.set("mode", mode);
  }

  const response = await apiGet<OverseasKisEnvelope>(
    `/api/overseas-stock/quote/brknews-title?${params.toString()}`,
  );
  const rows = Array.isArray(response?.output) ? response.output : [];
  return {
    headlines: rows
      .map((item: Record<string, unknown>) => ({
        id: String(item.cntt_usiq_srno ?? item.news_key ?? ""),
        time: `${String(item.data_dt ?? "")} ${String(item.data_tm ?? "").padStart(6, "0")}`.trim(),
        source: String(item.dorg ?? item.source ?? "KIS"),
        title: String(item.hts_pbnt_titl_cntt ?? item.title ?? "").trim(),
        category: String(item.class_name ?? item.news_lrdv_code ?? "").trim(),
      }))
      .filter((item: OverseasHeadlineItem) => item.title.length > 0),
    message: String(response?.msg1 ?? ""),
  };
}

export async function getOverseasPendingOrders(
  orderExchange: string,
  mode?: string,
  session?: string,
): Promise<OverseasOrderQueryResult<OverseasPendingOrder>> {
  const params = new URLSearchParams({
    OVRS_EXCG_CD: orderExchange,
    SORT_SQN: "DS",
  });
  if (mode) {
    params.set("mode", mode);
  }
  if (session) {
    params.set("session", session);
  }
  const { supported, rows, message } = await fetchKisListEnvelope(
    "/api/overseas-stock/account/inquire-nccs",
    params,
    "해외 미체결내역 조회 오류",
    (item): OverseasPendingOrder => ({
      orderNo: String(item.odno ?? ""),
      originalOrderNo: String(item.orgn_odno ?? ""),
      symbol: String(item.pdno ?? ""),
      sideCode: String(item.sll_buy_dvsn_cd ?? ""),
      sideLabel: String(item.sll_buy_dvsn_cd_name ?? item.sll_buy_dvsn_cd ?? ""),
      exchange: String(item.ovrs_excg_cd ?? orderExchange),
      currency: String(item.tr_crcy_cd ?? "USD"),
      orderedQty: toNumber(item.ft_ord_qty),
      filledQty: toNumber(item.ft_ccld_qty),
      remainingQty: toNumber(item.nccs_qty),
      orderPrice: toNumber(item.ft_ord_unpr3),
      filledPrice: toNumber(item.ft_ccld_unpr3),
      orderTime: String(item.ord_tmd ?? ""),
      rejectReason: String(item.rjct_rson ?? ""),
      afterHoursExtended:
        String(item.usa_amk_exts_rqst_yn ?? "").toUpperCase() === "Y",
    }),
    true,
  );
  return { supported, orders: rows, message };
}

export async function getOverseasReservedOrders(
  orderExchange: string,
  mode?: string,
): Promise<OverseasOrderQueryResult<OverseasReservedOrder>> {
  const today = formatTodayYmd();
  const params = new URLSearchParams({
    INQR_STRT_DT: today,
    INQR_END_DT: today,
    INQR_DVSN_CD: "00",
    OVRS_EXCG_CD: orderExchange,
  });
  if (mode) {
    params.set("mode", mode);
  }
  const { supported, rows, message } = await fetchKisListEnvelope(
    "/api/overseas-stock/account/order-resv-list",
    params,
    "해외 예약주문 조회 오류",
    (item): OverseasReservedOrder => ({
      receiptDate: String(item.rsvn_ord_rcit_dt ?? ""),
      reservedOrderNo: String(item.ovrs_rsvn_odno ?? ""),
      orderNo: String(item.odno ?? ""),
      symbol: String(item.pdno ?? ""),
      name: String(item.prdt_name ?? ""),
      exchange: String(item.ovrs_excg_cd ?? orderExchange),
      marketName: String(item.tr_mket_name ?? ""),
      sideCode: String(item.sll_buy_dvsn_cd ?? ""),
      sideLabel: String(item.sll_buy_dvsn_cd_name ?? item.sll_buy_dvsn_cd ?? ""),
      statusCode: String(item.ovrs_rsvn_ord_stat_cd ?? ""),
      statusLabel: String(item.ovrs_rsvn_ord_stat_cd_name ?? ""),
      orderedQty: toNumber(item.ft_ord_qty),
      filledQty: toNumber(item.ft_ccld_qty),
      orderPrice: toNumber(item.ft_ord_unpr3),
      receiptTime: String(item.ord_rcit_tmd ?? ""),
      forwardTime: String(item.ord_fwdg_tmd ?? ""),
      cancelYn: String(item.cncl_yn ?? ""),
      pendingReason: String(item.nprc_rson_text ?? ""),
    }),
  );
  return { supported, orders: rows, message };
}

export async function getOverseasOrderHistory(
  symbol: string,
  orderExchange: string,
  orderStartDate: string,
  orderEndDate: string,
  mode?: string,
  session?: string,
): Promise<OverseasOrderHistoryResult> {
  if (mode && mode.trim().toLowerCase() !== "prod") {
    throw new Error("브로커 모의계좌 모드는 제거되었습니다. mode=prod만 허용됩니다.");
  }
  const params = new URLSearchParams({
    PDNO: symbol,
    ORD_STRT_DT: orderStartDate,
    ORD_END_DT: orderEndDate,
    SLL_BUY_DVSN: "00",
    CCLD_NCCS_DVSN: "00",
    OVRS_EXCG_CD: orderExchange,
    SORT_SQN: "DS",
    ORD_DT: "",
    ORD_GNO_BRNO: "",
    ODNO: "",
  });
  if (mode) {
    params.set("mode", mode);
  }
  if (session) {
    params.set("session", session);
  }
  const { supported, rows, message } = await fetchKisListEnvelope(
    "/api/overseas-stock/account/inquire-ccnl",
    params,
    "해외 주문체결내역 조회 오류",
    (item): OverseasOrderHistoryRow => ({
      orderDate: String(item.ord_dt ?? ""),
      orderBranchNo: String(item.ord_gno_brno ?? ""),
      orderNo: String(item.odno ?? ""),
      originalOrderNo: String(item.orgn_odno ?? ""),
      sideCode: String(item.sll_buy_dvsn_cd ?? ""),
      sideLabel: String(item.sll_buy_dvsn_cd_name ?? item.sll_buy_dvsn_cd ?? ""),
      reviseCancelCode: String(item.rvse_cncl_dvsn ?? ""),
      reviseCancelLabel: String(
        item.rvse_cncl_dvsn_name ?? item.rvse_cncl_dvsn ?? "",
      ),
      symbol: String(item.pdno ?? ""),
      name: String(item.prdt_name ?? ""),
      orderedQty: toNumber(item.ft_ord_qty),
      orderedPrice: toNumber(item.ft_ord_unpr3),
      filledQty: toNumber(item.ft_ccld_qty),
      filledPrice: toNumber(item.ft_ccld_unpr3),
      filledAmount: toNumber(item.ft_ccld_amt3),
      remainingQty: toNumber(item.nccs_qty),
      statusLabel: String(item.prcs_stat_name ?? ""),
      rejectReason: String(item.rjct_rson ?? ""),
      rejectReasonLabel: String(item.rjct_rson_name ?? ""),
      orderTime: String(item.ord_tmd ?? ""),
      marketName: String(item.tr_mket_name ?? ""),
      currency: String(item.tr_crcy_cd ?? "USD"),
      exchange: String(item.ovrs_excg_cd ?? orderExchange),
      countryName: String(item.tr_natn_name ?? ""),
      domesticOrderDate: String(item.dmst_ord_dt ?? ""),
      brokerOrderTime: String(item.thco_ord_tmd ?? ""),
      afterHoursExtended:
        String(item.usa_amk_exts_rqst_yn ?? "").toUpperCase() === "Y",
      splitOrderLabel: String(item.splt_buy_attr_name ?? ""),
    }),
    true,
  );
  return { supported, orders: rows, message };
}
