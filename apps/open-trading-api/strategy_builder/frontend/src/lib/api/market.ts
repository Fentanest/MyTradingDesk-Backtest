import { apiGetIntraday, type IntradayCarrier } from "./intraday-http";
/**
 * Market API
 */

import { apiGet, buildApiUrl, type ApiRequestOptions } from "./client";
import { decodeTodayMinute, type TodayMinuteResponse } from "./today-minute";
import { decodeAftermarketSupport, type AftermarketSupport } from "./aftermarket-support";
import { decodePersistenceCoverage, type PersistenceCoverage } from "./n7s9-lrh";
export async function getTodayMinuteCandles(stockCode: string, market: "J" | "NX" | "UN", options?: ApiRequestOptions): Promise<TodayMinuteResponse> {
  const query = new URLSearchParams({market, period: "3m", window: "today"});
  return decodeTodayMinute(await apiGetIntraday<unknown>(`/api/markets/realtime/minute-candles/${stockCode}?${query}`, {symbol:stockCode,market:"KR",venue:market==="J"?"krx":market==="NX"?"nxt":"unified",source_period:"1m"}, options), stockCode, market);
}

export interface OrderbookData {
  stock_code: string;
  stock_name: string;
  current_price: number;
  ask_prices: number[];
  ask_volumes: number[];
  bid_prices: number[];
  bid_volumes: number[];
  total_ask_volume: number;
  total_bid_volume: number;
  expected_price: number;
  expected_volume: number;
}

export interface OrderbookResponse {
  status: "success" | "error";
  data?: OrderbookData;
  message?: string;
}

export interface PriceData {
  market?: SessionQuoteMarket | string;
  price: number;
  change: number;
  change_rate: number;
  open?: number;
  high: number;
  low: number;
  volume: number;
  turnover?: number;
  previous_close?: number;
  stock_code?: string;
  stock_name?: string;
  w52_high: number;
  w52_low: number;
  market_cap?: number;
  foreign_ownership?: number;
  per?: number;
  pbr?: number;
  eps?: number;
  bps?: number;
  credit_ratio?: number;
  // 체결강도(LS chdegree). 게이트웨이 LS-first /quote/price 가 md:last 에 값이 있을
  // 때만 싣는다 — 없으면 "정보 없음"과 실제 값(0 근처 포함)을 구분해야 하므로 optional.
  strength?: number;
  // LS 응답이면 "ls-redis". 미설정은 다른 원천 폴백이 아니라 unavailable이다.
  source?: string;
  /** t1102/t3320/t1926 세 원천이 모두 비었을 때 true. */
  fundamentals_unavailable?: boolean;
  fundamentals_unavailable_reason?: string;
  /** 일부 TR만 실패한 경우 성공 필드는 표시하되 이 값으로 부분 상태를 고지한다. */
  fundamentals_partial?: boolean;
}

export interface PriceResponse {
  status: "success" | "error";
  data?: PriceData;
  message?: string;
}

export type SessionQuoteMarket = "J" | "NX" | "UN";

export interface SessionQuoteKisOutput {
  rprs_mrkt_kor_name?: string;
  stck_prpr: string;
  prdy_vrss: string;
  prdy_ctrt: string;
  acml_tr_pbmn: string;
  acml_vol: string;
  stck_prdy_clpr: string;
  stck_oprc: string;
  stck_hgpr: string;
  stck_lwpr: string;
}

export interface SessionQuoteKisResponse {
  rt_cd?: string;
  msg_cd?: string;
  msg1?: string;
  output?: SessionQuoteKisOutput;
}

export interface InvestorFlowItem {
  label: string;
  netBuy: number;
  netQty?: number;
  buyQty?: number;
  sellQty?: number;
  buyAmount?: number;
  sellAmount?: number;
  share?: number;
}

export interface InvestorFlowHistoryItem {
  date: string;
  close: number;
  change: number;
  changePct: number;
  volume: number;
  turnover: number;
  flows: InvestorFlowItem[];
}

export interface InvestorFlowIntradayEstimateSlot {
  slot: string;
  label: string;
  foreignNetQty: number;
  institutionNetQty: number;
  combinedNetQty: number;
}

export interface InvestorFlowIntradayEstimate {
  available: boolean;
  note?: string;
  error?: string;
  stale?: boolean;
  stale_reason?: string;
  slots: InvestorFlowIntradayEstimateSlot[];
}

export interface ForeignTimeTrendPoint {
  time: string;
  label: string;
  current_price: number;
  change: number;
  change_pct: number;
  volume: number;
  foreign_sell_volume: number;
  foreign_buy_volume: number;
  global_net_buy_qty: number;
  foreign_net_buy_qty_delta: number;
}

export interface MemberSnapshotPartyView {
  code: string;
  name: string;
  qty: number;
  ratio?: number | null;
  foreign: boolean;
}

export interface MemberSnapshotViewData {
  foreign_net_qty: number;
  foreign_total_buy_qty: number;
  foreign_total_sell_qty: number;
  foreign_buy_ratio?: number | null;
  foreign_sell_ratio?: number | null;
  buyers: MemberSnapshotPartyView[];
  sellers: MemberSnapshotPartyView[];
}

export interface InvestorFlowData {
  code: string;
  market: string;
  scope?: string;
  scope_label?: string;
  basis_date: string;
  realtime: boolean;
  flows: InvestorFlowItem[];
  history?: InvestorFlowHistoryItem[];
  intraday_estimate?: InvestorFlowIntradayEstimate | null;
  foreign_time_trend?: ForeignTimeTrendPoint[] | null;
  foreign_time_trend_status?: "unsupported" | "unavailable" | "live" | string;
  member_snapshot?: MemberSnapshotViewData | null;
  note?: string;
  stale?: boolean;
  stale_reason?: string;
}

export interface InvestorFlowResponse {
  status: "success" | "error";
  data?: InvestorFlowData;
  message?: string;
}

export type InvestorAggregateDeskScope = "KOSPI" | "KOSDAQ" | "KOSPI200";
export type InvestorAggregateDeskMetric = "qty" | "amount";
export type InvestorAggregateDeskDirection = "buy" | "sell";

