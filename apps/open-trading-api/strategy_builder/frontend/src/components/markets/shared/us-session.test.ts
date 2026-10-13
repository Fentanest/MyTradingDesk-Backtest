/**
 * 미장 세션 계약 테스트 (TS 쪽).
 *
 * Go(`api-gateway-go/ussession/contract_test.go`)와 **같은 JSON 파일**을 읽는다.
 * 두 구현 중 한쪽만 시간표를 고치면 반대쪽이 여기서 깨진다 — 그게 이 파일의
 * 존재 이유다. 계약본이 없으면 skip 하지 않고 **실패**한다(skip 하면 장치가
 * 아니라 장식이다).
 *
 * 공용 세션 모듈 옆에서 package.json의 shared 시험 glob으로 수집한다.
 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import {
  US_SESSION_WINDOWS,
  parseUsSessionCode,
  usOrderWindowAt,
  usSessionAt,
  usSessionDeskId,
  usSessionFromLocal,
  type UsSessionCode,
} from "./us-session";
import { describeUsSession } from "./overseas-market-utils";

type ContractWindow = {
  code: UsSessionCode;
  label: string;
  start_min: number;
  end_min: number;
};

type ContractCase = {
  why: string;
  instant: string;
  et: string;
  code: UsSessionCode;
  trading_date: string;
  open: boolean;
};

type Contract = {
  version: number;
  timezone: string;
  windows: ContractWindow[];
  cases: ContractCase[];
};

// `apps/open-trading-api/contracts/...` 를 위로 올라가며 찾는다. 상대 경로 깊이를
// 박아 두면 파일이 한 칸 움직일 때마다 깨진다.
function locateContract() {
  let dir = dirname(fileURLToPath(import.meta.url));
  for (let depth = 0; depth < 12; depth += 1) {
    const candidate = join(dir, "contracts", "us-session-contract.json");
    try {
      return { path: candidate, raw: readFileSync(candidate, "utf8") };
    } catch {
      const parent = dirname(dir);
      if (parent === dir) break;
      dir = parent;
    }
  }
  throw new Error(
    "us-session-contract.json 을 찾지 못했다 — Go/TS 시간표 계약이 끊긴다",
  );
}

const contract = JSON.parse(locateContract().raw) as Contract;

test("시간표가 계약본과 같다", () => {
  assert.equal(contract.timezone, "America/New_York");
  assert.equal(US_SESSION_WINDOWS.length, contract.windows.length);
  contract.windows.forEach((want, index) => {
    const got = US_SESSION_WINDOWS[index];
    assert.deepEqual(
      { code: got.code, label: got.label, startMin: got.startMin, endMin: got.endMin },
      {
        code: want.code,
        label: want.label,
        startMin: want.start_min,
        endMin: want.end_min,
      },
      `창[${index}] 이 계약본과 다르다`,
    );
  });
  // 하루를 빈틈·겹침 없이 덮는가 — 덮지 않으면 어떤 분은 세션이 없다.
  assert.equal(US_SESSION_WINDOWS[0].startMin, 0);
  assert.equal(US_SESSION_WINDOWS[US_SESSION_WINDOWS.length - 1].endMin, 24 * 60);
  for (let i = 1; i < US_SESSION_WINDOWS.length; i += 1) {
    assert.equal(US_SESSION_WINDOWS[i].startMin, US_SESSION_WINDOWS[i - 1].endMin);
  }
});

test("계약본의 모든 케이스가 고정 시각 주입으로 맞는다", () => {
  for (const tc of contract.cases) {
    const instant = new Date(tc.instant);
    assert.ok(!Number.isNaN(instant.getTime()), `instant 파싱 실패: ${tc.instant}`);

    const got = usSessionAt(instant);
    assert.equal(`${got.etDate} ${got.etTime}`, tc.et, `ET 벽시계: ${tc.why}`);
    assert.equal(got.code, tc.code, `code: ${tc.why}`);
    assert.equal(got.tradingDate, tc.trading_date, `trading_date: ${tc.why}`);
    assert.equal(got.open, tc.open, `open: ${tc.why}`);

    // 피드 경로(ovsdate/trdtm)도 같은 답이어야 한다.
    const local = usSessionFromLocal(tc.et.slice(0, 10), tc.et.slice(11));
    assert.ok(local, `FromLocal 파싱 실패: ${tc.why}`);
    assert.equal(local.code, got.code, `FromLocal code: ${tc.why}`);
    assert.equal(local.tradingDate, got.tradingDate, `FromLocal trading_date: ${tc.why}`);
    assert.equal(local.open, got.open, `FromLocal open: ${tc.why}`);
  }
});

test("피드가 주는 원본 포맷(YYYYMMDD / HHMMSS)을 그대로 받는다", () => {
  // 실측 md:last:AAPL 의 trade_time 이 "175952" 였다.
  assert.equal(usSessionFromLocal("20260807", "175952")?.code, "after");
  assert.equal(usSessionFromLocal("2026-08-07", "17:59:52")?.code, "after");
  assert.equal(usSessionFromLocal("20260807", "0930")?.code, "regular");
  assert.equal(usSessionFromLocal("20260807", "092959")?.code, "premarket");
  for (const [date, clock] of [
    ["", "093000"],
    ["20260807", ""],
    ["2026080", "093000"],
    ["20260807", "9x3000"],
    ["20261307", "093000"],
    ["20260807", "253000"],
  ]) {
    assert.equal(usSessionFromLocal(date, clock), null, `${date}/${clock}`);
  }
});

test("서버/브라우저 로컬 존이 무엇이든 판정이 같다", () => {
  // 같은 절대 시각을 세 가지 표기로 준다.
  const codes = [
    "2026-08-07T13:30:00Z",
    "2026-08-07T09:30:00-04:00",
    "2026-08-07T22:30:00+09:00",
  ].map((iso) => usSessionAt(new Date(iso)));
  for (const got of codes) {
    assert.equal(got.code, "regular");
    assert.equal(got.tradingDate, "2026-08-07");
  }
});

test("세션 토큰 파싱 — 빈 값·미상은 '세션 미지정'", () => {
  const accepted: Record<string, UsSessionCode> = {
    pre: "premarket",
    premarket: "premarket",
    regular: "regular",
    after: "after",
    daytime: "daytime",
    "  REGULAR  ": "regular",
  };
  for (const [token, want] of Object.entries(accepted)) {
    assert.equal(parseUsSessionCode(token), want, token);
  }
  for (const token of ["", "   ", "nxt", "unified", "J", "정규장"]) {
    assert.equal(parseUsSessionCode(token), null, token);
  }
  assert.equal(usSessionDeskId("premarket"), "pre");
  assert.equal(usSessionDeskId("regular"), "regular");
  assert.equal(usSessionDeskId("after"), "after");
});

/* ── 구 데스크 계약 (describeUsSession) ───────────────────────────────── */

