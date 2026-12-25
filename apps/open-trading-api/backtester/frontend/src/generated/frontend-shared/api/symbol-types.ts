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