export interface InvestorAggregateDesk0440Row {
  rank: number;
  code: string;
  name: string;
  current_price: number;
  change: number;
  change_pct: number;
  volume: number;
  net_value: number;
  foreign_value: number;
  institution_value: number;
  investment_trust_value: number;
  bank_value: number;
  insurance_other_finance_value: number;
  pension_value: number;
  national_local_value: number;
  other_value: number;
}

export interface InvestorAggregateDesk0440Section {
  available: boolean;
  unsupported?: boolean;
  label: string;
  scope: InvestorAggregateDeskScope | string;
  scope_label: string;
  metric: InvestorAggregateDeskMetric | string;
  metric_label: string;
  unit_label: string;
  direction: InvestorAggregateDeskDirection | string;
  direction_label: string;
  rows: InvestorAggregateDesk0440Row[];
  row_count: number;
  primary_value_key?: string;
  /** W1 정본 이후 공식 KIS 0440 가집계. */
  source?: string;
  /** 과거 응답 호환 필드. 공식 장중 가집계에는 비어 있다. */
  basis_date?: string;
  note?: string;
  error?: string;
}

export interface InvestorAggregateDesk0441Row {
  rank: number;
  code: string;
  name: string;
  sell_qty: number | null;
  buy_qty: number | null;
  net_qty: number;
  volume: number;
  current_price: number;
  change: number;
  change_pct: number;
}

export interface InvestorAggregateDesk0441Table {
  label: string;
  direction: InvestorAggregateDeskDirection | string;
  rows: InvestorAggregateDesk0441Row[];
  row_count: number;
  error?: string;
}

export interface InvestorAggregateDesk0441Section {
  available: boolean;
  unsupported?: boolean;
  label: string;
  scope: InvestorAggregateDeskScope | string;
  scope_label: string;
  unit_label: string;
  absolute_values_available?: boolean;
  absolute_values_unsupported?: boolean;
  absolute_values_unsupported_reason?: "gross_buy_sell_not_in_official_response" | string;
  absolute_values_after_cutoff?: boolean;
  absolute_values_basis_date?: string;
  sell_top: InvestorAggregateDesk0441Table;
  buy_top: InvestorAggregateDesk0441Table;
  note?: string;
  error?: string;
}

export interface InvestorAggregateDeskData {
  scope: InvestorAggregateDeskScope | string;
  scope_label: string;
  metric: InvestorAggregateDeskMetric | string;
  metric_label: string;
  direction: InvestorAggregateDeskDirection | string;
  direction_label: string;
  fetched_at: string;
  hts_0440: InvestorAggregateDesk0440Section;
  hts_0441: InvestorAggregateDesk0441Section;
  note?: string;
  supports_kospi200?: boolean;
  kospi200_support_status?: "observed_supported_official_enumeration_unconfirmed" | string;
  stale?: boolean;
  stale_reason?: string;
}

export interface InvestorAggregateDeskResponse {
  status: "success" | "error";
  data?: InvestorAggregateDeskData;
  message?: string;
}

// ── 시장 전체 시간대별 투자자 매매추이 ──────────────────────────────────
// KRX 코스피/코스닥 당일 금액은 KIS 0403의 분별 영속 스냅샷, NXT/통합과
// 미확인 축은 LS t1602다. 두 소스 모두 아래 InvestorBreakdown 이름과 백만원
// 단위를 지켜 프론트 시계열 스토어가 같은 계약으로 병합한다.
export interface InvestorTimeTrendInvestors {
  individual: number;
  foreign_total: number;
  institution_total: number;
  securities: number;
  invest_trust: number;
  private_fund: number;
  bank: number;
  insurance: number;
  merchant_bank: number;
  pension_fund: number;
  other_corp: number;
  state_org: number;
}

export interface InvestorTimeTrendRow {
  /** 소스 시각(HHMMSS[00]); KIS 0403 기록은 Gateway KST 분시각 */
  time: string;
  /** HH:MM */
  label: string;
  investors: InvestorTimeTrendInvestors;
}

export interface InvestorTimeTrendData {
  available?: boolean;
  source?: "kis" | "ls" | string;
  tr?: string;
  market: string;
  exchange: string;
  /** value(금액 — 실측 백만원) | volume(수량) */
  unit: string;
  unit_label: string;
  day: string;
  mode: string;
  count: number;
  truncated: boolean;
  summary: InvestorTimeTrendInvestors;
  rows: InvestorTimeTrendRow[];
  stale?: boolean;
  stale_reason?: string;
  unavailable_reason?: string;
}

export interface InvestorTimeTrendResponse {
  status: "success" | "error";
  data?: InvestorTimeTrendData;
  message?: string;
}

/**
 * 시장 전체 시간대별 투자자 순매수(당일 누적·금액). 게이트웨이가 60초 캐시를
 * 두므로 KIS 기록/LS 조회 어느 축도 호출측 폴링은 60초 이상으로 유지한다.
 *
 * `exchange` 는 t1602 `exchgubun` 축(K=KRX / N=NXT / U=통합)을 그대로 전달한다.
 * 세션 탭이 통합·NXT 일 때 K 로 강제 다운그레이드하지 않기 위한 파라미터다
 * (CLAUDE.md 규칙 11). 기본값 K 로 기존 호출자는 동작이 바뀌지 않는다.
 */
export async function getInvestorTimeTrend(
  market: "kospi" | "kosdaq" | "kospi200" = "kospi",
  exchange: "K" | "N" | "U" = "K",
): Promise<InvestorTimeTrendResponse> {
  return apiGet<InvestorTimeTrendResponse>(
    `/api/markets/investor-time-trend?market=${market}&exchange=${exchange}`,
  );
}

// ── 시장 전체 일별 투자자 매매추이(LS t1665) ──────────────────────────
export interface InvestorDailyTrendRow {
  /** 실제 LS 응답 거래일(YYYYMMDD). */
  date: string;
  index_value: number;
  volume: InvestorTimeTrendInvestors;
  amount: InvestorTimeTrendInvestors;
}

export interface InvestorDailyTrendData {
  source: "ls" | string;
  tr: "t1665" | string;
  market: string;
  exchange: string | null;
  period: "D" | string;
  count: number;
  rows: InvestorDailyTrendRow[];
  stale?: boolean;
  stale_reason?: string;
}

