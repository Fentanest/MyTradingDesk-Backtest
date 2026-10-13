/**
 * 공용 데스크 표현 계약.
 *
 * 국장/미장 보드는 이미 슬롯 단위로 1:1 대응한다(Hero / Chart / Intraday /
 * Orderbook / OrderActivity / TradePanel / Technical). 여기 타입들은 그 슬롯을
 * **한 벌의 컴포넌트로 합치기 위한 계약**이고, 국장·미장 정식 데스크가
 * 데이터로 먼저 검증한 뒤 실제 보드가 라이브 데이터를 그대로 넣는 것이 목표다.
 *
 * 원칙: **표현(presentation)과 데이터를 분리**한다.
 *  - `MarketPresentation` = 시장마다 고정인 것(통화 포맷, 세션 이름, 거래소 라벨)
 *  - 시세·호가·체결은 매번 바뀌므로 컴포넌트 props 로 따로 받는다
 * 이렇게 나눠야 개발 샘플과 정식 라이브가 같은 컴포넌트를 쓸 수 있다.
 */

export type MarketId = "kr" | "us";

export type DeskInstrument = {
  code: string;
  name: string;
  /** 주문·상세 조회에 쓰는 원 거래소 코드(NAS/NYS/AMS 등). */
  exchange?: string;
  /** Missing quote never removes list membership or invents zero. */
  price: number | null;
  rate: number | null;
  /** U7 retained source proof and local validation instant, never source acquisition. */
  quoteFrame?: import("./live/stream").LsTickFrame;
  quoteValidatedAt?: number;
  /**
   * 사이드바 스파크라인이 그릴 **실측 체결가 꼬리**(오래된 값이 앞).
   * 없거나 2개 미만이면 곡선을 그리지 않는다 — 등락률을 시드로 난수 곡선을
   * 만들던 종전 구현이 라이브 모드에서도 가짜 그래프를 그렸다.
   */
  /**
   * 사이드바 곡선 계열. 값만 주면 균등 x 로 그리고, `{ts, v}` 로 주면 **시간
   * 비례 x + 공백 표기**가 켜진다(`spark-path.ts`). 기록 공백이 30초 구간과
   * 같은 폭으로 그려져 "한 틱 만에 튀었다"로 오독되던 것을 막기 위한 축이다.
   */
  spark?: number[] | { ts: number; v: number }[];
};

export type DeskLevel = { px: number; qty: number };

/**
 * 호가창 부가 정보 — 실제 `DomesticOrderbookCard` 가 함께 싣는 것들.
 * 가격/잔량만 그리면 체결강도·호가강도·예상체결가·연결상태가 통째로 빠진다.
 */
export type DeskOrderbookMeta = {
  /** 체결강도(%) */
  tradeStrength: number | null;
  tradeStrengthStatus: "live" | "idle";
  /** 호가강도(%) — 매수/매도 잔량 비 */
  orderbookStrength: number | null;
  /** 단일가 구간의 예상 체결가/체결량 */
  auctionNote?: string | null;
  expectedPrice: number | null;
  expectedVolume: number | null;
  /** 최우선 매도-매수. 한쪽 호가가 없으면 null, locked/crossed는 0/음수를 보존한다. */
  spread: number | null;
  origin: "sample" | "live";
  connected: boolean;
  /**
   * `connected === false` 일 때 어디가 끊긴 것인지. 배지 title 에 붙는다.
   * "연결 끊김"만으로는 LS 피드가 죽은 것인지 이 브라우저 스트림만 끊긴
   * 것인지 알 수 없어, 다음 사람이 매번 Redis 를 열어 보게 된다.
   */
  disconnectNote?: string | null;
  syncedAt: string;
  error?: string | null;
  /** 선택 세션이 주문 접수 전용/제한 상태인지(다른 실행 창과 겹칠 수 있음) */
  orderEntryOnly: boolean;
  /**
   * 지금 그려진 사다리의 **거래소 축**(J/NX/UN). 통합(UH1) 프레임은 같은 가격
   * 사다리 위에 krx/nxt/통합 잔량을 함께 싣기 때문에, 어느 축 잔량을 보고 있는지
   * 화면에 드러나지 않으면 사용자가 판별할 방법이 없다(제보 "통합인데 NXT 호가").
   */
  axis?: "J" | "NX" | "UN";
  /** 축 표기 옆에 붙일 짧은 사유(예: "선택 세션 LS 호가 없음"). */
  axisNote?: string | null;
};

