/**
 * 미장(미국 주식) 세션 판정 — **프론트 단일 진실원**.
 *
 * 게이트웨이 쪽 정본은 `api-gateway-go/ussession` 이고, 두 구현이 어긋나지 않게
 * `apps/open-trading-api/contracts/us-session-contract.json` 을 Go/TS 테스트가
 * **같이** 읽는다. 시간표를 고치려면 계약본부터 고쳐야 양쪽 테스트가 통과한다.
 *
 * ── 왜 다시 썼나 ────────────────────────────────────────────────────────
 * 종전에는 같은 시간표가 4벌(여기 2벌 + 게이트웨이 2벌) 하드코딩돼 있었고 전부
 * **KST 벽시계 + DST 분기**로 인코딩돼 있었다. 그런데 분기가 상수 일부에만
 * 걸려 있어서(regularStart 만 22:30 KST 고정) 겨울(EST)에는 정규장이
 * **ET 08:30 에 열린 것으로** 판정됐다 — 5개월간. ET 로 되돌려 보면 EDT/EST 열이
 * 1시간 어긋나는 게 그대로 보인다. 그래서 경계는 ET 벽시계로만 정의한다.
 *
 * ── 겹치는 구간 ────────────────────────────────────────────────────────
 * LS 는 주간거래·프리마켓·정규장·애프터 체결을 **같은 GSC 채널·같은 exchcd**
 * (81 뉴욕/아멕스, 82 나스닥)로 싣고 세션 필드를 주지 않는다. 즉 프레임만 보고
 * "이 체결이 어느 거래소/세션 소속인가" 를 가릴 근거가 없다. 그래서 세션은
 * **시각 창으로만** 자르고, 그 사실을 화면(description)에도 적어 둔다.
 *
 * ── 시간표 근거 ────────────────────────────────────────────────────────
 * LS OpenAPI 스펙에 미장 세션 시각 문서는 없다. 아래 값은 업계 표준값이다 —
 * NYSE/Nasdaq 정규장 09:30~16:00 ET, 확장세션 04:00~20:00 ET, 야간(한국
 * 주간거래) 20:00 ET 개시.
 */

export type UsSessionCode =
  | "closed"
  | "daytime"
  | "premarket"
  | "regular"
  | "after";

export const US_SESSION_TIMEZONE = "America/New_York";
const KR_TIMEZONE = "Asia/Seoul";

/** ET 자정 기준 분. **시간표는 여기 한 곳에서만 정의된다.** */
const PREMARKET_START_MIN = 4 * 60; // 04:00
const REGULAR_START_MIN = 9 * 60 + 30; // 09:30
const AFTER_START_MIN = 16 * 60; // 16:00
const DAYTIME_START_MIN = 20 * 60; // 20:00
const MINUTES_PER_DAY = 24 * 60;

export type UsSessionWindow = {
  code: UsSessionCode;
  label: string;
  startMin: number;
  endMin: number;
};

/**
 * 미장 세션 시간표 정본(ET 벽시계 분, [start,end) 반열림).
 * 주간거래는 자정을 넘기므로 두 줄로 쪼개져 있다 — 같은 세션이고 tradingDate 가
 * 두 줄을 하나로 묶는다.
 */
export const US_SESSION_WINDOWS: readonly UsSessionWindow[] = [
  { code: "daytime", label: "주간거래", startMin: 0, endMin: PREMARKET_START_MIN },
  {
    code: "premarket",
    label: "프리마켓",
    startMin: PREMARKET_START_MIN,
    endMin: REGULAR_START_MIN,
  },
  {
    code: "regular",
    label: "정규장",
    startMin: REGULAR_START_MIN,
    endMin: AFTER_START_MIN,
  },
  {
    code: "after",
    label: "애프터마켓",
    startMin: AFTER_START_MIN,
    endMin: DAYTIME_START_MIN,
  },
  {
    code: "daytime",
    label: "주간거래",
    startMin: DAYTIME_START_MIN,
    endMin: MINUTES_PER_DAY,
  },
];

/** 세션 구분이 시각 기준이라는 화면 고지(CLAUDE.md 12). */
export const US_SESSION_WINDOW_NOTICE =
  "세션은 ET 시각 창으로만 구분한다(거래소 귀속 아님)";

