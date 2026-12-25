/**
 * 전략 타입 정의
 */

import type {
  IndicatorConfig,
  ConditionGroup,
  StrategyListResponse as SharedStrategyListResponse,
  StrategyDetailResponse as SharedStrategyDetailResponse,
} from "@/generated/frontend-shared/strategy/api-types";

export type {
  IndicatorConfig,
  Condition,
  ConditionGroup,
  Category,
  CategoryListResponse,
} from "@/generated/frontend-shared/strategy/api-types";

/**
 * 파라미터 정의 (슬라이더용)
 */
export interface ParamDefinition {
  default: number;
  min: number;
  max: number;
  step?: number;
  type?: "int" | "float";
  label?: string;
}

export interface Strategy {
  id: string;
  name: string;
  description: string;
  category: string;
  tags?: string[];
  params?: Record<string, ParamDefinition>;  // 파라미터 정의
}

export interface StrategyDetail extends Strategy {
  indicators: IndicatorConfig[];
  entry: ConditionGroup;
  exit: ConditionGroup;
  param_values: Record<string, number>;
  risk_management: RiskConfig;
}

export interface RiskConfig {
  stop_loss?: { enabled: boolean; percent: number };
  take_profit?: { enabled: boolean; percent: number };
  trailing_stop?: { enabled: boolean; percent: number };
}

export interface StrategyListResponse extends SharedStrategyListResponse<Strategy> {}

export interface StrategyDetailResponse extends SharedStrategyDetailResponse<StrategyDetail> {}
