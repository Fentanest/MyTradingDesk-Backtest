import type { AuctionIndication } from "@/lib/api/market";
import type { IntradayDelivery } from "@/lib/api/intraday-http";
import type { AftermarketSupport } from "@/lib/api/aftermarket-support";
import type { OverseasDeskChart } from "@/lib/api/overseas-market";
import type { AuthorityExchange, SessionAuthority } from "@/lib/api/session-authority";
import type { PersistenceCoverage } from "@/lib/api/n7s9-lrh";
/**
 * 데스크 라이브 어댑터 계약 — **국장/미장 공용화의 핵심.**
 *
 * `live/kr.ts` 와 `live/us.ts` 는 시장별로 다른 API 를 때리지만, 반환은
 * 전부 이 파일의 `DeskLiveOverlay` 조각과 `DeskLiveAdapter` 시그니처로
 * 수렴한다. 소비자(`useDeskLiveData` → 데스크 페이지)는 시장을 모른 채 같은
 * 오버레이 계약을 읽고, 개발 검수에서 명시적으로 샘플 모드를 켰을 때만
 * 별도 목업을 읽는다 — 정식 화면에는 목업이 유입되지 않는다.
 *
 * 실패 정책: 도메인 하나가 죽어도 나머지는 산다. 각 도메인은 독립적으로
 * fetch 되고, 실패한 도메인은 `origin:"sample"` 상태와 실패 사유만 남긴다.
 * 페이지는 절대 크래시하지 않는다.
 */

import type {
  DeskAccount,
  DeskAgentReport,
  DeskCandle,
  DeskCommunity,
  DeskFinancialSeries,
  DeskFinancials,
  DeskFlow,
  DeskHeroStats,
  DeskHolding,
  DeskIndicators,
  DeskInstrument,
  DeskIntraday,
  DeskIntradayPoint,
  DeskLevel,
  DeskLinePoint,
  DeskMyPosition,
  DeskNewsItem,
  DeskOrder,
  DeskOrderMeta,
  DeskOrderbookMeta,
  DeskPeerRow,
  DeskStockInfo,
  DeskTechnical,
  DeskTile,
  DeskTrade,
  MarketId,
} from "../types";
import type { SparkSeedResult } from "./spark";

/* ── 세션 문맥 ─────────────────────────────────────────────────────────── */

/**
 * 데스크 세션 탭 → 데이터 파라미터 문맥.
 *
 *  - 국장: `"J"`(정규장) | `"NX"`(NXT) | `"UN"`(통합) — 시세·호가·분봉의
 *    market 파라미터로 그대로 전달된다. 기본 통합(UN). 축이 **거래소**다.
 *
 *  - 미장: `"daytime"`(주간거래) | `"pre"`(프리마켓) | `"regular"`(정규장) |
 *    `"after"`(애프터마켓) — 축이 거래소가 아니라 **ET 시각 창**이다. 값은
 *    `shared/us-session.ts` 의 `usSessionDeskId()` 산출물이고, 시간표는 그
 *    파일 하나에만 있다(규칙 12 — KST 고정 오프셋 하드코딩 금지).
 *
 *    주간거래 탭이 종전에 없었던 것은 시장 사실이 아니라 화면 상수의 누락이다.
 *    거래일 순서는 주간거래(ET 20:00) → 프리마켓(04:00) → 정규장(09:30) →
 *    애프터(16:00) 이고, 겹치는 구간의 거래소 귀속(BAQ/BAY/BAA vs NAS/NYS/AMS)은
 *    따지지 않는다 — 세션은 시각 창으로만 자른다.
 *
 * **현재 배선 상태**: 두 시장 모두 이 값이 데이터 경로를 실제로 가른다.
 * 국장은 요청 파라미터(`market=`)로, 미장은 `live/us.ts` 가 응답 배열을 시각
 * 창으로 잘라서 가른다(`filterBarsBySession` — 분봉/당일3분봉/호가 메타/스파크
 * 시드). 미장이 서버 파라미터를 쓰지 않는 이유는 `live/us.ts` 파일 주석에 있다
 * (탭마다 게이트웨이 캐시가 갈려 탭 전환이 1홉 재조회가 된다 — 규칙 13).
 */
export type DeskLiveSession = string;

/**
 * 계열/프레임이 실제로 속한 **세션 축**.
 *
 * 요청 세션(`DeskLiveSession`)과 이름이 겹치지만 의미가 다르다 — 이쪽은
 * "데이터가 스스로 밝힌 축"이고, 요청 세션은 "사용자가 고른 탭"이다. 규칙 12 는
 * 둘을 섞지 말라는 규칙이므로, 축은 **절대 요청 세션에서 찍지 않는다.**
 * 축을 읽을 수 없으면 `null`(축 불명)로 남긴다.
 *
 *  - 국장 `"J" | "NX" | "UN"` — **거래소** 축. 프레임의 LS `feed_mode` 가 자기서술한다.
 *  - 미장 `"daytime" | "premarket" | "regular" | "after"` — **ET 시각 창** 축.
 *    프레임은 `session_code`(ls-market-feed `sessions_us.go` 가 프레임의 현지
 *    시각으로 판정해 발행 → 게이트웨이 `Quote.SessionCode` → SSE)로, 봉은
 *    구간 시작 시각으로 판정한다. 어휘는 `shared/us-session.ts` 와 같은 계약본
 *    (`contracts/us-session-contract.json`)에서 온다.
 *
 * 두 축을 한 유니온에 둔 이유: 소비자(`DeskChartPanel`)가 "틱 축 == 봉 축"을
 * 시장을 모른 채 비교해야 하기 때문이다. 다만 **비교 실패 시 처리는 다르다** —
 * `isTimeWindowAxis()` 참고.
 */
