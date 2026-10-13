/**
 * 사이드바 스파크라인 계열 — **세션 정합 백필 시드 전용**.
 *
 * ── 왜 백필인가 ────────────────────────────────────────────────────────
 * 스트림 꼬리만으로 그린 곡선은 "방금 몇 초"라 종목끼리 비교가 되지 않고,
 * 스트림이 없는 문맥에서는 영원히 빈 칸이었다(미장이 그랬다). 곡선이 답해야
 * 하는 질문은 "오늘 이 종목이 어떤 모양이었나"지 "방금 얼마였나"가 아니다 —
 * 방금 값은 바로 옆 숫자가 이미 실시간으로 보여준다.
 *
 * ── 시드 소스와 세션 축 (CLAUDE.md 규칙 11·12) ─────────────────────────
 * 시드는 게이트웨이 트렌드 레코더(`/api/markets/trends/today`) 하나만 쓴다.
 * 국장에서 **세션 축이 존재하는 유일한 당일 시계열**이기 때문이다:
 * `regular`/`nxt`/`integrated` 가 각각 다른 파일이고, 각 시리즈는 **그 세션이
 * 열린 구간에만** 기록된다. 실측(2026-08-04 09:55, 같은 종목):
 *   regular    124점  09:00 시작
 *   nxt        223점  08:00 시작
 *   integrated 224점  08:00 시작
 * 즉 세션마다 실제로 다른 계열이다 — 이름만 다른 같은 파일이 아니다.
 *
 * 그 값 자체는 LS 통합(UN) 스냅샷 하나에서 온다 — 피드가 `unified` 단일 모드라
 * J/NX 전용 체결원이 아예 없다(handlers/market_trends.go recordDomesticBatch).
 * 즉 **세션별로 다른 것은 값의 축이 아니라 기록 창(window)이다.** 이 폴백의
 * 적용 범위는 사이드바 곡선 하나로 한정하고, 축을 J/NX 로 분해할 수 있는 원본
 * (축별 피드 샤드 또는 축별 REST)이 생기면 이 경로를 걷어낸다. 이 사실은
 * 주석에만 두지 않고 `sparkNote` 로 화면까지 내보낸다(규칙 11 "근거와 적용 범위").
 *
 * 반대로 **LS 실시간 1분봉(`/api/markets/realtime/candles`)은 쓰지 않는다.**
 * 그쪽은 코드당 키가 하나(`md:candle:{code}:1m`)라 세션 축이 구조적으로 없고,
 * 시간창까지 통합(08:00~20:00)이라 J 탭 곡선에 J 가 열지도 않은 구간이 들어온다.
 * 게이트웨이가 같은 판단으로 J/NX 요청에 통합 틱을 흘리지 않는데(market_redis.go
 * marketRedisStream 의 axis 게이트), 프론트가 우회 경로로 그 값을 되살리면
 * 서버가 세운 계약을 깨는 것이다.
 *
 * ── 라이브 틱을 꼬리에 붙이지 않는 이유 ──────────────────────────────
 * 시세 SSE 는 세션 전환 때 재구독되지만, 직전 연결의 마지막 틱을 새 세션 시드에
 * 섞는 순간 축이 섞일 수 있다. 더 근본적으로 **x축이 왜곡된다.** 시드는 30초
 * 격자의 하루(6~12시간)인데 꼬리는 수십 초다.
 *    시각 없는 `number[]` 를 균등 간격으로 그리므로 꼬리를 24점만 붙여도 곡선
 *    오른쪽 1/3 이 "최근 몇십 초"가 되고, 30초마다 시드가 앞으로 감길 때 그
 * 구간이 통째로 접히며 곡선 전체가 좌우로 출렁인다.
 *
 * 그래서 곡선의 갱신 주기는 레코더 주기(30초)와 같다. 구 데스크가 같은 64px
 * 곡선에서 쓰던 방식과 동일하다(useDeskSidebarTrend).
 */

import {
  getRecordedTrendToday,
  type RecordedTrendMarket,
  type RecordedTrendSession,
} from "@/lib/api/trend-recorder";