test("describeUsSession 이 세션 라벨을 ET 기준으로 낸다", () => {
  // ★ 회귀: KST 22:30 = ET 08:30(EST). 종전 구현은 여기서 정규장이라 했다.
  const winterPre = describeUsSession(new Date("2026-03-06T08:30:00-05:00"));
  assert.equal(winterPre.code, "premarket");
  const winterRegular = describeUsSession(new Date("2026-03-06T09:30:00-05:00"));
  assert.equal(winterRegular.code, "regular");
  // 여름도 같은 ET 시각에 같은 답.
  assert.equal(
    describeUsSession(new Date("2026-08-07T09:30:00-04:00")).code,
    "regular",
  );
  // ★ 한국 월요일 주간거래 — 종전에는 "장 마감" 이었다.
  const koreanMonday = describeUsSession(new Date("2026-08-10T10:00:00+09:00"));
  assert.equal(koreanMonday.code, "daytime");
  assert.equal(koreanMonday.routeHint, "/api/overseas-stock/order/daytime-order");
  // 토요일은 진짜로 닫혀 있다.
  const saturday = describeUsSession(new Date("2026-08-08T10:00:00-04:00"));
  assert.equal(saturday.code, "closed");
  assert.equal(saturday.tradable, false);
  // "after-extended" 는 더 이상 생성되지 않는다(ET 18:30 은 그냥 애프터).
  assert.equal(
    describeUsSession(new Date("2026-08-06T18:30:00-04:00")).code,
    "after",
  );
});

test("세션 라벨과 주문 창은 다른 축이다", () => {
  // ET 목요일 20:30 = KST 금요일 09:30. 세션은 주간거래지만 KIS 접수(10:00 KST)
  // 전이라 tradable=false 여야 한다 — 시장 사실과 브로커 정책의 분리.
  const beforeOrderOpen = describeUsSession(new Date("2026-08-06T20:30:00-04:00"));
  assert.equal(beforeOrderOpen.code, "daytime");
  assert.equal(beforeOrderOpen.tradable, false);
  assert.match(beforeOrderOpen.description, /주문 접수 전/);

  // 한 시간 뒤(KST 10:30)에는 접수가 열린다.
  const afterOrderOpen = describeUsSession(new Date("2026-08-06T21:30:00-04:00"));
  assert.equal(afterOrderOpen.code, "daytime");
  assert.equal(afterOrderOpen.tradable, true);
});

