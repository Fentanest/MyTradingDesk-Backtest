/** Low-level IANA time-zone wall-clock formatting shared by WTS and BT. */

export type ZonedParts = {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
  second: number;
};

const formatterCache = new Map<string, Intl.DateTimeFormat>();

/** Cached numeric `Intl.DateTimeFormat` (`h23` avoids a `24` midnight hour). */
export function zonedFormatter(timeZone: string): Intl.DateTimeFormat {
  let formatter = formatterCache.get(timeZone);
  if (!formatter) {
    formatter = new Intl.DateTimeFormat("en-US", {
      timeZone,
      year: "numeric",
      month: "2-digit",
      day: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
      hourCycle: "h23",
    });
    formatterCache.set(timeZone, formatter);
  }
  return formatter;
}

/** Decompose a `Date` (or epoch milliseconds) into time-zone wall-clock parts. */
export function zonedParts(
  date: Date | number,
  timeZone: string,
): ZonedParts {
  const instant = typeof date === "number" ? new Date(date) : date;
  const parts = Object.fromEntries(
    zonedFormatter(timeZone)
      .formatToParts(instant)
      .map((part) => [part.type, part.value]),
  ) as Record<string, string>;
  return {
    year: Number(parts.year),
    month: Number(parts.month),
    day: Number(parts.day),
    hour: Number(parts.hour) % 24,
    minute: Number(parts.minute),
    second: Number(parts.second),
  };
}

export function pickDateTimePart(
  parts: readonly { type: string; value: string }[],
  type: string,
): string {
  return parts.find((part) => part.type === type)?.value ?? "";
}