/**
 * 스파크라인 점 예산. 곡선이 64px 폭(DeskPanels SPARK_W)이고 선 굵기가 1.5px 라
 * 72점이면 x 간격이 64/71 ≈ 0.90px — 선보다 좁아 더 넣어도 굴곡이 안 생긴다.
 * 구 데스크가 같은 64px 곡선에서 고른 상한과 같다(DomesticWatchlistSidebar).
 *
 * 48/24 로 나누는 이유: 하루의 **모양**은 시드가 소유하고, 라이브는 방금 몇 초의
 * 실측 틱만 담당한다. 라이브 몫을 크게 잡으면 5Hz 배치가 하루치를 몇 분 만에
 * 밀어낸다.
 */
export const SPARK_SEED_MAX_POINTS = 72;

/**
 * 백필 시드 — 값 계열, 마지막 기록 시각(ms epoch), **거래일**.
 *
 * `date` 를 함께 들고 있어야 자정을 넘겨 데스크를 켜 둔 화면에서 전일 곡선이
 * "오늘 곡선"으로 계속 그려지는 것을 막을 수 있다. 레코더 응답의 `date` 는
 * 서버가 정한 거래일이라 클라이언트 시계를 믿지 않아도 된다.
 */
export type SparkSeed = { values: number[]; times: number[]; endTs: number; date: string };

export type SparkEntry = {
  seed: number[];
  /**
   * `times[i]` 는 `seed[i]` 의 관측 시각(ms epoch)이다. 값과 **같은 인덱스로**
   * 골라야 공백 표기가 성립한다 — 값만 줄이고 시각을 균등 분배하면 그 순간
   * 없는 시각을 지어내는 것이다(가짜 데이터 금지).
   *
   * 이게 있어야 사이드바 곡선이 기록 공백을 정직하게 그릴 수 있다. 레코더는
   * 장이 열린 구간에만 30초마다 쓰므로 세션 경계에 실제 구멍이 생긴다(실측:
   * 통합 계열 08:49:30 → 09:00:00, NXT 프리마켓 종료~정규장 개장 10분). 시각이
   * 없던 시절엔 그 10분이 30초 구간과 똑같은 폭의 계단 하나로 그려져
   * "한 틱 만에 튀었다"로 오독됐다.
   */
  times: number[];
  /** 시드가 덮는 마지막 시각(ms). 0 = 시드 없음. */
  seedEndTs: number;
  /** 이 시드가 속한 거래일. 응답 거래일이 달라지면 곡선을 버린다. */
  date: string;
};

export type SparkSeedResult = {
  /** 코드 → 시드. **기록이 없는 코드는 키를 생략한다** — "조회했는데 없음"과 */
  /*  "아직 안 물어봄"을 소비자가 구분해야 하기 때문이다. */
  seeds: Record<string, SparkSeed>;
  /** 빈 곡선의 사유(있으면). 지어낸 값으로 메우는 대신 사유를 남긴다. */
  note?: string;
};

export function emptySparkEntry(): SparkEntry {
  return { seed: [], times: [], seedEndTs: 0, date: "" };
}

