import assert from "node:assert/strict";
import { test } from "node:test";

import {
  realtimeKeyFreeSlots,
  realtimeFillNoticeLabel,
  realtimeKeyProvider,
  realtimeKeySlotTotals,
  realtimeMoveCost,
  realtimePendingMove,
  realtimeKeyStateLabel,
  realtimeMoveTargets,
  type RealtimeKeyReport,
} from "./realtime-keys";

test("realtimeKeySlotTotals sums every session of one key", () => {
  const key: RealtimeKeyReport = {
    id: "ls:0", name: "주문 키", order: true, active: true, session_limit: 3, session_subscription_budget: 195, sessions_used: 2,
    sessions: [
      { shard_id: 0, role: "system", connected: true, registrations: 67, budget: 199, trade_slots: 31, orderbook_slots: 31, market_slots: 5,
        symbols: [{ id: "kr:005930", code: "005930", market: "kospi", orderbook: true, bot: true, live: false }] },
      { shard_id: 1, role: "investor", connected: true, registrations: 6, budget: 199, trade_slots: 0, orderbook_slots: 0, market_slots: 6, symbols: null },
    ],
  };
  assert.deepEqual(realtimeKeySlotTotals(key), { registrations: 73, budget: 398, trade: 31, orderbook: 31, market: 11, symbols: 1 });
  assert.deepEqual(realtimeKeySlotTotals({ ...key, sessions: null }), { registrations: 0, budget: 0, trade: 0, orderbook: 0, market: 0, symbols: 0 });
});

test("every usable key is a move target and states are labelled", () => {
  const keys: RealtimeKeyReport[] = [
    { id: "ls:0", provider: "ls", name: "주문 키", order: true, active: true, session_limit: 3, session_subscription_budget: 195, sessions_used: 2 },
    { id: "kis:1", provider: "kis", name: "한투 #1", active: true, session_limit: 1, session_subscription_budget: 40, sessions_used: 0 },
    { id: "kis:2", provider: "kis", name: "한투 #2", active: true, session_limit: 1, session_subscription_budget: 40, sessions_used: 1 },
    { id: "kis:3", name: "한투 #3", active: true, shared_with_order: true, session_limit: 0, sessions_used: 0 }, // LS식 겸용 불가 키 모형
    { id: "ls:1", provider: "ls", name: "LS#1", active: true, error: "token_unavailable", session_limit: 0, sessions_used: 0 },
  ];
  assert.deepEqual(realtimeMoveTargets(keys, "kr:005930").map((key) => key.id), ["ls:0", "kis:1", "kis:2"]);
  assert.deepEqual(realtimeMoveTargets(keys, "us:AAPL").map((key) => key.id), ["ls:0"]);
  assert.equal(realtimeKeyProvider(keys[3]), "kis");
  assert.equal(realtimeKeyStateLabel(keys[4]), "토큰 실패");
  assert.equal(realtimeKeyStateLabel({ ...keys[1], active: false, error: "app_or_secret_missing" }), "키 짝 없음");
  assert.equal(realtimeKeyStateLabel(keys[1]), "활성");
});

test("move cost, free slots and pending moves follow the gateway rule", () => {
  const session = (registrations: number, budget: number, symbols: { id: string; orderbook: boolean; live?: boolean }[]) => ({
    shard_id: 0, role: "symbols", connected: true, registrations, budget, trade_slots: 0, orderbook_slots: 0, market_slots: 0,
    symbols: symbols.map((s) => ({ id: s.id, code: s.id.slice(3), market: "kospi", orderbook: s.orderbook, bot: !!s.live, live: !!s.live })),
  });
  const keys: RealtimeKeyReport[] = [
    { id: "ls:0", provider: "ls", name: "주문 키", active: true, session_limit: 2, session_subscription_budget: 195, sessions_used: 1,
      sessions: [session(195, 199, [{ id: "kr:005930", orderbook: true }, { id: "kr:000660", orderbook: true }])] },
    { id: "kis:1", provider: "kis", name: "한투 #1", active: true, session_limit: 1, session_subscription_budget: 40, sessions_used: 1,
      sessions: [session(37, 39, [{ id: "kr:035420", orderbook: false }, { id: "kr:051910", orderbook: true, live: true }])] },
  ];
  const [ls, kis] = keys;
  assert.equal(realtimeMoveCost(keys, kis, "kr:005930"), 1); // 한투: 실전 봇 아니면 체결 1칸
  assert.equal(realtimeMoveCost(keys, ls, "kr:035420"), 1); // LS 호가 방식 B: 실전 봇 아니면 체결 1칸
  assert.equal(realtimeMoveCost(keys, ls, "kr:051910"), 2); // 실전 봇: 체결+호가
  assert.equal(realtimeMoveCost(keys, kis, "kr:035420"), 0); // 이미 그 키
  assert.equal(realtimeMoveCost(keys, kis, "us:AAPL"), 2); // 어디에도 없는 종목
  assert.equal(realtimeKeyFreeSlots(keys, ls, {}), 199 + 195 - 195); // 열리지 않은 세션은 LS 예산 195
  assert.equal(realtimeKeyFreeSlots(keys, kis, { "kr:005930": "kis:1", "us:AAPL": "kis:1" }), 1); // 미장 구 pin은 차감 안 함
  assert.equal(realtimeKeyFreeSlots(keys, kis, { "us:AAPL": "kis:1" }), 2);
  assert.equal(realtimeKeyFreeSlots(keys, kis, { "kr:005930": "kis:1" }, "kr:005930"), 2);
  assert.deepEqual(realtimePendingMove(keys, { "kr:005930": "kis:1" }, "kr:005930"), { target: "kis:1", missing: false, unsupported: false });
  assert.deepEqual(realtimePendingMove(keys, { "us:AAPL": "kis:1" }, "us:AAPL"), { target: "kis:1", missing: false, unsupported: true });
  assert.equal(realtimePendingMove(keys, { "kr:035420": "kis:1" }, "kr:035420"), undefined); // 이미 반영
  assert.deepEqual(realtimePendingMove(keys, { "kr:005930": "kis:9" }, "kr:005930"), { target: "kis:9", missing: true, unsupported: false });
});

