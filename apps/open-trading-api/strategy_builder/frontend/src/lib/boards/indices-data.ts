/**
 * 정식 지수·업종 워크벤치 데이터 계층.
 *
 * U9: chart points are numeric epoch seconds; no current-day prefix is
 * asserted by the existing store DTO. Last stored day is separate from live quote.
 * 국내 대표지수 카드·목록 현재값은 LS t1511 root quote, 당일 과거 점과 기간
 * 차트는 canonical candle-store를 쓴다. 업종은 LS catalog와 명시적으로 선택한
 * 업종 한 건의 조회만 사용한다. 시장 root를 업종 가격 행으로 복제하지 않으며,
 * paced materialized store 전에는 상세 시세 미구현 상태를 전달한다. 라이브
 * quote 실패 시에만 마지막 같은-source 성공값을 stale로 남긴다. store 종가를
 * 현재값처럼 승격하는 안은 F-1 실시간성 회귀를 되살리므로 기각한다.
 */

import {
  domesticStockQuote,
  type GeneratedApiEnvelope,
} from "@/lib/api/generated";
import { apiGet } from "@/lib/api/client";
import { dataError, dateEpoch, domesticDateRange, domesticMinuteEpoch, epochSeconds, marketDate, normalizeTimeline, type IndexChartPoint } from "./index-series";
export type { IndexChartPoint } from "./index-series";

import { usSessionAt } from "@/components/markets/shared/us-session";

export const TILE_REFRESH_MS = 15_000;
export const OVERSEAS_TILE_REFRESH_MS = 60_000;
export const SECTOR_REFRESH_MS = 60_000;
export const DAILY_CACHE_MS = 5 * 60_000;

type IndexSeriesCacheEntry = {
  at: number;
  promise: Promise<IndexChartPoint[]>;
};

/**
 * 기간 지수 공용 promise 캐시.
 *
 * 지수 워크벤치와 종목 데스크 RS가 같은 store 기간봉을 각각 읽지 않도록
 * 컴포넌트 수명보다 위인 모듈 계층에 둔다. 실패 promise도 TTL 동안 보존해
 * 장애 중 재렌더/종목 전환이 호출 폭주로 이어지지 않게 한다(규칙 7).
 */
const indexSeriesCache = new Map<string, IndexSeriesCacheEntry>();

const DOMESTIC_CHART_GRANULARITY = "300";
const DOMESTIC_CATEGORY_SCREEN_CODE = "20214";

/* ── 지수 정의 ─────────────────────────────────────────────────────────── */

export type IndexRegion = "domestic" | "overseas";

export type IndexDef = {
  id: string;
  label: string;
  subtitle: string;
  region: IndexRegion;
  /** 국내: 업종코드(U), 해외: KIS 해외지수 심볼(N) — 실서비스 MAJOR_INDICES(:118) 동일 */
  code: string;
  /**
   * CATEGORICAL_PALETTE 인덱스 — **계열(지수) 고정 배정**.
   * 기본 순번(0,1,2,…)은 인접쌍 CVD 분리·채도 검증에 걸려서, 시스템 팔레트
   * 12색 중 검증을 통과하는 부분수열 [0,1,3,6,8,7]을 지수별로 고정 배정했다.
   * 비교 모드에서 계열 수가 바뀌어도 색은 지수를 따라가고 재배정되지 않는다.
   */
  paletteIdx: number;
};

/** 타일·비교 차트 계열 순서 — 팔레트 인접쌍 검증을 통과한 순서 그대로 둔다. */
export const MAJOR_INDICES: IndexDef[] = [
  {
    id: "kospi",
    label: "KOSPI",
    subtitle: "코스피 종합",
    region: "domestic",
    code: "0001",
    paletteIdx: 0,
  },
  {
    id: "kosdaq",
    label: "KOSDAQ",
    subtitle: "코스닥 종합",
    region: "domestic",
    code: "1001",
    paletteIdx: 1,
  },
  {
    id: "kospi200",
    label: "KOSPI200",
    subtitle: "코스피 200",
    region: "domestic",
    code: "2001",
    paletteIdx: 3,
  },
  {
    id: "spx",
    label: "S&P 500",
    subtitle: "미국 대형주",
    region: "overseas",
    code: "SPX",
    paletteIdx: 6,
  },
  {
    id: "nasdaq",
    label: "NASDAQ",
    subtitle: "나스닥 종합",
    region: "overseas",
    code: "COMP",
    paletteIdx: 8,
  },
  {
    id: "dji",
    label: "Dow Jones",
    subtitle: "다우 산업평균",
    region: "overseas",
    code: ".DJI",
    paletteIdx: 7,
  },
];

