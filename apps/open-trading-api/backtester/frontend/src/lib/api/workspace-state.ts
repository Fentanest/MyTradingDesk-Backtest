import { apiGet, apiPost } from "./client";

export interface WorkspaceStockEntry {
  code: string;
  name: string;
}

interface WorkspaceEnvelope<T> {
  status: "success" | "error";
  tr_id?: string;
  data: T;
}

export interface WorkspaceStocksPayload {
  user: string;
  mode: string;
  count: number;
  updated_at?: string;
  entries: WorkspaceStockEntry[];
}

export async function listBacktesterWorkspaceStocks(): Promise<WorkspaceStocksPayload> {
  const response = await apiGet<WorkspaceEnvelope<WorkspaceStocksPayload>>(
    "/api/workspace/backtester/stocks"
  );
  return response.data;
}

export async function syncBacktesterWorkspaceStocks(
  entries: WorkspaceStockEntry[],
): Promise<WorkspaceStocksPayload> {
  const response = await apiPost<WorkspaceEnvelope<WorkspaceStocksPayload>>(
    "/api/workspace/backtester/stocks",
    { entries }
  );
  return response.data;
}