function sameNumbers(a: number[], b: number[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

/**
 * 하루치 계열을 스파크라인 점 예산으로 줄인다.
 *
 * 평균/마지막값 버킷팅을 안 쓴 이유: 64px 곡선에서 하루의 정보는 사실상 "고점을
 * 언제 찍고 어디서 꺾였나"뿐인데 그 둘을 먼저 지운다. 여기서는 버킷마다 **직전
 * 출력점에서 더 멀리 벗어난 극값**을 남겨 굴곡을 보존한다. 출력값은 전부 실제
 * 관측가다 — 평균을 만들면 없던 가격을 그리게 된다(가짜 데이터 금지).
 * 값과 시각을 **같은 인덱스로** 골라야 공백 표기가 성립한다 — 값만 줄이고
 * 시각을 균등 분배하면 그 순간 없는 시각을 지어내게 된다(가짜 데이터 금지).
 *
 * 양 끝은 고정한다 — 눈이 먼저 보는 두 점이다. 끝 점은 최신가가 맞지만,
 * **첫 점이 항상 세션 시작가인 것은 아니다**: 레코더는 종목당 2000점 상한이라
 * 30초 간격 기준 약 16.7시간이 지나면 왼쪽 끝이 굴러가는 창의 경계가 된다.
 * 국장 하루(최대 12시간)는 상한 안이지만 미장/연장 세션은 걸릴 수 있다.
 */
export function downsampleSpark(
  values: number[],
  times: number[],
  budget: number,
): { values: number[]; times: number[] } {
  const last = values.length - 1;
  if (budget < 3) {
    if (values.length <= 2) return { values, times };
    return { values: [values[0], values[last]], times: [times[0], times[last]] };
  }
  if (values.length <= budget) return { values, times };
  const inner = budget - 2;
  const size = (values.length - 2) / inner;
  const outValues: number[] = [values[0]];
  const outTimes: number[] = [times[0]];
  for (let i = 0; i < inner; i++) {
    const from = 1 + Math.floor(i * size);
    const to = Math.max(from + 1, 1 + Math.floor((i + 1) * size));
    let lo = from;
    let hi = from;
    for (let j = from + 1; j < to; j++) {
      if (values[j] < values[lo]) lo = j;
      if (values[j] > values[hi]) hi = j;
    }
    const prev = outValues[outValues.length - 1];
    const pick = values[hi] - prev >= prev - values[lo] ? hi : lo;
    outValues.push(values[pick]);
    outTimes.push(times[pick]);
  }
  outValues.push(values[last]);
  outTimes.push(times[last]);
  return { values: outValues, times: outTimes };
}

/**
 * 레코더 포인트 배열 → 시드. 값이 0/음수/NaN 인 점은 버린다(0 하나가 곡선을
 * 바닥까지 끌어내려 하루 모양을 통째로 왜곡한다). 점이 2개 미만이면 시드를
 * 만들지 않는다 — 한 점은 곡선이 아니고, DeskSparkline 도 그리지 않는다.
 */
export function sparkSeedFromPoints(
  points: { timestamp: number; price: number }[],
  date: string,
  budget: number = SPARK_SEED_MAX_POINTS,
): SparkSeed | null {
  const values: number[] = [];
  const times: number[] = [];
  for (const point of points) {
    const price = Number(point.price);
    const ts = Number(point.timestamp);
    if (!Number.isFinite(price) || price <= 0) continue;
    // 시각이 없거나 역행하는 점은 버린다 — x축이 뒤로 접혀 곡선이 스스로를
    // 가로지르고, 공백 판정도 음수 간격 때문에 무너진다.
    if (!Number.isFinite(ts) || ts <= 0) continue;
    if (times.length > 0 && ts <= times[times.length - 1]) continue;
    values.push(price);
    times.push(ts);
  }
  if (values.length < 2) return null;
  const picked = downsampleSpark(values, times, budget);
  return { values: picked.values, times: picked.times, endTs: times[times.length - 1], date };
}

/**
 * 시드를 갈아 끼운다. 값·시각·거래일이 전부 그대로면 **같은 객체**를 돌려준다
 * (불필요한 리렌더를 만들지 않는다). 거래일이 달라지면 통째로 교체되므로,
 * 자정을 넘겨 켜 둔 화면에서 전일 곡선이 남지 않는다.
 */
export function applySparkSeed(entry: SparkEntry, seed: SparkSeed): SparkEntry {
  if (
    entry.seedEndTs === seed.endTs &&
    entry.date === seed.date &&
    sameNumbers(entry.seed, seed.values)
  ) {
    return entry;
  }
  return { seed: seed.values, times: seed.times, seedEndTs: seed.endTs, date: seed.date };
}

/**
 * 화면에 그릴 계열. 시드가 곧 계열이다 — 라이브 꼬리를 붙이지 않는 이유는
 * 파일 상단 "라이브 틱을 꼬리에 붙이지 않는 이유" 참조.
 */
export function sparkSeries(entry: SparkEntry): number[] {
  return entry.seed;
}

/** 곡선 점의 관측 시각(ms). 값 배열과 인덱스가 1:1 이다. 공백 표기가 이걸 쓴다. */
export function sparkTimes(entry: SparkEntry): number[] {
  return entry.times;
}

/**
 * 응답이 실제로 앞으로 나아갔는지 판정하는 지문. 레코더가 쓰지 않는 구간
 * (장 마감·주말)에서 같은 파일을 반복해 내려받지 않도록 폴 간격을 늘리는 근거다.
 */
export function sparkSeedSignature(seeds: Record<string, SparkSeed>): string {
  return Object.keys(seeds)
    .sort()
    .map((code) => `${code}:${seeds[code].date}:${seeds[code].endTs}:${seeds[code].values.length}`)
    .join("|");
}

/* ── 레코더 조회 ───────────────────────────────────────────────────────── */

/** 국장 세션 탭 → 레코더 세션 파일. 서버 normalizeTrendSession 과 1:1. */
export function trendSessionOf(session: string): RecordedTrendSession {
  if (session === "J") return "regular";
  if (session === "NX") return "nxt";
  return "integrated";
}

/**
 * 구독 목록 **전 종목 1콜** 백필(규칙 7). 브로커 호출은 0 이다 — 레코더가 이미
 * 30초마다 배치로 기록해 둔 당일 파일을 서버가 읽어 주는 것뿐이라, 프론트가 이걸
 * 부른다고 KIS/LS 호출량이 늘지 않는다.
 *
 * 응답 심볼 키는 서버가 정규화한 표기다(국장은 `A005930` 처럼 A 접두). 어댑터가
 * 넘긴 `normalizeCode` 로 데스크 표기에 맞춰 되돌린다.
 */
export async function fetchRecordedSparkSeeds(args: {
  market: RecordedTrendMarket;
  /** 국장만. 미장은 서버가 세션을 빈 문자열로 죽이므로 넘기지 않는다. */
  session?: RecordedTrendSession;
  codes: string[];
  normalizeCode: (raw: string) => string;
  budget?: number;
  /**
   * 축 사유(있으면 항상 표기). 값이 그 세션 전용 체결원에서 온 게 아닐 때,
   * 그 사실을 주석에만 두지 않고 화면까지 내보내기 위한 통로다(규칙 11).
   */
  axisNote?: string;
}): Promise<SparkSeedResult> {
  const { market, session, codes, normalizeCode } = args;
  if (codes.length === 0) return { seeds: {} };
  // 종목당 최근 N점만 받는다. 다운샘플이 어차피 예산으로 줄이므로 전량을 받을
  // 이유가 없다 — 여유분(×4)만 요청해 굴곡 정보를 남기고 페이로드를 줄인다.
  // 실측: 미장 14종목 전량 1.21MB → 이 상한에서 수십 KB 수준.
  const budget = args.budget ?? SPARK_SEED_MAX_POINTS;
  const response = await getRecordedTrendToday(market, session, codes, budget * 4);
  // 거래일은 **서버가 정한 값**을 그대로 쓴다. 클라이언트 시계로 자정을 판정하면
  // 브라우저 타임존이 KST 가 아닐 때 하루가 어긋난다.
  const date = (response.data?.date ?? "").trim();
  const seeds: Record<string, SparkSeed> = {};
  for (const series of response.data?.series ?? []) {
    const code = normalizeCode(series.symbol ?? "");
    if (!code) continue;
    const seed = sparkSeedFromPoints(series.points ?? [], date, budget);
    if (seed) seeds[code] = seed;
  }
  const missing = codes.filter((code) => !seeds[code]);
  if (missing.length === 0) return { seeds, note: args.axisNote };
  // 지어내지 않고 빈 곡선으로 두되, 왜 비었는지는 남긴다. 레코더는 장이 열린
  // 뒤부터 30초 간격으로 쓰므로 (a) 개장 전이거나 (b) 방금 구독에 넣은 종목이다.
  const missing_note =
    Object.keys(seeds).length === 0
      ? "스파크라인 백필 없음 — 당일 기록 시작 전(레코더는 장 개장 후부터 기록)"
      : `스파크라인 백필 없음 ${missing.length}종목 — 레코더 30초 간격(구독 직후 최대 1분)`;
  return { seeds, note: args.axisNote ? `${args.axisNote} · ${missing_note}` : missing_note };
}
