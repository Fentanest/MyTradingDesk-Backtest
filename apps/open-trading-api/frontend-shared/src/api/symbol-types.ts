/** Shared symbol master API DTOs. App-specific Symbol shapes stay local. */
export interface MasterStatus {
  kospi_count: number;
  kosdaq_count: number;
  total_count: number;
  kospi_updated: string | null;
  kosdaq_updated: string | null;
  needs_update: boolean;
}

export interface CollectResult {
  success: boolean;
  kospi_count: number;
  kosdaq_count: number;
  total_count: number;
  errors: string[];
}

export interface SymbolSearchResponse<TSymbol = unknown> {
  query: string;
  total: number;
  items: TSymbol[];
}

export interface SymbolDetailResponse<TSymbol = unknown> {
  status: string;
  data: TSymbol | null;
  message?: string;
}

export function normalizeMasterStatus(response: Record<string, unknown>): MasterStatus {
  const total =
    typeof response.total_count === "number"
      ? response.total_count
      : typeof response.total === "number"
        ? response.total
        : 0;
  const updated =
    typeof response.kospi_updated === "string"
      ? response.kospi_updated
      : typeof response.updated_at === "string"
        ? response.updated_at
        : null;

  return {
    kospi_count:
      typeof response.kospi_count === "number"
        ? response.kospi_count
        : total,
    kosdaq_count:
      typeof response.kosdaq_count === "number"
        ? response.kosdaq_count
        : 0,
    total_count: total,
    kospi_updated: updated,
    kosdaq_updated:
      typeof response.kosdaq_updated === "string" ? response.kosdaq_updated : updated,
    needs_update:
      typeof response.needs_update === "boolean"
        ? response.needs_update
        : response.loaded === false,
  };
}