export interface InvestorDailyTrendResponse {
  status: "success" | "error";
  data?: InvestorDailyTrendData;
  message?: string;
}

/**
 * 일별 0404 의미를 보존하는 LS t1665 자료. 카드 기준일은 이 응답의 최신
 * `rows[].date`이며 클라이언트의 오늘 날짜를 대신 붙이지 않는다.
 */
export async function getInvestorDailyTrend(
  market: "kospi" | "kosdaq" | "kospi200" = "kospi",
  exchange: "K" | "N" | "U" = "K",
): Promise<InvestorDailyTrendResponse> {
  return apiGet<InvestorDailyTrendResponse>(
    `/api/markets/investor-daily-trend?market=${market}&exchange=${exchange}`,
  );
}

// ── 국민연금(NPS) 지분공시 ──────────────────────────────────────────────
export interface NpsHoldingHistoryRow {
  date: string;
  stkrt: number | null;
  stkqy: number | null;
  stkrt_irds: number | null;
  stkqy_irds: number | null;
  reason: string;
  rcept_no: string;
}

export interface NpsHoldingRow {
  corp_code: string;
  code: string;
  name: string;
  stkrt: number | null;
  stkqy: number | null;
  stkrt_irds: number | null;
  stkqy_irds: number | null;
  last_report_date: string;
  report_reason: string;
  report_tp: string;
  rcept_no: string;
  /** 수치 출처 — "majorstock"(구조화 응답) | "document"(신고서 원문 파싱).
   *  majorstock 은 corp별 최근 보고만 주므로, 다른 보고자에 밀려난 종목(예: 삼성전자)은
   *  원문에서 읽어 되살린다. */
  rate_source?: "majorstock" | "document";
  history_count: number;
  history: NpsHoldingHistoryRow[];
  price?: number | null;
  market_value?: number | null;
  weight_pct?: number | null;
}

export interface NpsHoldingsData {
  generated_at: string;
  as_of_date: string;
  lookback_days: number;
  source: string;
  coverage_note: string;
  total_holdings: number;
  priced_count: number;
  total_market_value: number | null;
  weight_basis: string | null;
  holdings: NpsHoldingRow[];
  building?: boolean;
}

export interface NpsHoldingsResponse {
  status: "success" | "error";
  data?: NpsHoldingsData;
  message?: string;
}

export interface NpsChangeRow {
  corp_code: string;
  code: string;
  name: string;
  action: string;
  stkrt: number | null;
  stkrt_irds: number | null;
  stkqy: number | null;
  stkqy_irds: number | null;
  report_reason: string;
  report_tp: string;
  report_date: string;
  rcept_no: string;
}

export interface NpsBriefing {
  session_date: string;
  session?: string;
  source: string;
  note: string;
  change_count: number;
  counts: Record<string, number>;
  changes: NpsChangeRow[];
  summary_ko?: string;
  generated_at?: string;
}

export interface NpsBriefingRecent {
  session_date: string;
  session?: string;
  change_count: number;
  counts?: Record<string, number>;
  summary_ko?: string;
  generated_at?: string;
}

export interface NpsBriefingData {
  latest: NpsBriefing | null;
  last_change: NpsBriefing | null;
  recent: NpsBriefingRecent[];
}

export interface NpsBriefingResponse {
  status: "success" | "error";
  data?: NpsBriefingData;
  message?: string;
}

export interface CommunityPost {
  id?: string;
  title: string;
  author?: string;
  topic?: string;
  written_at?: string;
  url?: string;
  excerpt?: string;
  like_count?: number;
  reply_count?: number;
  read_count?: number;
  holding_status?: string;
  trade_context?: string[];
  image_urls?: string[];
}

export interface CommunitySource {
  source: string;
  source_label: string;
  status: "ok" | "empty" | "unavailable";
  note?: string;
  posts: CommunityPost[];
}

export interface CommunityData {
  code: string;
  company_name: string;
  refreshed_at: string;
  communities: CommunitySource[];
  stale?: boolean;
  stale_reason?: string;
}

export interface CommunityResponse {
  status: "success" | "error";
  data?: CommunityData;
  message?: string;
}

export interface DailyChartKisItem {
  stck_bsop_date: string;
  stck_oprc: string;
  stck_hgpr: string;
  stck_lwpr: string;
  stck_clpr: string;
  acml_vol: string;
}

export interface DailyChartKisResponse {
  rt_cd?: string;
  msg_cd?: string;
  msg1?: string;
  output2?: DailyChartKisItem[];
}

export async function getOrderbook(
  stockCode: string,
  mode?: string,
  market?: SessionQuoteMarket,
  options?: ApiRequestOptions,
): Promise<OrderbookResponse> {
  const params = new URLSearchParams();
  if (mode) {
    params.set("mode", mode);
  }
  if (market) {
    params.set("market", market);
  }
  const query = params.toString();
  return apiGet<OrderbookResponse>(
    `/api/domestic-stock/quote/orderbook/${stockCode}${query ? `?${query}` : ""}`,
    options,
  );
}

/**
 * 현재가 단건. `market`(J/NX/UN)은 **반드시 활성 세션을 넘길 것** — 게이트웨이가
 * 그 축으로 LS 버스를 고른다. 예전엔 이 파라미터가
 * 아예 없어 서버가 J 로 고정 조회했고, 그래서 통합 탭 hero 에 정규장 거래량이
 * 떴다(같은 화면에서 타일 거래량과 두 값 공존 — CLAUDE.md 11 위반).
 */
export async function getCurrentPrice(
  stockCode: string,
  mode?: string,
  market?: SessionQuoteMarket,
  options?: ApiRequestOptions,
): Promise<PriceResponse> {
  const params = new URLSearchParams();
  if (mode) params.set("mode", mode);
  if (market) params.set("market", market);
  const query = params.toString();
  return apiGet<PriceResponse>(
    `/api/domestic-stock/quote/price/${stockCode}${query ? `?${query}` : ""}`,
    options,
  );
}

