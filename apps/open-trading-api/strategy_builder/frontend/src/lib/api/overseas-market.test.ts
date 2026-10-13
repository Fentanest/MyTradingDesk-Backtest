/**
 * 구 미장 페이지 상세 차트의 LS 전환 — 응답 매핑 / 주기 매핑 / 빈 응답 / 캐시.
 *
 * **고정 픽스처로만 검증한다.** 이 테스트를 쓴 날은 휴장이라 실시간 검증이 안 된다.
 *
 * 픽스처는 **신 서버가 실제로 내보내는 모양**이다(코어엔진이 LS 원문 끝 라벨을
 * 구간 시작으로 되돌려 보내고 `bar_labeling:"interval_start"` 로 선언한다).
 * 값은 실측 2026-08-07 AAPL 3분봉에서 뽑았다 — 개장 물량 108,233 이 09:30 정규장
 * **첫** 봉에, 마감 크로스 161,407 이 15:57 정규장 **마지막** 봉에 들어 있다.
 * HTTP fixture는 실제 Response를 사용한다. json 전용 객체는 원문 byte 소비를 검증하지 못한다.
 */

import assert from "node:assert/strict";
import test from "node:test";

import {
  getOverseasChartSeries,
  getOverseasLsChart,
  lsChartToIntradayPoints,
  overseasChartExpiresAt,
  overseasLsChartPeriod,
  type OverseasIntradayPoint,
} from "./overseas-market";

/* ── 픽스처 ────────────────────────────────────────────────────────────── */

type RawBar = {
  ts: number;
  ts_end?: number;
  local_date: string;
  local_time: string;
  local_time_end?: string;
  trading_date: string;
  session: string;
  o: number;
  h: number;
  l: number;
  c: number;
  v: number;
  amount: number;
};

/** 2026-08-07 은 EDT(UTC-4). ET 벽시계 → epoch(초). */
function etSec(hour: number, minute: number, day = 7) {
  return Math.floor(Date.UTC(2026, 7, day, hour + 4, minute) / 1000);
}

const AAPL_3M: RawBar[] = [
  // 주간거래 첫 봉(ET 전날 20:00) — 거래일은 익일이다.
  {
    ts: etSec(20, 0, 6),
    ts_end: etSec(20, 3, 6),
    local_date: "20260806",
    local_time: "200000",
    local_time_end: "200300",
    trading_date: "2026-08-07",
    session: "daytime",
    o: 312.69,
    h: 312.73,
    l: 312.43,
    c: 312.66,
    v: 250,
    amount: 78167,
  },
  // 프리마켓 개시.
  {
    ts: etSec(4, 0),
    ts_end: etSec(4, 3),
    local_date: "20260807",
    local_time: "040000",
    local_time_end: "040300",
    trading_date: "2026-08-07",
    session: "premarket",
    o: 312.59,
    h: 313,
    l: 311.82,
    c: 312.2523,
    v: 16754,
    amount: 5234567,
  },
  // 개장 물량 — 정규장 첫 봉.
  {
    ts: etSec(9, 30),
    ts_end: etSec(9, 33),
    local_date: "20260807",
    local_time: "093000",
    local_time_end: "093300",
    trading_date: "2026-08-07",
    session: "regular",
    o: 311.4,
    h: 313.5,
    l: 311.1,
    c: 313.02,
    v: 108233,
    amount: 33861000,
  },
  // ET 정오 — 종전 KIS 경로가 "120000" 을 일봉 센티널로 쓰던 값이라 회귀 감시용.
  {
    ts: etSec(12, 0),
    ts_end: etSec(12, 3),
    local_date: "20260807",
    local_time: "120000",
    local_time_end: "120300",
    trading_date: "2026-08-07",
    session: "regular",
    o: 313.1,
    h: 313.2,
    l: 312.9,
    c: 313.05,
    v: 9012,
    amount: 2820000,
  },
  // 마감 크로스 — 정규장 마지막 봉.
  {
    ts: etSec(15, 57),
    ts_end: etSec(16, 0),
    local_date: "20260807",
    local_time: "155700",
    local_time_end: "160000",
    trading_date: "2026-08-07",
    session: "regular",
    o: 313.3,
    h: 313.45,
    l: 313.2,
    c: 313.37,
    v: 161407,
    amount: 50580000,
  },
];

