// 국장/미장 데스크와 백테스터가 함께 쓰는 순수 표현 헬퍼 정본.
//
// 출력 바이트가 같은 구현만 이곳으로 승격한다. 통화 기호·소수 자릿수·부호처럼
// 화면 계약이 다른 포맷터는 호출부에 남긴다. KST와 ET도 하나의 임의-zone 함수로
// 합치지 않는다. 아래 일반 시각 헬퍼는 KST 전용이며, ET 세션/DST 판정은 각 앱의
// us-session 계약 구현이 맡는다. 차트 **표시**만은 N15-A1의 주기별 규약을
// `createDeskChartTimeFormatter` 한 곳에 둔다. D/W/M/Y UTC 자정 라벨을 ET로
// 되돌리는 방식과 timestamp에 offset을 더하는 방식은 둘 다 거래일을 바꾸므로
// 기각했다.
//
// 타임스탬프 규약은 함수 이름과 단위에 박아 둔다.
// - 분봉: 실제 순간을 뜻하는 UTC epoch(sec/ms)를 시장 존으로 표시한다.
// - 일봉: 거래 날짜를 뜻하는 UTC 자정 epoch이며 현지 자정으로 재해석하지 않는다.

export const KST_TIME_ZONE = "Asia/Seoul";
export const US_MARKET_TIME_ZONE = "America/New_York";

export type DeskChartMarketId = "kr" | "us";
export type DeskChartTickKind = "year" | "month" | "day" | "time";

export type DeskChartTimeFormatter = {
  intraday: boolean;
  timeZone: "UTC" | typeof KST_TIME_ZONE | typeof US_MARKET_TIME_ZONE;
  formatLabel(epochSeconds: number): string;
  formatTick(epochSeconds: number, kind: DeskChartTickKind): string;
};

const deskChartFormatterCache = new Map<string, DeskChartTimeFormatter>();

/**
 * 데스크 차트의 epoch 초를 주기에 맞는 달력으로 표시한다.
 *
 * D/W/M/Y의 epoch는 거래일의 UTC 자정 **날짜 표현**이다. 이를 시장 존으로
 * 바꾸면 미장은 전날 저녁이 되어 하루 밀린다. 분봉 epoch만 실제 순간이므로
 * 시장 존(KST/ET)으로 표시한다. 이 함수는 표시에만 관여하며 epoch를 보정하거나
 * 거래일을 다시 계산하지 않는다.
 */
export function createDeskChartTimeFormatter(
  market: DeskChartMarketId,
  timeframe: string,
): DeskChartTimeFormatter {
  const intraday = /^\d+m$/i.test(timeframe.trim());
  const timeZone = intraday
    ? market === "us"
      ? US_MARKET_TIME_ZONE
      : KST_TIME_ZONE
    : "UTC";
  const cacheKey = `${market}|${intraday ? "minute" : "calendar"}`;
  const cached = deskChartFormatterCache.get(cacheKey);
  if (cached) return cached;

  const label = new Intl.DateTimeFormat("sv-SE", {
    timeZone,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    ...(intraday
      ? { hour: "2-digit", minute: "2-digit", hour12: false }
      : {}),
  });
  const year = new Intl.DateTimeFormat("ko-KR", { timeZone, year: "numeric" });
  const month = new Intl.DateTimeFormat("ko-KR", { timeZone, month: "short" });
  const day = new Intl.DateTimeFormat("ko-KR", { timeZone, day: "numeric" });
  const minute = new Intl.DateTimeFormat("ko-KR", {
    timeZone,
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });

  const formatter: DeskChartTimeFormatter = {
    intraday,
    timeZone,
    formatLabel(epochSeconds) {
      return label.format(new Date(epochSeconds * 1000));
    },
    formatTick(epochSeconds, kind) {
      const instant = new Date(epochSeconds * 1000);
      switch (kind) {
        case "year":
          return year.format(instant);
        case "month":
          return month.format(instant);
        case "day":
          return day.format(instant);
        default:
          return minute.format(instant);
      }
    },
  };
  deskChartFormatterCache.set(cacheKey, formatter);
  return formatter;
}

export type KstDateTimeParts = {
  year: number;
  month: number;
  day: number;
  weekday: string;
  hour: number;
  minute: number;
  second: number;
};

const kstPartsFormatter = new Intl.DateTimeFormat("en-CA", {
  timeZone: KST_TIME_ZONE,
  weekday: "short",
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
  hour12: false,
});

const kstYmdFormatter = new Intl.DateTimeFormat("en-CA", {
  timeZone: KST_TIME_ZONE,
  year: "numeric",
  month: "2-digit",
  day: "2-digit",
});

const kstMinuteFormatter = new Intl.DateTimeFormat("ko-KR", {
  timeZone: KST_TIME_ZONE,
  hour: "2-digit",
  minute: "2-digit",
  hour12: false,
});