// LS realtime bus (Redis) — domestic live price source after the LS cutover.
export interface LsRealtimeQuote {
  /** Original LS local clock/session proof, also present on the Go Quote DTO. */
  tz?: string;
  date?: string;
  /** US GSC's original KST pair; used only to prove absolute trade time. */
  kor_date?: string;
  kor_time?: string;
  session_code?: string;
  code: string;
  market: string;
  feed_mode?: "krx" | "nxt" | "unified" | string;
  price: number;
  change?: number;
  change_pct: number;
  trade_volume: number;
  acc_volume: number;
  turnover?: number;
  open: number;
  high: number;
  low: number;
  trade_time?: string;
  /** Explicit producer price convention, when a future feed publishes one. */
  price_basis?: string;
  session: string;
  recv_ts: number;
  present: boolean;
  // 체결강도(LS 체결 프레임 chdegree). 피드가 프레임에서 못 뽑은 코드는 필드 자체가
  // 빠지므로 optional — 소비자는 "정보 없음"과 실측값을 구분할 수 있다.
  strength?: number;
}

export interface LsRealtimePricesResponse {
  source: string;
  quotes: LsRealtimeQuote[];
}

export type LastKnownPriceAxis =
  | "krx"
  | "nxt"
  | "unified"
  | "daytime"
  | "premarket"
  | "regular"
  | "after";

/**
 * `include_stale=true`의 표시 전용 계약. 이 객체는 주문·차트 틱이 아니라
 * 데스크 현재가 readout을 콜드 부트스트랩하는 데만 사용한다.
 */
export type LastKnownPriceQuote = {
  kind: "live_tick" | "snapshot";
  market: "kr" | "us";
  symbol: string;
  quote_axis: LastKnownPriceAxis;
  price: number | null;
  source: string;
  price_date: string;
  quoted_at: string | null;
  observed_at: string | null;
  stale_reason: string;
  durable_at: string | null;
};

export type LastKnownPricesResponse = {
  source: string;
  market: "kr" | "us";
  quote_axis: LastKnownPriceAxis;
  quotes: LastKnownPriceQuote[];
};

function lastKnownTimestamp(value: unknown): value is string | null {
  return value === null ||
    (typeof value === "string" && value.length > 0 && Number.isFinite(Date.parse(value)));
}

function lastKnownDate(value: unknown): value is string {
  return typeof value === "string" && (value === "" || /^\d{4}-\d{2}-\d{2}$/.test(value));
}

function lastKnownAxis(value: unknown): value is LastKnownPriceAxis {
  return value === "krx" || value === "nxt" || value === "unified" ||
    value === "daytime" || value === "premarket" || value === "regular" || value === "after";
}

export function decodeLastKnownPrices(value: unknown): LastKnownPricesResponse {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("마지막 체결 응답이 객체가 아닙니다");
  }
  const raw = value as Record<string, unknown>;
  if (
    typeof raw.source !== "string" ||
    (raw.market !== "kr" && raw.market !== "us") ||
    !lastKnownAxis(raw.quote_axis) ||
    !Array.isArray(raw.quotes)
  ) {
    throw new Error("마지막 체결 응답 헤더가 손상되었습니다");
  }
  const quotes = raw.quotes.map((item, index): LastKnownPriceQuote => {
    if (!item || typeof item !== "object" || Array.isArray(item)) {
      throw new Error(`마지막 체결 응답 ${index}번 항목이 손상되었습니다`);
    }
    const quote = item as Record<string, unknown>;
    if (
      (quote.kind !== "live_tick" && quote.kind !== "snapshot") ||
      (quote.market !== "kr" && quote.market !== "us") ||
      typeof quote.symbol !== "string" || quote.symbol.length === 0 ||
      !lastKnownAxis(quote.quote_axis) ||
      !(quote.price === null || (typeof quote.price === "number" && Number.isFinite(quote.price) && quote.price > 0)) ||
      typeof quote.source !== "string" || quote.source.length === 0 ||
      !lastKnownDate(quote.price_date) ||
      !lastKnownTimestamp(quote.quoted_at) ||
      !lastKnownTimestamp(quote.observed_at) ||
      typeof quote.stale_reason !== "string" ||
      !lastKnownTimestamp(quote.durable_at)
    ) {
      throw new Error(`마지막 체결 응답 ${index}번 항목의 11필드 계약이 손상되었습니다`);
    }
    return quote as LastKnownPriceQuote;
  });
  return {
    source: raw.source,
    market: raw.market,
    quote_axis: raw.quote_axis,
    quotes,
  };
}

export async function getLastKnownPrices(
  stockCodes: string[],
  market: "kr" | "us",
  axis: LastKnownPriceAxis,
  options?: ApiRequestOptions,
): Promise<LastKnownPricesResponse> {
  const params = new URLSearchParams({
    codes: stockCodes.join(","),
    market,
    include_stale: "true",
  });
  if (market === "kr") params.set("venue", axis);
  else params.set("session", axis);
  return decodeLastKnownPrices(await apiGet<unknown>(
    `/api/markets/realtime/prices?${params.toString()}`,
    options,
  ));
}

/**
 * LS 버스 현재가 스냅샷. `market` 을 넘기면 게이트웨이가 **버스가 그 축을 실제로
 * 싣고 있을 때만** 값을 준다(아니면 present:false + bus_venue 사유). 체결 계열은
 * 축 분해가 없어 통합값을 J 라벨로 되돌려주는 사고가 나기 쉬우므로 항상 넘길 것.
 */
export async function getLsRealtimePrices(
  stockCodes: string[],
  market?: SessionQuoteMarket,
  options?: ApiRequestOptions,
): Promise<LsRealtimePricesResponse> {
  const params = new URLSearchParams();
  params.set("codes", stockCodes.join(","));
  if (market) params.set("market", market);
  return apiGet<LsRealtimePricesResponse>(
    `/api/markets/realtime/prices?${params.toString()}`,
    options,
  );
}

