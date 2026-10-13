// 신 데스크(components/markets/shared/desk/live/kr.ts)가 소비 시작 — S3 구 데스크 철거 목록에서 제외(철거 금지).
// 국장 시간 숫자는 contracts/domestic-session-contract.json의 named boundary가
// 유일한 정본이다. Track A에서 공식 09:00:30 경계를 확인해 종전 backend/desk
// 이중 시간표를 기각했고, 이 파일은 같은 초 단위 사실의 desk projection만 구현한다.
import type { SessionQuoteMarket } from "@/lib/api/market";
import domesticSessionContract from "@/generated/domestic-session-contract.json";
import {
  readKstDateTimeParts,
  type KstDateTimeParts,
} from "@/lib/markets/shared/desk-format";

/** KRX/NXT 공통 시간표가 돌려주는 현재 장 상태. */
export type MarketStatus = {
  label: string;
  hint: string;
  regularOpen: boolean;
  nxtOpen: boolean;
  singlePrice: boolean;
  tradeable: boolean;
  orderEntryOnly: boolean;
  executionOpen: boolean;
};

export type SeoulDateTimeParts = KstDateTimeParts;

export function readSeoulDateTimeParts(date = new Date()): SeoulDateTimeParts {
  return readKstDateTimeParts(date);
}

export function buildSeoulDate(
  date: Pick<SeoulDateTimeParts, "year" | "month" | "day">,
  hour: number,
  minute: number,
  second = 0,
) {
  const year = `${date.year}`.padStart(4, "0");
  const month = `${date.month}`.padStart(2, "0");
  const day = `${date.day}`.padStart(2, "0");
  const hh = `${hour}`.padStart(2, "0");
  const mm = `${minute}`.padStart(2, "0");
  const ss = `${second}`.padStart(2, "0");
  return new Date(`${year}-${month}-${day}T${hh}:${mm}:${ss}+09:00`);
}

export function previousSeoulBusinessDay(date = new Date()) {
  let cursor = buildSeoulDate(readSeoulDateTimeParts(date), 0, 0, 0);
  while (true) {
    cursor = new Date(cursor.getTime() - 24 * 60 * 60 * 1000);
    const { weekday } = readSeoulDateTimeParts(cursor);
    if (weekday !== "Sat" && weekday !== "Sun") {
      return cursor;
    }
  }
}

export function formatApiDate(date: Date) {
  const { year, month, day } = readSeoulDateTimeParts(date);
  return `${year}${`${month}`.padStart(2, "0")}${`${day}`.padStart(2, "0")}`;
}

export function formatApiTime(date: Date) {
  const { hour, minute, second } = readSeoulDateTimeParts(date);
  return `${`${hour}`.padStart(2, "0")}${`${minute}`.padStart(2, "0")}${`${second}`.padStart(2, "0")}`;
}

export function readSeoulClock(date = new Date()) {
  const { weekday, hour, minute, second } = readSeoulDateTimeParts(date);
  return {
    weekday,
    hour,
    minute,
    second,
  };
}

