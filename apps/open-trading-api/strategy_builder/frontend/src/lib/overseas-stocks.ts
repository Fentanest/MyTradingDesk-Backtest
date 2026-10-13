export interface OverseasWatchlistEntry {
  symbol: string;
  name: string;
  exchange: "NAS" | "NYS" | "AMS";
  daytimeExchange: "BAQ" | "BAY" | "BAA";
  orderExchange: string;
  productTypeCode: string;
  sector: string;
  realtimeKey: string;
  daytimeRealtimeKey: string;
}

type OverseasWatchlistExchange = OverseasWatchlistEntry["exchange"];

function normalizeTickerSymbol(value: string) {
  return value.trim().toUpperCase();
}

export function normalizeOverseasExchangeCode(
  value?: string | null,
): OverseasWatchlistExchange {
  switch ((value ?? "").trim().toUpperCase()) {
    case "NAS":
    case "NASD":
    case "BAQ":
      return "NAS";
    case "NYS":
    case "NYSE":
    case "BAY":
      return "NYS";
    case "AMS":
    case "AMEX":
    case "BAA":
      return "AMS";
    default:
      return "NAS";
  }
}

export function daytimeExchangeForOverseasMarket(
  exchange: OverseasWatchlistExchange,
): OverseasWatchlistEntry["daytimeExchange"] {
  switch (exchange) {
    case "NYS":
      return "BAY";
    case "AMS":
      return "BAA";
    default:
      return "BAQ";
  }
}

export function orderExchangeForOverseasMarket(
  exchange: OverseasWatchlistExchange,
) {
  switch (exchange) {
    case "NYS":
      return "NYSE";
    case "AMS":
      return "AMEX";
    default:
      return "NASD";
  }
}

export function productTypeForOverseasMarket(
  exchange: OverseasWatchlistExchange,
) {
  switch (exchange) {
    case "NYS":
      return "513";
    case "AMS":
      return "529";
    default:
      return "512";
  }
}

function inferOverseasSector(symbol: string, name: string) {
  const haystack = `${symbol} ${name}`.toUpperCase();
  if (haystack.includes("ETF")) {
    return "ETF";
  }
  return "기타";
}

export function createOverseasWatchlistEntry(input: {
  symbol: string;
  name?: string | null;
  exchange?: string | null;
  sector?: string | null;
}): OverseasWatchlistEntry {
  const symbol = normalizeTickerSymbol(input.symbol);
  const exchange = normalizeOverseasExchangeCode(input.exchange);
  const name = (input.name ?? "").trim() || symbol;
  const sector =
    (input.sector ?? "").trim() || inferOverseasSector(symbol, name);
  const daytimeExchange = daytimeExchangeForOverseasMarket(exchange);
  return {
    symbol,
    name,
    exchange,
    daytimeExchange,
    orderExchange: orderExchangeForOverseasMarket(exchange),
    productTypeCode: productTypeForOverseasMarket(exchange),
    sector,
    realtimeKey: regularRealtimeKey(exchange, symbol),
    daytimeRealtimeKey: daytimeRealtimeKey(daytimeExchange, symbol),
  };
}

export function coerceOverseasWatchlistEntry(
  value: unknown,
): OverseasWatchlistEntry | null {
  if (typeof value === "string") {
    return findOverseasWatchlistEntry(value) ?? null;
  }
  if (!value || typeof value !== "object") {
    return null;
  }
  const row = value as Record<string, unknown>;
  const symbol = typeof row.symbol === "string" ? row.symbol : "";
  if (!symbol.trim()) {
    return null;
  }
  const fallback = findOverseasWatchlistEntry(symbol);
  return createOverseasWatchlistEntry({
    symbol,
    name:
      typeof row.name === "string" && row.name.trim()
        ? row.name
        : fallback?.name,
    exchange:
      typeof row.exchange === "string" && row.exchange.trim()
        ? row.exchange
        : fallback?.exchange,
    sector:
      typeof row.sector === "string" && row.sector.trim()
        ? row.sector
        : fallback?.sector,
  });
}

export interface OverseasIndustryGroup {
  key: string;
  label: string;
  order: number;
}

function regularRealtimeKey(
  exchange: OverseasWatchlistEntry["exchange"],
  symbol: string,
) {
  return `D${exchange}${symbol}`;
}

function daytimeRealtimeKey(
  daytimeExchange: OverseasWatchlistEntry["daytimeExchange"],
  symbol: string,
) {
  return `R${daytimeExchange}${symbol}`;
}

function nasdaqEntry(
  symbol: string,
  name: string,
  sector: string,
): OverseasWatchlistEntry {
  return {
    symbol,
    name,
    exchange: "NAS",
    daytimeExchange: "BAQ",
    orderExchange: "NASD",
    productTypeCode: "512",
    sector,
    realtimeKey: regularRealtimeKey("NAS", symbol),
    daytimeRealtimeKey: daytimeRealtimeKey("BAQ", symbol),
  };
}