// LS realtime 통합 호가 (10-level orderbook from the LS Redis bus).
export interface LsRealtimeOrderbook {
  stock_code: string;
  market: string;
  ask_prices: number[];
  ask_volumes: number[];
  bid_prices: number[];
  bid_volumes: number[];
  total_ask_volume: number;
  total_bid_volume: number;
  /** 호가 시각(현지 벽시계 HHMMSS). 국장은 KST, 미장은 GSH loctime(ET). */
  hotime: string;
  /**
   * `hotime`/`date` 가 **어느 현지 벽시계인지** 자기서술한다
   * (`Asia/Seoul` | `America/New_York`). 이게 없으면 소비자가 시장 접두사로
   * 존을 추측하게 되고, 그게 미장에서 하루 어긋나던 오염의 원인이었다.
   */
  tz?: string;
  /**
   * 스냅샷의 현지 거래일 YYYYMMDD. `hotime` 은 시각만이라 날짜가 없다.
   * **미장 호가(GSH)에는 날짜 필드가 없어** 피드가 수신 시각을 tz 로 환산해
   * 파생한다 — 적용 범위는 호가 스냅샷 한정이다(호가는 본질적으로 "지금").
   */
  date?: string;
  /** 미장 전용 — GSH kortime(한국 호가시각). */
  kor_time?: string;
  recv_ts: number;
  present: boolean;
}

export interface LsRealtimeOrderbookResponse {
  source: string;
  orderbooks: LsRealtimeOrderbook[];
}

/**
 * LS 버스 호가 스냅샷. `market` 을 넘기면 **그 축의 잔량**만 온다 — 통합(UH1)
 * 프레임이 krx_/nxt_/unt_ 세 계열을 한 장에 싣기 때문에 추가 구독 없이 축이 갈린다.
 * 그 축이 없으면 다른 축으로 채우지 않고 present:false 로 온다.
 */
export async function getLsRealtimeOrderbook(
  stockCodes: string[],
  market?: SessionQuoteMarket,
  options?: ApiRequestOptions,
): Promise<LsRealtimeOrderbookResponse> {
  const params = new URLSearchParams();
  params.set("codes", stockCodes.join(","));
  if (market) params.set("market", market);
  return apiGet<LsRealtimeOrderbookResponse>(
    `/api/markets/realtime/orderbook?${params.toString()}`,
    options,
  );
}

/* ── 실시간 SSE 엔드포인트 URL ─────────────────────────────────────────────
 * 게이트웨이 SSE 는 `apiGet` 을 태울 수 없어(EventSource 가 직접 붙는다) URL 만
 * 여기서 만든다. 두 스트림 모두 `codes` 콤마 목록 하나가 계약의 전부이고,
 * **세션 파라미터가 없다** — LS 피드는 통합(feed_mode:"unified") 단일 채널이라
 * 요청 세션으로 축을 고를 수 없기 때문이다. 축은 프레임의 `feed_mode` 가
 * 자기서술하므로 소비자가 그 값으로만 판정해야 한다(규칙 12).
 *
 * URL 문자열을 각 소비자가 손으로 짜면 엔드포인트가 바뀔 때 누락이 생긴다 —
 * 실제로 체결(tape)·호가(OrderbookPanel)·연속시세(useContinuousTicker)가 각자
 * 같은 경로를 중복 작성하고 있었다. 신규 배선은 이 헬퍼만 쓴다.
 */

/** 체결/시세 스트림(md:tick) — 기본 `message` 이벤트로 `LsRealtimeQuote` 프레임. */
export function realtimeQuoteStreamUrl(
  stockCodes: string[],
  market?: SessionQuoteMarket,
): string {
  const params = new URLSearchParams();
  params.set("codes", stockCodes.join(","));
  // 축을 넘기면 게이트웨이가 버스 축과 다를 때 틱을 흘리지 않고 `axis` 이벤트로
  // 사유만 알린다 — J 탭에 통합 틱이 새어 들어가지 않게 하는 계약(규칙 12).
  if (market) params.set("market", market);
  return buildApiUrl(`/api/markets/realtime/stream?${params.toString()}`);
}

/**
 * 호가 스트림(md:obtick + md:tick) — 네임드 이벤트 `orderbook`(10단계)과
 * `tick`(체결, 체결강도 포함)이 한 연결로 온다.
 */
/**
 * LS 실시간 피드 자체의 건강 상태(`md:feed:status`).
 *
 * **호가 스트림이 끊겼을 때만** 부른다. 정상 구간에 상시 폴을 얹으면 아무것도
 * 얻지 못하면서 요청만 는다. 답하는 질문은 "내 브라우저 스트림이 끊긴 것인가,
 * 피드 자체가 죽은 것인가" 하나다 — 사용자에게 보일 사유가 달라진다.
 */
export type RealtimeFeedStatus = {
  configured: boolean;
  reachable?: boolean;
  error?: string;
  status?: Record<string, string | number | boolean | null>;
  slo?: {
    measurement_window?: string;
    read_gap_max_us?: string | number | null;
    publish_errors?: string | number | null;
    reconnects?: string | number | null;
    startup_state?: string | null;
    token_last_success_at?: string | null;
  };
};

export function fetchRealtimeFeedStatus(
  options?: ApiRequestOptions,
): Promise<RealtimeFeedStatus> {
  return apiGet<RealtimeFeedStatus>("/api/markets/realtime/status", options);
}

export function realtimeOrderbookStreamUrl(
  stockCodes: string[],
  market?: SessionQuoteMarket,
): string {
  const params = new URLSearchParams();
  params.set("codes", stockCodes.join(","));
  // 호가는 축별로 걸러 오고, 체결(tick)은 버스 축과 같을 때만 온다.
  if (market) params.set("market", market);
  return buildApiUrl(`/api/markets/realtime/orderbook-stream?${params.toString()}`);
}

// LS realtime VI(변동성완화장치) state from the LS feed (md:vi:*).
export interface LsRealtimeVI {
  code: string;
  market: string;
  active: boolean;
  kind: string; // 정적 | 동적 | 정적&동적
  vi_gubun: string; // raw 0/1/2/3
  trg_price: string;
  static_ref: string;
  dynamic_ref: string;
  time: string;
  recv_ts: number;
}

export interface LsRealtimeVIResponse {
  source: string;
  vi?: LsRealtimeVI[]; // present when ?codes= is queried (per requested code)
  active?: LsRealtimeVI[]; // present when no codes (all currently-active VIs)
}

// getLsRealtimeVI returns VI for specific codes (badging) or, with no codes, every
// currently-active VI across the market.
export async function getLsRealtimeVI(
  stockCodes?: string[],
): Promise<LsRealtimeVIResponse> {
  const params = new URLSearchParams();
  if (stockCodes && stockCodes.length > 0) {
    params.set("codes", stockCodes.join(","));
  }
  const query = params.toString();
  return apiGet<LsRealtimeVIResponse>(
    `/api/markets/realtime/vi${query ? `?${query}` : ""}`,
  );
}