export type DeskLiveAxis = "J" | "NX" | "UN" | "daytime" | "premarket" | "regular" | "after";

export type QuoteAxisContext = {
  axis: DeskLiveAxis | null;
  state: "open" | "closed" | null;
  tradingDate: string | null;
};

/** 서버가 판정한 현재 버킷의 권위 상태. 브라우저 달력/틱으로 추론하지 않는다. */
export type DeskCurrentBarState =
  | "present"
  | "not_expected"
  | "missing_retryable"
  | "seeded";

/**
 * 차트가 현재 버킷을 어떻게 다뤄야 하는지 서버 응답에서 보존한 메타데이터.
 * `expectedBucket`은 시장 존으로 계산된 서버 식별자이며, `retryAt`은 상태가 바뀔
 * 수 있는 다음 시장 경계다. `source=quote_seed`는 D 공식 정규장 시드만 허용한다.
 */
export type DeskCandleAuthority = {
  state: DeskCurrentBarState;
  currentBarTs: number | null;
  expectedBucket: string;
  stateAsOf: string;
  retryAt: string;
  source: string;
  tradingDate: string;
  expectedSourceAxis: string;
  liveLegOutcome: "bars" | "no_row" | "skipped" | "error";
  liveLegRows: number;
  skippedReason: string;
  providerErrorClass: string;
  providerErrorMessage: string;
  finality: "forming" | "provisional" | "final" | "";
};

/**
 * 라이브 틱 overlay 정책. 일봉 이상은 공식 정규장 봉 하나라는 계약 때문에
 * 국장은 전부 끄고, 미장 D만 정규장 축의 누적 거래량/가격 갱신을 허용한다.
 */
export type DeskLiveBarPolicy =
  | "server_authority"
  | "desk_all_sessions"
  | "official_regular_daily"
  | "off";

/**
 * 이 축이 **시각 창**인가(미장 세션), 아니면 **거래소**인가(국장).
 *
 * 축 불일치의 의미가 정반대라 소비자가 이걸 구분해야 한다:
 *  · 거래소 축(국장) — 계열은 하루 전체를 덮고 축은 "어느 거래소 집계인가"만
 *    말한다. 축이 달라도 **가격은 유효**하다(LS 는 통합 단일 채널이라 여기서
 *    가격까지 막으면 J/NX 탭이 영구히 멈춘다). 거래량만 막는다.
 *  · 시각 창 축(미장) — 계열이 그 시각 창으로 **이미 잘려 있다**. 축이 다른
 *    틱은 그 창 밖의 체결이므로 가격까지 쓰면 프리마켓 탭에 정규장 봉이 열린다
 *    (규칙 12 세션 혼입). 그래서 이 축에서는 표본을 통째로 버린다.
 */
export function isTimeWindowAxis(axis: DeskLiveAxis | null | undefined): boolean {
  return axis === "daytime" || axis === "premarket" || axis === "regular" || axis === "after";
}

/* ── 도메인/상태 ───────────────────────────────────────────────────────── */

/** 독립적으로 fetch/폴링되는 데이터 도메인. 실패도 도메인 단위로 격리된다. */
export type DeskLiveDomain =
  | "quote" // 구독종목 배치 시세 + 선택종목 타일
  | "hero" // 선택종목 상단 요약(52주/PER/시총 …)
  | "candles" // 상세 차트 캔들 + 파생 지표
  | "orderbook" // 호가 10단계 + 체결강도/호가강도 메타
  | "tape" // 체결 스트림(SSE)
  | "intraday" // 당일 3분봉
  | "technical" // 계산 지표(일봉에서 산출)
  | "flow" // 수급(국장 전용)
  | "news" // 종목 헤드라인
  | "community" // 커뮤니티
  | "stockInfo" // 기업개요·재무 요약·공시·증권사 리포트
  | "financials" // 재무(연/분기 손익, 5개년)
  | "agents" // TradingAgents 보고서
  | "account" // 계좌/보유/내 포지션
  | "orders"; // 주문 활동

export type DeskLiveOrigin = "live" | "sample";

export type DeskLiveDomainStatus = {
  origin: DeskLiveOrigin;
  /** origin:"live" 일 때 실제 동기화 시각(HH:MM:SS). */
  syncedAt?: string;
  /** 실패 사유 또는 부분 폴백 사유 — 상태 칩 title 에 노출된다. */
  error?: string;
};

export type DeskLiveStatus = Record<DeskLiveDomain, DeskLiveDomainStatus>;

export const DESK_LIVE_DOMAIN_LABELS: Record<DeskLiveDomain, string> = {
  quote: "시세",
  hero: "종목 요약",
  candles: "차트",
  orderbook: "호가",
  tape: "체결",
  intraday: "당일 3분봉",
  technical: "계산 지표",
  flow: "종목수급",
  news: "뉴스",
  community: "커뮤니티",
  stockInfo: "기업정보",
  financials: "재무",
  agents: "AI 분석",
  account: "계좌",
  orders: "주문",
};

export function buildEmptyDeskLiveStatus(): DeskLiveStatus {
  const out = {} as DeskLiveStatus;
  (Object.keys(DESK_LIVE_DOMAIN_LABELS) as DeskLiveDomain[]).forEach((d) => {
    out[d] = { origin: "sample" };
  });
  return out;
}

/* ── 오버레이 ──────────────────────────────────────────────────────────── */

/**
 * 라이브로 채워진 조각. 소비자는 필드별로 `overlay.x ?? mock.x` 병합한다.
 *
 * `intraday`/`flow`/`financials` 는 **Partial** 이다 — 실데이터 소스가 있는
 * 섹션만 라이브로 얹고(예: 3분봉 points 는 라이브, 저장 기록은 목업),
 * 나머지 섹션은 목업이 남는다. 어떤 섹션이 폴백인지는 status.error 에 적는다.
 */
