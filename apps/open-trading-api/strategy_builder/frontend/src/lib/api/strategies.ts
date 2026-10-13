/**
 * Strategies API
 */

import { apiGet, apiPost } from "./client";
import type {
  ExecuteRequest,
  ExecuteResponse,
  StrategyExecutionCostDefaults,
  StrategyGraphSummary,
  StrategyInfo,
  StrategyRiskDefaults,
  StrategyWatchBotDefaults,
  StrategyTimeframe,
} from "@/types/signal";
import type { BuilderState } from "@/types/builder";

export interface StrategiesListResponse {
  strategies: StrategyInfo[];
}

export interface StrategyTemplateSummary {
  id: string;
  name: string;
  description: string;
  category: string;
  tags?: string[];
  strategy_version?: number;
  builder_mode?: "algorithm_graph" | "stage_builder";
  param_group_count?: number;
  state_variable_count?: number;
  graph_summary?: StrategyGraphSummary;
  recommended_timeframe?: StrategyTimeframe;
  watchbot_defaults?: StrategyWatchBotDefaults;
  risk_defaults?: StrategyRiskDefaults;
  execution_cost_defaults?: StrategyExecutionCostDefaults;
  file?: string;
}

export interface StrategyTemplateDetail {
  id: string;
  name: string;
  yaml: string;
  strategy_version?: number;
  builder_mode?: "algorithm_graph" | "stage_builder";
  param_group_count?: number;
  state_variable_count?: number;
  graph_summary?: StrategyGraphSummary;
  recommended_timeframe?: StrategyTimeframe;
  watchbot_defaults?: StrategyWatchBotDefaults;
  risk_defaults?: StrategyRiskDefaults;
  execution_cost_defaults?: StrategyExecutionCostDefaults;
}

export interface StrategyTemplatesResponse {
  success: boolean;
  data: StrategyTemplateSummary[];
  total: number;
  templates: StrategyTemplateSummary[];
}

export interface StrategyTemplateDetailResponse {
  success: boolean;
  data: StrategyTemplateDetail;
}

export async function listStrategies(): Promise<StrategiesListResponse> {
  return apiGet<StrategiesListResponse>("/api/strategies");
}

export async function listStrategyTemplates(): Promise<StrategyTemplatesResponse> {
  return apiGet<StrategyTemplatesResponse>("/api/files/templates");
}

export async function getStrategyTemplate(
  templateId: string,
): Promise<StrategyTemplateDetailResponse> {
  return apiGet<StrategyTemplateDetailResponse>(
    `/api/files/templates/${encodeURIComponent(templateId)}`
  );
}

export async function executeStrategy(
  strategyId: string,
  stocks: string[],
  params: Record<string, number | string> = {},
  builderState?: BuilderState,
  signalTimeframe?: StrategyTimeframe,
): Promise<ExecuteResponse> {
  const request: ExecuteRequest = {
    strategy_id: strategyId,
    stocks,
    params,
    builder_state: builderState,
    signal_timeframe: signalTimeframe,
  };
  return apiPost<ExecuteResponse>("/api/strategies/execute", request);
}