export type DeskTrade = {
  t: string;
  px: number;
  qty: number;
  side: "매수" | "매도";
};

export type DeskTile = {
  label: string;
  value: string;
  /** `ds-up` / `ds-down` / "" — 방향 강조가 필요한 타일만 */
  tone?: string;
};

export type DeskPeerRow = {
  label: string;
  value: string;
  /** 양수=상승 톤, 음수=하락 톤, 0=중립 */
  rate: number;
};

/**
 * 세션 탭 하나.
 *
 * `id` 는 **어댑터에 그대로 넘어가는 세션 파라미터**다(국장 J/NX/UN,
 * 미장 daytime/pre/regular/after). 종전에는 여기 라벨만 두고 화면 쪽 상수
 * 배열(`SESSION_IDS`)과 **인덱스로 짝지어** 있었다 — 미장에 주간거래 탭을
 * 하나 넣는 순간 라벨과 id 가 조용히 한 칸씩 어긋나는 구조라, 짝을 계약
 * 안에서 묶는다.
 *
 * `active`(활성 세션 하드코딩)는 뺐다. "지금 어느 세션인가"는 상수가 아니라
 * **시계가 답하는 값**이다(미장은 `shared/us-session.ts` 의 ET 시각 창). 상수로
 * 박아 두면 휴장일에도 "정규장 활성"으로 그려진다.
 */
export type DeskSession = {
  /** 어댑터 세션 파라미터 = 탭 id. */
  id: string;
  /** 탭에 찍히는 짧은 이름. */
  label: string;
  /**
   * 이 세션을 고른 동안 상단바 거래소 자리에 찍을 축 표기.
   *
   * 국장은 세션 탭이 곧 거래소 축(J/NX/UN)이라 축 이름이 그대로 오고, 미장은
   * 거래소가 아니라 **ET 시각 창**이라 창 범위를 함께 적는다(규칙 12 — 미장
   * 세션은 거래소 귀속이 아니라 시각으로만 갈린다).
   */
  axisLabel: string;
};

export type MarketPresentation = {
  id: MarketId;
  deskLabel: string;
  exchange: string;
  /** 시장 고유 기능. 수급 탭은 국장에만 존재하며 데이터 도착 여부로 숨기지 않는다. */
  hasFlow: boolean;
  /**
   * 세션 탭 — **거래일 순서**로 싣는다.
   * 국장=정규장/NXT/통합, 미장=주간거래/프리마켓/정규장/애프터.
   */
  sessions: DeskSession[];
  /**
   * 첫 진입 탭(`sessions[].id` 중 하나).
   *
   * 미장은 화면이 마운트 직후 **현재 세션**으로 한 번 옮기고(시계 판독),
   * 장이 닫혀 있으면 이 값에 머문다. 서버 렌더와 브라우저가 다른 탭을 그리지
   * 않도록 초기값 자체는 시계를 읽지 않는 상수여야 한다.
   */
  defaultSession: string;
  /** 국장은 정수 원, 미장은 소수 2자리 달러 */
  price: (n: number | null) => string;
  qty: (n: number) => string;
  /** 차트 우측 가격축 최소 호가 단위. 국장 1원, 미장 0.01달러. */
  priceMinMove: number;
  /** 우측 하단 슬롯 제목. 국장=투자자별 수급, 미장=연장거래/파생 */
  peerLabel: string;
};

/** 차트 크롬. `token`=데스크에 녹임(투명 배경), `tv`=TradingView 자체 크롬 */
export type DeskChartChrome = "token" | "tv";