export function describeMarketStatus(date = new Date()): MarketStatus {
  const parts = readSeoulDateTimeParts(date);
  const { weekday, hour, minute, second } = parts;
  const seconds = hour * 3600 + minute * 60 + second;
  const boundaries = domesticSessionContract.boundaries;
  const effectiveFrom = domesticSessionContract.effective_selector.rules[0].effective_from;
  const tradingDate = `${parts.year}-${`${parts.month}`.padStart(2, "0")}-${`${parts.day}`.padStart(2, "0")}`;
  const aftermarketEffective = tradingDate >= effectiveFrom;
  const within = (start: keyof typeof boundaries, end: keyof typeof boundaries) =>
    seconds >= boundaries[start] && seconds < boundaries[end];
  const isWeekend = weekday === "Sat" || weekday === "Sun";
  if (isWeekend) {
    return {
      label: "장 마감",
      hint: "주말에는 본장과 NXT가 모두 닫혀 있습니다.",
      regularOpen: false,
      nxtOpen: false,
      singlePrice: false,
      tradeable: false,
      orderEntryOnly: false,
      executionOpen: false,
    };
  }

  const nxtPreOpen = within("nxt_pre_open", "nxt_pre_close");
  const openingAuction = within("nxt_pre_close", "krx_regular_open");
  const krxLeadOpen = within("krx_regular_open", "nxt_main_open");
  const krxNxtRegular = within("nxt_main_open", "nxt_close_restriction_open");
  const closingRestriction = within("nxt_close_restriction_open", "nxt_after_order_open");
  const closingPriceAfterOrder = within("nxt_after_order_open", "nxt_after_execution_open");
  const closingPriceAfterExecution = within("nxt_after_execution_open", "closing_price_end");
  const nxtAfterOpen = within("closing_price_end", "nxt_after_close");

  if (nxtPreOpen) {
    return {
      label: "NXT 프리마켓",
      hint: "08:00~08:50 NXT 프리마켓 체결 시간입니다.",
      regularOpen: false,
      nxtOpen: true,
      singlePrice: false,
      tradeable: true,
      orderEntryOnly: false,
      executionOpen: true,
    };
  }
  if (openingAuction) {
    return {
      label: "시가 단일가",
      hint: "08:50~09:00 시가 단일가 체결 구간입니다. 예상체결가와 예상수량 중심으로 봐야 합니다.",
      regularOpen: false,
      nxtOpen: false,
      singlePrice: true,
      tradeable: true,
      orderEntryOnly: true,
      executionOpen: false,
    };
  }
  if (krxLeadOpen) {
    return {
      label: "KRX 본장",
      hint: "09:00~09:00:30 구간입니다. KRX 본장이 먼저 열리고 NXT 메인은 09:00:30에 시작합니다.",
      regularOpen: true,
      nxtOpen: false,
      singlePrice: false,
      tradeable: true,
      orderEntryOnly: false,
      executionOpen: true,
    };
  }
  if (krxNxtRegular) {
    return {
      label: "KRX 본장 + NXT 메인",
      hint: "09:00:30~15:20 KRX 정규장과 NXT 메인마켓이 함께 진행 중입니다.",
      regularOpen: true,
      nxtOpen: true,
      singlePrice: false,
      tradeable: true,
      orderEntryOnly: false,
      executionOpen: true,
    };
  }
  if (closingRestriction) {
    return {
      label: "종가 단일가 · NXT 접수 제한",
      hint: "15:20~15:30 KRX 종가 단일가와 NXT 주문 접수 제한 구간입니다.",
      regularOpen: false,
      nxtOpen: false,
      singlePrice: true,
      tradeable: true,
      orderEntryOnly: true,
      executionOpen: false,
    };
  }
  if (closingPriceAfterOrder) {
    return {
      label: "종가매매 · NXT 애프터 접수",
      hint: "15:30~15:40 종가매매는 진행되고 NXT 애프터 연속 체결은 15:40에 시작합니다.",
      regularOpen: false,
      nxtOpen: false,
      singlePrice: false,
      tradeable: true,
      orderEntryOnly: true,
      executionOpen: true,
    };
  }
  if (closingPriceAfterExecution) {
    return {
      label: "종가매매 + NXT 애프터",
      hint: "15:40~16:00 종가매매와 NXT 애프터 체결이 함께 진행 중입니다.",
      regularOpen: false,
      nxtOpen: true,
      singlePrice: false,
      tradeable: true,
      orderEntryOnly: false,
      executionOpen: true,
    };
  }
  if (nxtAfterOpen) {
    return {
      label: aftermarketEffective ? "KRX + NXT 애프터마켓" : "NXT 애프터",
      hint: aftermarketEffective
        ? "16:00~20:00 KRX와 NXT 애프터마켓 체결이 함께 진행 중입니다."
        : "16:00~20:00 NXT 애프터마켓 체결이 계속되는 시간입니다.",
      regularOpen: false,
      nxtOpen: true,
      singlePrice: false,
      tradeable: true,
      orderEntryOnly: false,
      executionOpen: true,
    };
  }

  return {
    label: "장 마감",
    hint: "현재는 본장과 NXT 사이 휴장 구간입니다.",
    regularOpen: false,
    nxtOpen: false,
    singlePrice: false,
    tradeable: false,
    orderEntryOnly: false,
    executionOpen: false,
  };
}

export function buildIntradayQueryAnchors(
  market: SessionQuoteMarket,
  now = new Date(),
) {
  const marketStatus = describeMarketStatus(now);
  const currentParts = readSeoulDateTimeParts(now);
  const currentSeoul = buildSeoulDate(
    currentParts,
    currentParts.hour,
    currentParts.minute,
    currentParts.second,
  );
  const previousBusinessDay = previousSeoulBusinessDay(now);
  const previousBusinessParts = readSeoulDateTimeParts(previousBusinessDay);
  const anchors: Date[] = [];
  const seen = new Set<string>();
  const push = (value: Date) => {
    const key = `${formatApiDate(value)}-${formatApiTime(value)}`;
    if (seen.has(key)) {
      return;
    }
    seen.add(key);
    anchors.push(value);
  };
  const sameDayAt = (hour: number, minute: number, second = 0) =>
    buildSeoulDate(currentParts, hour, minute, second);
  const previousDayAt = (hour: number, minute: number, second = 0) =>
    buildSeoulDate(previousBusinessParts, hour, minute, second);

  if (market === "J") {
    if (marketStatus.regularOpen) {
      push(currentSeoul);
    }
    push(sameDayAt(15, 30));
    push(previousDayAt(15, 30));
    return anchors;
  }

  if (market === "NX") {
    if (marketStatus.nxtOpen) {
      push(currentSeoul);
    }
    push(sameDayAt(20, 0));
    push(sameDayAt(15, 20));
    push(sameDayAt(8, 50));
    push(previousDayAt(20, 0));
    return anchors;
  }

  if (marketStatus.regularOpen || marketStatus.nxtOpen) {
    push(currentSeoul);
  }
  push(sameDayAt(20, 0));
  push(sameDayAt(15, 30));
  push(sameDayAt(8, 50));
  push(previousDayAt(20, 0));
  return anchors;
}

export function currentSeoulDateDigits(now = new Date()) {
  return formatApiDate(now);
}