/** 일봉 계열: `local_time` 이 빈 문자열이고 `ts` 는 거래일 UTC 자정이다. */
function dailyBar(ymd: string, close: number): RawBar {
  const ts = Math.floor(
    Date.UTC(
      Number(ymd.slice(0, 4)),
      Number(ymd.slice(4, 6)) - 1,
      Number(ymd.slice(6, 8)),
    ) / 1000,
  );
  return {
    ts,
    local_date: ymd,
    local_time: "",
    trading_date: `${ymd.slice(0, 4)}-${ymd.slice(4, 6)}-${ymd.slice(6, 8)}`,
    session: "",
    o: close - 1,
    h: close + 2,
    l: close - 2,
    c: close,
    v: 1000,
    amount: 1000 * close,
  };
}

function chartPayload(bars: RawBar[], extra: Record<string, unknown> = {}) {
  return {
    symbol: "AAPL",
    exchange: "NAS",
    exchcd: "82",
    period: "3m",
    timezone: "America/New_York",
    session_counts: {},
    session_exact: true,
    bar_labeling: "interval_start",
    bar_labeling_note: "코어엔진이 구간 시작으로 정규화",
    market_open_local: "200000",
    market_close_local: "180000",
    market_hours_note: "",
    stale: false,
    error: "",
    empty_reason: "",
    total_count: bars.length,
    candles: bars,
    current_bar_state: bars.length > 0 ? "present" : "not_expected",
    current_bar_ts: bars.at(-1)?.ts ?? null,
    expected_bucket: bars.at(-1)?.trading_date ?? "2026-08-08",
    state_as_of: "2026-08-08T00:00:00Z",
    retry_at: "2099-01-01T00:00:00Z",
    cache: { expires_at: Math.floor(Date.now() / 1000) + 300, client_ttl_sec: 300 },
    ...extra,
  };
}

/* ── fetch 목 ──────────────────────────────────────────────────────────── */

function installFetch(route: (url: string) => unknown): string[] {
  const urls: string[] = [];
  globalThis.fetch = ((input: RequestInfo | URL) => {
    const url = String(input);
    urls.push(url);
    const payload = route(url);
    return Promise.resolve(new Response(JSON.stringify(payload), {
      status: 200,
      headers: { "content-type": "application/json" },
    }));
  }) as typeof fetch;
  return urls;
}

/** 주기별 응답을 갈라 주는 라우터. `period=` 쿼리로만 판단한다. */
function chartRoute(byPeriod: Record<string, unknown>) {
  return (url: string) => {
    const period = new URL(url, "http://x").searchParams.get("period") ?? "";
    return byPeriod[period] ?? chartPayload([]);
  };
}

/* ── 주기 매핑 ─────────────────────────────────────────────────────────── */

test("주기 매핑: 구 페이지 어휘(D/W/M/Y + 1~240분)가 서버 어휘와 항등이다", () => {
  for (const timeframe of ["D", "W", "M", "Y"] as const) {
    assert.equal(overseasLsChartPeriod(timeframe), timeframe);
  }
  for (const minutes of [1, 3, 5, 10, 15, 30, 60, 120, 240]) {
    assert.equal(overseasLsChartPeriod(`${minutes}m`), `${minutes}m`);
  }
  // 범위 밖은 안전한 기본으로 접는다(서버에 미상 주기를 보내지 않는다).
  assert.equal(overseasLsChartPeriod("999m"), "1m");
  assert.equal(overseasLsChartPeriod("헛소리"), "D");
});

test("주기 매핑: `1M`(대문자)은 월봉, `1m`(소문자)은 1분봉 — 케이스가 구분자다", () => {
  // 서버(코어엔진 `normalize_period` / 게이트웨이 `normalizeOverseasChartPeriod`)가
  // 같은 규약을 쓴다. 종전에는 서버가 `1M` 을 1분봉으로 처리했고(실측: tr g3203,
  // 1분 간격 봉), 이쪽은 `1M`/`1W`/`1Y` 를 전부 "D" 로 접어 어휘가 실제로는
  // 같지 않았다.
  assert.equal(overseasLsChartPeriod("1M"), "M");
  assert.equal(overseasLsChartPeriod(" 1M "), "M");
  assert.equal(overseasLsChartPeriod("1m"), "1m");
  assert.equal(overseasLsChartPeriod("1MO"), "M");
  assert.equal(overseasLsChartPeriod("1D"), "D");
  assert.equal(overseasLsChartPeriod("1W"), "W");
  assert.equal(overseasLsChartPeriod("1Y"), "Y");
});