test("주문 창 — KIS 운영 시각(KST)은 KST 로, 시장 경계는 ET 표로", () => {
  // 예약주문 블랙아웃 16:30~16:45 KST (KIS 시스템 정산).
  const blackout = usOrderWindowAt(new Date("2026-08-07T16:35:00+09:00"));
  assert.equal(blackout.reservationBlocked, true);
  assert.equal(blackout.reservation, false);
  const beforeBlackout = usOrderWindowAt(new Date("2026-08-07T16:25:00+09:00"));
  assert.equal(beforeBlackout.reservationBlocked, false);
  assert.equal(beforeBlackout.reservation, true);

  // 예약주문 마감은 **ET 정규장 10분 전**이다(종전에는 22:20 KST 고정이라
  // 겨울에 한 시간 일찍 닫혔다).
  assert.equal(
    usOrderWindowAt(new Date("2026-03-06T09:25:00-05:00")).reservation,
    false,
    "EST 정규장 5분 전에는 닫혀야 한다",
  );
  assert.equal(
    usOrderWindowAt(new Date("2026-03-06T09:15:00-05:00")).reservation,
    true,
    "EST 정규장 15분 전에는 열려 있어야 한다",
  );

  // 일반주문 창 = 프리/정규/애프터. 세션에서 바로 나온다.
  assert.equal(usOrderWindowAt(new Date("2026-08-07T04:00:00-04:00")).general, true);
  assert.equal(usOrderWindowAt(new Date("2026-08-07T19:59:00-04:00")).general, true);
  assert.equal(usOrderWindowAt(new Date("2026-08-06T20:30:00-04:00")).general, false);
});

// ★ 회귀 고정: 예약주문 창이 **정규장 개시 후에 되살아나면 안 된다**.
//
// 종전 구현은 "정규장까지 남은 분"을 자정 랩어라운드로 계산해 상한으로 썼는데,
// 그 값은 개장 직후에도 성립한다(ET 09:31 → 1,439분 남음). 그래서 미국 정규장이
// 이미 열려 거래 중인 KST 22:31~23:59(EDT) / 23:31~23:59(EST) 에 reservation=true
// 가 됐고, KST 자정에 하한이 다시 걸려야 꺼졌다. 종전 테스트는 개장 **전** 두 점만
// 봤기 때문에 이 부활을 잡지 못했다.
test("예약주문 창은 정규장이 열린 뒤 되살아나지 않는다", () => {
  const closedDuringRegular = [
    // EDT
    "2026-08-07T09:30:00-04:00", // 개시 순간
    "2026-08-07T09:31:00-04:00", // ← 종전 true (KST 22:31)
    "2026-08-07T10:00:00-04:00", // ← 종전 true (KST 23:00)
    "2026-08-07T10:59:00-04:00", // ← 종전 true (KST 23:59)
    "2026-08-07T13:00:00-04:00",
    "2026-08-07T15:59:00-04:00",
    // EST 에서도 같은 부활이 재현됐다(KST 23:31~23:59).
    "2026-03-06T10:31:00-05:00",
    "2026-03-06T10:59:00-05:00",
  ];
  for (const iso of closedDuringRegular) {
    const at = new Date(iso);
    assert.equal(usSessionAt(at).code, "regular", `${iso} 는 정규장이어야 한다`);
    assert.equal(
      usOrderWindowAt(at).reservation,
      false,
      `${iso}: 정규장 중인데 예약주문 창이 열려 있다`,
    );
  }

  // 애프터마켓·정규장 사이 어느 지점에서도 다시 열리지 않는다.
  assert.equal(
    usOrderWindowAt(new Date("2026-08-07T16:30:00-04:00")).reservation,
    false,
    "애프터마켓 구간에서 예약주문 창이 열렸다",
  );

  // 반대로, 개시 전 구간은 종전과 똑같이 열려 있어야 한다(수리가 창을 좁히지
  // 않았다는 확인). ET 21:00 EDT = KST 10:00 — KIS 접수 시작 시각.
  assert.equal(
    usOrderWindowAt(new Date("2026-08-06T21:00:00-04:00")).reservation,
    true,
    "KST 10:00 접수 시작이 닫혔다",
  );
  assert.equal(
    usOrderWindowAt(new Date("2026-08-07T03:00:00-04:00")).reservation,
    true,
    "주간거래 구간(KST 16:00)이 닫혔다",
  );
  assert.equal(
    usOrderWindowAt(new Date("2026-08-07T09:19:00-04:00")).reservation,
    true,
    "정규장 11분 전이 닫혔다",
  );
  assert.equal(
    usOrderWindowAt(new Date("2026-08-07T09:20:00-04:00")).reservation,
    false,
    "정규장 10분 전 컷오프가 안 걸렸다",
  );
});