// LS realtime 장운영정보 (사이드카/서킷브레이커/장상태) per market (md:market-status).
export interface LsMarketStatus {
  market: string; // kospi | kosdaq | unknown
  jangubun: string;
  jstatus: string;
  sidecar: string; // "on" | "off" | "" (unknown)
  circuit: string; // "on" | "off" | "" (unknown)
  recv_ts: number;
}

export interface LsMarketStatusResponse {
  source: string;
  markets: LsMarketStatus[];
}

export async function getLsMarketStatus(): Promise<LsMarketStatusResponse> {
  return apiGet<LsMarketStatusResponse>(`/api/markets/realtime/market-status`);
}

// ── LS realtime 시장 전체 투자자 매매추이 (md:investor:{venue}:{market}) ──
// LS BMT(KRX)/NBT(NXT)/UBT(통합) 실시간 프레임을 피드가 정규화해 Redis 에 싣고,
// 게이트웨이가 스냅샷/시계열/SSE 로 흘린다. 조회형 t1602(위 getInvestorTimeTrend)
// 와 **같은 단위(금액 백만원)·같은 주체 필드명**이라 한 차트에 섞어 쓸 수 있다.
// venue 어휘는 피드 어휘(krx|nxt|unified), 조회형 exchange(K|N|U)와는 축이 다르다.

/**
 * 피드/게이트웨이 venue 어휘 — `md:investor:{venue}:{market}` 의 앞 축.
 * 피드 investorCatalog(ls-market-feed/investor.go)의 `Venue` 값과 1:1 이다.
 */
export type LsRealtimeInvestorVenue = "krx" | "nxt" | "unified";

export interface LsRealtimeInvestorBreakdown {
  private_fund: number;
  securities: number;
  insurance: number;
  invest_trust: number;
  bank: number;
  merchant_bank: number;
  pension_fund: number;
  other_corp: number;
  individual: number;
  foreign_registered: number;
  foreign_unregistered: number;
  state_org: number;
  foreign_total: number;
  institution_total: number;
  other_total: number;
}

export interface LsRealtimeInvestorSnapshot {
  target: string; // "krx:kospi"
  venue: LsRealtimeInvestorVenue | string;
  exchange: "K" | "N" | "U" | string; // 조회형 t1602 exchgubun 축(조인 키)
  market: string; // kospi | kosdaq
  tr_cd: string; // BMT(KRX) | NBT(NXT) | UBT(통합)
  upcode: string;
  ex_upcode: string;
  /** 거래일(KST YYYYMMDD) — label/time 에 날짜가 없어 전일 누적을 가르는 유일한 축 */
  date: string;
  /** LS 원문 8자리(HHMMSS+2) — 정렬/중복제거 키 */
  time: string;
  /** HH:MM — 조회형 rows 의 label 과 같은 규약 */
  label: string;
  session: string;
  recv_ts: number;
  value_unit: string; // "백만원"
  volume_unit: string; // "천주"(단위 미확정 — 프론트는 금액만 사용)
  /** feed가 raw frame에 적용한 배율. W2 이후 정상값은 1, legacy 당일 entry는 100. */
  value_scale?: number;
  volume_scale?: number;
  net_value: LsRealtimeInvestorBreakdown;
  net_volume: LsRealtimeInvestorBreakdown;
  total_buy_value: number;
  total_sell_value: number;
  total_buy_volume: number;
  total_sell_volume: number;
  /** 주체 제로섬 자가진단값 — 0 근방이 정상 */
  net_check_value: number;
  slot_codes: string[];
  /** Redis HASH 가 비어 있으면 false(=아직 데이터 없음). 호출자는 조회형으로 폴백. */
  present: boolean;
}

export interface LsRealtimeInvestorResponse {
  source: string;
  target: string;
  snapshot: LsRealtimeInvestorSnapshot;
  /** series=1 일 때만 실린다(분당 1건, 오래된→최신). */
  series?: LsRealtimeInvestorSnapshot[];
}

/**
 * 실시간 투자자 매매추이 스냅샷(+옵션 시계열). 조회형이 실패했을 때의 백필용
 * 이며, 상시 갱신은 SSE(`/api/markets/realtime/investor-stream`)가 담당한다.
 *
 * 게이트웨이 허용목록은 현재 6조합 전부다 — 스펙 확정 3종
 * (krx:kospi/krx:kosdaq/unified:kospi)에 더해 2026-08-03 장중 실측으로 승격된
 * unified:kosdaq(UBT U301)·nxt:kospi(NBT N001)·nxt:kosdaq(NBT N301)이 **조건 없이**
 * 통과한다. 즉 400 은 어휘 밖 조합일 때만 나온다.
 *
 * 통과했다고 값이 있는 건 아니다: 프레임이 아직 없거나 거래일이 오늘이 아니면
 * 게이트웨이가 에러가 아니라 `present:false` 를 준다. 그때 호출자는 조회형 t1602
 * (`getInvestorTimeTrend`) 폴링을 유지한 채 재시도하면 된다(규칙 11 — 임의로 다른
 * 거래소 값으로 대체하지 않는다).
 */
export async function getLsRealtimeInvestor(
  market: "kospi" | "kosdaq",
  venue: LsRealtimeInvestorVenue,
  opts?: { series?: boolean; limit?: number },
): Promise<LsRealtimeInvestorResponse> {
  const params = new URLSearchParams({ market, venue });
  if (opts?.series) {
    params.set("series", "1");
    if (opts.limit != null) {
      params.set("limit", `${Math.max(1, Math.min(720, Math.floor(opts.limit)))}`);
    }
  }
  return apiGet<LsRealtimeInvestorResponse>(
    `/api/markets/realtime/investor?${params.toString()}`,
  );
}