test("분봉은 폭을 지정하지 않고(주기별 기본은 서버가 정한다) 세션도 넘기지 않는다", async () => {
  const urls = installFetch(chartRoute({ "3m": chartPayload(AAPL_3M) }));
  await getOverseasChartSeries({
    symbol: "PARAM1",
    exchange: "NAS",
    timeframe: "3m",
  });
  assert.equal(urls.length, 1);
  const query = new URL(urls[0], "http://x").searchParams;
  assert.equal(query.get("period"), "3m");
  // 종전에는 `days=1` 하드코딩이었다. 그 값은 1분봉 기준이라 240분봉이 6봉으로
  // 붕괴했다(실측) — 주기별 폭 산식은 코어엔진 `default_minute_days` 한 곳에만 둔다.
  assert.equal(query.get("days"), null);
  assert.equal(query.get("exchange"), "NAS");
  // 세션마다 게이트웨이 캐시가 갈리면 탭당 1홉이 된다(규칙 7). 구 페이지에는
  // 세션 탭이 없고 전 세션 통짜로 그린다(규칙 13).
  assert.equal(query.get("session"), null);
});

test("굵은 분봉도 폭을 하드코딩하지 않는다(240분봉 6봉 붕괴 회귀 방지)", async () => {
  for (const timeframe of ["60m", "120m", "240m"] as const) {
    const urls = installFetch(
      chartRoute({ [timeframe]: chartPayload(AAPL_3M, { period: timeframe }) }),
    );
    await getOverseasChartSeries({
      symbol: `COARSE${timeframe}`,
      exchange: "NAS",
      timeframe,
    });
    const query = new URL(urls[0], "http://x").searchParams;
    assert.equal(query.get("period"), timeframe);
    assert.equal(
      query.get("days"),
      null,
      `${timeframe} 에 폭을 하드코딩하면 서버의 주기별 기본이 죽는다`,
    );
  }
});

test("일봉(D)은 폭을 지정하지 않는다(서버 기본 깊이를 쓴다)", async () => {
  const urls = installFetch(
    chartRoute({ D: chartPayload([dailyBar("20260807", 313)], { period: "D" }) }),
  );
  await getOverseasChartSeries({
    symbol: "DAYPARAM1",
    exchange: "NYS",
    timeframe: "D",
  });
  const query = new URL(urls[0], "http://x").searchParams;
  assert.equal(query.get("period"), "D");
  assert.equal(query.get("days"), null);
  assert.equal(query.get("limit"), null);
  assert.equal(query.get("exchange"), "NYS");
});

test("W/M/Y 도 폭을 싣지 않는다 — 우리가 고른 숫자가 스토어 읽기 창이 되면 안 된다", async () => {
  // 종전에는 여기서 W 3500 / M 7300 / Y 14600 을 실어 보냈다. 코어엔진은 `days` 가
  // 명시되면 그 값을 **디스크 읽기 하한**으로도 쓰므로(`daily_windows` 의
  // `store_floor`), 그 순간 스토어 깊이가 프론트 상수에 잘린다 — 실측
  // `candle-store/us/W/AAPL.csv` 821행(2011-01-07~) 중 3,500일 하한(2017-01-09)을
  // 넘긴 504행만 나가고 317행(약 6년)이 탈락했다.
  //
  // 미지정이면 코어엔진이 스토어 전량을 읽고, 스토어 미스일 때만
  // `daily_default_back`(D 1,448 / W 3,500 / M 15,200 / Y 20,000일)으로 LS 를 친다.
  // LS 콜 수는 그대로다(`daily_max_pages(period, None)` = W·M·Y 1장).
  //
  // 되돌리기 검증: `OVERSEAS_DAILY_CHART_DAYS` 같은 프론트 상수를 되살리면
  // `days` 가 다시 실려 이 단언이 실패한다.
  for (const timeframe of ["W", "M", "Y"] as const) {
    const urls = installFetch(
      chartRoute({
        [timeframe]: chartPayload([dailyBar("20260807", 313)], {
          period: timeframe,
        }),
      }),
    );
    await getOverseasChartSeries({
      symbol: `WIDE${timeframe}`,
      exchange: "NAS",
      timeframe,
    });
    const query = new URL(urls[0], "http://x").searchParams;
    assert.equal(query.get("period"), timeframe);
    assert.equal(query.get("days"), null, `${timeframe} 폭을 실으면 안 된다`);
  }
});

