import assert from "node:assert/strict";
import { test } from "node:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";

import { MoveSelect, PendingBadge, RealtimeFillNoticeStatus } from "./RealtimeKeyPanel";
import type { RealtimeKeyReport } from "../../lib/api/realtime-keys";

test("notice status retains AS1 rejection after SC1 success ACK", () => {
  const key: RealtimeKeyReport = {
    id: "ls:0", name: "LS #1", active: true, session_limit: 3, sessions_used: 1,
    fill_notice: {
      tr_cds: ["SC1"], registered_at: 1, last_notice_at: 0, session_state: "registered_partial",
      tr_states: { SC1: { state: "registered", rsp_cd: "00000", rsp_msg: "domestic registered", ack_at: 2 }, AS1: { state: "unavailable", rsp_cd: "fixture-denied", rsp_msg: "overseas notice permission denied", ack_at: 1 } },
      last_rsp_cd: "00000", last_rsp_msg: "domestic registered",
    },
  };
  const html = renderToStaticMarkup(createElement(RealtimeFillNoticeStatus, { keyReport: key }));
  assert.match(html, /AS1 사용 불가 \(fixture-denied\): overseas notice permission denied/);
  assert.match(html, /SC1 등록: domestic registered/);
});

test("disconnected notice source is shown as waiting through reconnect failures", () => {
  const key: RealtimeKeyReport = {
    id: "kis:0", name: "한투 #1", active: true, session_limit: 1, sessions_used: 1,
    fill_notice: {
      tr_cds: ["H0STCNI0", "H0GSCNI0"], registered_at: 1700000000000, last_notice_at: 0, session_state: "reconnecting",
      tr_states: { H0STCNI0: { state: "registered", ack_at: 1700000000000 }, H0GSCNI0: { state: "registered", ack_at: 1700000001000 } },
    },
  };
  const html = renderToStaticMarkup(createElement(RealtimeFillNoticeStatus, { keyReport: key }));
  assert.match(html, /H0STCNI0 재연결 대기 \(마지막 등록 시각 /);
  assert.match(html, /H0GSCNI0 재연결 대기 \(마지막 등록 시각 /);
  assert.doesNotMatch(html, /H0STCNI0 등록|H0GSCNI0 등록/);
  const recovered = renderToStaticMarkup(createElement(RealtimeFillNoticeStatus, { keyReport: {
    ...key, fill_notice: { ...key.fill_notice!, session_state: "registered", tr_states: {
      H0STCNI0: { state: "registered", ack_at: 1700000002000 }, H0GSCNI0: { state: "registered", ack_at: 1700000003000 },
    } },
  } }));
  assert.match(recovered, /H0STCNI0 등록 · H0GSCNI0 등록/);
});

test("legacy US KIS pin is explained without offering a KIS target", () => {
  const keys: RealtimeKeyReport[] = [
    { id: "ls:0", provider: "ls", name: "LS #1", active: true, session_limit: 1, session_subscription_budget: 195, sessions_used: 0 },
    { id: "kis:1", provider: "kis", name: "한투 #2", active: true, session_limit: 1, session_subscription_budget: 40, sessions_used: 0 },
  ];
  const assignments = { "us:AAPL": "kis:1" };
  const select = renderToStaticMarkup(createElement(MoveSelect, {
    symbolId: "us:AAPL", label: "AAPL", keys, assignments, busy: false, onMove: () => {},
  }));
  const badge = renderToStaticMarkup(createElement(PendingBadge, { keys, assignments, symbolId: "us:AAPL" }));
  assert.match(select, /value="" selected=""|selected="" value=""/);
  assert.match(select, /value="ls:0"/);
  assert.doesNotMatch(select, /value="kis:1"/);
  assert.match(badge, /미장은 LS 전용/);
  assert.doesNotMatch(badge, /이동 대기/);
  const domestic = renderToStaticMarkup(createElement(MoveSelect, {
    symbolId: "kr:005930", label: "005930", keys, assignments: {}, busy: false, onMove: () => {},
  }));
  assert.match(domestic, /value="kis:1"/);
});