export type DeskLiveOverlay = {
  auction?: AuctionIndication | null;
  /** H authority for the exact chart response currently rendered. */
  persistenceCoverage?: PersistenceCoverage | null;
  /** Optional evidence follows its domain snapshot, never candle authority. */
  candleEvidence?: IntradayDelivery | null;
  intradayEvidence?: IntradayDelivery | null;
  /** N15 server-bound all-session minute capability. */
  deskChart?: OverseasDeskChart | null;
  /** N15-F display-only D object. This type is not accepted by any writer API. */
  sessionFormingBar?: DeskSessionFormingBar | null;
  watchlist?: DeskInstrument[];
  /** U7 list success/empty/stale/error is independent of quote availability. */
  watchlistStatus?: import("./us-watchlist").DeskListState;
  tiles?: DeskTile[];
  hero?: DeskHeroStats;
  candles?: DeskCandle[];
  /** UC-5 price-bearing input, separate from display-only inferred minutes. */
  officialCandles?: DeskCandle[];
  indicators?: DeskIndicators;
  /** 시장 벤치마크 대비 상대강도. 일/주/월/년봉에서만 채운다. */
  rsSeries?: DeskLinePoint[];
  /** RS만 비운 제한된 사유. 캔들 도메인 자체는 계속 live다. */
  rsNote?: string;
  asks?: DeskLevel[];
  bids?: DeskLevel[];
  orderbookMeta?: DeskOrderbookMeta;
  tape?: DeskTrade[];
  intraday?: Partial<DeskIntraday>;
  /** 기록 보기 전용 상태. 당일 3분봉 폴과 별도인 lazy 레코더 조회 결과다. */
  intradayHistory?: DeskAuxiliaryStatus;
  technical?: DeskTechnical;
  flow?: Partial<DeskFlow>;
  peers?: DeskPeerRow[];
  news?: DeskNewsItem[];
  community?: DeskCommunity;
  /**
   * 기업개요·재무 요약·공시·증권사 리포트 4조각(`DeskStockInfoPanel` 의 `data`).
   *
   * 이 슬롯이 없어서 새 데스크의 기업정보 탭 절반이 "소스 미제공"으로 떠 있었다
   * — 소스(`/api/context/{market}/{ticker}/{company-overview,official,reports}`)는
   * 전부 status ok 인데 어댑터 계약에 자리가 없었던 것이다.
   *
   * **부분 채움이 정상이다.** 네 조각은 서로 다른 패널에서 오고 하나가 비는 것이
   * 실제 상태일 수 있다(예: 미장 공시 = `status:"empty"`). 비는 조각은 빈 배열로
   * 두고 그 사유를 `partialNote` 에 적는다 — 목업으로 메우지 않는다.
   */
  stockInfo?: DeskStockInfo;
  financials5y?: DeskFinancialSeries;
  financials?: Partial<DeskFinancials>;
  agentReports?: DeskAgentReport[];
  account?: DeskAccount;
  holdings?: DeskHolding[];
  myPosition?: DeskMyPosition | null;
  orders?: DeskOrder[];
  orderMeta?: DeskOrderMeta;
  /**
   * 주문 카드 "최근 주문/체결 내역"의 **이력 소스 상태** — 어댑터가 이력 조회를
   * 실제로 시도한 결과만 싣는다. 종전에는 페이지가 unsupported 상수를 주입해
   * 이력이 실제로 도착해도 "미제공" 고지가 남았다. 이력 도착=live,
   * 조회 실패=failed(+reason). 값이 없으면 아직 첫 응답 전이다.
   */
  orderHistory?: DeskAuxiliaryStatus;
  /**
   * `candles` 를 실제로 만들어 낸 세션 축. 지금까지는 `partialNote` 문자열로만
   * 남아 기계가 읽을 수 없었다 — 차트 틱 경로가 "스트림 축 == 봉 축" 을 판정해야
   * 거래량을 안전하게 누적할 수 있으므로 기계가 읽는 필드로 따로 싣는다(규칙 12).
   *
   * **`null` 은 "이 계열에는 세션 축이 없다"는 적극적 선언이다**(미장 일봉 이상 —
   * LS g3204 가 시각을 안 주고 네 탭이 같은 계열을 본다). `undefined`(필드 생략)와
   * 달리 오버레이 병합에서 직전 축을 덮어 지운다 — 분봉 탭에서 일봉 탭으로 옮길 때
   * 직전 세션 축이 남아 "세션으로 갈린 계열"인 척하지 않게 하려면 반드시 실어야 한다.
   */
  candleAxis?: DeskLiveAxis | null;
  /** 현재 버킷의 서버 권위 상태. 누락이면 구 서버로 보고 보수적으로 동작한다. */
  candleAuthority?: DeskCandleAuthority;
  /** 차트 틱 overlay 허용 범위. */
  liveBarPolicy?: DeskLiveBarPolicy;
  /** Optional KRX aftermarket extension support; null clears an older axis response. */
  aftermarketSupport?: AftermarketSupport | null;
};

/**
 * N15-F display-only D object, mapped 1:1 from the server `session_forming`
 * envelope (N15-R3-2). The browser never assembles or re-dates it: every
 * response replaces it wholesale, an identity change or an error discards the
 * old value, and expiry is the server lifetime measured on the local clock.
 */