/** 절대 시각을 KST 벽시계 구성요소로 분해한다. */
export function readKstDateTimeParts(date: Date = new Date()): KstDateTimeParts {
  const parts = kstPartsFormatter.formatToParts(date);
  const lookup = (type: string) =>
    parts.find((part) => part.type === type)?.value ?? "";
  return {
    year: Number.parseInt(lookup("year"), 10) || 0,
    month: Number.parseInt(lookup("month"), 10) || 1,
    day: Number.parseInt(lookup("day"), 10) || 1,
    weekday: lookup("weekday"),
    hour: Number.parseInt(lookup("hour"), 10) || 0,
    minute: Number.parseInt(lookup("minute"), 10) || 0,
    second: Number.parseInt(lookup("second"), 10) || 0,
  };
}

/** ko-KR 천단위 구분 숫자 포맷 (기본 소수점 0자리). */
export function formatNumber(value: number, maximumFractionDigits = 0, minimumFractionDigits = 0) {
  return new Intl.NumberFormat("ko-KR", { maximumFractionDigits, minimumFractionDigits }).format(
    value,
  );
}

/** 브라우저 ko-KR 기본 자릿수 규약을 그대로 쓰는 숫자 포맷. */
export function formatKrwNumber(value: number) {
  return value.toLocaleString("ko-KR");
}

/** Math.round 뒤 ko-KR 기본 포맷 — 소수 입력의 기존 반올림 방향까지 보존한다. */
export function formatRoundedKrwNumber(value: number) {
  return Math.round(value).toLocaleString("ko-KR");
}

/** 표현층의 null 자리표시자만 공유한다. 숫자별 반올림 규약은 formatter가 소유한다. */
export function nullableDeskNumber(
  formatter: (value: number) => string,
): (value: number | null) => string {
  return (value) => value == null ? "―" : formatter(value);
}

/** 원화 전자리 표기 — "1,234원"(입력의 기본 locale 소수 규약 보존). */
export function formatKrw(value: number) {
  return `${formatKrwNumber(value)}원`;
}

/** 반올림 원화 표기 — "1,234원". */
export function formatRoundedWon(value: number) {
  return `${formatRoundedKrwNumber(value)}원`;
}

/**
 * 퍼센트 포맷.
 * - number 두 번째 인자: 데스크 자릿수(양수 + 부호 항상 표시)
 * - boolean 두 번째 인자: 구 lib/utils의 showSign 계약(자릿수 2 고정)
 */
export function formatPercent(
  value: number,
  digitsOrShowSign: number | boolean = 2,
) {
  const digits = typeof digitsOrShowSign === "number" ? digitsOrShowSign : 2;
  const showSign = typeof digitsOrShowSign === "boolean" ? digitsOrShowSign : true;
  const sign = showSign && value > 0 ? "+" : "";
  return `${sign}${value.toFixed(digits)}%`;
}

/** 등락 tone 텍스트 팔레트 — 상승 rose / 하락 sky / 보합 slate. */
export function toneClasses(value: number) {
  if (value > 0) return "text-rose-600";
  if (value < 0) return "text-sky-600";
  return "text-slate-500";
}

/** KRW 가격 — "1,234원"(소수점 0자리 Intl 반올림). */
export function formatPrice(value: number) {
  return `${formatNumber(value)}원`;
}

/** KRW 대금 압축 표기 — 조/억/만 단위(자릿수에 따라 소수 1자리). */
export function formatUnit(value: number) {
  const abs = Math.abs(value);
  if (abs >= 1_000_000_000_000) {
    return `${(value / 1_000_000_000_000).toFixed(abs >= 10_000_000_000_000 ? 0 : 1)}조`;
  }
  if (abs >= 100_000_000) {
    return `${(value / 100_000_000).toFixed(abs >= 1_000_000_000 ? 0 : 1)}억`;
  }
  if (abs >= 10_000) {
    return `${(value / 10_000).toFixed(abs >= 1_000_000 ? 0 : 1)}만`;
  }
  return formatNumber(value);
}

/** 주식 수 압축 표기 — "1.2M주"/"3.4만주"/"1,234주". */
export function formatShares(value: number) {
  if (value >= 1_000_000) {
    return `${(value / 1_000_000).toFixed(1)}M주`;
  }
  if (value >= 10_000) {
    return `${(value / 10_000).toFixed(1)}만주`;
  }
  return `${formatNumber(value)}주`;
}

/** 주식 수 전체 자리 표기 — "1,234주"(반올림). */
export function formatShareCount(value: number) {
  return `${formatNumber(Math.round(value))}주`;
}

/** 구 strategy_builder/backtester lib/utils의 compact KRW 숫자 출력. */
export function formatCurrency(value: number): string {
  return new Intl.NumberFormat("ko-KR", {
    notation: value >= 100_000_000 ? "compact" : "standard",
    maximumFractionDigits: 1,
  }).format(value);
}

/** 구 strategy_builder/backtester lib/utils의 ko-KR 날짜 출력. */
export function formatDate(date: string | Date): string {
  const resolved = typeof date === "string" ? new Date(date) : date;
  return resolved.toLocaleDateString("ko-KR", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  });
}