// 분봉 상세차트 데이터 소스: 과거=DB 캔들스토어(LS 적재) + 오늘=LS 실시간 피드 병합.
// KIS 분봉을 쓰지 않는다. ts는 진짜 UTC epoch다. N9 메타데이터는 서버가
// 형성 여부와 수신 완전성을 별도로 판정한 값이며 클라이언트가 추측하지 않는다.
export interface TsOhlcBar {
  ts: number;
  o: number;
  h: number;
  l: number;
  c: number;
  v: number;
  capture_coverage?: "complete" | "partial";
  finality?: "forming" | "final";
  source?: string;
}

/**
 * 계열 자기서술 — 국장 일봉/분봉과 미장 차트가 **같은 이름·같은 의미**로 싣는다.
 *
 * `error` 와 `empty_reason` 의 계약(게이트웨이 `market_daily_live.go` 와 동일):
 *  - `error`        = **이 홉이 답을 얻지 못했다**(전송/HTTP/파싱/타임아웃).
 *  - `empty_reason` = 답은 얻었는데 **왜 0행인가**(코어엔진이 만든 한국어 한 문장).
 *  - 0행이면 둘 중 **적어도 하나**는 채워져 있다.
 *  - 소비자 규칙은 배타가 아니라 **우선순위**다: `error` 가 있으면 폴백(더 넓은
 *    세션 문맥 — 규칙 13), 없고 `empty_reason` 만 있으면 폴백을 멈추고 고지한다.
 */
export interface SeriesEmptyFacts extends IntradayCarrier {
  aftermarket_support: AftermarketSupport | null;
  /** N7-§9-H persistence authority for exactly the returned history rows. */
  persistenceCoverage: PersistenceCoverage;
  error?: string;
  /** 0행의 사유. 행이 있으면 서버가 null 을 준다. */
  empty_reason?: string | null;
  /**
   * 사유의 **기계 분기 어휘**(국장·미장 공용):
   *  - `axis_empty`   : 그 축을 조회했고 자료가 없다 → **축 폴백을 멈추고 고지**.
   *  - `not_ingested` : 우리 적재 결손이다 → 폴백을 계속한다(규칙 15).
   *  - `window`       : 요청 구간에만 없다.
   *  - `fetch_failed` : 장애다 → 더 넓은 세션 문맥으로 폴백(규칙 13).
   * 구버전 서버는 이 필드를 안 주므로 `undefined` = 종전 폴백 동작.
   */
  empty_kind?: "axis_empty" | "not_ingested" | "window" | "fetch_failed" | null;
  /** 이 축이 아는 가장 최근 봉(YYYYMMDD). */
  latest_bar_date?: string | null;
  /** 그 봉으로부터 오늘까지의 **캘린더** 일수(거래일이 아니다). */
  axis_stale_days?: number | null;
  /** 현재 시장 버킷의 서버 권위 상태. 브라우저가 날짜/세션으로 추측하지 않는다. */
  current_bar_state?: "present" | "not_expected" | "missing_retryable" | "seeded";
  /** 현재 권위 봉의 epoch 초. 봉이 없으면 null. */
  current_bar_ts?: number | null;
  /** 서버가 기대하는 현재 버킷(날짜 또는 epoch 문자열). */
  expected_bucket?: string | null;
  /** 상태를 판정한 UTC RFC3339 시각. */
  state_as_of?: string | null;
  /** 이 상태를 다시 판정해야 하는 UTC RFC3339 시각. */
  retry_at?: string | null;
  /** present/seeded 봉의 출처. */
  current_bar_source?: string | null;
  /** 서버 시장 존으로 판정한 현재 기대 공식 거래일. */
  trading_date?: string | null;
  /** 국장 K|N|U, 미장 official_regular. */
  expected_source_axis?: "K" | "N" | "U" | "official_regular" | null;
  /** provider live leg의 고정 결과 enum. */
  live_leg_outcome?: "bars" | "no_row" | "skipped" | "error" | null;
  live_leg_rows?: number | null;
  skipped_reason?: string | null;
  provider_error_class?: string | null;
  provider_error_message?: string | null;
  current_bar_finality?: "forming" | "provisional" | "final" | null;
  current_bar_capture_coverage?: "complete" | "partial" | null;
}

export interface MinuteCandlesResponse extends SeriesEmptyFacts {
  source: string;
  venue: string;
  period: string;
  candles: TsOhlcBar[];
}

// 딥 히스토리 기본 요청 봉 수. limit 미전달 시 게이트웨이가 최근 3000봉만 돌려줘
// 축적된 1m 스토어(통합 기준 2만 봉 ≈ 약 1개월)가 차트에 닿지 않던 것을 상향.
// 게이트웨이/엔진 상한은 200k — 페이로드 균형상 2만으로 시작(스크롤 페이지네이션은 추후).
export const MINUTE_CANDLES_DEEP_LIMIT = 20_000;
// 보유 일봉 최장 표본은 10,914행(2026-08-24 재측정)이다. 구 6,000 기본값은
// ALL 범위에서 20여 년을 조용히 잘랐다. 서버 상한(200k)보다 충분히 낮고
// 실제 응답은 보유 행수에서 멈추므로,
// 분봉과 같은 20k 예산으로 전체 이력과 향후 증가 여유를 함께 보존한다.
export const DAILY_CANDLES_DEEP_LIMIT = 20_000;

export async function getMinuteCandles(
  stockCode: string,
  market: SessionQuoteMarket,
  intervalMinutes: number,
  limit: number = MINUTE_CANDLES_DEEP_LIMIT,
  options?: ApiRequestOptions,
): Promise<MinuteCandlesResponse> {
  const params = new URLSearchParams({
    market,
    period: `${Math.max(1, Math.floor(intervalMinutes))}m`,
    limit: `${Math.max(1, Math.floor(limit))}`,
  });
  type Wire = Omit<MinuteCandlesResponse, "persistenceCoverage" | "aftermarket_support"> & { persistence_coverage?: unknown; aftermarket_support?: unknown };
  const response = await apiGetIntraday<Wire>(
    `/api/markets/realtime/minute-candles/${stockCode}?${params.toString()}`,
    {symbol:stockCode,market:"KR",source_period:params.get("period")!},
    options,
  );
  return {
    ...response,
    aftermarket_support: decodeAftermarketSupport(response.aftermarket_support),
    persistenceCoverage: decodePersistenceCoverage(response.persistence_coverage, {
      asset: "equity_kr", market: "kr", symbol: stockCode, timeframe: params.get("period")!,
    }),
  };
}