export type DeskSessionFormingBar = {
  schemaVersion: 1;
  displayOnly: true;
  symbol: string;
  tradingDate: string | null;
  session: "daytime" | "premarket" | "regular" | "after" | null;
  sessionStartTs: number | null;
  windowStart: number | null;
  windowEnd: number | null;
  authorityGeneration: string | null;
  /** Server identity hash; a change means the old F is gone. */
  identityKey: string | null;
  /** Server as_of of this snapshot (late responses are rejected by it). */
  asOf: number | null;
  requestGeneration?: number | null;
  /**
   * UC-4 (G3/D6): minutes before this are the API-observed prefix; the active
   * session's later minutes may update the display cell from the socket only.
   */
  apiAuthorityBefore?: number | null;
  nextBoundaryTs: number | null;
  /**
   * `supply_paused` (N15-R3-3): a verified g3203 supply gap stopped the own
   * feed aggregate. It is never current, never no_trade and never final.
   */
  state: "available" | "no_trade" | "supply_paused" | "unavailable" | "stale";
  reason: string;
  kind: "provider_unsettled" | "quote_seed" | "own_feed_aggregate" | null;
  priceBasis: "official_regular" | string | null;
  /** The CURRENT value; only in `available`. Never the paused prefix. */
  bar: Readonly<DeskCandle> | null;
  /**
   * `supply_paused` only: the last verified prefix kept by the server (its
   * window/dataAsOf/evidenceGeneration are the fields of this object). It is
   * deliberately not `unsettled`: live ticks and LIVE/current styling never
   * touch it. Rendering it is R3-5's overlay decision; null otherwise.
   */
  lastObservedPrefix: Readonly<DeskCandle> | null;
  observedOneMinuteCount: number | null;
  verifiedNoTradeCount: number | null;
  requiredPrefixCount: number | null;
  evidenceGeneration: string | null;
  dataAsOf: number | null;
  /** Why dataAsOf is null (never filled with a request time). */
  dataAsOfReason: string | null;
  observedAt: number | null;
  validUntil: number | null;
  retryAt: number | null;
  /**
   * Monotonic (performance.now) deadline: receipt + (valid_until − served_at)
   * − whole request duration. Never compared with the wall clock.
   */
  deadlineMonoMs: number | null;
  /** True only when the server issued a positive lifetime (refresh at expiry). */
  hasServerLifetime: boolean;
  capability: "confirmed" | "unconfirmed";
  /** "lost" = the last poll failed: state unknown, no value shown. */
  connection: "ok" | "lost";
  diagnostics: import("@/lib/api/session-forming").SessionFormingDiagnostics | null;
  /** N15-R3-3 source TR + dated supply-policy statement (null = none sent). */
  supply: import("@/lib/api/session-forming").SessionFormingSupply | null;
};

/* ── 실시간 스트림 프레임 ──────────────────────────────────────────────── */

/**
 * 시세(체결) 스트림 한 프레임 — 게이트웨이 `/api/markets/realtime/stream` 의
 * `LsRealtimeQuote` 를 데스크 계약으로 정규화한 것.
 *
 * "정보 없음"과 0 을 구분한다: LS 가 안 실어 준 필드는 `null` 이다. 0 으로 메우면
 * 차트 거래량이 0 으로 리셋되거나 체결강도가 0% 로 표시된다.
 */
export type DeskLiveQuoteFrame = {
  code: string;
  price: number;
  change: number;
  changeRate: number;
  /** 이번 체결 수량 — 테이프 행과 분봉 거래량 증분에 쓴다. */
  tradeVolume: number;
  /** 당일 누적 거래량 — 일봉 거래량에만, 그것도 축이 일치할 때만. */
  accVolume: number | null;
  open: number | null;
  high: number | null;
  low: number | null;
  /** 체결강도(LS chdegree, %). 프레임에 없으면 null. */
  strength: number | null;
  /** 원본 체결시각 "HH:MM:SS" — 로컬 시계로 지어내지 않는다. */
  tradeTime: string;
  /** recv_ts(ms). 분봉 버킷 판정의 유일한 시각 근거. */
  ts: number;
  /** 프레임 자기서술 축(feed_mode). 읽을 수 없으면 null. */
  axis: DeskLiveAxis | null;
  /** Original KST/ET pairs agree on this absolute trade second; never recv_ts. */
  tradeTs: number | null;
  /** Source-described US trading date. It is never derived from recv_ts. */
  tradingDate: string | null;
  /** Producer-declared price convention. Missing/unknown cannot update a desk bar. */
  priceBasis: string | null;
};

/** 호가 스트림 한 프레임 — 사다리 순서는 `fetchOrderbook` 과 동일 규약. */
export type DeskLiveBookFrame = {
  code: string;
  /** 먼 매도호가가 배열 앞(사다리 상단). */
  asks: DeskLevel[];
  bids: DeskLevel[];
  totalAsk: number;
  totalBid: number;
  ts: number;
};

/* ── 차트 틱 버스 ──────────────────────────────────────────────────────── */

/**
 * 200ms flush 한 번을 접어 만든 **차트용 틱 1건**. 배치 안의 여러 체결을
 * 이미 fold 했으므로 차트는 flush 당 `series.update()` 를 한 번만 부른다.
 */
export type DeskLiveTick = {
  code: string;
  /** 배치 마지막 체결가 = 봉 close. */
  price: number;
  /** 배치 내 최고/최저 — 봉 high/low 누적용(마지막 값만 쓰면 꼬리가 잘린다). */
  batchHigh: number;
  batchLow: number;
  /** 배치 합산 체결량 — **분봉** 거래량 증분. */
  tradeVolume: number;
  /** 당일 누적 거래량 — **일/주/월/년봉** 거래량. 없으면 null. */
  accVolume: number | null;
  /** 프레임이 실어 준 당일 시가. 없으면 null. */
  open: number | null;
  ts: number;
  axis: DeskLiveAxis | null;
  tradeTs: number | null;
  priceBasis: string | null;
  requestGeneration: string | null;
};

/**
 * 틱 구독 버스 — **React 상태가 아니다.** identity 가 영원히 고정이라 차트가
 * prop 으로 받아도 memo 가 깨지지 않고, 구독은 effect 안에서만 일어나므로
 * 틱이 리렌더를 유발하지 않는다(규칙 14: 훅을 쪼개지 않고 리렌더만 격리).
 */
