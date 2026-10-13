import { apiGet, apiPost } from "./client";
import type { StoredStrategy } from "@/types/builder";

export interface WorkspaceStockEntry {
  code: string;
  name: string;
}

interface WorkspaceEnvelope<T> {
  status: "success" | "error";
  tr_id?: string;
  data: T;
}

export interface BuilderCustomStrategiesPayload {
  user: string;
  mode: string;
  count: number;
  updated_at?: string;
  strategies: StoredStrategy[];
}

export interface WorkspaceStocksPayload {
  user: string;
  mode: string;
  count: number;
  updated_at?: string;
  entries: WorkspaceStockEntry[];
}

export async function listBuilderCustomStrategies(): Promise<BuilderCustomStrategiesPayload> {
  const response = await apiGet<WorkspaceEnvelope<BuilderCustomStrategiesPayload>>(
    "/api/workspace/strategy-builder/custom-strategies"
  );
  return response.data;
}

export async function syncBuilderCustomStrategies(
  strategies: StoredStrategy[],
): Promise<BuilderCustomStrategiesPayload> {
  const response = await apiPost<WorkspaceEnvelope<BuilderCustomStrategiesPayload>>(
    "/api/workspace/strategy-builder/custom-strategies",
    { strategies }
  );
  return response.data;
}

export async function listExecuteWorkspaceStocks(): Promise<WorkspaceStocksPayload> {
  const response = await apiGet<WorkspaceEnvelope<WorkspaceStocksPayload>>(
    "/api/workspace/strategy-builder/execute-stocks"
  );
  return response.data;
}

export async function syncExecuteWorkspaceStocks(
  entries: WorkspaceStockEntry[],
): Promise<WorkspaceStocksPayload> {
  const response = await apiPost<WorkspaceEnvelope<WorkspaceStocksPayload>>(
    "/api/workspace/strategy-builder/execute-stocks",
    { entries }
  );
  return response.data;
}
