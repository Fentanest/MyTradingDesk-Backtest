// 백테스트 시각 키 처리. 브라우저 로컬 시간대를 쓰지 않는다 — 모든 표시는
// 시장 시간대(KR=Asia/Seoul, US=America/New_York)로 계산한다.
//
// 서버 키: 일/주/월/연봉은 `YYYY-MM-DD`, 분봉은 오프셋 포함 ISO-8601
// (`2026-11-01T01:30:00-04:00`). 오프셋이 있는 키는 11월 US 서머타임 해제 때의
// 같은 벽시계 시각 두 개(01:30-04:00 / 01:30-05:00)를 서로 다른 epoch 로 구분한다.
// 오프셋이 없는 옛 키(`YYYY-MM-DDTHH:MM:SS`, `YYYY-MM-DD HH:MM`)는 시장 현지 시각으로 본다.

import { zonedParts } from "@/generated/frontend-shared/utils/zoned-time";

const DATE_ONLY = /^\d{4}-\d{2}-\d{2}$/;
const OFFSET_SUFFIX = /(Z|[+-]\d{2}:?\d{2})$/i;
const NAIVE =
  /^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2})(?::(\d{2}))?$/;

export function marketTimezone(market?: string | null): string {
  return market?.trim().toLowerCase() === "us" ? "America/New_York" : "Asia/Seoul";
}

interface WallClock {
  year: string;
  month: string;
  day: string;
  hour: string;
  minute: string;
  second: string;
}

function wallClock(epochMs: number, timeZone: string): WallClock {
  const parts = zonedParts(epochMs, timeZone);
  const pad = (value: number) => String(value).padStart(2, "0");
  return {
    year: String(parts.year),
    month: pad(parts.month),
    day: pad(parts.day),
    hour: pad(parts.hour),
    minute: pad(parts.minute),
    second: pad(parts.second),
  };
}

function zoneOffsetMs(epochMs: number, timeZone: string): number {
  const w = wallClock(epochMs, timeZone);
  const asUtc = Date.UTC(
    Number(w.year),
    Number(w.month) - 1,
    Number(w.day),
    Number(w.hour),
    Number(w.minute),
    Number(w.second),
  );
  return asUtc - Math.floor(epochMs / 1000) * 1000;
}

function wallToEpochMs(
  parts: [number, number, number, number, number, number],
  timeZone: string,
): number {
  const guess = Date.UTC(parts[0], parts[1] - 1, parts[2], parts[3], parts[4], parts[5]);
  const first = guess - zoneOffsetMs(guess, timeZone);
  return guess - zoneOffsetMs(first, timeZone);
}

/** 키를 epoch ms 로 바꾼다. `YYYY-MM-DD` 는 UTC 자정(일봉 축의 일관 표현). */
export function parseBacktestDateKey(value: string, market?: string | null): number | null {
  const trimmed = value?.trim();
  if (!trimmed) return null;
  if (DATE_ONLY.test(trimmed)) {
    const ms = Date.parse(`${trimmed}T00:00:00Z`);
    return Number.isNaN(ms) ? null : ms;
  }
  if (OFFSET_SUFFIX.test(trimmed) && trimmed.includes("T")) {
    const ms = Date.parse(trimmed);
    return Number.isNaN(ms) ? null : ms;
  }
  const naive = NAIVE.exec(trimmed);
  if (!naive) return null;
  const [, y, mo, d, h, mi, s] = naive;
  const ms = wallToEpochMs(
    [Number(y), Number(mo), Number(d), Number(h), Number(mi), Number(s ?? 0)],
    marketTimezone(market),
  );
  return Number.isNaN(ms) ? null : ms;
}

export function compareBacktestChartKeys(a: string, b: string, market?: string | null): number {
  const parsedA = parseBacktestDateKey(a, market);
  const parsedB = parseBacktestDateKey(b, market);
  if (parsedA !== null && parsedB !== null) return parsedA - parsedB;
  return a.localeCompare(b);
}

export function isDailyBacktestInterval(interval: string | undefined): boolean {
  if (!interval) return true;
  const normalized = interval.trim().toLowerCase();
  return (
    normalized === "1d" ||
    normalized === "d" ||
    normalized === "day" ||
    normalized === "daily" ||
    normalized === "1w" ||
    normalized === "w" ||
    normalized === "week" ||
    normalized === "weekly" ||
    normalized === "1mo" ||
    normalized === "month" ||
    normalized === "monthly" ||
    normalized === "1y" ||
    normalized === "year" ||
    normalized === "yearly"
  );
}

function marketWall(value: string, market?: string | null): WallClock | null {
  const ms = parseBacktestDateKey(value, market);
  return ms === null ? null : wallClock(ms, marketTimezone(market));
}

/** 키가 속한 시장 현지 날짜(`YYYY-MM-DD`). 날짜 키는 그대로 돌려준다. */
export function marketDateOfKey(value: string, market?: string | null): string {
  const trimmed = value?.trim() ?? "";
  if (DATE_ONLY.test(trimmed)) return trimmed;
  const w = marketWall(trimmed, market);
  return w ? `${w.year}-${w.month}-${w.day}` : trimmed.slice(0, 10);
}

