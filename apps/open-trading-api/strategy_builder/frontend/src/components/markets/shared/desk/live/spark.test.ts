import assert from "node:assert/strict";
import test from "node:test";

/** 값 배열에 30초 간격 가짜 시각을 붙인다(공백 없는 정상 계열). */
function stamps(values: number[], startMs = 1_785_801_600_000): number[] {
  return values.map((_, i) => startMs + i * 30_000);
}

import {
  applySparkSeed,
  downsampleSpark,
  emptySparkEntry,
  fetchRecordedSparkSeeds,
  sparkSeedFromPoints,
  sparkSeedSignature,
  sparkSeries,
  sparkTimes,
  trendSessionOf,
  SPARK_SEED_MAX_POINTS,
} from "./spark";

/* ── 다운샘플 ──────────────────────────────────────────────────────────── */

test("downsampleSpark: 예산 이하면 원본을 그대로 돌려준다", () => {
  const values = [1, 2, 3];
  const times = stamps(values);
  const out = downsampleSpark(values, times, 48);
  assert.equal(out.values, values);
  assert.equal(out.times, times);
});

test("downsampleSpark: 예산 길이로 줄이고 양 끝을 고정한다", () => {
  const values = Array.from({ length: 780 }, (_, i) => 1000 + i);
  const out0 = downsampleSpark(values, stamps(values), SPARK_SEED_MAX_POINTS);
  const out = out0.values;
  assert.equal(out.length, SPARK_SEED_MAX_POINTS);
  assert.equal(out[0], values[0]);
  assert.equal(out[out.length - 1], values[values.length - 1]);
});

test("downsampleSpark: 출력이 전부 실제 관측값이다(평균을 만들지 않는다)", () => {
  const values = Array.from({ length: 500 }, (_, i) => 100 + (i % 7));
  const seen = new Set(values);
  for (const v of downsampleSpark(values, stamps(values), 20).values) assert.ok(seen.has(v));
});

test("downsampleSpark: 버킷 안 스파이크를 지우지 않는다", () => {
  // 평균/마지막값 버킷팅이면 사라질 단발 고점. 극값 보존 규칙이면 남아야 한다.
  const values = Array.from({ length: 400 }, () => 100);
  values[137] = 180;
  const out = downsampleSpark(values, stamps(values), 20);
  assert.ok(out.values.includes(180), "버킷 고점이 사라졌다");
  // 값과 시각은 **같은 인덱스**로 뽑혀야 한다 — 없는 시각을 지어내면 안 된다.
  const at = out.values.indexOf(180);
  assert.equal(out.times[at], stamps(values)[137]);
});

/* ── 레코더 포인트 → 시드 ─────────────────────────────────────────────── */

test("sparkSeedFromPoints: 0/음수/NaN 가격을 버린다", () => {
  const seed = sparkSeedFromPoints(
    [
      { timestamp: 10, price: 100 },
      { timestamp: 20, price: 0 },
      { timestamp: 30, price: Number.NaN },
      { timestamp: 40, price: -5 },
      { timestamp: 50, price: 110 },
    ],
    "2026-08-04",
  );
  assert.deepEqual(seed?.values, [100, 110]);
  assert.equal(seed?.endTs, 50);
  // 거래일은 서버 응답 값을 그대로 들고 다닌다(클라이언트 시계를 믿지 않는다).
  assert.equal(seed?.date, "2026-08-04");
});

test("sparkSeedFromPoints: 유효 점이 2개 미만이면 시드를 만들지 않는다", () => {
  assert.equal(sparkSeedFromPoints([{ timestamp: 10, price: 100 }], "2026-08-04"), null);
  assert.equal(sparkSeedFromPoints([], "2026-08-04"), null);
});

/* ── 시드 교체 ─────────────────────────────────────────────────────────── */

test("applySparkSeed: 값이 그대로면 같은 객체를 돌려준다(리렌더를 만들지 않는다)", () => {
  const entry = applySparkSeed(emptySparkEntry(), { values: [1, 2, 3], times: stamps([1, 2, 3]), endTs: 100, date: "2026-08-04" });
  assert.equal(
    applySparkSeed(entry, { values: [1, 2, 3], times: stamps([1, 2, 3]), endTs: 100, date: "2026-08-04" }),
    entry,
  );
});

test("applySparkSeed: 시드가 앞으로 가면 새 객체로 갈린다", () => {
  const entry = applySparkSeed(emptySparkEntry(), { values: [1, 2], times: stamps([1, 2]), endTs: 100, date: "2026-08-04" });
  const next = applySparkSeed(entry, { values: [1, 2, 3], times: stamps([1, 2, 3]), endTs: 200, date: "2026-08-04" });
  assert.notEqual(next, entry);
  assert.deepEqual(sparkSeries(next), [1, 2, 3]);
});