export type DeskTickSource = {
  subscribe: (listener: (tick: DeskLiveTick) => void) => () => void;
  /** 마지막 틱 — 60초 폴이 `setData` 로 봉을 갈아끼운 직후 재적용용. */
  getLast: () => DeskLiveTick | null;
};

/* ── 고빈도 스냅샷 ─────────────────────────────────────────────────────── */

/** 스트림이 채우는 종목별 시세 — 상단바 가격·사이드바 행이 읽는다. */
export type DeskLiveQuoteSnapshot = {
  /** REST 부트스트랩도 원래 서버 kind를 보존한다. 둘 다 표시용 상태다. */
  kind: "live_tick" | "snapshot";
  code: string;
  price: number;
  change: number | null;
  changeRate: number | null;
  strength: number | null;
  tradeTime: string;
  /** SSE 수신 시각. REST 부트스트랩은 틱/평가 경로에 못 들어가도록 0이다. */
  ts: number;
  axis: DeskLiveAxis | null;
  tradingDate: string | null;
  source: string;
  priceDate: string;
  quotedAt: number | null;
  observedAt: number | null;
  staleReason: string;
  durableAt: number | null;
};

/** 스트림이 채우는 호가 — `overlay.asks/bids` 보다 항상 최신이다. */
export type DeskLiveBookSnapshot = {
  code: string;
  asks: DeskLevel[];
  bids: DeskLevel[];
  /** 매수/매도 잔량비(%) — `deriveOrderbookStrength` 와 같은 정의. */
  orderbookStrength: number | null;
  /** 체결강도(%) — 호가 연결의 `tick` 이벤트에서만 취한다. */
  tradeStrength: number | null;
  /** 한쪽 호가가 아직 없으면 null. 0(locked)과 음수(crossed)는 실측 상태다. */
  spread: number | null;
  syncedAt: string;
  ts: number;
};

/**
 * `useDeskLiveData` 의 **고빈도** 반환값. 저빈도 `overlay` 와 분리돼 있어
 * 200ms flush 가 `overlay` 를 무효화하지 않는다(무거운 패널은 memo 로 보호).
 *
 * 값이 비어 있으면(초기/스트림 없음) 소비자는 지금처럼 `overlay ?? mock` 만
 * 쓰면 된다 — 이 스냅샷은 **덮어쓰기 우선순위가 가장 높은 얇은 층**이다.
 */
export type DeskLiveSnapshot = {
  /** 구독 전 종목의 최신 시세. 키는 어댑터 정규화 코드. */
  byCode: Record<string, DeskLiveQuoteSnapshot>;
  /**
   * 코드별 사이드바 스파크라인 계열(백필 시드 + 이 연결의 라이브 꼬리).
   *
   * `byCode` 안에 넣지 않은 이유: 곡선은 **프레임이 한 번도 안 온 종목에도**
   * 있어야 하는데(백필의 존재 이유), `byCode` 엔트리는 price/changeRate 를
   * 요구하므로 거기에 실으려면 없는 가격을 지어내게 된다. 값이 2개 미만인
   * 코드는 키가 없다 — 한 점은 곡선이 아니다.
   */
  sparkByCode: Record<string, number[]>;
  /**
   * 위 계열과 **인덱스 병렬**인 봉 시각(초 epoch). 3분봉 시드로 바꾸면서 생긴 값이다.
   *
   * 없으면 곡선을 균등 x축으로 그릴 수밖에 없고, 그러면 기록 공백(국장 통합의
   * 08:49:30→09:00:00, 미장의 KST 09:00~10:00)이 평범한 한 칸 계단으로 그려져
   * "한 틱 만에 튀었다"로 오독된다. 공백을 끊을지 이을지는 이 값을 받은 렌더러가
   * 정한다 — 여기서 점을 지어내 메우지 않는다.
   */
  sparkTimesByCode: Record<string, number[]>;
  /** 스파크라인이 비어 있는 사유(있으면). 없는 곡선을 지어내지 않는다. */
  sparkNote: string | null;
  /**
   * 선택 종목의 최신 시세 — `byCode[정규화된 선택 코드]` 를 훅이 대신 찾아 둔 것.
   * 소비자가 어댑터별 코드 정규화 규칙(`A000660` vs `000660`)을 알 필요가 없게
   * 한다. 프레임이 아직 없으면 `null` — 0 이나 폴 값으로 메우지 않는다.
   */
  selected: DeskLiveQuoteSnapshot | null;
  /** 선택 종목 호가. 스트림 미개통이면 null. */
  book: DeskLiveBookSnapshot | null;
  /** 선택 종목 체결 테이프(최대 60행). 스트림 미개통이면 null. */
  tape: DeskTrade[] | null;
  /** 차트 틱 버스 — identity 고정. */
  ticks: DeskTickSource;
  /** 마지막으로 **적용한** 시세/호가 프레임 시각(ms). 0=아직 없음. */
  quoteFrameAt: number;
  bookFrameAt: number;
  /**
   * 스트림이 **지금도** 프레임을 넣고 있는가. 훅이 0.5초 하트비트로 갱신한다.
   *
   * 소비자는 이 값이 참일 때만 스트림 스냅샷을 폴 값보다 우선해야 한다. 그렇지
   * 않으면 스트림이 죽은 뒤 화면이 얼어붙은 스냅샷에 갇힌다 — 폴은 stale-gate 가
   * 풀려 정상적으로 다시 도는데도 그 값이 죽은 스냅샷에 가려지기 때문이다.
   * (소비자가 직접 `Date.now() - quoteFrameAt` 을 계산하면 렌더가 불순해진다.)
   */
  quoteStreamAlive: boolean;
  bookStreamAlive: boolean;
  /**
   * 호가 SSE **파이프**가 살아 있나 — 연결 배지의 근거다.
   *
   * `bookStreamAlive`(데이터 신선도)와 다른 질문에 답한다. 조용한 시장에서는
   * 호가 프레임이 8~9초씩 안 오므로 그걸 연결 판정에 쓰면 정상 스트림이
   * 깜빡인다. 이쪽은 게이트웨이 하트비트(`event: hb`, 5초)로 갱신되어
   * 빈 시장에도 참으로 남는다.
   */
  bookPipeAlive: boolean;
  /**
   * 파이프가 죽은 **사유** — 피드 자체가 죽었나, 이 브라우저 스트림만 끊겼나.
   * 살아 있으면 null. `md:feed:status` 의 샤드 수로 가른다.
   */
  bookPipeNote: string | null;
};