/** KST 벽시계 날짜를 YYYYMMDD로. */
export function formatKstYmd(at: Date = new Date()): string {
  return kstYmdFormatter.format(at).replace(/-/g, "");
}

/** KST 벽시계 날짜를 YYYY-MM-DD로. */
export function formatKstIsoDate(at: Date = new Date()): string {
  const parts = readKstDateTimeParts(at);
  const pad = (value: number) => String(value).padStart(2, "0");
  return `${String(parts.year).padStart(4, "0")}-${pad(parts.month)}-${pad(parts.day)}`;
}

/** YYYYMMDD 또는 YYYY-MM-DD 를 YYYY-MM-DD 로 정규화한다. 빈 값은 fallback. */
export function formatYmdDash(
  raw: string | null | undefined,
  fallback = "—",
): string {
  if (raw == null) return fallback;
  const trimmed = raw.trim();
  if (!trimmed) return fallback;
  if (/^\d{8}$/.test(trimmed)) {
    return `${trimmed.slice(0, 4)}-${trimmed.slice(4, 6)}-${trimmed.slice(6, 8)}`;
  }
  if (/^\d{4}-\d{2}-\d{2}$/.test(trimmed)) return trimmed;
  return raw;
}

/** 분봉의 진짜 UTC epoch 초를 KST HH:MM 라벨로 표시한다. */
export function formatKstMinuteEpochSeconds(epochSeconds: number): string {
  return kstMinuteFormatter.format(new Date(epochSeconds * 1000));
}

/** 분봉/트렌드의 진짜 UTC epoch 밀리초를 KST HH:MM 라벨로 표시한다. */
export function formatKstMinuteEpochMilliseconds(epochMilliseconds: number): string {
  return kstMinuteFormatter.format(new Date(epochMilliseconds));
}

/** 일봉 YYYYMMDD를 그 날짜의 UTC 자정 epoch 밀리초로 표현한다. */
export function dailyDateUtcMidnightEpochMilliseconds(yyyymmdd: string): number {
  return Date.UTC(
    Number(yyyymmdd.slice(0, 4)),
    Number(yyyymmdd.slice(4, 6)) - 1,
    Number(yyyymmdd.slice(6, 8)),
  );
}

/** HHMMSS/HHMM 숫자 문자열 → "HH:MM:SS"/"HH:MM" 라벨. */
export function normalizeIntradayTimeLabelWithSeconds(value: string) {
  const digits = value.replace(/\D/g, "");
  if (digits.length >= 6) {
    return `${digits.slice(0, 2)}:${digits.slice(2, 4)}:${digits.slice(4, 6)}`;
  }
  if (digits.length >= 4) {
    return `${digits.slice(0, 2)}:${digits.slice(2, 4)}`;
  }
  return value;
}

/** KIS 숫자 문자열(콤마 포함) → 정수. 빈 값/파싱 실패는 0. */
export function parseKisInt(value: string | number | null | undefined) {
  const normalized = `${value ?? ""}`.replace(/,/g, "").trim();
  if (!normalized) return 0;
  const parsed = Number.parseInt(normalized, 10);
  return Number.isFinite(parsed) ? parsed : 0;
}

/** KIS 숫자 값(콤마 포함 문자열 또는 number) → number. 빈 값/파싱 실패는 0. */
export function parseKisNumber(value: unknown) {
  if (typeof value === "number") {
    return Number.isFinite(value) ? value : 0;
  }
  if (typeof value === "string") {
    const trimmed = value.trim().replace(/,/g, "");
    if (!trimmed) {
      return 0;
    }
    const parsed = Number(trimmed);
    return Number.isFinite(parsed) ? parsed : 0;
  }
  return 0;
}

/** 소수 비율(수수료 0.0025 등)을 백분율로 표시한다. */
export function formatPercentRatio(value: number, digits = 5): string {
  return `${formatNumber(value * 100, digits)}%`;
}

/** 존이 명시된 ISO 시각을 KST로 표시한다. 존 없는 입력은 추측하지 않는다. */
export function formatKstTimestamp(
  value: string | null | undefined,
  options: { date?: boolean; seconds?: boolean; fallback?: string } = {},
): string {
  const fallback = options.fallback ?? "―";
  if (typeof value !== "string" || !value.trim()) return fallback;
  if (!/(?:Z|[+-]\d{2}:?\d{2})$/i.test(value.trim())) return fallback;
  const instant = new Date(value);
  if (!Number.isFinite(instant.getTime())) return fallback;
  const p = readKstDateTimeParts(instant);
  const pad = (n: number) => String(n).padStart(2, "0");
  const clock = `${pad(p.hour)}:${pad(p.minute)}${options.seconds ? `:${pad(p.second)}` : ""}`;
  return options.date ? `${p.year}-${pad(p.month)}-${pad(p.day)} ${clock} KST` : clock;
}
