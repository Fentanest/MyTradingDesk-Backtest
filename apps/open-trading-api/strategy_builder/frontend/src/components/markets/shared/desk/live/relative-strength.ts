/**
 * 종목의 시장 대비 상대강도(Relative Strength) 순수 계산.
 *
 * RSI나 체결강도가 아니라 `종목 종가 / 벤치마크 지수 종가`를 첫 공통 거래일
 * 100으로 리베이스한 계열이다. 보이는 범위가 아니라 **전체 교집합의 첫 봉**을
 * 기준으로 삼아 팬/줌 때 기준선이 바뀌지 않게 한다.
 */

import type { DeskCandle, DeskLinePoint } from "../types";

export type IndexClosePoint = { time: number; close: number };
export type RelativeStrengthPeriod = "D" | "W" | "M" | "Y";
export type RelativeStrengthBenchmarkId = "kospi" | "kosdaq" | "nasdaq" | "spx";

export function domesticBenchmarkForExchange(
  exchange: string | null | undefined,
): RelativeStrengthBenchmarkId | null {
  const normalized = exchange?.trim().toLowerCase();
  if (normalized === "kospi") return "kospi";
  if (normalized === "kosdaq") return "kosdaq";
  return null;
}

export function usBenchmarkForExchange(
  exchange: string | null | undefined,
): RelativeStrengthBenchmarkId | null {
  const normalized = exchange?.trim().toUpperCase();
  if (normalized === "NAS" || normalized === "NASD") return "nasdaq";
  if (
    normalized === "NYS" ||
    normalized === "NYSE" ||
    normalized === "AMS" ||
    normalized === "AMEX"
  ) {
    return "spx";
  }
  return null;
}

function validClose(value: number): boolean {
  return Number.isFinite(value) && value > 0;
}

/** YYYYMMDD를 거래일 그대로 UTC 자정 epoch 초로 옮긴다(현지시간 재해석 금지). */
export function indexDateToEpochSeconds(value: string): number | null {
  if (!/^\d{8}$/.test(value)) return null;
  const year = Number(value.slice(0, 4));
  const month = Number(value.slice(4, 6));
  const day = Number(value.slice(6, 8));
  const epoch = Date.UTC(year, month - 1, day) / 1000;
  const date = new Date(epoch * 1000);
  if (
    date.getUTCFullYear() !== year ||
    date.getUTCMonth() !== month - 1 ||
    date.getUTCDate() !== day
  ) {
    return null;
  }
  return epoch;
}

/** U9 decoder가 검증한 숫자 epoch를 그대로 소비한다. 별도 외부 YYYYMMDD helper는 유지한다. */
export function indexChartPointsToCloses(
  points: { timestamp: number; close: number }[],
): IndexClosePoint[] {
  return points.flatMap((point) => {
    const time = Number.isSafeInteger(point.timestamp) ? point.timestamp : null;
    return time == null || !validClose(point.close)
      ? []
      : [{ time, close: point.close }];
  });
}

function periodKey(time: number, period: RelativeStrengthPeriod): string {
  const date = new Date(time * 1000);
  const year = date.getUTCFullYear();
  if (period === "Y") return String(year);
  if (period === "M") {
    return `${year}-${String(date.getUTCMonth() + 1).padStart(2, "0")}`;
  }
  if (period === "W") {
    // 월요일을 주 시작으로 삼는다. 시간은 UTC epoch 그대로이고 timezone 변환은 없다.
    const day = Math.floor(time / 86_400);
    const monday = day - ((date.getUTCDay() + 6) % 7);
    return `W:${monday}`;
  }
  return `D:${time}`;
}

/**
 * 일봉 지수를 달력 주/월/년으로 접는다. 각 버킷의 시각과 종가는 마지막 실제
 * 거래일 것을 쓴다. 휴장일을 채우거나 5/21/252개 고정 묶음으로 근사하지 않는다.
 */
export function foldIndexCloses(
  points: IndexClosePoint[],
  period: RelativeStrengthPeriod,
): IndexClosePoint[] {
  const buckets = new Map<string, IndexClosePoint>();
  [...points]
    .filter((point) => Number.isFinite(point.time) && validClose(point.close))
    .sort((left, right) => left.time - right.time)
    .forEach((point) => buckets.set(periodKey(point.time, period), point));
  return [...buckets.values()].sort((left, right) => left.time - right.time);
}

export function buildRelativeStrength(
  stock: DeskCandle[],
  index: IndexClosePoint[],
): DeskLinePoint[] {
  const indexByTime = new Map<number, number>();
  index.forEach((point) => {
    if (Number.isFinite(point.time) && validClose(point.close)) {
      indexByTime.set(point.time, point.close);
    }
  });

  const ratios = [...stock]
    .sort((left, right) => left.time - right.time)
    .flatMap((candle) => {
      const indexClose = indexByTime.get(candle.time);
      if (!validClose(candle.close) || indexClose == null) return [];
      return [{ time: candle.time, ratio: candle.close / indexClose }];
    })
    .filter((point) => validClose(point.ratio));

  const base = ratios[0]?.ratio;
  if (base == null || !validClose(base)) return [];
  return ratios.map(({ time, ratio }) => ({ time, value: (100 * ratio) / base }));
}