export type DeskCandle = {
  socketGeneration?: number;
  socketLastEvent?: string;
  socketLastTradeTs?: number;
  time: number;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
  /**
   * 진행 중(미확정) 봉 — 오늘 일봉이거나 아직 끝나지 않은 주/월/연 버킷.
   * 게이트웨이 `daily-candles` 가 실어 주는 서버 권위 표식이다(`DailyLiveBar`).
   * 라이브 틱을 마지막 봉에 덧칠해도 되는지 판정하는 1순위 근거 — 클라이언트가
   * 로컬 시계로 "오늘인가"를 계산하면 휴장/시차/세션 경계에서 전 거래일 봉을
   * 덧칠한다. 표식이 없는 폴백 경로에서는 `undefined` 다.
   */
  unsettled?: boolean;
  /** N9 서버 권위 분봉의 형성/마감 상태. */
  finality?: "forming" | "final";
  /** 서버 수신이 버킷 시작부터 연속이었는지. finality와 독립이다. */
  captureCoverage?: "complete" | "partial";
  /** 서버가 판정한 거래일. 브라우저 로컬 달력으로 복원하지 않는다. */
  tradingDate?: string;
  /** 봉 단위 provenance (`store` | `ls` | `quote_seed` 등). */
  origin?: string;
  /** Server-owned US session attribution for all-session minute display. */
  marketSession?: "daytime" | "premarket" | "regular" | "after" | null;
  attribution?: "confirmed" | "unconfirmed";
  attributionReason?: string;
  evidenceState?: "final" | "forming" | "no_trade" | "unavailable" | "conflict";
  evidenceReason?: string;
  /** UC-5 display-only inference; never a storage, ledger, or indicator proof. */
  estimate?: "no_trade_display" | "contains_estimated_minutes";
  estimatedMinuteCount?: number;
};

/** 가격축과 독립인 차트 선 한 점(RS 등). */
export type DeskLinePoint = { time: number; value: number };

/** 차트 오버레이/서브패널 시리즈. null 은 미산출 구간(워밍업). */
export type DeskIndicators = {
  ma5: (number | null)[];
  ma20: (number | null)[];
  ma60: (number | null)[];
  ma120: (number | null)[];
  wma30: (number | null)[];
  bbUpper: (number | null)[];
  bbLower: (number | null)[];
  rsi14: (number | null)[];
};

/* ── 데스크 기능 패널 데이터 ────────────────────────────────────────────
 * 실제 보드의 패널들과 1:1 대응한다:
 *   IntradayTrend / Technical / OrderActivity / StockInfo / InvestorFlow /
 *   Community. 전부 props 로 받아 프리뷰는 목업을, 실 보드는 라이브를 넣는다.
 * -------------------------------------------------------------------- */

/**
 * 당일 3분봉 한 점. `t` 는 표시용 라벨(HH:MM).
 * 트렌드 레코더의 저장 기록은 가격만 보존하므로 `volume` 은 선택적이다.
 */
export type DeskIntradayPoint = {
  t: string;
  value: number;
  volume?: number | null;
  ts?: number;
  plotTs?: number;
  tsEnd?: number;
  gapBefore?: boolean;
  stale?: boolean;
  sourceAcquiredAt?: string | null;
  marketSession?: "daytime" | "premarket" | "regular" | "after" | null;
  attribution?: "confirmed" | "unconfirmed";
  attributionReason?: string;
};
export type DeskTodayWindow = { startTs: number | null; endTs: number | null; asOf: string; tradingDate: string; coverage: "complete" | "partial" | "unavailable"; status: string };


export type DeskIntraday = {
  points: DeskIntradayPoint[];
  /** 거래량가중평균가 — 실 보드도 기준선으로 그린다 */
  vwap: number | null;
  prevClose: number | null;
  today?: DeskTodayWindow | null;
  /** 기록 보기 탭에서 고를 수 있는 저장 날짜 — 실 패널의 "저장 날짜 칩" */
  recordedDates: string[];
  /** 날짜별 저장된 추세 */
  recorded: Record<string, DeskIntradayPoint[]>;
};

/**
 * 계산 지표 — 실제 `DomesticTechnicalCard` 는 4그룹으로 묶고 지표마다
 * "무엇을 보는 값인지"를 함께 적는다. 값만 나열하면 해석을 못 한다.
 */
export type DeskTechnicalGroup = {
  title: "추세" | "모멘텀" | "변동성" | "거래량";
  caption: string;
  rows: { label: string; value: string; role: string; tone?: string }[];
};

export type DeskTechnical = {
  groups: DeskTechnicalGroup[];
  /** 0~100 오실레이터는 게이지로 보인다 */
  gauges: { label: string; value: number; min: number; max: number; zones: [number, number]; zoneLabels: [string, string, string] }[];
};