// 자정을 넘겨 데스크를 켜 둔 화면에서 **전일 곡선이 오늘 곡선으로 계속 그려지던**
// 회귀. 값이 우연히 같아도 거래일이 다르면 갈려야 한다.
test("applySparkSeed: 거래일이 바뀌면 값이 같아도 교체한다", () => {
  const entry = applySparkSeed(emptySparkEntry(), { values: [1, 2], times: stamps([1, 2]), endTs: 100, date: "2026-08-03" });
  const next = applySparkSeed(entry, { values: [1, 2], times: stamps([1, 2]), endTs: 100, date: "2026-08-04" });
  assert.notEqual(next, entry);
  assert.equal(next.date, "2026-08-04");
});

// 스파크라인은 **시드가 곧 계열**이다 — 세션 탭이 바뀌어도 재연결되지 않는
// 시세 SSE 의 틱을 꼬리에 붙이면 다른 세션 값이 섞이고 x축이 왜곡된다.
test("sparkSeries: 시드를 그대로 돌려준다(라이브 꼬리 없음)", () => {
  const entry = applySparkSeed(emptySparkEntry(), { values: [5, 6, 7], times: stamps([5, 6, 7]), endTs: 1, date: "2026-08-04" });
  assert.deepEqual(sparkSeries(entry), [5, 6, 7]);
  assert.deepEqual(sparkSeries(emptySparkEntry()), []);
});

/* ── 폴 지문 ───────────────────────────────────────────────────────────── */

test("sparkSeedSignature: 키 순서와 무관하고, 앞으로 나아가면 달라진다", () => {
  const d = "2026-08-04";
  const a = sparkSeedSignature({
    "005930": { values: [1, 2], times: stamps([1, 2]), endTs: 10, date: d },
    "000660": { values: [1, 2, 3], times: stamps([1, 2, 3]), endTs: 20, date: d },
  });
  const b = sparkSeedSignature({
    "000660": { values: [1, 2, 3], times: stamps([1, 2, 3]), endTs: 20, date: d },
    "005930": { values: [1, 2], times: stamps([1, 2]), endTs: 10, date: d },
  });
  assert.equal(a, b);
  const moved = sparkSeedSignature({
    "005930": { values: [1, 2], times: stamps([1, 2]), endTs: 40, date: d },
    "000660": { values: [1, 2, 3], times: stamps([1, 2, 3]), endTs: 20, date: d },
  });
  assert.notEqual(a, moved);
  // 거래일이 넘어가면 값이 같아도 지문이 달라져야 폴 백오프가 즉시 풀린다.
  const nextDay = sparkSeedSignature({
    "005930": { values: [1, 2], times: stamps([1, 2]), endTs: 10, date: "2026-08-05" },
    "000660": { values: [1, 2, 3], times: stamps([1, 2, 3]), endTs: 20, date: "2026-08-05" },
  });
  assert.notEqual(a, nextDay);
});

/* ── 세션 매핑 ─────────────────────────────────────────────────────────── */

test("trendSessionOf: 탭 id → 레코더 세션 파일", () => {
  assert.equal(trendSessionOf("J"), "regular");
  assert.equal(trendSessionOf("NX"), "nxt");
  assert.equal(trendSessionOf("UN"), "integrated");
  // 알 수 없는 값은 가장 넓은 문맥으로 — J 로 강등하지 않는다(규칙 11).
  assert.equal(trendSessionOf(""), "integrated");
});

/* ── 레코더 조회 ───────────────────────────────────────────────────────── */

type FetchCall = { url: string };

function installFetch(payload: unknown): FetchCall[] {
  const calls: FetchCall[] = [];
  (globalThis as unknown as { fetch: unknown }).fetch = (url: string) => {
    calls.push({ url: String(url) });
    return Promise.resolve({
      ok: true,
      status: 200,
      json: () => Promise.resolve(payload),
      text: () => Promise.resolve(JSON.stringify(payload)),
    } as unknown as Response);
  };
  return calls;
}

test("fetchRecordedSparkSeeds: 전 종목을 한 번에 묻고 A 접두를 벗긴다", async () => {
  const calls = installFetch({
    status: "success",
    data: {
      market: "domestic",
      session: "regular",
      date: "2026-08-04",
      series: [
        {
          symbol: "A005930",
          points: [
            { timestamp: 1, price: 100 },
            { timestamp: 2, price: 101 },
          ],
        },
        {
          symbol: "A000660",
          points: [
            { timestamp: 1, price: 200 },
            { timestamp: 3, price: 202 },
          ],
        },
      ],
    },
  });
  const result = await fetchRecordedSparkSeeds({
    market: "domestic",
    session: "regular",
    codes: ["005930", "000660", "086520"],
    normalizeCode: (raw) => raw.replace(/^A/, ""),
  });
  // 규칙 7 — 종목이 몇이든 왕복 1회.
  assert.equal(calls.length, 1);
  assert.ok(calls[0].url.includes("symbols=005930%2C000660%2C086520"));
  assert.ok(calls[0].url.includes("session=regular"));
  // 종목당 전량(최대 2000점)을 받지 않는다 — 곡선 예산의 여유분만 요청한다.
  // 이게 빠지면 미장에서 30초마다 1.2MB 를 받던 상태로 되돌아간다(규칙 7).
  assert.ok(calls[0].url.includes(`points=${SPARK_SEED_MAX_POINTS * 4}`));
  assert.deepEqual(result.seeds["005930"].values, [100, 101]);
  assert.equal(result.seeds["000660"].endTs, 3);
  // 기록이 없는 코드는 **키를 만들지 않고** 사유만 남긴다(지어내지 않는다).
  assert.equal(result.seeds["086520"], undefined);
  assert.ok(result.note?.includes("1종목"));
});