/* ── 어댑터 계약 ───────────────────────────────────────────────────────── */

export type DeskLiveContext = {
  /** 선택 종목 코드(국장 6자리 / 미장 심볼). */
  code: string;
  session: DeskLiveSession;
  /** 차트 기간 id — `1m`…`240m` / `D` / `W` / `M` / `Y`. */
  timeframe: string;
  /** 첫 실제 종목 문맥에서 고정한 분봉 응답 상한. 회전·리사이즈로 바꾸지 않는다. */
  candleLimit?: number;
  /** Server-owned US current-session authority. Missing/expired means current data is unavailable. */
  usAuthority?: Readonly<SessionAuthority>;
  chartValidation?: "reconnect" | "session_transition" | "periodic";
  /** UC-4: renew an expired D forming lifetime from the server's last observation. */
  formingRenew?: boolean;
  /**
   * 이 회차 요청의 수명 — 종목/세션이 바뀌어 도메인 effect 가 정리되면 abort 된다.
   *
   * 훅은 원래도 취소된 회차의 결과를 **버렸다**(`cancelled` 가드). 이 신호는 거기에
   * 더해 **네트워크까지 끊기 위한 것**이다: context-service 기업정보 패널은 콜드
   * 빌드가 6~17초라, 종목을 빠르게 훑으면 버려질 요청이 그만큼 쌓인다.
   * 전달은 선택이다 — 신호를 읽지 않는 fetcher 는 지금까지의 동작 그대로다.
   */
  signal?: AbortSignal;
};

/**
 * 시세 스트림 전용 문맥 — **구독 전 종목**이 한 연결에 실린다(규칙 7: 종목당
 * 연결을 만들지 않는다). `code` 는 그 중 선택 종목이다.
 */
export type DeskLiveStreamContext = DeskLiveContext & { codes: string[] };

/**
 * 체결통보 스트림 문맥 — 코드 문맥이 아니라 **계좌/모드 문맥**이다.
 * 체결통보 WS(H0STCNI*·H0GSCNI*)는 tr_key 가 종목이 아니라 HTS ID 라 선택
 * 종목·세션과 무관하고, 훅도 종목/세션 전환에 이 연결을 끊지 않는다.
 */
export type DeskNoticeContext = {
  /** 거래 모드 — 실전/모의 TR id(…CNI0/…CNI9)를 가른다. */
  mode: string;
  /** 체결통보 tr_key = 실시간 사용자 id(HTS ID). 빈 값이면 훅이 아예 열지 않는다. */
  realtimeUserId: string;
};

/**
 * 체결통보 1건 — KIS notice 메시지(코어엔진 kis_ws.rs 정규화)를 데스크 어휘로
 * 옮긴 것. **수신 전용**이다(주문 전송·취소·정정 호출 없음 — S3 범위).
 * `fillQty`/`fillPrice` 는 **이번 통보분**이고(접수·거부 통보에서는 0 일 수
 * 있다), 잔량·원주문 정보의 권위는 여전히 REST 폴(fetchOrders)이다.
 */
export type DeskOrderNotice = {
  orderNo: string;
  /** 어댑터 정규화 코드(국장 6자리 / 미장 심볼). */
  code: string;
  name: string;
  side: DeskOrder["side"];
  fillQty: number;
  fillPrice: number;
  /** 통보 시각 "HH:MM:SS" 라벨 — 어댑터 배선(notice.ts)이 정규화한다. */
  fillTime: string;
  orderQty: number;
  isFill: boolean;
  isRejected: boolean;
  isAccepted: boolean;
};

/**
 * 도메인 fetch 결과 — 오버레이 조각 + 부분 폴백 사유(있으면).
 * throw 하면 도메인 전체 실패로 처리되고 화면에는 실패 사유가 남는다.
 */
export type DeskDomainPatch = {
  quoteError?: string;
  overlay: DeskLiveOverlay;
  /** 일부 섹션의 실데이터가 비었을 때 그 사유(상태 칩 title 노출). */
  partialNote?: string;
  /**
   * UC-4: nothing was confirmed (periodic check skipped / not connected /
   * failed). Keep the displayed overlay; only the status note changes.
   */
  retainOverlay?: boolean;
};

export type DeskDomainFetcher = (ctx: DeskLiveContext) => Promise<DeskDomainPatch>;

/** 도메인 내부의 별도 lazy 소스 상태(기록 보기·주문 이력). */
export type DeskAuxiliaryStatus = {
  phase: "pending" | "live" | "failed" | "unsupported";
  reason?: string;
};

export type DeskIntradayHistoryResult = {
  dates: string[];
  selectedDate: string | null;
  /** null은 해당 날짜 파일이 없다는 뜻이며, 화면에서는 빈 계열로 확정한다. */
  points: DeskIntradayPoint[] | null;
};

export type DeskIntradayHistoryFetcher = (
  ctx: DeskLiveContext,
  date?: string,
) => Promise<DeskIntradayHistoryResult>;