test("오늘 봉만 실패한 응답은 사유가 화면까지 간다(조용한 반쪽 차트 금지)", async () => {
  installFetch(
    chartRoute({
      D: chartPayload([dailyBar("20260806", 312)], {
        period: "D",
        // 코어엔진은 이때 200 + 과거 봉 + live_error 로 응답하고
        // error/stale 은 null/false 다. 이 필드를 안 읽으면 오늘 봉이 통째로
        // 빠진 차트가 완전 정상으로 렌더된다.
        live_error: "LS 예산(8s) 초과",
        source: "store",
        provenance: { kind: "store", reported: true, source: "store" },
        store_rows: 1,
        live_rows: 0,
        store_coverage: { from: "20070103", to: "20260806", note: "amount=0" },
      }),
    }),
  );
  const series = await getOverseasChartSeries({
    symbol: "LIVEERR",
    exchange: "NAS",
    timeframe: "D",
  });
  assert.ok(series);
  assert.match(series.sourceNote ?? "", /오늘 봉 조회 실패: LS 예산\(8s\) 초과/);
  // 전체 실패가 아니므로 과거 봉은 그대로 나온다.
  assert.equal(series.points.length, 1);
});

test("truncated 응답은 잘렸다는 사실을 고지한다", async () => {
  const reason = "요청 완료 거래일 20260828이 없다 — 불완전 계열";
  installFetch(
    chartRoute({
      D: chartPayload([dailyBar("20260807", 313)], {
        period: "D",
        truncated: true,
        truncated_reason: reason,
      }),
    }),
  );
  const series = await getOverseasChartSeries({
    symbol: "TRUNC1",
    exchange: "NAS",
    timeframe: "D",
  });
  assert.match(series?.sourceNote ?? "", /20260828/);
  assert.match(series?.sourceNote ?? "", /불완전 계열/);
});

/* ── 응답 매핑 ─────────────────────────────────────────────────────────── */

test("매핑: 구 페이지가 읽는 9개 필드가 전부 채워진다", async () => {
  installFetch(chartRoute({ "3m": chartPayload(AAPL_3M) }));
  const series = await getOverseasChartSeries({
    symbol: "MAP1",
    exchange: "NAS",
    timeframe: "3m",
  });
  assert.ok(series);
  assert.equal(series.points.length, AAPL_3M.length);
  const keys: Array<keyof OverseasIntradayPoint> = [
    "timestamp",
    "date",
    "time",
    "open",
    "high",
    "low",
    "close",
    "volume",
    "turnover",
  ];
  for (const point of series.points) {
    for (const key of keys) {
      const value = point[key];
      if (typeof value === "number") {
        assert.ok(Number.isFinite(value), `${key} 가 유한수가 아니다`);
      } else {
        assert.equal(typeof value, "string");
      }
    }
  }
});

test("매핑: timestamp 는 구간 시작의 **참 epoch(ms)** 다", async () => {
  installFetch(chartRoute({ "3m": chartPayload(AAPL_3M) }));
  const series = await getOverseasChartSeries({
    symbol: "MAP2",
    exchange: "NAS",
    timeframe: "3m",
  });
  const open = series!.points.find((point) => point.time === "093000");
  assert.ok(open);
  assert.equal(open.timestamp, etSec(9, 30) * 1000);
  // 개장 물량은 정규장 **첫** 봉에 있다(끝 라벨이면 09:33 봉에 붙는다).
  assert.equal(open.volume, 108233);
  // 폐기한 toKstTimestamp 는 ET 벽시계를 +09:00 으로 붙여 참값보다 13시간
  // 이른 epoch 를 만들었다 — 그 값이 다시 나오지 않는지 못을 박는다.
  const mangled = new Date("2026-08-07T09:30:00+09:00").getTime();
  assert.notEqual(open.timestamp, mangled);
  assert.equal(open.timestamp - mangled, 13 * 3_600_000);
});