/* ── 업종 그룹 — 실서비스 DOMESTIC_CATEGORY_GROUPS(:184) 동일 ──────────── */

export type SectorGroupDef = {
  id: string;
  label: string;
  rootCode: string;
  marketClassCode: string;
  belongingClassCode: string;
};

export const SECTOR_GROUPS: SectorGroupDef[] = [
  {
    id: "kospi-sectors",
    label: "코스피",
    rootCode: "0001",
    marketClassCode: "K",
    belongingClassCode: "3",
  },
  {
    id: "kosdaq-sectors",
    label: "코스닥",
    rootCode: "1001",
    marketClassCode: "Q",
    belongingClassCode: "3",
  },
  {
    id: "kospi200-sectors",
    label: "코스피200",
    rootCode: "2001",
    marketClassCode: "K2",
    belongingClassCode: "0",
  },
];

/* ── 결과 타입 ─────────────────────────────────────────────────────────── */

export type TileSnapshot = {
  price: number;
  change: number;
  changePct: number;
  spark: number[];
  points: IndexChartPoint[];
  dataAsOf?: string;
  quoteSource?: "live" | "stored";
  chartDataAsOf?: string;
  chartError?: string;
  freshness?: "fresh" | "stale" | "unavailable";
  staleReason?: string;
  chartFreshness?: "fresh" | "stale" | "unavailable";
  chartStaleReason?: string;
};

export type IndexTimeframe = "intraday" | "D" | "W" | "M" | "Y";

export type DailyPoint = IndexChartPoint & { date: string };

export type SectorRow = {
  code: string;
  name: string;
  price: number;
  change: number | null;
  changePct: number | null;
  volume: number | null;
  issuesUp: number | null;
  issuesDown: number | null;
  issuesFlat: number | null;
};

export type SectorRowsResult = {
  rows: SectorRow[];
  detailPriceStatus: "available" | "unimplemented";
};

/* ── 응답 파싱 헬퍼 — 실서비스와 같은 필드 계약(:208~:461) ─────────────── */

type Row = Record<string, unknown>;

function asRecord(value: unknown): Row | null {
  return typeof value === "object" && value !== null ? (value as Row) : null;
}

function toNumber(value: unknown): number | null {
  if (typeof value === "number") return Number.isFinite(value) ? value : null;
  if (typeof value === "string") {
    const trimmed = value.trim().replaceAll(",", "");
    if (!trimmed) return null;
    const parsed = Number(trimmed);
    return Number.isFinite(parsed) ? parsed : null;
  }
  return null;
}

function unwrapEnvelopeData(response: GeneratedApiEnvelope): Row | null {
  const envelope = asRecord(response);
  if (!envelope) return null;
  if ("data" in envelope && asRecord(envelope.data))
    return asRecord(envelope.data);
  return envelope;
}

function hasEnvelopeError(response: GeneratedApiEnvelope): boolean {
  return asRecord(response)?.status === "error";
}

function envelopeRows(response: GeneratedApiEnvelope): Row[] {
  const data = unwrapEnvelopeData(response);
  const raw = data?.output2 ?? data?.output;
  if (!Array.isArray(raw)) throw dataError("차트 배열 없음");
  return raw.map(value => {
    const row = asRecord(value);
    if (!row || Array.isArray(value)) throw dataError("차트 행 형식");
    return row;
  });
}

function periodLookbackYears(period: Exclude<IndexTimeframe, "intraday">) {
  return period === "Y" ? 20 : period === "M" ? 8 : period === "W" ? 3 : 1;
}