/**
 * 시장별 어댑터 — kr.ts / us.ts 가 **같은 모양**으로 구현한다.
 * 없는 도메인(미장 수급 등)은 필드를 생략하면 되고, 그 도메인은 영구히
 * `origin:"sample"` 로 남는다.
 */
export type DeskLiveAdapter = {
  market: MarketId;
  rules: DeskMarketRules;
  /** 도메인별 폴링 주기(ms). 생략 시 폴링 없음(1회 fetch). */
  intervals: Partial<Record<DeskLiveDomain, number>>;
  /**
   * UC-4: the candles interval is a periodic API check of the focused chart
   * (`validation=periodic`), not an interactive re-read.
   */
  periodicChartCheck?: boolean;
  /**
   * 코드 정규화 — 스트림 프레임의 코드와 화면 선택 코드를 같은 표기로 맞춘다.
   * 국장은 `A000660`/`000660` 표기가 섞여 들어와 이게 없으면 선택 종목 프레임을
   * 못 알아본다. 생략하면 항등 함수.
   */
  normalizeCode?: (code: string) => string;
  fetchQuote: DeskDomainFetcher;
  fetchHero?: DeskDomainFetcher;
  fetchCandles: DeskDomainFetcher;
  fetchOrderbook: DeskDomainFetcher;
  /** Independent indication patch; never changes orderbook success/failure. */
  fetchAuction?: DeskDomainFetcher;
  /**
   * 체결 테이프 스트림(SSE). 프레임이 올 때마다 최신 테이프(최대 60행)를
   * 콜백으로 준다. 반환값은 정리 함수. 연결 실패가 지속되면 콜백이 불리지
   * 않아 마지막 실데이터/빈 상태를 유지한다(EventSource 자체 재연결 + onDown 알림).
   */
  openTapeStream?: (
    ctx: DeskLiveContext,
    onTrades: (trades: DeskTrade[], syncedAt: string) => void,
    onDown: (error: string) => void,
  ) => () => void;
  /**
   * 시세 스트림(SSE) — **구독 전 종목 1연결**.
   *
   * 프레임은 어댑터 안에서 200ms 배치로 묶여 배열로 온다(배치 안 순서는 보존 —
   * 테이프가 체결 순서를 쓴다). 반환값은 정리 함수.
   *
   * 이 필드를 구현한 어댑터에서는 훅이 `openTapeStream` 을 **열지 않는다** —
   * 같은 `md:tick` 채널을 두 연결로 받으면 순서 역전으로 현재가가 뒤로 튀기
   * 때문이다. 테이프도 여기서 온 프레임으로 만든다.
   *
   * 필드를 생략하면 그 시장은 폴링 + `openTapeStream` 경로로 떨어진다.
   * **현재 kr/us 어댑터는 둘 다 이 필드를 구현한다** — 즉 지금 시점에 그 폴백
   * 경로를 타는 어댑터는 없다. 시장을 새로 붙일 때를 위한 확장점으로만 남긴다.
   */
  openQuoteStream?: (
    ctx: DeskLiveStreamContext,
    onFrames: (frames: DeskLiveQuoteFrame[], syncedAt: string) => void,
    onDown: (error: string) => void,
  ) => () => void;
  /**
   * 사이드바 스파크라인 백필 — 구독 목록 **전 종목 1콜**(규칙 7). 반환은
   * 코드→당일 계열이고, 기록이 없는 코드는 **키를 생략한다**("조회했는데 없음"과
   * "아직 안 물어봄"을 훅이 구분해야 한다).
   *
   * 세션 문맥이 있는 시장은 반드시 `ctx.session` 계열을 돌려준다(규칙 12).
   * 시드가 왜 이 소스여야 하는지는 `live/spark.ts` 파일 주석에 적어 뒀다.
   */
  fetchSparkSeed?: (ctx: DeskLiveStreamContext) => Promise<SparkSeedResult>;
  /**
   * 이 시장의 시드가 **세션별로 다른 계열인가**. 국장은 참이다 — 레코더가
   * regular/nxt/integrated 를 각각 다른 파일로 쓰고 기록 창도 다르다(실측
   * 09:00 시작 124점 vs 08:00 시작 223점).
   *
   * 미장도 참이다. 종전에는 게이트웨이 `normalizeTrendSession` 이 미장 요청의
   * 세션 토큰을 무조건 빈 문자열로 죽여 세 탭 응답이 바이트 단위로 같았는데,
   * 지금은 그 함수가 `ussession.Parse` 로 미장 토큰을 흡수하고 레코더도 세션이
   * 열린 구간에만 `.../{symbol}/sessions/{session}/{date}.json` 을 따로 쓴다
   * (`market_trends.go` recordOverseasQuotes / seriesPath). 즉 세션마다 실제로
   * 다른 기록 창이 있고, `live/us.ts fetchSparkSeed` 가 그 세션을 넘긴다.
   *
   * 세션별 파일은 이 배선 배포 뒤 장이 한 번 열려야 생긴다 — 그때까지는 us.ts 가
   * 세션 미분리 레거시 계열로 1콜 더 내려가고 **그 사실을 note 로 화면에 낸다**
   * (섞인 계열에 세션 라벨을 붙여 내보내지 않는다).
   *
   * 훅은 이 값으로 **세션 전환 시 시드를 버릴지**를 정한다. 거짓인데 버리면
   * 곡선이 깜빡였다가 같은 값으로 돌아오고 그 사이 큰 응답을 다시 받는다.
   */
  sparkSeedSessionScoped?: boolean;
  /**
   * 호가 스트림(SSE) — **선택 종목 1연결**. 200ms 배치의 최신 1건만 준다
   * (호가는 스냅샷이라 중간 프레임을 버려도 손실이 없다).
   *
   * `strength` 는 같은 연결의 `tick` 이벤트에서 온 체결강도다. 이 연결의 체결
   * 프레임은 **가격에 쓰지 않는다** — 가격 권위는 `openQuoteStream` 하나로 고정.
   */
  openOrderbookStream?: (
    ctx: DeskLiveContext,
    onBook: (
      book: DeskLiveBookFrame,
      tradeStrength: number | null,
      syncedAt: string,
    ) => void,
    onDown: (error: string) => void,
    /**
     * **파이프가 살아 있다**는 신호. 어떤 프레임이든(하트비트 `hb` 포함) 도착할
     * 때마다 부른다.
     *
     * `onBook` 과 갈라 두는 이유: `onBook` 은 **호가가 움직였다**는 뜻이라
     * 마감 후 조용한 종목에서는 8~9초씩 안 온다. 그걸 연결 판정에 쓰면 정상
     * 스트림이 `REST 폴백` 으로 깜빡인다(2026-08-19 079550 실측 — 같은 시각
     * 피드는 23/23 정상이었다). 연결 배지는 이쪽을, REST 폴 트리거는
     * `onBook` 쪽 신선도를 본다.
     */
    onAlive?: () => void,
    onAuction?: (row: AuctionIndication | null) => void,
  ) => () => void;
  fetchIntraday?: DeskDomainFetcher;
  /**
   * 트렌드 레코더 저장 기록. 최초 date 생략 1콜로 날짜+최신 계열을 받고,
   * 다른 날짜는 사용자가 칩을 고를 때만 조회한다. 캐시는 훅이 소유한다.
   */
  fetchIntradayHistory?: DeskIntradayHistoryFetcher;
  fetchTechnical?: DeskDomainFetcher;
  fetchFlow?: DeskDomainFetcher;
  /**
   * 수급 스트림(SSE) — 프레임마다 flow 오버레이 **조각**을 준다(테이프와 같은 모양).
   * `fetchFlow` 폴링을 대체하지 않는다: 폴링이 기준선을, 스트림이 최신 분 증분을
   * 채우고 둘은 같은 시계열 스토어(`live/investor.ts`)에 병합된다.
   * 실시간 소스가 없는 세션/시장이면 아무 것도 열지 않고 onDown 만 알린다
   * (조회형 폴링이 그대로 카드를 유지한다 — CLAUDE.md 규칙 11).
   */
  openFlowStream?: (
    ctx: DeskLiveContext,
    onPatch: (patch: Partial<DeskFlow>, syncedAt: string) => void,
    onDown: (error: string) => void,
  ) => () => void;
  fetchNews?: DeskDomainFetcher;
  fetchCommunity?: DeskDomainFetcher;
  /**
   * 기업개요·공시·증권사 리포트 + 재무 요약. 콜드 빌드가 6~17초라 재무·뉴스와
   * **다른 도메인**으로 떼어 폴 주기를 길게 잡는다(`intervals.stockInfo`).
   * 재무 요약은 `fetchFinancials` 가 이미 받는 응답을 재사용한다 —
   * `live/context-panel.ts` 의 프라미스 캐시가 두 호출을 하나로 합친다.
   */
  fetchStockInfo?: DeskDomainFetcher;
  fetchFinancials?: DeskDomainFetcher;
  fetchAgents?: DeskDomainFetcher;
  fetchAccount?: DeskDomainFetcher;
  fetchOrders?: DeskDomainFetcher;
  /**
   * 체결통보 스트림(WS) — **계좌/모드 단위 1연결**(선택 종목 무관, 규칙 7).
   * 접수·체결·거부 통보를 받는 대로 `onNotice` 로 넘기고, `onStatus` 로 실제
   * 연결 상태를 알린다 — `orderMeta.noticeConnected` 배지는 이 값만 근거로
   * 한다(폴 경로가 연결 상태를 지어내지 않는다). 반환값은 정리 함수.
   * **수신 전용이다** — 주문 전송/취소/정정 호출은 이 계약에 없다(S3 범위).
   */
  openNoticeStream?: (
    ctx: DeskNoticeContext,
    onNotice: (notice: DeskOrderNotice) => void,
    onStatus: (connected: boolean) => void,
  ) => () => void;
};

