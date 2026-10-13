import assert from "node:assert/strict";
import test from "node:test";

import {
  dailyDateUtcMidnightEpochMilliseconds,
  formatCurrency,
  formatDate,
  formatKrw,
  formatKrwNumber,
  formatKstMinuteEpochMilliseconds,
  formatKstMinuteEpochSeconds,
  formatKstYmd,
  formatNumber,
  formatPercent,
  formatPrice,
  formatRoundedKrwNumber,
  formatRoundedWon,
  formatShareCount,
  formatShares,
  formatUnit,
  normalizeIntradayTimeLabelWithSeconds,
  parseKisInt,
  parseKisNumber,
  toneClasses,
} from "@/lib/markets/shared/desk-format";

function assertUtf8Same(actual: string, legacy: string, label: string) {
  assert.deepEqual(
    Buffer.from(actual, "utf8"),
    Buffer.from(legacy, "utf8"),
    `${label}: 출력 UTF-8 바이트가 달라졌다`,
  );
}

const legacyCurrency = (value: number) =>
  new Intl.NumberFormat("ko-KR", {
    notation: value >= 100_000_000 ? "compact" : "standard",
    maximumFractionDigits: 1,
  }).format(value);

const legacyUtilsPercent = (value: number, showSign = true) => {
  const sign = showSign && value > 0 ? "+" : "";
  return `${sign}${value.toFixed(2)}%`;
};

const legacyDeskPercent = (value: number, digits = 2) => {
  const sign = value > 0 ? "+" : "";
  return `${sign}${value.toFixed(digits)}%`;
};

const legacyDate = (date: string | Date) => {
  const resolved = typeof date === "string" ? new Date(date) : date;
  return resolved.toLocaleDateString("ko-KR", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  });
};

test("strategy_builder와 backtester의 구 lib/utils 출력 바이트를 보존한다", () => {
  for (const value of [-123_456_789.25, -1, 0, 1.25, 99_999_999, 100_000_000, 9_876_543_210]) {
    assertUtf8Same(formatCurrency(value), legacyCurrency(value), `currency ${value}`);
    for (const showSign of [true, false]) {
      assertUtf8Same(
        formatPercent(value, showSign),
        legacyUtilsPercent(value, showSign),
        `utils percent ${value}/${showSign}`,
      );
    }
  }

  for (const date of [
    "2026-08-31T00:00:00Z",
    "2026-12-31T23:59:59-05:00",
    new Date("2026-03-08T07:00:00Z"),
  ]) {
    assertUtf8Same(formatDate(date), legacyDate(date), `date ${String(date)}`);
  }
});

test("기존 desk-format과 원화 포맷 3벌 이상의 출력 바이트를 보존한다", () => {
  const values = [-12_345.5, -0.5, 0, 0.5, 1.25, 9_999, 10_000, 999_999, 1_000_000, 100_000_000, 1_000_000_000_000];
  for (const value of values) {
    const legacyNumber = new Intl.NumberFormat("ko-KR", {
      maximumFractionDigits: 0,
    }).format(value);
    assertUtf8Same(formatNumber(value), legacyNumber, `number ${value}`);
    assertUtf8Same(formatPrice(value), `${legacyNumber}원`, `price ${value}`);
    assertUtf8Same(formatKrwNumber(value), value.toLocaleString("ko-KR"), `krw number ${value}`);
    assertUtf8Same(formatKrw(value), `${value.toLocaleString("ko-KR")}원`, `krw ${value}`);
    assertUtf8Same(
      formatRoundedKrwNumber(value),
      Math.round(value).toLocaleString("ko-KR"),
      `rounded number ${value}`,
    );
    assertUtf8Same(
      formatRoundedWon(value),
      `${Math.round(value).toLocaleString("ko-KR")}원`,
      `rounded won ${value}`,
    );
    for (const digits of [0, 1, 2, 4]) {
      assertUtf8Same(
        formatPercent(value, digits),
        legacyDeskPercent(value, digits),
        `desk percent ${value}/${digits}`,
      );
    }
  }

  assert.equal(formatUnit(9_999), "9,999");
  assert.equal(formatUnit(10_000), "1.0만");
  assert.equal(formatUnit(100_000_000), "1.0억");
  assert.equal(formatUnit(1_000_000_000_000), "1.0조");
  assert.equal(formatShares(1_234), "1,234주");
  assert.equal(formatShares(34_000), "3.4만주");
  assert.equal(formatShares(1_200_000), "1.2M주");
  assert.equal(formatShareCount(1_234.6), "1,235주");
  assert.equal(toneClasses(1), "text-rose-600");
  assert.equal(toneClasses(-1), "text-sky-600");
  assert.equal(toneClasses(0), "text-slate-500");
});

test("느슨한 파싱과 시간 라벨의 기존 출력을 보존한다", () => {
  assert.equal(normalizeIntradayTimeLabelWithSeconds("09:30:05"), "09:30:05");
  assert.equal(normalizeIntradayTimeLabelWithSeconds("0930"), "09:30");
  assert.equal(normalizeIntradayTimeLabelWithSeconds("9"), "9");
  assert.equal(parseKisInt("1,234.9"), 1_234);
  assert.equal(parseKisInt(""), 0);
  assert.equal(parseKisNumber("1,234.5"), 1_234.5);
  assert.equal(parseKisNumber(Number.NaN), 0);

  const instant = new Date("2026-08-31T15:05:00Z"); // 2026-09-01 00:05 KST
  const legacyYmd = new Intl.DateTimeFormat("en-CA", {
    timeZone: "Asia/Seoul",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  })
    .format(instant)
    .replace(/-/g, "");
  const legacyMinute = new Intl.DateTimeFormat("ko-KR", {
    timeZone: "Asia/Seoul",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  }).format(instant);
  assertUtf8Same(formatKstYmd(instant), legacyYmd, "KST YYYYMMDD");
  assertUtf8Same(
    formatKstMinuteEpochMilliseconds(instant.getTime()),
    legacyMinute,
    "minute epoch ms",
  );
  assertUtf8Same(
    formatKstMinuteEpochSeconds(instant.getTime() / 1000),
    legacyMinute,
    "minute epoch sec",
  );
  assert.equal(
    dailyDateUtcMidnightEpochMilliseconds("20260831"),
    Date.UTC(2026, 7, 31),
  );
});
