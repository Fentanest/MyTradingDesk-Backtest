/** U9: numeric seconds and exact source dates own the timeline.
 * Labels/browser today/sequential repair are not time authorities. Sorting may
 * collapse identical OHLCV only; conflicting duplicates remain a data error.
 */
export type IndexChartPoint = {
  timestamp: number; label: string; value: number;
  open: number; high: number; low: number; close: number; volume: number;
};
export function dataError(detail: string): Error {
  return new Error(`지수 데이터 오류: ${detail}`);
}
export function epochSeconds(raw: unknown): number {
  const n = typeof raw === "number" ? raw : typeof raw === "string" && /^-?\d+$/.test(raw) ? Number(raw) : NaN;
  // Calendar range 0001..9999; milliseconds/current calendar strings are not
  // silently divided, rounded, or attached to the browser's date.
  if (!Number.isSafeInteger(n) || n < -62135596800 || n > 253402300799) throw dataError("epoch seconds");
  return n;
}
export function dateEpoch(raw: unknown): number {
  if (typeof raw !== "string" || !/^\d{8}$/.test(raw)) throw dataError("YYYYMMDD");
  const y = Number(raw.slice(0, 4)), m = Number(raw.slice(4, 6)), d = Number(raw.slice(6));
  const date = new Date(0); date.setUTCFullYear(y, m - 1, d); date.setUTCHours(0, 0, 0, 0);
  if (y < 1 || date.getUTCFullYear() !== y || date.getUTCMonth() !== m - 1 || date.getUTCDate() !== d) throw dataError("존재하지 않는 날짜");
  return date.getTime() / 1000;
}
export function domesticMinuteEpoch(date: unknown, clock: unknown): number {
  if (typeof clock !== "string" || !/^\d{6}$/.test(clock)) throw dataError("HHMMSS");
  const h = Number(clock.slice(0, 2)), m = Number(clock.slice(2, 4)), s = Number(clock.slice(4));
  if (h > 23 || m > 59 || s > 59) throw dataError("존재하지 않는 시각");
  return dateEpoch(date) + h * 3600 + m * 60 + s - 9 * 3600;
}
export function marketDate(time: number, zone: "Asia/Seoul" | "America/New_York" | "UTC"): string {
  const parts = new Intl.DateTimeFormat("en", { timeZone: zone, year: "numeric", month: "2-digit", day: "2-digit" }).formatToParts(new Date(epochSeconds(time) * 1000));
  return ["year", "month", "day"].map(k => parts.find(p => p.type === k)!.value).join("");
}
export function domesticDateRange(now: number, years: number): [string, string] {
  const end = marketDate(Math.floor(now / 1000), "Asia/Seoul");
  const y = Number(end.slice(0, 4)) - years, m = Number(end.slice(4, 6)), d = Number(end.slice(6));
  // Clamp the request bound's leap day explicitly, preserving the old lookback
  // duration without host-local setFullYear overflow.
  const last = new Date(Date.UTC(y, m, 0)).getUTCDate();
  return [`${y}${String(m).padStart(2, "0")}${String(Math.min(d, last)).padStart(2, "0")}`, end];
}
type Values = { value: number; open?: number; high?: number; low?: number; close?: number; volume?: number };
export function normalizeTimeline<T extends Values>(points: readonly T[], time: (point: T) => number): T[] {
  const keys = ["value", "open", "high", "low", "close", "volume"] as const;
  for (const p of points) {
    epochSeconds(time(p));
    if (typeof time(p) !== "number" || !Number.isFinite(p.value) || keys.some(k => p[k] !== undefined && !Number.isFinite(p[k]))) throw dataError("시각/OHLCV");
  }
  const ordered = [...points].sort((a, b) => time(a) - time(b));
  return ordered.filter((p, i) => {
    const prior = ordered[i - 1];
    if (!prior || time(prior) !== time(p)) return true;
    if (keys.some(k => prior[k] !== p[k])) throw dataError("같은 timestamp의 OHLCV 충돌");
    return false;
  });
}

/** Tick labels have an explicit market zone; daily timestamps remain UTC dates. */
export function formatIndexTime(timestamp: number, showDate: boolean, market: "kr" | "us"): string {
  return new Intl.DateTimeFormat("ko-KR", showDate
    ? {timeZone:"UTC", year:"numeric", month:"2-digit", day:"2-digit"}
    : {timeZone:market === "us" ? "America/New_York" : "Asia/Seoul", hour:"2-digit", minute:"2-digit", hourCycle:"h23"}
  ).format(new Date(epochSeconds(timestamp)*1000));
}
