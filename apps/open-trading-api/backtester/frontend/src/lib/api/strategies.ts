/**
 * 전략 API
 */

import { apiGet, apiMutate } from "./client";
import { strategyText } from "../display";
import type {
  StrategyListResponse,
  StrategyDetailResponse,
  CategoryListResponse,
  Strategy,
  StrategyDetail,
  ParamDefinition,
} from "@/types";

type BackendStrategy = {
  id?: string;
  name?: string;
  description?: string;
  category?: string;
  params?: Array<{
    name?: string;
    label?: string;
    min?: number;
    max?: number;
    default?: number;
    step?: number;
  }>;
};

function normalizeParamMap(
  params?: BackendStrategy["params"]
): Record<string, ParamDefinition> | undefined {
  if (!Array.isArray(params) || params.length === 0) return undefined;
  return Object.fromEntries(
    params
      .filter((param) => typeof param?.name === "string" && param.name)
      .map((param) => [
        param!.name!,
        {
          default: typeof param?.default === "number" ? param.default : 0,
          min: typeof param?.min === "number" ? param.min : 0,
          max: typeof param?.max === "number" ? param.max : 0,
          step: typeof param?.step === "number" ? param.step : 1,
          label: param?.label || param?.name || "",
        },
      ])
  );
}

function normalizeStrategy(strategy: BackendStrategy): Strategy {
  return {
    id: strategy.id || "",
    name: strategyText(strategy.name || strategy.id || ""),
    description: strategyText(strategy.description || ""),
    category: strategy.category || "uncategorized",
    params: normalizeParamMap(strategy.params),
  };
}

/**
 * 전략 목록 조회
 */
export async function listStrategies(category?: string): Promise<StrategyListResponse> {
  const path = category
    ? `/api/strategies?category=${encodeURIComponent(category)}`
    : "/api/strategies";
  const response = await apiGet<{ strategies?: BackendStrategy[] }>(path);
  const data = Array.isArray(response.strategies)
    ? response.strategies.map(normalizeStrategy)
    : [];
  return {
    success: true,
    data,
    total: data.length,
  };
}

/**
 * 전략 상세 조회
 */
export async function getStrategy(id: string): Promise<StrategyDetailResponse> {
  const response = await apiGet<Record<string, unknown>>(`/api/strategies/${encodeURIComponent(id)}`);
  const metadata = (response.metadata || {}) as Record<string, unknown>;
  const strategy = (response.strategy || {}) as Record<string, unknown>;
  const detail: StrategyDetail = {
    id: String(strategy.id || id),
    name: strategyText(String(metadata.name || strategy.id || id)),
    description: strategyText(String(metadata.description || "")),
    category: String(strategy.category || "uncategorized"),
    params: normalizeParamMap(strategy.params as BackendStrategy["params"]),
    indicators: Array.isArray(strategy.indicators)
      ? (strategy.indicators as StrategyDetail["indicators"])
      : [],
    entry: (strategy.entry as StrategyDetail["entry"]) || { logic: "AND", conditions: [] },
    exit: (strategy.exit as StrategyDetail["exit"]) || { logic: "OR", conditions: [] },
    param_values: {},
    risk_management: (response.risk as StrategyDetail["risk_management"]) || {},
  };
  if (detail.params) {
    Object.entries(detail.params).forEach(([name, def]) => {
      detail.param_values[name] = def.default;
    });
  }
  return { success: true, data: detail };
}

/**
 * 카테고리 목록 조회
 */
export async function getCategories(): Promise<CategoryListResponse> {
  const response = await apiGet<{ categories?: string[]; data?: Array<{ id?: string; name?: string }> }>("/api/strategies/categories");
  const data = Array.isArray(response.data) && response.data.length > 0
    ? response.data.map((item) => ({ id: item.id || "", name: item.name || item.id || "" }))
    : Array.isArray(response.categories)
      ? response.categories.map((name) => ({ id: name, name }))
      : [];
  return { success: true, data };
}

/**
 * 전략 YAML 조회
 */
export interface StrategyYamlArtifact {
  id: string;
  storage_id: string;
  name: string;
  yaml: string;
  source_sha256: string;
  readonly: boolean;
  template: boolean;
}
export interface StrategyYamlResponse { success: boolean; data: StrategyYamlArtifact }

export async function getStrategyYaml(id: string): Promise<StrategyYamlResponse> {
  const response = await apiGet<{ success?: boolean; data?: Partial<StrategyYamlArtifact> }>(
    `/api/strategies/${encodeURIComponent(id)}/yaml`
  );
  return {
    success: response.success !== false,
    data: {
      id: response.data?.id || id,
      storage_id: response.data?.storage_id || id,
      name: strategyText(response.data?.name || id),
      yaml: response.data?.yaml || "",
      source_sha256: response.data?.source_sha256 || "",
      readonly: response.data?.readonly ?? true,
      template: response.data?.template ?? false,
    },
  };
}

export async function saveStrategyYaml(id: string, yaml: string, expectedSha256: string | null): Promise<StrategyYamlResponse> {
  const response = await apiMutate<StrategyYamlResponse>(
    `/api/strategies/${encodeURIComponent(id)}/yaml`, "PUT",
    { yaml_content: yaml, expected_sha256: expectedSha256 },
  );
  if (!response.success || response.data?.yaml !== yaml || response.data?.storage_id !== id || !/^[a-f0-9]{64}$/.test(response.data?.source_sha256 ?? "")) {
    throw new Error("저장한 전략을 확인하지 못했습니다. 다시 불러온 뒤 확인해 주세요.");
  }
  return response;
}