/** 차트 키 표기: 일봉 `YYYY-MM-DD`, 분봉 시장 현지 `YYYY-MM-DD HH:MM`. */
export function formatBacktestChartKey(
  value: string,
  interval: string | undefined,
  market?: string | null,
): string {
  if (isDailyBacktestInterval(interval)) return marketDateOfKey(value, market);
  const w = marketWall(value, market);
  return w ? `${w.year}-${w.month}-${w.day} ${w.hour}:${w.minute}` : value;
}

export function formatTradeTimestamp(
  value: string,
  interval: string | undefined,
  market?: string | null,
): string {
  if (!value) return "-";
  if (isDailyBacktestInterval(interval)) return value.slice(0, 10);
  const w = marketWall(value, market);
  return w ? `${w.year}-${w.month}-${w.day} ${w.hour}:${w.minute}:${w.second}` : value;
}

export function formatXAxisLabel(value: string, market?: string | null): string {
  const trimmed = value?.trim() ?? "";
  if (DATE_ONLY.test(trimmed)) return trimmed.slice(5);
  const w = marketWall(trimmed, market);
  return w ? `${w.hour}:${w.minute}` : trimmed.slice(5);
}

export function formatTooltipLabel(value: string, market?: string | null): string {
  const trimmed = value?.trim() ?? "";
  if (DATE_ONLY.test(trimmed)) return trimmed;
  const w = marketWall(trimmed, market);
  return w ? `${w.year}-${w.month}-${w.day} ${w.hour}:${w.minute}:${w.second}` : trimmed;
}

/** 거래 시각을 차트 점(`chartData[].date`)에 맞춘다. epoch 가 같은 점을 1순위로 쓴다. */
export function normalizeTradeMarkerDate(
  tradeTime: string,
  interval: string | undefined,
  chartData: ReadonlyArray<{ date: string }>,
  market?: string | null,
): string {
  if (!tradeTime) return "";
  const daily = isDailyBacktestInterval(interval);
  const normalizedTradeKey = daily
    ? marketDateOfKey(tradeTime, market)
    : tradeTime;
  if (chartData.length === 0) return normalizedTradeKey;

  const exact = chartData.find((point) => point.date === tradeTime || point.date === normalizedTradeKey);
  if (exact) return exact.date;

  const tradeDay = marketDateOfKey(tradeTime, market);
  if (daily) {
    return chartData.find((point) => marketDateOfKey(point.date, market) === tradeDay)?.date
      ?? normalizedTradeKey;
  }

  const tradeMs = parseBacktestDateKey(tradeTime, market);
  const dated = chartData
    .map((point) => ({ key: point.date, ms: parseBacktestDateKey(point.date, market) }))
    .filter((point): point is { key: string; ms: number } => point.ms !== null);
  if (tradeMs !== null && dated.length > 0) {
    const sameMs = dated.find((point) => point.ms === tradeMs);
    if (sameMs) return sameMs.key;
    const sameDay = dated.filter((point) => marketDateOfKey(point.key, market) === tradeDay);
    const candidates = sameDay.length > 0 ? sameDay : dated;
    let best = candidates[0];
    for (const point of candidates) {
      if (Math.abs(point.ms - tradeMs) < Math.abs(best.ms - tradeMs)) best = point;
    }
    return best.key;
  }
  return chartData.find((point) => marketDateOfKey(point.date, market) === tradeDay)?.date
    ?? normalizedTradeKey;
}

/** 수집 구간 끝점 날짜. 일·주·월·연봉은 UTC 날짜, 분봉은 시장 현지 날짜. */
export function formatCollectionDateLabel(
  ts: number | null,
  timeframe: string,
  market?: string | null,
): string {
  if (ts === null) return "미확인";
  if (/^\d+m$/i.test(timeframe) || /^\d+h$/i.test(timeframe)) {
    const w = wallClock(ts * 1000, marketTimezone(market));
    return `${w.year}-${w.month}-${w.day}`;
  }
  return new Date(ts * 1000).toISOString().slice(0, 10);
}

/** `YYYY-MM-DD`를 `deltaMonths`개월 이동하되 대상 월의 말일로 클램프한다. */
export function shiftMonthsYmd(ymd: string, deltaMonths: number): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(ymd.trim());
  if (!match) return ymd;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const totalMonths = year * 12 + (month - 1) + deltaMonths;
  const targetYear = Math.floor(totalMonths / 12);
  const targetMonthIdx = ((totalMonths % 12) + 12) % 12;
  const maxDay = new Date(Date.UTC(targetYear, targetMonthIdx + 1, 0)).getUTCDate();
  const clampedDay = Math.min(day, maxDay);
  const y = String(targetYear).padStart(4, "0");
  const m = String(targetMonthIdx + 1).padStart(2, "0");
  const d = String(clampedDay).padStart(2, "0");
  return `${y}-${m}-${d}`;
}
