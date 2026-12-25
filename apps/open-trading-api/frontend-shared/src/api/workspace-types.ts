/** Shared workspace storage response types for WTS and BT. */
export interface WorkspaceStockEntry {
  code: string;
  name: string;
}

export interface WorkspaceEnvelope<T> {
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