function domesticPoint(
  row: Row,
  timestamp: number,
  label = String(timestamp),
): IndexChartPoint {
  const value = toNumber(row.bstp_nmix_prpr);
  if (value === null) throw dataError("국내 지수 종가");
  const field = (key: string) => { const n = toNumber(row[key]); if (n === null) throw dataError(key); return n; };
  return {
    timestamp,
    label,
    value,
    open: field("bstp_nmix_oprc"),
    high: field("bstp_nmix_hgpr"),
    low: field("bstp_nmix_lwpr"),
    close: value,
    volume: field(row.cntg_vol === undefined ? "acml_vol" : "cntg_vol"),
  };
}

/* ── 타일: 국내 시간별지수(분) — 실서비스 :505 파라미터 그대로 ─────────── */

type StoreIndexCandle = {
  ts: number;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
};

type StoreIndexSeriesResponse = {
  source?: string;
  candles?: StoreIndexCandle[];
  stale?: boolean;
  stale_reason?: string;
  unavailable?: boolean;
  unavailable_reason?: string;
};

async function fetchStoreOverseasIndexSeries(
  code: string,
  timeframe: string,
  count: number,
): Promise<{ candles: StoreIndexCandle[]; stale: boolean; reason?: string }> {
  const params = new URLSearchParams({ timeframe, count: String(count) });
  const response = await apiGet<StoreIndexSeriesResponse>(
    `/api/overseas-stock/quote/index-series/${encodeURIComponent(code)}?${params.toString()}`,
  );
  if (response.unavailable || !Array.isArray(response.candles)) {
    throw new Error(
      response.unavailable_reason || "캔들스토어 해외 지수가 unavailable 입니다.",
    );
  }
  const points = response.candles.map((raw) => {
    const row = asRecord(raw);
    if (!row) throw dataError("해외 지수 행");
    const ts = epochSeconds(row.ts);
    if (["1d", "1w", "1mo"].includes(timeframe) && ts % 86400 !== 0) throw dataError("기간봉 UTC 자정");
    const field = (key: string) => { const n = row[key]; if (typeof n !== "number" || !Number.isFinite(n)) throw dataError(key); return n; };
    return { ts, value: field("close"), open: field("open"), high: field("high"), low: field("low"), close: field("close"), volume: field("volume") };
  });
  return { candles: normalizeTimeline(points, point => point.ts), stale: response.stale === true, reason: response.stale_reason ?? response.unavailable_reason };
}

function storeIntradayIndexPoint(candle: StoreIndexCandle): IndexChartPoint {
  const session = usSessionAt(new Date(candle.ts * 1000));
  return {
    timestamp: candle.ts,
    label: session.etTime.slice(0, 5),
    value: candle.close,
    open: candle.open,
    high: candle.high,
    low: candle.low,
    close: candle.close,
    volume: candle.volume,
  };
}

function storeDailyIndexPoint(candle: StoreIndexCandle): DailyPoint {
  const date = new Date(candle.ts * 1000)
    .toISOString()
    .slice(0, 10)
    .replaceAll("-", "");
  return {
    timestamp: candle.ts,
    date,
    label: date,
    value: candle.close,
    open: candle.open,
    high: candle.high,
    low: candle.low,
    close: candle.close,
    volume: candle.volume,
  };
}