export type UsSession = {
  code: UsSessionCode;
  label: string;
  open: boolean;
  /** 판정에 실제로 쓴 현지 벽시계. */
  etDate: string; // YYYY-MM-DD
  etTime: string; // HH:MM:SS
  /** 이 순간이 속한 거래일. 야간(20:00~)은 익일에 속한다. */
  tradingDate: string; // YYYY-MM-DD
  /** ET 창 표기("09:30 ~ 16:00"). 마감이면 빈 문자열. */
  etRange: string;
};

/* ── 존 변환 (고정 오프셋 하드코딩 없음) ─────────────────────────────── */

const formatterCache = new Map<string, Intl.DateTimeFormat>();

function zonedFormatter(timeZone: string) {
  let formatter = formatterCache.get(timeZone);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat("en-US", {
      timeZone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      // h23: 자정이 "24" 로 나오는 엔진 차이를 막는다.
      hourCycle: "h23",
    });
    formatterCache.set(timeZone, formatter);
  }
  return formatter;
}

type ZonedParts = {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
  second: number;
};

/**
 * `date` 를 해당 타임존의 벽시계로 분해한다.
 *
 * 종전 코드는 `new Date(date.toLocaleString("en-US", { timeZone }))` 를 썼는데,
 * 이건 로캘 문자열을 다시 파싱하는 것이라 엔진/로캘에 따라 깨진다. formatToParts
 * 는 그런 재파싱이 없다.
 */
function zonedParts(date: Date, timeZone: string): ZonedParts {
  const parts = Object.fromEntries(
    zonedFormatter(timeZone)
      .formatToParts(date)
      .map((part) => [part.type, part.value]),
  ) as Record<string, string>;
  return {
    year: Number(parts.year),
    month: Number(parts.month),
    day: Number(parts.day),
    hour: Number(parts.hour) % 24,
    minute: Number(parts.minute),
    second: Number(parts.second),
  };
}

function pad2(value: number) {
  return String(value).padStart(2, "0");
}

function minutesToRange(startMin: number, endMin: number) {
  const fmt = (min: number) => `${pad2(Math.floor(min / 60) % 24)}:${pad2(min % 60)}`;
  return `${fmt(startMin)} ~ ${fmt(endMin)}`;
}

/* ── 판정 ───────────────────────────────────────────────────────────── */

function windowForMinute(minuteOfDay: number): UsSessionWindow | null {
  for (const window of US_SESSION_WINDOWS) {
    if (minuteOfDay >= window.startMin && minuteOfDay < window.endMin) {
      return window;
    }
  }
  return null;
}

function sessionFromParts(parts: ZonedParts): UsSession {
  const minuteOfDay = parts.hour * 60 + parts.minute;
  const base = Date.UTC(parts.year, parts.month - 1, parts.day);
  // 거래일: 야간(20:00~)은 익일에 속한다. 달력 연산이라 UTC 로 해도 안전하다.
  const tradingMs =
    minuteOfDay >= DAYTIME_START_MIN ? base + 24 * 60 * 60 * 1000 : base;
  const tradingDay = new Date(tradingMs);

  const window = windowForMinute(minuteOfDay);
  // 주말 판정은 **거래일** 기준이다. ET 일요일 21:00 은 거래일이 월요일이라
  // 열려 있고(= 한국 월요일 오전 주간거래), ET 금요일 21:00 은 거래일이
  // 토요일이라 닫혀 있다. 종전 게이트웨이 구현은 요일을 ET, 시각을 KST 로 재
  // 기준이 섞여 있어서 한국 월요일 주간거래를 통째로 빠뜨렸다.
  const weekday = tradingDay.getUTCDay();
  const weekend = weekday === 0 || weekday === 6;
  const closed = weekend || window === null;

  const isoDate = (ms: number) => new Date(ms).toISOString().slice(0, 10);
  return {
    code: closed ? "closed" : window!.code,
    label: closed ? "장 마감" : window!.label,
    open: !closed,
    etDate: isoDate(base),
    etTime: `${pad2(parts.hour)}:${pad2(parts.minute)}:${pad2(parts.second)}`,
    tradingDate: isoDate(tradingMs),
    etRange: closed ? "" : minutesToRange(window!.startMin, window!.endMin),
  };
}