export type DeskOrder = {
  requestedVenue?: string;
  orderVenue?: string;
  originalOrderNo?: string;
  brokerPriceType?: string;
  priceTypeLabel?: string;
  time: string;
  side: "매수" | "매도";
  /** 시장가 주문은 가격이 없다 */
  priceType: "지정가" | "시장가";
  price: number | null;
  qty: number;
  /** 미체결 수량 — 0 이면 전량 체결 */
  openQty: number;
  /** 실제 카드가 쓰는 상태 — 예약주문·거부 포함 */
  status: "접수" | "부분체결" | "체결" | "거부" | "취소" | "예약";
  /** 실시간 체결통보(H0STCNI0/H0STCNI9)로 들어온 건인지 */
  fromNotice?: boolean;
  /**
   * 주문번호(odno) — S3 취소/정정 배선·체결통보 병합·미체결/이력 dedup 의
   * **공통 선행 식별자**. 목업 행에는 없다(optional). 이 값 없이 인덱스 key 로
   * 행을 세우면 병합 후 재정렬 때 React 가 행을 엉뚱하게 재사용한다.
   */
  orderNo?: string;
  /** 주문 조직번호(ord_orgno) — KIS 취소/정정 요청의 필수 파라미터. */
  orgNo?: string;
  /** 종목 코드 — 주문 조회는 계좌 단위라 선택 종목과 다를 수 있다. */
  code?: string;
};

/** 주문 패널 상태 — 실제 카드는 인증/동기화 상태를 함께 보여준다. */
export type DeskOrderMeta = {
  authRequired: boolean;
  syncing: boolean;
  /**
   * 체결통보 WS **실제** 연결 상태. optional 인 이유: 이 값을 아는 것은
   * WS 를 소유한 훅(useDeskLiveData 의 openNoticeStream 배선)뿐이라, REST 폴
   * 경로(어댑터 fetchOrders)는 필드를 비워 두고 훅이 적용 시점에 찍는다 —
   * 폴이 false 를 지어내면 연결돼 있는데도 배지가 15초마다 "대기"로 튄다.
   */
  noticeConnected?: boolean;
  syncedAt: string;
};

/**
 * 종목 정보 4섹션 — context-service 의 `company-overview` / `financials` /
 * `official` / `reports` 패널에 1:1 대응한다.
 *
 * 값이 **없을 수 있는 필드는 전부 optional** 이다. 소스가 안 주는 목표가를 빈
 * 문자열로, 안 주는 YoY 를 `0` 으로 메우면 화면에 "목표가 없음"이 아니라
 * "괴리 +0.0%"라는 **없는 진술**이 선다(가짜 데이터 금지 규약).
 */
export type DeskStockInfo = {
  facts: { label: string; value: string }[];
  /** `yoy` 는 소스가 전년 값을 함께 줄 때만. 없으면 표에 `―` 로 남는다. */
  financials: { label: string; value: string; yoy?: number }[];
  /** `href` 는 원본(DART/SEC) 링크. 피드에 원문 URL 이 없는 건은 생략한다. */
  filings: { date: string; title: string; source: string; href?: string }[];
  /**
   * `date` 는 발행일. 목표가를 싣지 않는 리포트가 있어 `target`/`rate` 는 optional.
   *
   * `hrefIsHub` 는 **그 링크가 글 원문이 아니라 종목/커버리지 목록 페이지**라는
   * 표시다. 소스가 per-item URL 을 주지 않는 경우가 실제로 있다(실측 2026-08-04:
   * us/NVDA `action_entries[].link` 5건 전부 `""`, kr/000660 씽크풀 엔트리는 전건
   * 같은 `https://www.thinkpool.com/item/000660`). 이걸 그냥 `href` 로만 실으면
   * 화면에 「원문 열기」가 뜨는데 눌러 보면 목록으로 간다 — KIS 헤드라인을 걷어낸
   * 이유와 **똑같은 결함**이라, 링크가 있는 척하지 않도록 화면이 어휘와 스타일을
   * 바꿔 그린다(`DeskOpenSource` 의 `hub`).
   */
  reports: {
    date: string;
    broker: string;
    title: string;
    target?: string;
    rate?: number;
    href?: string;
    hrefIsHub?: boolean;
  }[];
};

export type DeskFlowRow = {
  date: string;
  /** 투자자별 순매수(양수=순매수). 국장은 외국인/기관/개인, 미장은 대체 지표 */
  values: number[];
};

