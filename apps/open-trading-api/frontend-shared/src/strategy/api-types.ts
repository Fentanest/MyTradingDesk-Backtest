/** Shared strategy API DTOs; apps extend these with their own fields. */
export interface StrategyBase {
  id: string;
  name: string;
  description: string;
  category: string;
  tags?: string[];
}

export interface IndicatorConfig {
  id: string;
  alias?: string;
  params: Record<string, number | string>;
}

export interface Condition {
  indicator: string;
  operator: string;
  compare_to: string | number;
}

export interface ConditionGroup {
  logic: "AND" | "OR";
  conditions: Condition[];
}

export interface StrategyListResponse<TStrategy = StrategyBase> {
  success: boolean;
  data: TStrategy[];
  total: number;
}

export interface StrategyDetailResponse<TDetail = unknown> {
  success: boolean;
  data: TDetail;
}

export interface Category {
  id: string;
  name: string;
}

export interface CategoryListResponse {
  success: boolean;
  data: Category[];
}