/**
 * 절대 시각에서 세션을 판정한다. 피드가 현지 시각을 실어 주지 않는 경로 전용 —
 * 프레임에 ovsdate/trdtm 이 있으면 usSessionFromLocal 이 항상 더 정확하다
 * (타임존 변환도 서머타임 분기도 타지 않는다).
 */
export function usSessionAt(date: Date = new Date()): UsSession {
  return sessionFromParts(zonedParts(date, US_SESSION_TIMEZONE));
}

/**
 * **피드가 실어 준 현지 날짜·시각**으로 세션을 판정한다(LS GSC 의 ovsdate/trdtm,
 * md:last 의 date/trade_time + tz). 타임존 변환이 없으므로 서머타임과 무관하고,
 * 지연·재전송 프레임도 수신 시각이 아니라 체결 시각으로 라벨링된다.
 *
 * etDate: "20260807" | "2026-08-07", etTime: "175952" | "17:59:52" | "1759".
 * 파싱 실패면 null.
 */
export function usSessionFromLocal(
  etDate: string,
  etTime: string,
): UsSession | null {
  const rawDate = etDate.trim().replace(/[-/]/g, "");
  if (!/^\d{8}$/.test(rawDate)) return null;
  let rawTime = etTime.trim().replace(/:/g, "");
  if (/^\d{4}$/.test(rawTime)) rawTime += "00";
  if (!/^\d{6}$/.test(rawTime)) return null;

  const parts: ZonedParts = {
    year: Number(rawDate.slice(0, 4)),
    month: Number(rawDate.slice(4, 6)),
    day: Number(rawDate.slice(6, 8)),
    hour: Number(rawTime.slice(0, 2)),
    minute: Number(rawTime.slice(2, 4)),
    second: Number(rawTime.slice(4, 6)),
  };
  if (
    parts.month < 1 ||
    parts.month > 12 ||
    parts.day < 1 ||
    parts.day > 31 ||
    parts.hour > 23 ||
    parts.minute > 59 ||
    parts.second > 59
  ) {
    return null;
  }
  return sessionFromParts(parts);
}

/** 거래일(YYYY-MM-DD). 야간 주간거래가 자정을 넘겨도 하나로 이어진다. */
export function usTradingDateAt(date: Date = new Date()) {
  return usSessionAt(date).tradingDate;
}

/**
 * UI 탭 id / 쿼리 토큰 → 세션 코드. 데스크 탭 id("pre")와 버스 코드("premarket")
 * 를 모두 받는다. 빈 값·미상은 null — 호출부는 "세션 미지정"으로 다뤄 **종전
 * 동작**을 유지해야 한다(세션 없이 부르는 구 데스크).
 */
export function parseUsSessionCode(token: string): UsSessionCode | null {
  switch (token.trim().toLowerCase()) {
    case "daytime":
    case "day":
    case "daymarket":
    case "overnight":
      return "daytime";
    case "premarket":
    case "pre":
    case "pre-market":
      return "premarket";
    case "regular":
    case "reg":
    case "main":
    case "core":
      return "regular";
    case "after":
    case "aftermarket":
    case "after-market":
    case "post":
      return "after";
    case "closed":
      return "closed";
    default:
      return null;
  }
}

/** 데스크 세션 탭 id(pre|regular|after)로의 매핑. */
export function usSessionDeskId(code: UsSessionCode) {
  return code === "premarket" ? "pre" : code;
}

/* ── 주문 창 (세션 라벨과 **다른 축**) ────────────────────────────────── */

/**
 * 주문 가능 창은 **브로커 정책**이고, 세션 라벨은 **시장 사실**이다. 둘을 한
 * 반환값에 묶으면(종전 describeUsSession 이 그랬다) "세션은 열렸지만 아직 주문은
 * 못 받는" 구간을 표현할 수 없다.
 *
 * 그래서 여기서만 KST 창이 남는다 — KIS 예약주문 정산 블랙아웃(16:30~16:45 KST)과
 * 주간거래 접수 시작(10:00 KST)은 시장 경계가 아니라 KIS 운영 시각이다. 시장
 * 경계(프리/정규/애프터/야간의 끝)는 전부 위 ET 표에서 나온다.
 *
 * ⚠ 미해결: 주간거래 접수가 정말 KST 10:00 부터인지 문서 근거가 없다(LS 스펙에
 * 미장 장운영 TR 이 없고, 키움은 실계좌라 코드 추측 금지 — CLAUDE.md 19).
 * 종전 구현값을 그대로 보존했고, **세션 라벨(ET 20:00 개시)과는 분리**돼 있으므로
 * 실측이 붙으면 이 함수만 고치면 된다.
 */