export type DeskFlow = {
  columns: string[];
  rows: DeskFlowRow[];
  unit: string;
  /** 매수/매도 상위 회원사 — 실제 수급 카드가 함께 싣는 정보 */
  members: { buy: { name: string; qty: number }[]; sell: { name: string; qty: number }[] };
  /** 외국계 시간흐름 — HTS [0433] 대응 장중 순매수 수량 흐름 */
  foreignIntraday: { t: string; net: number }[];
  /** Gateway의 foreign_time_trend_status를 섹션 단위로 보존한다. */
  foreignIntradayStatus: "unsupported" | "unavailable" | "live";
  /** HTS 0442 장중 기관 추정 — 확정 전 가집계 */
  institutionEstimate: {
    asOf: string;
    slots: { t: string; values: number[] }[];
    columns: string[];
  };
  /**
   * 오늘 장중 추정 수량 흐름 — 실제 카드의 "당일 시간별(차수별) 기관·외국인 수급"
   * 꺾은선. 실 응답 `intraday_estimate.slots` 의
   * foreignNetQty/institutionNetQty/combinedNetQty 에 1:1 대응하며,
   * **시간순(1차 → 최신)** 으로 정렬해 싣는다 — 차트는 배열 순서대로 그린다.
   * (`institutionEstimate` 표와 소스는 같지만, 표는 최신이 위·컬럼이 유동이라
   *  차트 계약을 필드로 분리해 계열을 지어내지 않는다.)
   */
  institutionIntraday: {
    /** 슬롯 라벨 — 실 응답 label 그대로(예: "1차 추정 (09:30/10:00)") */
    slots: { t: string; foreign: number; institution: number; combined: number }[];
    /** 실 응답 note — "장중 추정치는 외국인/기관 집계만 제공됩니다." */
    note?: string;
  };
  /**
   * 오늘 시장 전체 투자자별 누적 순매수(LS t1602 summary).
   * **종목 단위** 장중 세부 기관 분류는 거래소가 발표하지 않으므로(위
   * institutionIntraday 가 외국인/기관계뿐인 이유), 기관별 세분화는 이
   * **시장 전체 축**으로 제공한다. 대금(백만원 응답 → 억원 환산)만 싣는다 —
   * 수량 필드는 단위 미검증이라 표기하지 않는다(실측: 기관 세부 합 = 기관계,
   * 전 주체 합 ≈ 0 항등식으로 대금 분류 의미 검증 완료).
   */
  marketInvestorToday?: {
    asOf: string;
    rows: { label: string; group: "주체" | "기관 세부" | "기타"; netAmtEok: number }[];
    note?: string;
  };
  /**
   * 오늘 시장 전체 시간대별 투자자 순매수 **곡선**(LS t1602 시간대별투자자
   * 매매추이). 위 marketInvestorToday(t1602 summary 스냅샷 바)와 같은
   * 카드에 시간축 곡선을 추가한다 — 스냅샷은 "지금 얼마", 곡선은 "언제부터
   * 쌓였나"를 답한다. `groups` 는 DeskSeriesChart(periods+series) 계약에
   * 바로 꽂히는 모양: 주체(개인/외국인/기관계) 1차트 + 기관 세부 7계열 1차트.
   * 값 단위는 `unit`(실측: t1602 금액 응답 백만원 → 억원 환산해 싣는다 —
   * 아래 스냅샷 바와 같은 단위로 맞춰 카드 안에서 눈금이 호환되게).
   */
  marketInvestorIntradaySeries?: {
    /** HH:MM 시간축(오름차순) */
    times: string[];
    groups: {
      title: "주체" | "기관 세부";
      series: { label: string; values: (number | null)[] }[];
    }[];
    unit: string;
    asOf: string;
    note?: string;
  };
  /** 회원사 합산 현재치 */
  memberTotals: { label: string; value: number }[];
};

/**
 * 커뮤니티 글 — 실제 `CommunityPost` 필드를 그대로 따른다.
 * 종전에는 `sentiment`(감성)라는 **실제에 없는 필드**를 내가 지어내 넣고,
 * 정작 실제에 있는 좋아요·조회수·보유상태·매매맥락·이미지를 빠뜨렸다.
 */
export type DeskCommunityPost = {
  title: string;
  author?: string;
  topic?: string;
  writtenAt: string;
  url: string;
  excerpt?: string;
  likeCount?: number;
  replyCount?: number;
  readCount?: number;
  /** 작성자의 보유 상태 — 실제 응답이 싣는 값(예: "보유중") */
  holdingStatus?: string;
  /** 매매 맥락 태그 */
  tradeContext?: string[];
  imageUrls?: string[];
};

