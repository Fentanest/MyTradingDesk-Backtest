import { apiGet, apiPost } from "./client";
import type {
  WorkspaceEnvelope,
  WorkspaceStockEntry,
  WorkspaceStocksPayload,
} from "@/generated/frontend-shared/api/workspace-types";

export type {
  WorkspaceEnvelope,
  WorkspaceStockEntry,
  WorkspaceStocksPayload,
} from "@/generated/frontend-shared/api/workspace-types";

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
