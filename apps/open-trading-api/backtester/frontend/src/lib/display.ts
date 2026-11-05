/** Display-only translations; strategy IDs and execution payloads stay intact. */
export function strategyText(value: string): string {
  return value
    .replace("다시계열 최소 표본. LEAN/Rust 교차검증용.", "전략입니다.")
    .replace("stage builder 샘플", "전략")
    .replace(/\bfixed_cash\b/g, "고정 금액").replace(/\bfixed_qty\b/g, "고정 수량");
}

/** Operational timestamps carry an explicit zone; never expose invalid/raw values. */
export function statusTimestamp(value: unknown, fallback = "미확인"): string {
  if (typeof value !== "string" || !value.trim() || !/(?:Z|[+-]\d{2}:?\d{2})$/i.test(value)) return fallback;
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return fallback;
  const parts = new Intl.DateTimeFormat("en-CA", {
    timeZone: "Asia/Seoul", year: "numeric", month: "2-digit", day: "2-digit",
    hour: "2-digit", minute: "2-digit", second: "2-digit", hourCycle: "h23",
  }).formatToParts(date);
  const part = (type: Intl.DateTimeFormatPartTypes) => parts.find(p => p.type === type)?.value;
  return `${part("year")}-${part("month")}-${part("day")} ${part("hour")}:${part("minute")}:${part("second")} KST`;
}
