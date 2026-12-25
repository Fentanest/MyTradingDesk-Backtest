import assert from "node:assert/strict";
import test from "node:test";

import { pickDateTimePart, zonedFormatter, zonedParts } from "./zoned-time";

test("zonedFormatter is cached and uses h23", () => {
  const first = zonedFormatter("Asia/Seoul");
  const second = zonedFormatter("Asia/Seoul");
  assert.equal(first, second);
  assert.equal(
    (first.resolvedOptions() as Intl.ResolvedDateTimeFormatOptions & { hourCycle?: string }).hourCycle,
    "h23",
  );
});

test("zonedParts decomposes UTC instants into market wall clocks", () => {
  const instant = new Date("2026-10-25T18:14:31.716Z");
  assert.deepEqual(zonedParts(instant, "Asia/Seoul"), {
    year: 2026, month: 10, day: 26, hour: 3, minute: 14, second: 31,
  });
  assert.deepEqual(zonedParts(instant.getTime(), "America/New_York"), {
    year: 2026, month: 10, day: 25, hour: 14, minute: 14, second: 31,
  });
});

test("zonedParts maps midnight to hour 0, never 24", () => {
  const midnightKst = new Date("2026-10-25T15:00:00Z");
  const parts = zonedParts(midnightKst, "Asia/Seoul");
  assert.equal(parts.year, 2026);
  assert.equal(parts.month, 10);
  assert.equal(parts.day, 26);
  assert.equal(parts.hour, 0);
  assert.equal(parts.minute, 0);
  assert.equal(parts.second, 0);
});

test("pickDateTimePart reads formatToParts values with empty fallback", () => {
  const parts = zonedFormatter("Asia/Seoul").formatToParts(new Date("2026-10-25T18:14:31Z"));
  assert.equal(pickDateTimePart(parts, "year"), "2026");
  assert.equal(pickDateTimePart(parts, "hour"), "03");
  assert.equal(pickDateTimePart(parts, "timeZoneName"), "");
});
