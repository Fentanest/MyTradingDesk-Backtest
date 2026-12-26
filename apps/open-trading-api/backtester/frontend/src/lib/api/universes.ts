/** BT #82-A: shared KR/US screener + universe snapshot client (contracts/universe schema 1.0). */
import { apiDelete, apiGet, apiGetBlob, apiPost } from "./client";
import { UNIVERSE_ID_PATTERN } from "@/generated/frontend-shared/api/common-types";

export { UNIVERSE_ID_PATTERN };

export type UniverseMarket = "kr" | "us";
export type UniverseKind = "static_pit" | "current_snapshot";
export type ScreenerMode = "pit" | "current_snapshot";

export interface ScreenerSymbol {
  code: string;
  name?: string;
  exchange?: string;
  exchange_name?: string;
  metrics?: Record<string, number>;
}

export interface ScreenerRequest {
  mode: ScreenerMode;
  market: UniverseMarket;
  as_of?: string;
  preset?: "collection-targets";
  exchange?: string;
  min_price?: number;
  max_price?: number;
  adv_days?: number;
  min_adv?: number;
  return_days?: number;
  min_return_pct?: number;
  max_return_pct?: number;
  volatility_days?: number;
  max_volatility_pct?: number;
  rank_by?: "close" | "adv" | "return_pct" | "volatility_pct" | "rsi";
  rank_order?: "asc" | "desc";
  limit?: number;
  /** Current catalog value only: the core rejects it in PIT mode. */
  industry_code?: string;
}

export interface ScreenerResult {
  kind: UniverseKind;
  market: UniverseMarket;
  as_of: string | null;
  matched_count: number;
  symbols: ScreenerSymbol[];
  warnings: string[];
}

export interface UniverseSnapshot {
  schema_version: "1.0";
  id: string;
  name: string;
  market: UniverseMarket;
  kind: UniverseKind;
  created_at: string;
  as_of?: string | null;
  description?: string;
  source?: { preset?: string | null; pit_eligible?: boolean; filters?: Record<string, unknown>; notes?: string };
  symbols: { code: string; name?: string; exchange?: string; exchange_name?: string }[];
}

export interface UniverseSummary {
  id: string; name: string; market: UniverseMarket; kind: UniverseKind;
  created_at: string; as_of: string | null; symbol_count: number;
}

/** Filters that exist only for the current catalog; never valid for a backtest PIT universe. */
export const CURRENT_ONLY_FILTERS = ["industry_code"] as const;

export function runScreener(request: ScreenerRequest, signal?: AbortSignal) {
  return apiPost<ScreenerResult>("/api/screener/run", request, signal ? { signal } : undefined);
}

export async function listUniverses(): Promise<UniverseSummary[]> {
  const res = await apiGet<{ universes: UniverseSummary[] }>("/api/universes");
  return res.universes;
}

export const getUniverse = (id: string) => apiGet<UniverseSnapshot>(`/api/universes/${encodeURIComponent(id)}`);
export const saveUniverse = (snapshot: UniverseSnapshot) => apiPost<{ id: string }>("/api/universes", snapshot);
export const deleteUniverse = (id: string) => apiDelete<{ id: string }>(`/api/universes/${encodeURIComponent(id)}`);
export const exportUniverse = (id: string, format: "json" | "csv") =>
  apiGetBlob(`/api/universes/${encodeURIComponent(id)}/export?format=${format}`);

/** Builds a contract-conforming snapshot. `pit_eligible` is true only for a static PIT result. */
export function buildSnapshot(
  id: string, name: string, result: ScreenerResult, filters: Record<string, unknown>, now = new Date(),
): UniverseSnapshot {
  if (!UNIVERSE_ID_PATTERN.test(id)) throw new Error("유니버스 id는 영문·숫자·._- 만, 최대 64자입니다.");
  if (result.symbols.length === 0) throw new Error("저장할 종목이 없습니다.");
  const pit = result.kind === "static_pit";
  return {
    schema_version: "1.0", id, name: name.trim() || id, market: result.market, kind: result.kind,
    created_at: now.toISOString(), as_of: result.as_of,
    source: { preset: typeof filters.preset === "string" ? filters.preset : null, pit_eligible: pit, filters },
    symbols: result.symbols.map(({ code, name: n, exchange, exchange_name }) => ({
      code, ...(n ? { name: n } : {}), ...(exchange ? { exchange } : {}), ...(exchange_name ? { exchange_name } : {}),
    })),
  };
}

/** Only PIT results may feed a backtest stock list without an explicit warning. */
export const isBacktestSafe = (kind: UniverseKind) => kind === "static_pit";
