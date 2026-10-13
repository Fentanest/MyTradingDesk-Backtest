export type AftermarketSupport = {
  schema_version: 1;
  scope: "krx_aftermarket_extension";
  fact_revision: "n18-broker-facts-20260919";
  effective_from: "20260914";
  trading_date: string | null;
  state: "not_effective" | "unavailable";
  reason: "before_effective_date" | "contracts_pending" | "calendar_unverified";
};

const EFFECTIVE_FROM = "20260914";
const MESSAGE = "KRX 애프터마켓 데이터 지원 미확인";

function validDate(value: unknown): value is string {
  if (typeof value !== "string" || !/^\d{8}$/.test(value)) return false;
  const year = Number(value.slice(0, 4));
  const month = Number(value.slice(4, 6));
  const day = Number(value.slice(6, 8));
  const date = new Date(Date.UTC(year, month - 1, day));
  return date.getUTCFullYear() === year && date.getUTCMonth() === month - 1 && date.getUTCDate() === day;
}

export function decodeAftermarketSupport(value: unknown): AftermarketSupport | null {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return null;
  const support = value as Record<string, unknown>;
  if (
    support.schema_version !== 1 ||
    support.scope !== "krx_aftermarket_extension" ||
    support.fact_revision !== "n18-broker-facts-20260919" ||
    support.effective_from !== EFFECTIVE_FROM ||
    !(support.trading_date === null || validDate(support.trading_date))
  ) return null;

  if (support.state === "not_effective" && support.reason === "before_effective_date") {
    if (support.trading_date === null || support.trading_date >= EFFECTIVE_FROM) return null;
    return support as AftermarketSupport;
  }
  if (support.state === "unavailable" && support.reason === "contracts_pending") {
    if (support.trading_date === null || support.trading_date < EFFECTIVE_FROM) return null;
    return support as AftermarketSupport;
  }
  if (support.state === "unavailable" && support.reason === "calendar_unverified") {
    return support as AftermarketSupport;
  }
  return null;
}

export function aftermarketSupportMessage(
  market: string,
  support: AftermarketSupport | null | undefined,
): string | null {
  if (market === "NX" || (market !== "J" && market !== "UN")) return null;
  if (support?.state === "not_effective") return null;
  return MESSAGE;
}
