/**
 * API Module Exports
 */

// Client
export {
  apiGet,
  apiPost,
  apiDelete,
  ApiError,
  type ApiResponse,
  type LogEntry,
} from "./client";

// Auth
export {
  login,
  getAuthStatus,
  logout,
  switchMode,
} from "./auth";

// Symbols
export {
  searchSymbols,
  getMasterStatus,
  collectMasterFiles,
} from "./symbols";


// Strategies
export {
  listStrategies,
  listStrategyTemplates,
  getStrategyTemplate,
  executeStrategy,
  type StrategiesListResponse,
  type StrategyTemplateSummary,
  type StrategyTemplateDetail,
  type StrategyTemplatesResponse,
  type StrategyTemplateDetailResponse,
} from "./strategies";

export {
  listBuilderCustomStrategies,
  syncBuilderCustomStrategies,
  listExecuteWorkspaceStocks,
  syncExecuteWorkspaceStocks,
  type WorkspaceStockEntry,
  type BuilderCustomStrategiesPayload,
  type WorkspaceStocksPayload,
} from "./workspace-state";



// Market
export {
  getOrderbook,
  getCurrentPrice,
  type OrderbookData,
  type OrderbookResponse,
  type PriceData,
  type PriceResponse,
} from "./market";

export {
  RealtimeSocket,
  type RealtimeMessage,
  type RealtimeSocketHandlers,
  listRealtimeCatalog,
  type RealtimeCatalogEntry,
  type RealtimeCatalogResponse,
  type RealtimeCatalogQuery,
} from "./realtime";

// Generated registry-backed SDK
export * as generatedApi from "./generated";
