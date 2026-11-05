export const BACKTEST_INTERVAL_OPTIONS = [
  { value: "1d", label: "일봉" },
  { value: "1m", label: "1분봉" },
  { value: "3m", label: "3분봉" },
  { value: "5m", label: "5분봉" },
  { value: "10m", label: "10분봉" },
  { value: "15m", label: "15분봉" },
  { value: "30m", label: "30분봉" },
  { value: "60m", label: "60분봉" },
  { value: "120m", label: "120분봉" },
  { value: "240m", label: "240분봉" },
  { value: "1w", label: "주봉" },
  { value: "1mo", label: "월봉" },
  { value: "1y", label: "년봉" },
] as const;

type IntervalSupport = {
  options: readonly (typeof BACKTEST_INTERVAL_OPTIONS[number])[];
  hint: string;
};

const domestic: IntervalSupport = {
  options: BACKTEST_INTERVAL_OPTIONS,
  hint: "선택한 거래소의 저장된 봉으로 평가합니다.",
};
const regular: IntervalSupport = {
  options: BACKTEST_INTERVAL_OPTIONS,
  hint: "정규장 자료로 평가합니다.",
};
const extended: IntervalSupport = {
  options: BACKTEST_INTERVAL_OPTIONS.filter(option => !["60m", "120m", "240m"].includes(option.value)),
  hint: "분봉은 선택한 시간대의 1~30분봉, 일·주·월·년봉은 정규장 자료로 평가합니다.",
};

// Union of automatic execution routes. LEAN's capability JSON permits the full
// list for kr/J and us/regular. Rust also handles kr/NX/UN and US extended
// sessions; its session_grid_exact guard excludes 60/120/240m for the latter.
// Rust D/W/M/Y consume official regular-session US bars in every session.
// Kept here because the frontend image is built from frontend/ only; importing
// lean_backend's JSON outside that Docker context would break image builds.
const SUPPORT: Record<string, Record<string, IntervalSupport>> = {
  kr: { J: domestic, NX: domestic, UN: domestic },
  us: { regular, daytime: extended, premarket: extended, after: extended },
};
const unavailable: IntervalSupport = { options: [], hint: "다른 거래 시간대를 선택해 주세요." };

export function backtestIntervalSupport(market: string, session: string): IntervalSupport {
  return SUPPORT[market]?.[session] ?? unavailable;
}