/**
 * 커뮤니티 소스 — 소스별 수집 상태를 함께 보여준다.
 * 국장은 토스/네이버/씽크풀 3소스, 미장은 Reddit/StockTwits 2소스가 기본이며
 * 패널은 **소스 개수만큼 열을 잡는다**(국장 3열 / 미장 2열 × 글 2열 = 4열).
 */
export type DeskCommunitySource = {
  source: string;
  sourceLabel: string;
  status: "ok" | "empty" | "unavailable";
  note?: string;
  /** 소스별 갱신 시각(`last_refresh_at`). 없으면 패널 공통 갱신 시각을 쓴다. */
  refreshedAt?: string;
  posts: DeskCommunityPost[];
};

/** 커뮤니티 패널 전체 — 동기화 메타 포함. */
export type DeskCommunity = {
  market: "domestic" | "overseas";
  sources: DeskCommunitySource[];
  origin: "sample" | "live";
  refreshedAt: string;
  stale?: boolean;
  staleReason?: string | null;
  error?: string | null;
};

/**
 * 종목 상단 요약 — 실제 Hero 섹션이 싣던 값들.
 * 시가/고가/저가만 남기면 트레이더가 늘 보던 거래대금·52주·PER 이 사라진다.
 */
export type DeskHeroStats = {
  rows: { label: string; value: string; tone?: string }[];
};

/** 차트 기간 — 실제 데스크와 같은 세분화(분봉 + 일/주/월/년). */
export type DeskTimeframe = { id: string; label: string; group: "분" | "기간" };

/** 데스크 메인 영역 탭 — 실제 보드의 패널 구성과 같다. */
export type DeskTabId =
  | "chart"
  | "intraday"
  | "technical"
  | "info"
  | "flow"
  | "community"
  | "account";

/** 모바일 고정 차트 아래의 표현 탭. 차트 자체는 상단에 항상 렌더된다. */
export type DeskMobileTabId =
  | "orderbook"
  | "tape"
  | "orders"
  | Exclude<DeskTabId, "chart">;

export type DeskMobileTab = { id: DeskMobileTabId; label: string };

/**
 * 종목 뉴스 — **원문 링크가 있는 매체 헤드라인**.
 *
 * 종전 소스(KIS 헤드라인)는 제목만 주고 원문 URL 이 없어(`link_count: 0`,
 * 전 항목 `url: null`) 사용자가 기사를 열 수 없었다. 지금 소스는
 * context-service `headlines` 패널이고, 응답 키는
 * `title / source / published_at / link / excerpt / full_excerpt / link_status`
 * 다 — **`sentiment` 키는 응답에도 타입에도 없다.** 그래서 종전의
 * 상방/중립/주의 배지는 소스가 영원히 없는 열이라 계약에서 뺐다(지어내면
 * 가짜 데이터 규약 위반).
 */
export type DeskNewsItem = {
  /** 발행 시각 표시 문자열(`published_at`). */
  at: string;
  /** 매체명(`source`) — 예: 디지털데일리, 뉴시스. */
  source: string;
  title: string;
  /** 원문 URL. 피드가 URL 을 안 실은 건은 없다(그 건은 "요약 다이제스트"로 표시). */
  href?: string;
  /** 본문 발췌(`excerpt`) — 있으면 제목 아래 2줄까지. */
  excerpt?: string;
};

/** 재무 5개년 시계열 — 매출/영업이익/순이익. */
export type DeskFinancialSeries = {
  years: string[];
  series: { label: string; values: number[]; unit: string }[];
};

/**
 * 재무제표 전체 — 실제 `FinancialStatementsPanel` 구성.
 * 재무제표 5종(손익/포괄손익/재무상태/자본변동/현금흐름) + 핵심 비율 3그룹
 * (수익성/성장성/안정성) + 기간(연/반기/분기).
 */

/** 재무제표 한 행 — `values[i]` 는 같은 표의 `periods[i]` 컬럼 값(표시 문자열). */
export type DeskStatementRow = { label: string; values: string[] };

/**
 * 재무제표 한 종 = 기간 다중 컬럼 표. 기간 버튼이 컬럼 개수를 바꾼다:
 * 연=5개년, 반기=10구간, 분기=20구간(소스가 주는 만큼). **최신이 왼쪽**
 * (`periods[0]` = 최신) — 트레이더는 최신부터 본다.
 *
 * 시계열이 없는 제표(KR 자본변동표, US 재무상태/현금흐름 = 스냅샷 소스)는
 * `periods = ["당기", "전기"]` 2컬럼으로 같은 계약을 그대로 쓴다.
 * `rows` 가 비어 있으면 소스 미제공 — 패널이 빈 상태 문구를 보여 준다.
 */
