import assert from "node:assert/strict";
import test from "node:test";
import { KR_RULES, US_RULES, marketRulesFor } from "./market-rules";
import type { DeskLiveOverlay } from "./types";

test("규칙과 어댑터는 조회마다 같은 모듈 객체와 함수 참조를 돌려준다", () => {
  for (const [market, rules] of [
    ["kr", KR_RULES], ["us", US_RULES],
  ] as const) {
    assert.equal(marketRulesFor(market), rules);
    assert.equal(marketRulesFor(market), marketRulesFor(market));
    assert.equal(marketRulesFor(market).expectedAxis, rules.expectedAxis);
  }
});

test("데스크 초기 세션과 권위 거래소 선택은 시장 규칙을 따른다", () => {
  assert.equal(KR_RULES.initialSession("UN"), "UN");
  assert.equal(KR_RULES.initialSession("J"), "J");
  assert.equal(US_RULES.initialSession("regular"), "");
  assert.equal(KR_RULES.authorityExchange("", null), null);
  assert.equal(KR_RULES.authorityExchange("005930", "NAS"), null);
  assert.equal(US_RULES.authorityExchange("", null), "NAS");
  assert.equal(US_RULES.authorityExchange("", "NYS"), "NAS");
  assert.equal(US_RULES.authorityExchange("AAPL", "NAS"), "NAS");
  assert.equal(US_RULES.authorityExchange("IBM", "NYS"), "NYS");
  assert.equal(US_RULES.authorityExchange("AAPL", null), null);
  assert.equal(KR_RULES.requiresSessionAuthority, false);
  assert.equal(US_RULES.requiresSessionAuthority, true);
});

test("예상 축·권위 문맥·세션 인자는 기존 인라인 분기와 같다", () => {
  assert.equal(KR_RULES.historySession("UN"), "UN");
  assert.equal(US_RULES.historySession("regular"), "all");
  assert.equal(US_RULES.candleSession("regular", "D"), "regular");
  assert.equal(US_RULES.candleSession("regular", "1m"), "all");
  assert.equal(KR_RULES.candleSession("NX", "1m"), "NX");
});

test("마지막 스냅샷 축과 국장 코드의 엄격 허용 범위를 고정한다", () => {
  assert.deepEqual(["krx", "nxt", "unified", "bad"].map(KR_RULES.lastKnownAxis), ["J", "NX", "UN", null]);
  assert.deepEqual(["daytime", "premarket", "regular", "after", "bad"].map(US_RULES.lastKnownAxis),
    ["daytime", "premarket", "regular", "after", null]);
  assert.deepEqual(["005930", "A005930", " a005930 ", "5930", "X005930", "A00593X"].map(KR_RULES.lastKnownCodeAccepted),
    [true, true, true, false, false, false]);
});

test("세션 변경 삭제·보존 필드와 입력 불변성을 유지한다", () => {
  const input = {
    asks: [], bids: [], tape: [], tiles: [], hero: {} as DeskLiveOverlay["hero"],
    orderbookMeta: {} as DeskLiveOverlay["orderbookMeta"],
    watchlist: [{ code: "005930", price: 100, rate: 2 }],
    intraday: { points: [] }, intradayHistory: { phase: "live" },
    candleEvidence: null, intradayEvidence: null, sessionFormingBar: null,
    auction: { expected_price: "72400" },
    candles: [], indicators: {} as DeskLiveOverlay["indicators"],
    aftermarketSupport: {} as DeskLiveOverlay["aftermarketSupport"],
  } as unknown as DeskLiveOverlay;
  const original = structuredClone(input);
  const kr = KR_RULES.resetOverlayOnSessionChange(input);
  const us = US_RULES.resetOverlayOnSessionChange(input);
  assert.deepEqual(input, original);
  for (const out of [kr, us]) {
    for (const key of ["asks", "bids", "tape", "tiles", "hero", "orderbookMeta", "auction"]) assert.equal(key in out, false);
    assert.deepEqual(out.watchlist?.map(({ price, rate }) => ({ price, rate })), [{ price: null, rate: null }]);
    assert.equal(out.aftermarketSupport, null);
    assert.equal(out.candles, input.candles);
    assert.equal(out.indicators, input.indicators);
  }
  for (const key of ["intraday", "intradayHistory", "candleEvidence", "intradayEvidence"]) assert.equal(key in kr, false);
  assert.equal("sessionFormingBar" in us, false);
  assert.equal(us.intraday, input.intraday);
  assert.equal(us.intradayHistory, input.intradayHistory);
  assert.equal(us.candleEvidence, input.candleEvidence);
});