// 일/주/월/년봉 상세차트 데이터 소스: 과거=DB 캔들스토어(KRX/NXT 마감 후 적재) +
// 오늘=LS 미확정 봉. 분봉 선례(getMinuteCandles)와 같은 무캐시 경로다 —
// `/quote/daily`는 6시간 캐시라 오늘 봉을 실으면 아침 값이 종일 얼어붙는다.
export interface DailyLiveBar extends TsOhlcBar {
  date: string;
  /** 진행 중(미확정) 봉 — 오늘 일봉이거나 아직 끝나지 않은 주/월/연 버킷. */
  unsettled: boolean;
}

export interface DailyLiveCandlesResponse extends SeriesEmptyFacts {
  source: string;
  venue: string;
  period: string;
  unsettled_count: number;
  unsettled_source: string | null;
  candles: DailyLiveBar[];
}

export async function getDailyLiveCandles(
  stockCode: string,
  market: SessionQuoteMarket,
  period: "D" | "W" | "M" | "Y",
  limit = DAILY_CANDLES_DEEP_LIMIT,
  options?: ApiRequestOptions,
): Promise<DailyLiveCandlesResponse> {
  const params = new URLSearchParams({
    market,
    period,
    limit: `${Math.max(1, Math.floor(limit))}`,
  });
  type Wire = Omit<DailyLiveCandlesResponse, "persistenceCoverage" | "aftermarket_support"> & { persistence_coverage?: unknown; aftermarket_support?: unknown };
  const response = await apiGetIntraday<Wire>(
    `/api/markets/realtime/daily-candles/${stockCode}?${params.toString()}`,
    {symbol:stockCode,market:"KR"},
    options,
  );
  return {
    ...response,
    aftermarket_support: decodeAftermarketSupport(response.aftermarket_support),
    persistenceCoverage: decodePersistenceCoverage(response.persistence_coverage, {
      asset: "equity_kr", market: "kr", symbol: stockCode, timeframe: period,
    }),
  };
}

export async function getSessionQuote(
  stockCode: string,
  market: SessionQuoteMarket,
  mode?: string,
): Promise<SessionQuoteKisResponse> {
  const params = new URLSearchParams();
  if (mode) {
    params.set("mode", mode);
  }
  params.set("FID_COND_MRKT_DIV_CODE", market);
  params.set("FID_INPUT_ISCD", stockCode);
  return apiGet<SessionQuoteKisResponse>(
    `/api/domestic-stock/quote/inquire-price-2?${params.toString()}`,
  );
}

export async function getInvestorFlow(
  stockCode: string,
  mode?: string,
  scope?: string,
): Promise<InvestorFlowResponse> {
  const params = new URLSearchParams();
  if (mode) {
    params.set("mode", mode);
  }
  if (scope) {
    params.set("scope", scope);
  }
  const query = params.toString();
  return apiGet<InvestorFlowResponse>(
    `/api/domestic-stock/quote/investor-flow/${stockCode}${query ? `?${query}` : ""}`,
  );
}

export async function getInvestorAggregateDesk(
  scope: InvestorAggregateDeskScope,
  metric: InvestorAggregateDeskMetric,
  direction: InvestorAggregateDeskDirection,
  mode?: string,
): Promise<InvestorAggregateDeskResponse> {
  const params = new URLSearchParams({
    scope,
    metric,
    direction,
  });
  if (mode) {
    params.set("mode", mode);
  }
  return apiGet<InvestorAggregateDeskResponse>(
    `/api/domestic-stock/quote/investor-aggregate-desk?${params.toString()}`,
  );
}

export async function getNpsHoldings(): Promise<NpsHoldingsResponse> {
  return apiGet<NpsHoldingsResponse>(`/api/nps/holdings`);
}

export async function getNpsBriefing(): Promise<NpsBriefingResponse> {
  return apiGet<NpsBriefingResponse>(`/api/nps/briefing`);
}

export async function getCommunity(
  stockCode: string,
  companyName?: string,
  limit = 24,
): Promise<CommunityResponse> {
  const params = new URLSearchParams();
  params.set("limit", `${limit}`);
  if (companyName) {
    params.set("name", companyName);
  }
  return apiGet<CommunityResponse>(
    `/api/domestic-stock/quote/community/${stockCode}?${params.toString()}`,
  );
}

export async function getDailyChart(
  stockCode: string,
  mode?: string,
  from?: string,
  to?: string,
  period = "D",
  market: SessionQuoteMarket = "J",
  options?: ApiRequestOptions,
): Promise<DailyChartKisResponse> {
  const params = new URLSearchParams();
  if (mode) {
    params.set("mode", mode);
  }
  if (from) {
    params.set("from", from);
  }
  if (to) {
    params.set("to", to);
  }
  params.set("period", period);
  params.set("market", market);
  return apiGet<DailyChartKisResponse>(
    `/api/domestic-stock/quote/daily/${stockCode}?${params.toString()}`,
    options,
  );
}

/** U10: auction values have separate ownership from the orderbook ladder. */
export interface AuctionIndication {
  schema_version: 1;
  symbol: string;
  venue: "krx" | "nxt" | "unified";
  state: "available" | "pending" | "unavailable" | "unconfirmed" | "stale" | "ended" | "invalidated";
  reason: string | null;
  phase: "opening_auction" | "closing_auction" | null;
  source_time: string | null;
  recv_ts: number | null;
  activation_id: string | null;
  expected_price: string | null;
  expected_volume: string | null;
  change_sign: string | null;
  change: string | null;
  change_rate: string | null;
  expected_ask: string | null;
  expected_bid: string | null;
  expected_ask_qty: string | null;
  expected_bid_qty: string | null;
}
export interface AuctionIndicationResponse {
  schema_version: 1;
  capabilities: string[];
  items: AuctionIndication[];
}
export function getAuctionIndication(codes: string[], market: SessionQuoteMarket, options?: ApiRequestOptions): Promise<AuctionIndicationResponse> {
  const params = new URLSearchParams({ codes: codes.join(","), market });
  return apiGet<AuctionIndicationResponse>(`/api/markets/realtime/auction-indication?${params}`, options);
}