export async function fetchDomesticTile(
  def: IndexDef,
  mode?: string,
): Promise<TileSnapshot> {
  const response = await domesticStockQuote.getInquireIndexTimeprice({
    FID_INPUT_HOUR_1: DOMESTIC_CHART_GRANULARITY,
    FID_INPUT_ISCD: def.code,
    FID_COND_MRKT_DIV_CODE: "U",
    mode,
  });
  if (hasEnvelopeError(response))
    throw new Error("국내 지수 데이터를 가져오지 못했습니다.");
  const metadata = unwrapEnvelopeData(response);
  const liveQuote = asRecord(metadata?.live_quote);
  let points: IndexChartPoint[] = [];
  let chartError: string | undefined;
  let chartDataAsOf: string | undefined;
  try {
    points = normalizeTimeline(envelopeRows(response).map(row => {
      const clock = row.bsop_hour ?? row.stck_cntg_hour;
      const time = domesticMinuteEpoch(row.stck_bsop_date, clock);
      return domesticPoint(row, time, `${String(clock).slice(0, 2)}:${String(clock).slice(2, 4)}`);
    }), point => point.timestamp);
    chartDataAsOf = points.length ? marketDate(points.at(-1)!.timestamp, "Asia/Seoul") : undefined;
    if (chartDataAsOf) points = points.filter(point => marketDate(point.timestamp, "Asia/Seoul") === chartDataAsOf);
    if (metadata?.chart_data_as_of !== undefined) {
      dateEpoch(metadata.chart_data_as_of);
      if (chartDataAsOf && chartDataAsOf !== metadata.chart_data_as_of) throw dataError("chart_data_as_of 충돌");
    }
  } catch (error) {
    points = [];
    chartDataAsOf = undefined;
    chartError = error instanceof Error ? error.message : "지수 데이터 오류";
  }
  const price = toNumber(liveQuote?.bstp_nmix_prpr);
  if (price === null || price === 0)
    throw new Error("국내 대표지수 LS 실시간 quote가 비어 있습니다.");
  return {
    price,
    change: toNumber(liveQuote?.bstp_nmix_prdy_vrss) ?? 0,
    changePct: toNumber(liveQuote?.bstp_nmix_prdy_ctrt) ?? 0,
    spark: points.map((point) => point.value),
    quoteSource: "live",
    chartDataAsOf,
    chartError,
    points,
    // live 카드에 store의 기준일을 붙이면 다시 지연 종가처럼 보인다. 차트의
    // chart_data_as_of는 서버 응답에 남되 카드 표시용 dataAsOf로 승격하지 않는다.
    dataAsOf: undefined,
    freshness:
      metadata?.freshness === "fresh" ||
      metadata?.freshness === "stale" ||
      metadata?.freshness === "unavailable"
        ? metadata.freshness
        : undefined,
    staleReason:
      typeof metadata?.stale_reason === "string"
        ? metadata.stale_reason
        : undefined,
    chartFreshness:
      metadata?.chart_freshness === "fresh" ||
      metadata?.chart_freshness === "stale" ||
      metadata?.chart_freshness === "unavailable"
        ? metadata.chart_freshness
        : undefined,
    chartStaleReason:
      typeof metadata?.chart_stale_reason === "string"
        ? metadata.chart_stale_reason
        : undefined,
  };
}

/* ── 타일: 해외 지수 분봉 — 실서비스 :539 파라미터 그대로 ──────────────── */

export async function fetchOverseasTile(
  def: IndexDef,
  _mode?: string,
): Promise<TileSnapshot> {
  // Store index routes have no mode axis; keep the existing caller signature.
  void _mode;
  const stored = await fetchStoreOverseasIndexSeries(def.code, "15m", 500);
  const candles = stored.candles;
  if (candles.length === 0)
    throw new Error("캔들스토어 해외 지수 15분봉이 비어 있습니다.");
  const latestDate = usSessionAt(new Date(candles.at(-1)!.ts * 1000)).etDate;
  const lastStoredDay = candles.filter(
    (candle) => usSessionAt(new Date(candle.ts * 1000)).etDate === latestDate,
  );
  const points = lastStoredDay.map(storeIntradayIndexPoint);
  const latest = lastStoredDay.at(-1)!;
  const base = lastStoredDay[0]?.open ?? latest.close;
  const change = latest.close - base;
  return {
    price: latest.close,
    quoteSource: "stored",
    freshness: stored.stale ? "stale" : "fresh",
    chartFreshness: stored.stale ? "stale" : "fresh",
    chartStaleReason: stored.reason,
    dataAsOf: latestDate.replaceAll("-", ""),
    chartDataAsOf: latestDate.replaceAll("-", ""),
    change,
    changePct: base !== 0 ? (change / base) * 100 : 0,
    spark: points.map((point) => point.value),
    points,
  };
}

/* ── 일봉: 국내 기간별 지수차트 — 실서비스 :692 파라미터 그대로 ────────── */