// Every populated field is compared in the complete result, including account and
// order fields that must survive a session switch.
const before = {
  asks: [{ price: 101 }],
  bids: [{ price: 99 }],
  orderbookMeta: { spread: 2 },
  tape: [{ px: 100 }],
  tiles: [{ label: "open" }],
  hero: { price: 100 },
  watchlist: [{ code: "005930", price: 100, rate: 2, name: "삼성전자" }],
  watchlistStatus: { status: "success" },
  aftermarketSupport: { supported: true },
  intraday: { points: [{ ts: 1 }] },
  intradayHistory: { phase: "live" },
  candleEvidence: { source: "candle" },
  intradayEvidence: { source: "intraday" },
  sessionFormingBar: { displayOnly: true },
  candles: [{ ts: 1, c: 100 }],
  indicators: { sma: [100] },
  candleAxis: "UN",
  candleAuthority: { state: "ready" },
  liveBarPolicy: "off",
  persistenceCoverage: { state: "complete" },
  deskChart: { bars: [] },
  rsSeries: [{ ts: 1, value: 2 }],
  rsNote: "retained",
  technical: { rating: "hold" },
  flow: { summary: "retained" },
  peers: [{ code: "000660" }],
  news: [{ title: "retained" }],
  community: { items: [] },
  stockInfo: { name: "retained" },
  financials5y: { years: [] },
  financials: { years: [] },
  agentReports: [{ title: "retained" }],
  account: { balance: 1000 },
  holdings: [{ code: "005930", qty: 1 }],
  myPosition: { code: "005930", qty: 1 },
  orders: [{ orderNo: "1" }],
  orderMeta: { noticeConnected: true },
  orderHistory: { phase: "live" },
} as unknown as DeskLiveOverlay;

const commonAfter = {
  watchlist: [{ code: "005930", price: null, rate: null, name: "삼성전자" }],
  watchlistStatus: { status: "success" },
  aftermarketSupport: null,
  candles: [{ ts: 1, c: 100 }],
  indicators: { sma: [100] },
  candleAxis: "UN",
  candleAuthority: { state: "ready" },
  liveBarPolicy: "off",
  persistenceCoverage: { state: "complete" },
  deskChart: { bars: [] },
  rsSeries: [{ ts: 1, value: 2 }],
  rsNote: "retained",
  technical: { rating: "hold" },
  flow: { summary: "retained" },
  peers: [{ code: "000660" }],
  news: [{ title: "retained" }],
  community: { items: [] },
  stockInfo: { name: "retained" },
  financials5y: { years: [] },
  financials: { years: [] },
  agentReports: [{ title: "retained" }],
  account: { balance: 1000 },
  holdings: [{ code: "005930", qty: 1 }],
  myPosition: { code: "005930", qty: 1 },
  orders: [{ orderNo: "1" }],
  orderMeta: { noticeConnected: true },
  orderHistory: { phase: "live" },
};

test("KR session reset matches the complete fixture and leaves input untouched", () => {
  const original = structuredClone(before);
  const after = KR_RULES.resetOverlayOnSessionChange(before);
  assert.deepEqual(after, { ...commonAfter, sessionFormingBar: { displayOnly: true } });
  assert.deepEqual(before, original);
  assert.notEqual(after, before);
  assert.notEqual(after.watchlist, before.watchlist);
});

test("US session reset preserves all-session history and evidence in the complete fixture", () => {
  const original = structuredClone(before);
  const after = US_RULES.resetOverlayOnSessionChange(before);
  assert.deepEqual(after, {
    ...commonAfter,
    intraday: { points: [{ ts: 1 }] },
    intradayHistory: { phase: "live" },
    candleEvidence: { source: "candle" },
    intradayEvidence: { source: "intraday" },
  });
  assert.deepEqual(before, original);
  assert.notEqual(after, before);
  assert.notEqual(after.watchlist, before.watchlist);
});

test("absent watchlist stays absent while explicit null fields retain their meaning", () => {
  const input = { myPosition: null, candleAxis: null, aftermarketSupport: null };
  assert.deepEqual(KR_RULES.resetOverlayOnSessionChange(input), input);
  assert.deepEqual(US_RULES.resetOverlayOnSessionChange(input), input);
});