test("매핑: 현지 원문(date/time)과 amount→turnover 가 그대로 온다", async () => {
  installFetch(chartRoute({ "3m": chartPayload(AAPL_3M) }));
  const series = await getOverseasChartSeries({
    symbol: "MAP3",
    exchange: "NAS",
    timeframe: "3m",
  });
  const first = series!.points[0];
  // 야간 주간거래 봉의 date 는 **현지 달력일**(20260806)이다 — 거래일(08-07)이 아니다.
  assert.equal(first.date, "20260806");
  assert.equal(first.time, "200000");
  assert.equal(first.turnover, 78167);
  assert.equal(first.open, 312.69);
  assert.equal(first.high, 312.73);
  assert.equal(first.low, 312.43);
  assert.equal(first.close, 312.66);
});

test("매핑: 일봉 계열의 time 은 빈 문자열이다(센티널을 만들지 않는다)", async () => {
  installFetch(
    chartRoute({
      D: chartPayload([dailyBar("20260806", 312), dailyBar("20260807", 313)], {
        period: "D",
      }),
    }),
  );
  const series = await getOverseasChartSeries({
    symbol: "MAP4",
    exchange: "NAS",
    timeframe: "D",
  });
  assert.deepEqual(
    series!.points.map((point) => point.time),
    ["", ""],
  );
  // 일봉 ts 는 그 날짜의 UTC 자정 — 어느 타임존에서 읽어도 날짜가 안 바뀐다.
  assert.equal(series!.points[1].timestamp, Date.UTC(2026, 7, 7));
});

test("lsChartToIntradayPoints 는 봉 순서를 바꾸지 않는다", () => {
  const points = lsChartToIntradayPoints([
    {
      startTs: 100,
      endTs: 280,
      localDate: "20260807",
      localTime: "093000",
      localTimeEnd: "093300",
      tradingDate: "2026-08-07",
      serverSession: "regular",
      open: 1,
      high: 2,
      low: 0.5,
      close: 1.5,
      volume: 10,
      amount: 15,
    },
  ]);
  assert.deepEqual(points, [
    {
      timestamp: 100_000,
      date: "20260807",
      time: "093000",
      open: 1,
      high: 2,
      low: 0.5,
      close: 1.5,
      volume: 10,
      turnover: 15,
    },
  ]);
});

/* ── 사유 노출(가짜 데이터 금지의 짝) ──────────────────────────────────── */

test("stale/error/라벨 보정 사유가 sourceNote 로 나온다", async () => {
  installFetch(
    chartRoute({
      "3m": chartPayload(AAPL_3M, {
        stale: true,
        error: "코어엔진 지연",
        market_hours_note: "LS 헤더 공급 종료 ET 18:00",
      }),
    }),
  );
  const series = await getOverseasChartSeries({
    symbol: "NOTE1",
    exchange: "NAS",
    timeframe: "3m",
  });
  assert.equal(series!.source, "LS");
  assert.ok(series!.sourceNote?.includes("스테일 캐시 응답"));
  assert.ok(series!.sourceNote?.includes("코어엔진 지연"));
  assert.ok(series!.sourceNote?.includes("ET 18:00"));
});

test("장 운영 공백 고지는 분봉에만 붙는다(일봉엔 그런 공백이 없다)", async () => {
  installFetch(
    chartRoute({
      D: chartPayload([dailyBar("20260807", 313)], {
        period: "D",
        market_hours_note: "LS 헤더 공급 종료 ET 18:00",
      }),
    }),
  );
  const series = await getOverseasChartSeries({
    symbol: "NOTE2",
    exchange: "NAS",
    timeframe: "D",
  });
  assert.equal(series!.sourceNote, undefined);
});