export async function fetchDomesticDailySeries(
  code: string,
  mode?: string,
  period: Exclude<IndexTimeframe, "intraday"> = "D",
): Promise<DailyPoint[]> {
  const [start, end] = domesticDateRange(Date.now(), periodLookbackYears(period));
  const response = await domesticStockQuote.getInquireDailyIndexchartprice({
    FID_COND_MRKT_DIV_CODE: "U",
    FID_INPUT_ISCD: code,
    FID_INPUT_DATE_1: start,
    FID_INPUT_DATE_2: end,
    FID_PERIOD_DIV_CODE: period,
    mode,
  });
  if (hasEnvelopeError(response))
    throw new Error("기간별 지수 데이터를 가져오지 못했습니다.");
  const metadata = unwrapEnvelopeData(response);
  if (metadata?.freshness === "stale" || metadata?.freshness === "unavailable") {
    throw new Error(
      typeof metadata.stale_reason === "string"
        ? metadata.stale_reason
        : "국내 지수 기간봉이 최신 확정 거래일을 충족하지 못했습니다.",
    );
  }
  return normalizeTimeline(envelopeRows(response).map(row => {
    const date = row.stck_bsop_date;
    const point = domesticPoint(row, dateEpoch(date), String(date));
    return { ...point, date: String(date) };
  }), point => point.timestamp);
}

/* ── 일봉: 해외 기간별 지수차트 — 실서비스 :808 파라미터 그대로 ────────── */

export async function fetchOverseasDailySeries(
  code: string,
  _mode?: string,
  period: Exclude<IndexTimeframe, "intraday"> = "D",
): Promise<DailyPoint[]> {
  if (period === "Y") throw new Error("해외 지수 원본 연봉 미지원");
  const timeframe = period === "D" ? "1d" : period === "W" ? "1w" : "1mo";
  const stored = await fetchStoreOverseasIndexSeries(code, timeframe, 500);
  if (stored.stale) throw new Error(stored.reason || "해외 지수 기간봉이 stale 입니다.");
  return stored.candles.map(storeDailyIndexPoint);
}

export async function fetchIndexSeries(
  def: IndexDef,
  timeframe: IndexTimeframe,
  mode?: string,
): Promise<IndexChartPoint[]> {
  if (timeframe === "intraday") {
    const snapshot =
      def.region === "domestic"
        ? await fetchDomesticTile(def, mode)
        : await fetchOverseasTile(def, mode);
    if (snapshot.chartError) throw new Error(snapshot.chartError);
    return snapshot.points;
  }
  return def.region === "domestic"
    ? fetchDomesticDailySeries(def.code, mode, timeframe)
    : fetchOverseasDailySeries(def.code, mode, timeframe);
}

/**
 * 대표 지수 기간봉을 5분 동안 공유한다. `force`는 지수 워크벤치의 명시적
 * 새로고침에만 쓰며, 새 promise를 같은 키에 다시 넣으므로 이후 데스크 조회도
 * 그 결과를 공유한다.
 */
export function fetchCachedIndexSeries(
  def: IndexDef,
  timeframe: IndexTimeframe,
  mode?: string,
  options: { force?: boolean } = {},
): Promise<IndexChartPoint[]> {
  // 정식 FE는 X-Trade-Mode가 prod 고정이다. 지수 보드는 명시적 `prod`, 데스크는
  // 생략(undefined)으로 같은 요청을 표현하므로 캐시 키에서는 하나로 합친다.
  const modeKey = !mode || mode === "prod" ? "prod" : mode;
  const key = `${modeKey}:${def.region}:${def.code}:${timeframe}`;
  const now = Date.now();
  const hit = indexSeriesCache.get(key);
  if (!options.force && hit && now - hit.at < DAILY_CACHE_MS) {
    return hit.promise;
  }
  const promise = fetchIndexSeries(def, timeframe, mode);
  indexSeriesCache.set(key, { at: now, promise });
  return promise;
}

export async function fetchSectorSeries(
  code: string,
  timeframe: IndexTimeframe,
  mode?: string,
): Promise<IndexChartPoint[]> {
  if (timeframe !== "intraday") {
    return fetchDomesticDailySeries(code, mode, timeframe);
  }
  const response = await domesticStockQuote.getInquireIndexTimeprice({
    FID_INPUT_HOUR_1: DOMESTIC_CHART_GRANULARITY,
    FID_INPUT_ISCD: code,
    FID_COND_MRKT_DIV_CODE: "U",
    mode,
  });
  if (hasEnvelopeError(response))
    throw new Error("업종 차트 데이터를 가져오지 못했습니다.");
  const metadata = unwrapEnvelopeData(response);
  if (metadata?.chart_freshness === "stale" || metadata?.chart_freshness === "unavailable") {
    throw new Error(typeof metadata.chart_stale_reason === "string" ? metadata.chart_stale_reason : "업종 저장 차트 조회 불가");
  }
  const points = normalizeTimeline(envelopeRows(response).map(row => {
    const clock = row.bsop_hour ?? row.stck_cntg_hour;
    return domesticPoint(row, domesticMinuteEpoch(row.stck_bsop_date, clock), `${String(clock).slice(0, 2)}:${String(clock).slice(2, 4)}`);
  }), point => point.timestamp);
  const latest = points.length ? marketDate(points.at(-1)!.timestamp, "Asia/Seoul") : undefined;
  if (metadata?.chart_data_as_of !== undefined) {
    dateEpoch(metadata.chart_data_as_of);
    if (latest && metadata.chart_data_as_of !== latest) throw dataError("업종 chart_data_as_of 충돌");
  }
  return points.filter(point => marketDate(point.timestamp, "Asia/Seoul") === latest);
}