function nyseEntry(
  symbol: string,
  name: string,
  sector: string,
): OverseasWatchlistEntry {
  return {
    symbol,
    name,
    exchange: "NYS",
    daytimeExchange: "BAY",
    orderExchange: "NYSE",
    productTypeCode: "512",
    sector,
    realtimeKey: regularRealtimeKey("NYS", symbol),
    daytimeRealtimeKey: daytimeRealtimeKey("BAY", symbol),
  };
}

function amexEntry(
  symbol: string,
  name: string,
  sector: string,
): OverseasWatchlistEntry {
  return {
    symbol,
    name,
    exchange: "AMS",
    daytimeExchange: "BAA",
    orderExchange: "AMEX",
    productTypeCode: "512",
    sector,
    realtimeKey: regularRealtimeKey("AMS", symbol),
    daytimeRealtimeKey: daytimeRealtimeKey("BAA", symbol),
  };
}

export const DEFAULT_OVERSEAS_WATCHLIST_ENTRIES: OverseasWatchlistEntry[] = [
  nasdaqEntry("AAPL", "Apple", "빅테크"),
  nasdaqEntry("NVDA", "NVIDIA", "반도체"),
  nasdaqEntry("MSFT", "Microsoft", "빅테크"),
  nasdaqEntry("AMZN", "Amazon", "플랫폼"),
  nasdaqEntry("META", "Meta", "플랫폼"),
  nasdaqEntry("GOOGL", "Alphabet", "빅테크"),
  nasdaqEntry("AVGO", "Broadcom", "반도체"),
  nasdaqEntry("AMD", "AMD", "반도체"),
  nasdaqEntry("TSLA", "Tesla", "자동차"),
  nasdaqEntry("PLTR", "Palantir", "소프트웨어"),
  nasdaqEntry("QQQ", "Invesco QQQ", "ETF"),
  nasdaqEntry("SOXX", "iShares Semiconductor ETF", "ETF"),
  nyseEntry("KO", "Coca-Cola", "소비재"),
  nyseEntry("JPM", "JPMorgan Chase", "금융"),
  nyseEntry("XOM", "Exxon Mobil", "에너지"),
  nyseEntry("WMT", "Walmart", "소비재"),
  nyseEntry("LLY", "Eli Lilly", "헬스케어"),
  amexEntry("SPY", "SPDR S&P 500 ETF", "ETF"),
  amexEntry("DIA", "SPDR Dow Jones ETF", "ETF"),
  amexEntry("IWM", "iShares Russell 2000 ETF", "ETF"),
];

export const OVERSEAS_WATCHLIST = DEFAULT_OVERSEAS_WATCHLIST_ENTRIES;

export function getSessionAwareOverseasExchange(
  entry: OverseasWatchlistEntry,
  sessionCode:
    | "daytime"
    | "premarket"
    | "regular"
    | "after"
    | "after-extended"
    | "closed",
) {
  return sessionCode === "daytime" ? entry.daytimeExchange : entry.exchange;
}

export function getSessionAwareOverseasRealtimeKey(
  entry: OverseasWatchlistEntry,
  sessionCode:
    | "daytime"
    | "premarket"
    | "regular"
    | "after"
    | "after-extended"
    | "closed",
) {
  return sessionCode === "daytime"
    ? entry.daytimeRealtimeKey
    : entry.realtimeKey;
}

export function getLsOverseasRealtimeKey(entry: OverseasWatchlistEntry) {
  const exchangePrefix = entry.exchange === "NAS" ? "82" : "81";
  return `${exchangePrefix}${entry.symbol}`;
}

export function getOverseasIndustryGroup(
  sector: string,
): OverseasIndustryGroup {
  if (sector === "반도체") {
    return { key: "semiconductor", label: "반도체", order: 0 };
  }
  if (sector === "빅테크") {
    return { key: "big-tech", label: "빅테크", order: 1 };
  }
  if (sector === "플랫폼") {
    return { key: "platform", label: "플랫폼", order: 2 };
  }
  if (sector === "자동차") {
    return { key: "auto", label: "자동차", order: 3 };
  }
  if (sector === "소프트웨어") {
    return { key: "software", label: "소프트웨어", order: 4 };
  }
  if (sector === "금융") {
    return { key: "finance", label: "금융", order: 5 };
  }
  if (sector === "에너지") {
    return { key: "energy", label: "에너지", order: 6 };
  }
  if (sector === "소비재") {
    return { key: "consumer", label: "소비재", order: 7 };
  }
  if (sector === "헬스케어") {
    return { key: "healthcare", label: "헬스케어", order: 8 };
  }
  if (sector === "ETF") {
    return { key: "etf", label: "ETF", order: 9 };
  }
  return { key: sector || "other", label: sector || "기타", order: 10 };
}

export function findOverseasWatchlistEntry(
  symbol: string,
  entries: OverseasWatchlistEntry[] = DEFAULT_OVERSEAS_WATCHLIST_ENTRIES,
) {
  const normalizedSymbol = normalizeTickerSymbol(symbol);
  return entries.find((entry) => entry.symbol === normalizedSymbol);
}