export type DeskMarketRules = {
  initialSession: (defaultSession: DeskLiveSession) => DeskLiveSession;
  authorityExchange: (selected: string, selectedExchange: AuthorityExchange | null) => AuthorityExchange | null;
  timeZone: "Asia/Seoul" | "America/New_York";
  expectedAxis: (session: DeskLiveSession) => DeskLiveAxis | null;
  quoteAxisContext: (session: DeskLiveSession, usAuthority?: Readonly<SessionAuthority>) => QuoteAxisContext;
  lastKnownAxis: (quoteAxis: string) => DeskLiveAxis | null;
  frameScope: "all" | "trading-date";
  reopenClosedAxisOnNewDay: boolean;
  historySession: (session: DeskLiveSession) => DeskLiveSession;
  candleSession: (session: DeskLiveSession, timeframe: string) => DeskLiveSession;
  resetOverlayOnSessionChange: (next: DeskLiveOverlay) => DeskLiveOverlay;
  intradayTodayMode: boolean;
  tickGenerationSource: "deskChart" | "none";
  requiresSessionAuthority: boolean;
  fmt: { price: (n: number) => string; qty: (n: number) => string };
  lastKnownCodeAccepted: (code: string) => boolean;
};

/* ── 공용 유틸 ─────────────────────────────────────────────────────────── */

/** 동기화 시각 라벨(HH:MM:SS, 로컬). */
export function nowTimeLabel(): string {
  return new Date().toLocaleTimeString("ko-KR", {
    hour12: false,
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

export function errorMessage(error: unknown, fallback: string): string {
  return error instanceof Error && error.message ? error.message : fallback;
}