test("구 서버(끝 라벨)면 한 주기 되돌리고 그 사실을 사유로 남긴다", async () => {
  // 구 배포본은 라벨이 구간 끝이고 bar_labeling 을 밝히지 않는다.
  const endLabelled = AAPL_3M.map((bar) => ({
    ...bar,
    ts: bar.ts + 180,
    ts_end: undefined,
  }));
  installFetch(
    chartRoute({
      "3m": chartPayload(endLabelled, { bar_labeling: undefined }),
    }),
  );
  const series = await getOverseasChartSeries({
    symbol: "LEGACY1",
    exchange: "NAS",
    timeframe: "3m",
  });
  assert.equal(series!.points[2].timestamp, etSec(9, 30) * 1000);
  assert.ok(series!.sourceNote?.includes("한 주기 되돌"));
});

/* ── 빈 응답 / 실패 ────────────────────────────────────────────────────── */

test("빈 응답은 null 이 아니라 빈 계열 + 사유다(휴장은 장애가 아니다)", async () => {
  installFetch(
    chartRoute({
      "3m": chartPayload([], { empty_reason: "LS 응답 0건(휴장)" }),
    }),
  );
  const series = await getOverseasChartSeries({
    symbol: "EMPTY1",
    exchange: "NAS",
    timeframe: "3m",
  });
  assert.ok(series);
  assert.deepEqual(series.points, []);
  assert.equal(series.emptyReason, "LS 응답 0건(휴장)");
});

test("error 가 실린 빈 응답은 null 이다(호출부가 오류로 표시한다)", async () => {
  installFetch(
    chartRoute({
      "3m": chartPayload([], {
        error: "코어엔진 HTTP 502",
        empty_reason: "코어엔진 HTTP 502",
      }),
    }),
  );
  const series = await getOverseasChartSeries({
    symbol: "FAIL1",
    exchange: "NAS",
    timeframe: "3m",
  });
  assert.equal(series, null);
});

test("네트워크 실패도 null 이다", async () => {
  globalThis.fetch = (() => Promise.reject(new Error("boom"))) as typeof fetch;
  const series = await getOverseasChartSeries({
    symbol: "FAIL2",
    exchange: "NAS",
    timeframe: "5m",
  });
  assert.equal(series, null);
});

/* ── W/M/Y 가드 ────────────────────────────────────────────────────────── */

test("A3: 주봉이 비어도 일봉을 재조회·재집계하지 않는다", async () => {
  const urls = installFetch(
    chartRoute({
      W: chartPayload([], { period: "W" }),
    }),
  );
  const series = await getOverseasChartSeries({
    symbol: "WEEK1",
    exchange: "NAS",
    timeframe: "W",
  });
  assert.equal(series!.points.length, 0);
  assert.equal(urls.length, 1);
  assert.ok(urls[0].includes("period=W"));
});

test("일봉 가드는 재귀하지 않는다(D 가 비면 그대로 빈 계열)", async () => {
  const urls = installFetch(
    chartRoute({ D: chartPayload([], { empty_reason: "자료 없음" }) }),
  );
  const series = await getOverseasChartSeries({
    symbol: "NORECUR1",
    exchange: "NAS",
    timeframe: "D",
  });
  assert.deepEqual(series!.points, []);
  assert.equal(series!.emptyReason, "자료 없음");
  assert.equal(urls.length, 1);
});

/* ── 호출량(규칙 7) ────────────────────────────────────────────────────── */

test("같은 종목·주기를 다시 물어도 LS 홉이 늘지 않는다", async () => {
  const urls = installFetch(chartRoute({ "3m": chartPayload(AAPL_3M) }));
  await getOverseasChartSeries({
    symbol: "CACHE1",
    exchange: "NAS",
    timeframe: "3m",
  });
  await getOverseasChartSeries({
    symbol: "CACHE1",
    exchange: "NAS",
    timeframe: "3m",
  });
  assert.equal(urls.length, 1);
});