test("order key uses feed-owned 38 symbol slots and shows notice state", () => {
  const key: RealtimeKeyReport = {
    id: "kis:0", provider: "kis", name: "한투 #1", order: true, active: true,
    session_limit: 1, session_subscription_budget: 38, sessions_used: 0,
    fill_notice: { tr_cds: ["H0STCNI0", "H0GSCNI0"], registered_at: 1700000000000,
      last_notice_at: 1700000001000, session_state: "registered",
      last_rsp_cd: "00000", last_rsp_msg: "registered", last_ack_at: 1700000002000 },
  };
  assert.equal(key.fill_notice?.last_rsp_cd, "00000");
  assert.equal(key.fill_notice?.last_ack_at, 1700000002000);
  assert.equal(realtimeKeyFreeSlots([key], key, {}), 38);
  assert.match(realtimeFillNoticeLabel(key), /체결통보 한투 H0STCNI0 등록 · H0GSCNI0 등록 · 마지막 수신 시각/);
  assert.match(realtimeFillNoticeLabel({ ...key, fill_notice: undefined }), /H0STCNI0 상태 확인 중 · H0GSCNI0 상태 확인 중 · 마지막 수신 시각 수신 전/);
  const partial: RealtimeKeyReport = { ...key, id: "ls:0", provider: "ls", fill_notice: {
    tr_cds: ["SC1"], registered_at: 1700000000000, last_notice_at: 0, session_state: "registered_partial",
    tr_states: { SC1: { state: "registered", rsp_cd: "00000" }, AS1: { state: "unavailable", rsp_cd: "fixture-denied" } },
  } };
  assert.match(realtimeFillNoticeLabel(partial), /SC1 등록 · AS1 사용 불가 \(fixture-denied\)/);
  const rejected: RealtimeKeyReport = { ...partial, fill_notice: {
    ...partial.fill_notice!, tr_states: {
      SC1: { state: "registered", rsp_cd: "00000", rsp_msg: "domestic registered", ack_at: 1700000001000 },
      AS1: { state: "unavailable", rsp_cd: "fixture-denied", rsp_msg: "overseas notice permission denied", ack_at: 1700000000000 },
    },
    last_rsp_cd: "00000", last_rsp_msg: "domestic registered", last_ack_at: 1700000001000,
  } };
  assert.match(realtimeFillNoticeLabel(rejected), /AS1 사용 불가 \(fixture-denied\): overseas notice permission denied/);
  assert.match(realtimeFillNoticeLabel(rejected), /SC1 등록: domestic registered/);
  assert.doesNotMatch(realtimeFillNoticeLabel(rejected), /마지막 등록 응답/);
  const reconnecting: RealtimeKeyReport = { ...rejected, fill_notice: { ...rejected.fill_notice!, session_state: "reconnecting" } };
  assert.match(realtimeFillNoticeLabel(reconnecting), /SC1 재연결 대기 \(마지막 등록 시각 /);
  assert.doesNotMatch(realtimeFillNoticeLabel(reconnecting), /SC1 등록/);
  assert.match(realtimeFillNoticeLabel({ ...reconnecting, fill_notice: { ...reconnecting.fill_notice!, session_state: "registered_partial" } }), /SC1 등록/);
  const bothDenied: RealtimeKeyReport = { ...rejected, fill_notice: { ...rejected.fill_notice!, tr_cds: [], session_state: "reconnecting", tr_states: {
    SC1: { state: "unavailable", rsp_cd: "domestic-denied", rsp_msg: "domestic notice permission denied" },
    AS1: { state: "unavailable", rsp_cd: "overseas-denied", rsp_msg: "overseas notice permission denied" },
  } } };
  assert.match(realtimeFillNoticeLabel(bothDenied), /SC1 사용 불가 \(domestic-denied\): domestic notice permission denied/);
  assert.match(realtimeFillNoticeLabel(bothDenied), /AS1 사용 불가 \(overseas-denied\): overseas notice permission denied/);
  // F2-18: LS silence is unconfirmed (not a rejection); a data frame confirms; other account TRs are summarized.
  const unconfirmed: RealtimeKeyReport = { ...rejected, fill_notice: { ...rejected.fill_notice!, tr_cds: ["SC0"], session_state: "registered_partial", tr_states: {
    SC1: { state: "unconfirmed" }, AS1: { state: "registered", frame_confirmed: true },
    SC0: { state: "registered", frame_confirmed: true }, TC3: { state: "unavailable", rsp_cd: "fixture-no-futures" }, C01: { state: "unconfirmed" },
  } } };
  const label = realtimeFillNoticeLabel(unconfirmed);
  assert.match(label, /SC1 응답 없음\(미확인\) · AS1 등록\(수신 확인\)/);
  assert.match(label, /기타 계좌 TR 14건 등록 1 · 미확인 1 · 사용 불가 1 · 대기 11/);
  assert.doesNotMatch(label, /SC1 등록|SC1 사용 불가/);
});