/* ── 업종: 구분별전체시세 — 실서비스 :655 파라미터 그대로 ──────────────── */

/**
 * LS t8424 업종코드 범위 필터.
 *
 * 2026-09-03 catalog 252행 실측으로 KOSPI=002..030,
 * KOSPI200=111..122, KOSDAQ=303..346이다. 001/101/301은 대표지수 root라
 * 여기서 제외한다. 예전 KIS 4자리 범위는 LS의 3자리 upcode와 맞지 않는다.
 */
function sectorCodeMatchesGroup(code: string, group: SectorGroupDef): boolean {
  const normalized = code.trim();
  if (!/^\d{3}$/.test(normalized)) return false;
  const numeric = Number.parseInt(normalized, 10);
  if (!Number.isFinite(numeric)) return false;
  if (group.marketClassCode === "K") return numeric >= 2 && numeric <= 30;
  if (group.marketClassCode === "Q") return numeric >= 303 && numeric <= 346;
  if (group.marketClassCode === "K2") return numeric >= 111 && numeric <= 122;
  return false;
}

export async function fetchSectorRows(
  group: SectorGroupDef,
  mode?: string,
): Promise<SectorRowsResult> {
  const response = await domesticStockQuote.getInquireIndexCategoryPrice({
    FID_COND_MRKT_DIV_CODE: "U",
    FID_INPUT_ISCD: group.rootCode,
    FID_COND_SCR_DIV_CODE: DOMESTIC_CATEGORY_SCREEN_CODE,
    FID_MRKT_CLS_CODE: group.marketClassCode,
    FID_BLNG_CLS_CODE: group.belongingClassCode,
    mode,
  });
  if (hasEnvelopeError(response))
    throw new Error(`${group.label} 업종 시세를 가져오지 못했습니다.`);
  const data = unwrapEnvelopeData(response);
  if (data?.detail_price_status === "unimplemented") {
    return { rows: [], detailPriceStatus: "unimplemented" };
  }
  const rows: SectorRow[] = [];
  envelopeRows(response).forEach((row) => {
    const name =
      typeof row.hts_kor_isnm === "string" ? row.hts_kor_isnm.trim() : "";
    const code =
      typeof row.bstp_cls_code === "string"
        ? row.bstp_cls_code.trim()
        : typeof row.stck_shrn_iscd === "string"
          ? row.stck_shrn_iscd.trim()
          : "";
    const price = toNumber(row.bstp_nmix_prpr);
    if (
      !name ||
      !code ||
      price === null ||
      !sectorCodeMatchesGroup(code, group)
    )
      return;
    rows.push({
      code,
      name,
      price,
      change: toNumber(row.bstp_nmix_prdy_vrss),
      changePct: toNumber(row.bstp_nmix_prdy_ctrt),
      volume: toNumber(row.acml_vol),
      issuesUp: toNumber(row.ascn_issu_cnt),
      issuesDown: toNumber(row.down_issu_cnt),
      issuesFlat: toNumber(row.stnr_issu_cnt),
    });
  });
  if (rows.length === 0)
    throw new Error(`${group.label} 업종 응답이 비어 있습니다.`);
  // 실서비스(:645)와 같은 정렬 — 등락률 절대값 큰 순
  return {
    rows: rows.sort(
      (a, b) => Math.abs(b.changePct ?? 0) - Math.abs(a.changePct ?? 0),
    ),
    detailPriceStatus: "available",
  };
}