test("A6: 공용 프런트 캐시는 서버 절대 만료를 t0/t50/t100에서 연장하지 않는다", async () => {
  const realNow = Date.now;
  const t0 = 2_000_000_000_000;
  let now = t0;
  Date.now = () => now;
  const expiresAt = t0 + 100_000;
  const urls = installFetch(() =>
    chartPayload([dailyBar("20330518", 313)], {
      period: "D",
      cache: { expires_at: expiresAt / 1000, client_ttl_sec: 100 },
    }),
  );
  try {
    const args = { symbol: "CACHEABS1", exchange: "NAS", period: "D" };
    await getOverseasLsChart(args);
    assert.equal(urls.length, 1, "t0");
    now = t0 + 50_000;
    await getOverseasLsChart(args);
    assert.equal(urls.length, 1, "t50");
    now = t0 + 100_000;
    await getOverseasLsChart(args);
    assert.equal(urls.length, 2, "t100");
  } finally {
    Date.now = realNow;
  }
});

test("A6: not_expected 프런트 만료는 retry_at을 넘지 않는다", () => {
  const t0 = Date.parse("2033-05-18T00:00:00Z");
  assert.equal(
    overseasChartExpiresAt(
      {
        cacheExpiresAt: t0 + 100_000,
        currentBarState: "not_expected",
        retryAt: new Date(t0 + 37_000).toISOString(),
        period: "D",
        currentBarFinality: null,
      },
      t0,
      300_000,
    ),
    t0 + 37_000,
  );
});

test("N0: D forming/provisional 프런트 만료는 권위 retry_at을 넘지 않는다", () => {
  const t0 = Date.parse("2033-05-18T00:00:00Z");
  for (const currentBarFinality of ["forming", "provisional"] as const) {
    assert.equal(
      overseasChartExpiresAt(
        {
          cacheExpiresAt: t0 + 100_000,
          currentBarState: "present",
          retryAt: new Date(t0 + 29_000).toISOString(),
          period: "D",
          currentBarFinality,
        },
        t0,
        300_000,
      ),
      t0 + 29_000,
    );
  }
});

test("A6: 공용 프런트 캐시는 missing_retryable 응답을 저장하지 않는다", async () => {
  const urls = installFetch(() =>
    chartPayload([], {
      period: "D",
      current_bar_state: "missing_retryable",
      retry_at: "2026-09-03T15:33:00Z",
      cache: { expires_at: 0, client_ttl_sec: 0 },
    }),
  );
  const args = { symbol: "CACHEMISS1", exchange: "NAS", period: "D" };
  await getOverseasLsChart(args);
  await getOverseasLsChart(args);
  assert.equal(urls.length, 2);
});

test("N0: 미장 권위 enum과 provisional finality가 TS 경계를 모두 통과한다", async () => {
  installFetch(() =>
    chartPayload([dailyBar("20260807", 313)], {
      period: "D",
      trading_date: "2026-08-07",
      expected_source_axis: "official_regular",
      live_leg_outcome: "no_row",
      live_leg_rows: 0,
      skipped_reason: "",
      provider_error_class: "",
      provider_error_message: "",
      current_bar_finality: "provisional",
    }),
  );
  const series = await getOverseasLsChart({
    symbol: "N0AUTHORITY1",
    exchange: "NAS",
    period: "D",
  });
  assert.ok(series);
  assert.equal(series.tradingDate, "2026-08-07");
  assert.equal(series.expectedSourceAxis, "official_regular");
  assert.equal(series.liveLegOutcome, "no_row");
  assert.equal(series.liveLegRows, 0);
  assert.equal(series.skippedReason, "");
  assert.equal(series.providerErrorClass, "");
  assert.equal(series.providerErrorMessage, "");
  assert.equal(series.currentBarFinality, "provisional");
});

test("주기가 다르면 별도 조회다(캐시 키가 섞이지 않는다)", async () => {
  const urls = installFetch(
    chartRoute({
      "3m": chartPayload(AAPL_3M),
      D: chartPayload([dailyBar("20260807", 313)], { period: "D" }),
    }),
  );
  await getOverseasChartSeries({
    symbol: "CACHE2",
    exchange: "NAS",
    timeframe: "3m",
  });
  await getOverseasChartSeries({
    symbol: "CACHE2",
    exchange: "NAS",
    timeframe: "D",
  });
  assert.equal(urls.length, 2);
});
