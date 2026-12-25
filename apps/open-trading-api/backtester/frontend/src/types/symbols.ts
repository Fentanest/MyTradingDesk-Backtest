/**
 * Symbols Types
 * 
 * Stock Master File Management System
 */

import type {
  MasterStatus as SharedMasterStatus,
  CollectResult as SharedCollectResult,
  SymbolSearchResponse as SharedSymbolSearchResponse,
} from "@/generated/frontend-shared/api/symbol-types";

export type MasterStatus = SharedMasterStatus;
export type CollectResult = SharedCollectResult;

export interface Symbol {
  code: string;
  name: string;
  exchange: "kospi" | "kosdaq" | "nasdaq" | "nyse" | "amex" | "all";
  exchange_name: string;
}

export interface SymbolSearchResponse extends SharedSymbolSearchResponse<Symbol> {}