export type UsOrderWindow = {
  daytime: boolean;
  general: boolean;
  reservation: boolean;
  reservationBlocked: boolean;
};

const KIS_DAYTIME_ORDER_OPEN_KST_MIN = 10 * 60; // 10:00 KST
const KIS_RESERVATION_BLACKOUT_START_KST_MIN = 16 * 60 + 30;
const KIS_RESERVATION_BLACKOUT_END_KST_MIN = 16 * 60 + 45;
const KIS_RESERVATION_CUTOFF_BEFORE_REGULAR_MIN = 10;

/**
 * 예약주문 접수 상한(ET 분). 정규장 개시 10분 전 = 09:20 ET.
 *
 * 시간표 상수에서 파생하므로 시간표를 고치면 자동으로 따라온다(하드코딩 5번째
 * 사본을 만들지 않는다).
 */
const RESERVATION_ET_CUTOFF_MIN =
  REGULAR_START_MIN - KIS_RESERVATION_CUTOFF_BEFORE_REGULAR_MIN;

export function usOrderWindowAt(date: Date = new Date()): UsOrderWindow {
  const session = usSessionAt(date);
  const kst = zonedParts(date, KR_TIMEZONE);
  const kstMinutes = kst.hour * 60 + kst.minute;
  const et = zonedParts(date, US_SESSION_TIMEZONE);
  const etMinutes = et.hour * 60 + et.minute;

  // 예약주문 창의 **상한**은 "이 거래일의 정규장이 아직 안 열렸는가"다. 거래일은
  // ET 20:00 에 시작해 다음 09:30 에 정규장으로 넘어가므로, 개시 전 구간은
  // [20:00, 24:00) ∪ [00:00, 09:30) 이고 여기서 마감 10분을 당긴다.
  //
  // 종전에는 "정규장까지 남은 분"을 자정 랩어라운드로 계산해(etMinutes >
  // REGULAR_START_MIN 이면 MINUTES_PER_DAY - etMinutes + REGULAR_START_MIN) 그
  // 값 하나만 상한으로 썼다. 그런데 그 식은 **개장 직후에도 성립한다** — ET 09:31
  // 이면 1,439분이 남았다고 답하므로 조건이 되살아나, 정규장이 이미 열려 거래
  // 중인 KST 22:31~23:59(EDT) 구간에서 reservation=true 가 됐다(KST 하한이 자정에
  // 다시 걸려야 꺼졌다). 구간을 직접 적으면 랩어라운드 자체가 사라진다.
  const beforeRegularCutoff =
    etMinutes >= DAYTIME_START_MIN || etMinutes < RESERVATION_ET_CUTOFF_MIN;

  const reservationBlocked =
    kstMinutes >= KIS_RESERVATION_BLACKOUT_START_KST_MIN &&
    kstMinutes < KIS_RESERVATION_BLACKOUT_END_KST_MIN;

  return {
    // 끝(ET 04:00)은 표에서, 시작(10:00 KST)은 KIS 정책에서.
    daytime:
      session.code === "daytime" &&
      kstMinutes >= KIS_DAYTIME_ORDER_OPEN_KST_MIN,
    general:
      session.code === "premarket" ||
      session.code === "regular" ||
      session.code === "after",
    // 하한(10:00 KST)은 KIS 접수 시작이라 KST 축, 상한은 시장 경계라 ET 축이다.
    // 두 축을 쓰는 것 자체는 의도이고(위 함수 주석), 각 축이 **닫힌 구간**을
    // 만들어야 한다는 게 규약이다 — 랩어라운드로 열린 상한은 상한이 아니다.
    reservation:
      kstMinutes >= KIS_DAYTIME_ORDER_OPEN_KST_MIN &&
      !reservationBlocked &&
      beforeRegularCutoff,
    reservationBlocked,
  };
}