export type DeskStatementTable = { periods: string[]; rows: DeskStatementRow[] };

export type DeskStatementKind =
  | "손익계산서" | "포괄손익계산서" | "재무상태표" | "자본변동표" | "현금흐름표";

export type DeskRatioGroup = {
  title: "수익성" | "성장성" | "안정성";
  rows: { label: string; value: number; unit: "%" | "배" }[];
};

/** 비율 시계열 — 월/분기/반기/년 각각 5개년치. */
export type DeskRatioPeriodicity = "월" | "분기" | "반기" | "년";

export type DeskRatioSeriesGroup = {
  title: "수익성" | "성장성" | "안정성";
  /** 성장률처럼 0 기준이 의미 있는 그룹 */
  zeroLine: boolean;
  /**
   * `null` = 결측 구간(공시 전·산출 불가). 실데이터(DART/us_finance)는 성장률
   * 초기 구간처럼 값이 진짜 없는 기간이 있고, 0 으로 메꾸면 없는 값을
   * 지어내는 것이라 null 을 계약에 포함한다. 차트는 결측을 선 끊김으로 그린다.
   */
  series: { label: string; values: (number | null)[]; unit: string }[];
};

export type DeskRatioSeries = Record<
  DeskRatioPeriodicity,
  { periods: string[]; groups: DeskRatioSeriesGroup[] }
>;

export type DeskFinancialPeriod = "연" | "반기" | "분기";

export type DeskFinancials = {
  /** 비율 시계열 — 표만으로는 추세를 못 읽는다 */
  ratioSeries: DeskRatioSeries;
  /**
   * 절대치(매출/영업이익/순이익) 시계열. 종전에는 `fiveYear` 연간 5개로 고정돼
   * 기간 버튼을 눌러도 그래프가 그대로였다.
   */
  absoluteSeries: DeskRatioSeries;
  granularities: DeskFinancialPeriod[];
  unitLabel: string;
  /**
   * 연/반기/분기 버튼이 **컬럼 개수를 바꾼다**. 종전에는 어느 축이든
   * 당기/전기 2컬럼뿐이라 분기를 눌러도 최근 분기 하나만 보였다 — 이제
   * 각 표가 `DeskStatementTable` 로 전체 시계열을 컬럼으로 싣는다.
   */
  byPeriod: Record<
    DeskFinancialPeriod,
    { statements: Record<DeskStatementKind, DeskStatementTable> }
  >;
  fiveYear: DeskFinancialSeries;
};

/** TradingAgents 실행 API의 분석 보고서 연결. */
export type DeskAgentReport = {
  runId: string;
  date: string;
  signal: string;
  tone: number;
  summary: string;
  href: string;
};

/** 증권사 계좌 — 4사(KIS/키움/LS/토스) 실전·모의. */
export type DeskAccount = {
  id: string;
  broker: string;
  label: string;
  mode: "실전" | "모의";
  accountNo: string;
  /** KIS 계좌 상품코드. 해외 주문 바디의 ACNT_PRDT_CD 근거. */
  productCode?: string;
  cash: number | null;
  /** Broker-specific label for the cash amount. */
  cashLabel?: string;
  cashState?: "actual" | "unavailable";
  cashReason?: string;
  totalEvalStatus?: "complete" | "partial";
  buyAmount: number;
  evalAmount: number;
  totalEval: number;
  unrealized: number;
  unrealizedRate: number;
  realized: number;
  /** 보유평가가 선택 세션의 LS quote SSE로 재계산 중인지. 수량은 항상 REST 스냅샷. */
  valuationLive?: boolean;
};

export type DeskHolding = {
  code: string;
  name: string;
  qty: number;
  avgPrice: number;
  lastPrice: number;
  evalAmount: number;
  pnl: number;
  pnlRate: number;
  weight: number;
};

/** 보유 중일 때 종목 상단에 함께 띄우는 내 포지션 요약. */
export type DeskMyPosition = {
  qty: number;
  /** 주문 가능 수량이 별도로 제공될 때 실제 매도 상한으로 사용한다. */
  orderableQty?: number;
  avgPrice: number;
  lastPrice: number;
  pnl: number;
  pnlRate: number;
};

/** 데스크 메인 영역 탭에 계좌 추가. */