test("fetchRecordedSparkSeeds: 미장은 세션 파라미터를 넘기지 않는다", async () => {
  const calls = installFetch({
    status: "success",
    data: { market: "overseas", date: "2026-08-03", series: [] },
  });
  const result = await fetchRecordedSparkSeeds({
    market: "overseas",
    codes: ["AAPL", "TSLA"],
    normalizeCode: (raw) => raw.toUpperCase(),
  });
  assert.equal(calls.length, 1);
  assert.ok(!calls[0].url.includes("session="));
  assert.deepEqual(result.seeds, {});
  assert.ok(result.note?.includes("당일 기록 시작 전"));
});

test("fetchRecordedSparkSeeds: 조회할 코드가 없으면 호출하지 않는다", async () => {
  const calls = installFetch({ status: "success", data: { series: [] } });
  const result = await fetchRecordedSparkSeeds({
    market: "domestic",
    codes: [],
    normalizeCode: (raw) => raw,
  });
  assert.equal(calls.length, 0);
  assert.deepEqual(result.seeds, {});
});

/* ── 시각 축 ───────────────────────────────────────────────────────────── */

// 곡선이 기록 공백을 정직하게 그리려면 값과 **같은 인덱스의 시각**이 필요하다.
// 레코더는 장이 열린 구간에만 30초마다 쓰므로 세션 경계에 실제 구멍이 생긴다
// (실측: 통합 계열 08:49:30 → 09:00:00, NXT 프리마켓 종료~정규장 개장 10분).
test("sparkSeedFromPoints: 시각을 값과 같은 인덱스로 싣는다", () => {
  const seed = sparkSeedFromPoints(
    [
      { timestamp: 1_000, price: 100 },
      { timestamp: 2_000, price: 110 },
      { timestamp: 3_000, price: 105 },
    ],
    "2026-08-04",
  );
  assert.deepEqual(seed?.values, [100, 110, 105]);
  assert.deepEqual(seed?.times, [1_000, 2_000, 3_000]);
  assert.equal(seed?.endTs, 3_000);
});

// 공백을 **메우지 않는다.** 없는 구간은 없는 채로 두고, 그 사실은 times 간격으로
// 소비자에게 전달된다. 여기서 보간하면 없던 관측을 지어내는 것이다.
test("sparkSeedFromPoints: 공백 구간을 보간으로 메우지 않는다", () => {
  const seed = sparkSeedFromPoints(
    [
      { timestamp: 1_785_801_570_000, price: 1_603_000 }, // 08:49:30
      { timestamp: 1_785_802_200_000, price: 1_602_000 }, // 09:00:00 (10분 공백)
    ],
    "2026-08-04",
  );
  assert.equal(seed?.values.length, 2, "공백에 점을 만들어 넣었다");
  assert.equal(seed!.times[1] - seed!.times[0], 630_000, "10분 30초 간격이 보존돼야 한다");
});

// 시각이 없거나 역행하는 점은 버린다 — x축이 뒤로 접혀 곡선이 스스로를 가로지르고
// 공백 판정도 음수 간격 때문에 무너진다.
test("sparkSeedFromPoints: 시각 없음·역행 점을 버린다", () => {
  const seed = sparkSeedFromPoints(
    [
      { timestamp: 1_000, price: 100 },
      { timestamp: 0, price: 101 },
      { timestamp: 900, price: 102 },
      { timestamp: 1_000, price: 103 },
      { timestamp: 2_000, price: 104 },
    ],
    "2026-08-04",
  );
  assert.deepEqual(seed?.values, [100, 104]);
  assert.deepEqual(seed?.times, [1_000, 2_000]);
});

test("sparkTimes: 값 배열과 길이가 같다", () => {
  const values = Array.from({ length: 500 }, (_, i) => 1000 + (i % 13));
  const seed = sparkSeedFromPoints(
    values.map((price, i) => ({ timestamp: 1_000 + i * 30_000, price })),
    "2026-08-04",
  )!;
  const entry = applySparkSeed(emptySparkEntry(), seed);
  assert.equal(sparkTimes(entry).length, sparkSeries(entry).length);
  assert.equal(sparkSeries(entry).length, SPARK_SEED_MAX_POINTS);
});
