import type { SignalPreviewRequest } from "../api/signal-preview";
import type {
  BuilderAlgorithmState,
  BuilderConditionGroup,
  BuilderRuntimeParam,
  BuilderState,
  ConditionOperand,
} from "@/generated/frontend-shared/strategy/builder-types";
import { normalizeStrategyTimeframe } from "@/generated/frontend-shared/strategy/strategy-timeframes";
import { seriesTimeframeLabel } from "@/generated/frontend-shared/strategy/constants";
import { parseYamlToBuilderState } from "@/generated/frontend-shared/strategy/yamlImporter";
import type { StrategyCheckResult } from "@/types/file";

export type SignalPreviewMarket = "kr" | "us";
export type SignalPreviewKrVenue = "krx" | "nxt" | "unified";
export type SignalPreviewUsSession = "regular" | "premarket" | "after" | "daytime";

export const SIGNAL_PREVIEW_KR_VENUES: ReadonlyArray<{ value: SignalPreviewKrVenue; label: string }> = [
  { value: "krx", label: "KRX 정규장" },
  { value: "nxt", label: "NXT 넥스트레이드" },
  { value: "unified", label: "통합" },
];

export const SIGNAL_PREVIEW_US_SESSIONS: ReadonlyArray<{ value: SignalPreviewUsSession; label: string }> = [
  { value: "regular", label: "정규장" },
  { value: "premarket", label: "프리마켓" },
  { value: "after", label: "애프터마켓" },
  { value: "daytime", label: "주간거래" },
];

export interface SignalPreviewInitial {
  market?: SignalPreviewMarket;
  symbol?: string;
  timeframe?: string;
  startDate?: string;
  endDate?: string;
  venue?: string;
  session?: string;
}

export interface SignalPreviewSyncedState {
  market: SignalPreviewMarket;
  symbol: string;
  timeframe: string;
  startDate: string;
  endDate: string;
  venue?: string;
  session?: string;
}

/** 패널이 마운트되거나 상위 결과가 바뀔 때 채울 입력 상태. */
export function resolveSignalPreviewInitial(
  initial: SignalPreviewInitial | undefined,
  symbols?: readonly string[],
): SignalPreviewSyncedState {
  return {
    market: initial?.market ?? "kr",
    symbol: initial?.symbol ?? symbols?.[0] ?? "",
    timeframe: initial?.timeframe ?? "1d",
    startDate: initial?.startDate ?? "",
    endDate: initial?.endDate ?? "",
    ...(initial?.venue !== undefined ? { venue: initial.venue } : {}),
    ...(initial?.session !== undefined ? { session: initial.session } : {}),
  };
}

/** 상위 결과 식별에 쓰는 입력 값 서명(값이 바뀔 때만 상태·이전 결과를 동기화). */
export function signalPreviewSyncSignature(state: SignalPreviewSyncedState): string {
  return [
    state.market,
    state.symbol,
    state.timeframe,
    state.startDate,
    state.endDate,
    state.venue ?? "",
    state.session ?? "",
  ].join("\u0001");
}

/** 이전 상태와 새 초기값을 비교해 바뀐 경우에만 새 상태와 결과 초기화 여부를 돌려준다. */
export function applySignalPreviewInitial(
  prev: SignalPreviewSyncedState,
  initial: SignalPreviewInitial | undefined,
  symbols?: readonly string[],
): { state: SignalPreviewSyncedState; resetResult: boolean } {
  const next = resolveSignalPreviewInitial(initial, symbols);
  const changed =
    prev.market !== next.market ||
    prev.symbol !== next.symbol ||
    prev.timeframe !== next.timeframe ||
    prev.startDate !== next.startDate ||
    prev.endDate !== next.endDate ||
    prev.venue !== next.venue ||
    prev.session !== next.session;
  return { state: changed ? next : prev, resetResult: changed };
}

function conditionGroupHasConditions(group: BuilderConditionGroup | undefined): boolean {
  if (!group) return false;
  if (group.conditions.length > 0) return true;
  return (group.groups ?? []).some((child) => conditionGroupHasConditions(child));
}

export interface SignalPreviewCandidateState {
  algorithm?: Pick<BuilderAlgorithmState, "builderMode" | "graph">;
  entry?: BuilderConditionGroup;
  exit?: BuilderConditionGroup;
  trading?: BuilderConditionGroup;
}

/**
 * 현재 편집 중인 전략이 신호 미리보기 요청으로 그래프 계획을 만들 수 있는지 판별한다.
 * 초기 빈 `stage_builder`나 노드 없는 `algorithm_graph`는 백엔드에서 422(STRATEGY_NOT_GRAPH)가
 * 나므로 미리보기를 호출하지 않는다.
 */
export function canPreviewStrategySignals(
  state: SignalPreviewCandidateState,
  check?: Pick<StrategyCheckResult, "document"> | null,
): boolean {
  if (check?.document?.valid === false) return false;
  if (state.algorithm?.builderMode === "algorithm_graph") {
    return (state.algorithm.graph?.nodes?.length ?? 0) > 0;
  }
  return (
    conditionGroupHasConditions(state.entry) ||
    conditionGroupHasConditions(state.exit) ||
    conditionGroupHasConditions(state.trading)
  );
}

/** 자동 갱신 조건(체크박스·비활성·입력 준비·미리보기 가능 여부)을 한 판정으로 모은다. */
export function shouldAutoRunSignalPreview(input: {
  autoRun: boolean;
  disabled?: boolean;
  ready: boolean;
  previewable?: boolean;
}): boolean {
  return input.autoRun && !input.disabled && input.ready && input.previewable !== false;
}

/** 시장·거래소/세션 선택을 신호 미리보기 요청의 venue·session 코드로 정규화한다. */
export function resolveSignalPreviewSessionContext(
  market: SignalPreviewMarket,
  venue?: string,
  session?: string,
): { venue: string; session: string } {
  if (market === "us") {
    const usSession = SIGNAL_PREVIEW_US_SESSIONS.some((option) => option.value === session)
      ? (session as SignalPreviewUsSession)
      : "regular";
    return { venue: "us", session: usSession };
  }
  const krVenue: SignalPreviewKrVenue =
    venue === "nxt" || (venue !== "unified" && session === "NX")
      ? "nxt"
      : venue === "unified" || session === "UN"
        ? "unified"
        : "krx";
  return { venue: krVenue, session: krVenue === "nxt" ? "NX" : krVenue === "unified" ? "UN" : "J" };
}

function resolveSyncValue(value: unknown, runtimeParams: readonly BuilderRuntimeParam[]): unknown {
  if (typeof value !== "string" || !value.startsWith("$")) return value;
  const name = value.startsWith("$params.") ? value.slice("$params.".length) : value.slice(1);
  const param = runtimeParams.find((candidate) => candidate.name === name);
  return param?.defaultValue !== undefined ? param.defaultValue : value;
}

function isExternalSeriesTarget(value: unknown, runtimeParams: readonly BuilderRuntimeParam[]): boolean {
  const resolved = resolveSyncValue(value, runtimeParams);
  return typeof resolved === "string" && resolved.trim() !== "" && resolved.trim() !== "self";
}

function operandHasExternalTarget(operand: ConditionOperand | undefined, runtimeParams: readonly BuilderRuntimeParam[]): boolean {
  return Boolean(operand && isExternalSeriesTarget(operand.seriesTarget, runtimeParams));
}

function collectOperandTimeframes(operand: ConditionOperand | undefined, runtimeParams: readonly BuilderRuntimeParam[], out: string[]): void {
  if (!operand) return;
  const resolved = resolveSyncValue(operand.seriesTimeframe, runtimeParams);
  if (typeof resolved === "string" && resolved !== "" && resolved !== "context") out.push(resolved);
}

function groupHasExternalTarget(
  group: BuilderConditionGroup | undefined,
  runtimeParams: readonly BuilderRuntimeParam[],
): boolean {
  if (!group) return false;
  for (const condition of group.conditions) {
    if (isExternalSeriesTarget(condition.candleScope?.seriesTarget, runtimeParams)) return true;
    if (operandHasExternalTarget(condition.left, runtimeParams)) return true;
    if (operandHasExternalTarget(condition.right, runtimeParams)) return true;
    if (operandHasExternalTarget(condition.low, runtimeParams)) return true;
    if (operandHasExternalTarget(condition.high, runtimeParams)) return true;
  }
  return (group.groups ?? []).some((child) => groupHasExternalTarget(child, runtimeParams));
}

function groupHasExternalTimeframe(
  group: BuilderConditionGroup | undefined,
  runtimeParams: readonly BuilderRuntimeParam[],
  previewTf: string,
  out: string[],
): void {
  if (!group) return;
  for (const condition of group.conditions) {
    const scopeTf = resolveSyncValue(condition.candleScope?.timeframe, runtimeParams);
    if (typeof scopeTf === "string" && scopeTf !== "" && scopeTf !== "context" && normalizeStrategyTimeframe(scopeTf) !== previewTf) {
      out.push(scopeTf);
    }
    for (const operand of [condition.left, condition.right, condition.low, condition.high]) {
      const values: string[] = [];
      collectOperandTimeframes(operand, runtimeParams, values);
      for (const value of values) {
        if (normalizeStrategyTimeframe(value) !== previewTf) out.push(value);
      }
    }
  }
  for (const child of group.groups ?? []) groupHasExternalTimeframe(child, runtimeParams, previewTf, out);
}

/**
 * Rust `graph_plan_requires_external_series`와 같은 조건으로, 단일 차트 신호 미리보기가
 * 422(EXTERNAL_SERIES_UNSUPPORTED)로 거절될 전략을 요청 전에 안내한다.
 */
export function getExternalSeriesPreviewNotice(
  state: BuilderState,
  previewTimeframe?: string,
): string | null {
  const runtimeParams = state.algorithm?.runtimeParams ?? [];
  const groups = [state.entry, state.exit, state.trading];
  const nodes = (state.algorithm?.graph?.nodes ?? []) as Array<{ data?: Record<string, unknown> }>;
  const hasExternalTarget = groups.some((group) => groupHasExternalTarget(group, runtimeParams))
    || nodes.some((node) =>
      ["series_target", "left_series_target", "right_series_target"]
        .some((key) => isExternalSeriesTarget(node.data?.[key], runtimeParams)));
  if (hasExternalTarget) {
    return "지수(KOSPI·S&P 500 등)나 다른 종목을 함께 참조하는 병행 전략은 단일 차트 미리보기 대신 우측 상단 [백테스트 →]에서 전체 시뮬레이션으로 검증할 수 있습니다.";
  }
  const indicators = state.indicators ?? [];
  const usesBenchmark = indicators.some((indicator) => {
    const id = String(resolveSyncValue(indicator.indicatorId, runtimeParams));
    return id === "beta" || id === "alpha" || Boolean(indicator.benchmarkTarget);
  });
  if (usesBenchmark) {
    return "시장 벤치마크(베타·알파) 참조 전략은 우측 상단 [백테스트 →]에서 지수 데이터를 함께 불러와 검증할 수 있습니다.";
  }
  if (previewTimeframe) {
    const normalizedPreview = normalizeStrategyTimeframe(previewTimeframe);
    const timeframes: string[] = [];
    for (const group of groups) groupHasExternalTimeframe(group, runtimeParams, normalizedPreview, timeframes);
    for (const node of nodes) {
      for (const key of ["series_timeframe", "left_series_timeframe", "right_series_timeframe"]) {
        const resolved = resolveSyncValue(node.data?.[key], runtimeParams);
        if (typeof resolved === "string" && resolved !== "" && resolved !== "context"
          && normalizeStrategyTimeframe(resolved) !== normalizedPreview) {
          timeframes.push(resolved);
        }
      }
    }
    if (timeframes.length > 0) {
      const tf = normalizeStrategyTimeframe(timeframes[0]);
      return `전략에 다른 봉 주기(${seriesTimeframeLabel(tf)}) 병행 조건이 포함되어 있습니다. 우측 상단 [백테스트 →]에서 다중 봉 주기를 함께 검증해 보세요.`;
    }
  }
  return null;
}

/** 미리보기 패널이 현재 YAML과 주기 선택으로 외부 시리즈 차단 안내를 계산한다. */
export function getYamlExternalSeriesPreviewNotice(yaml: string, previewTimeframe: string): string | null {
  if (!yaml.trim()) return null;
  try {
    const parsed = parseYamlToBuilderState(yaml).state;
    return getExternalSeriesPreviewNotice(parsed, previewTimeframe);
  } catch {
    return null;
  }
}

export interface SignalPreviewRequestInput {
  strategy_yaml: string;
  market: SignalPreviewMarket;
  symbol: string;
  timeframe: string;
  start_date: string;
  end_date: string;
  venue?: string;
  session?: string;
  max_bars?: number;
}

/** 미리보기 요청 페이로드. 전략이 세션 문맥을 요구해도 실패하지 않도록 항상 venue·session 을 싣는다. */
export function buildSignalPreviewRequest(input: SignalPreviewRequestInput): SignalPreviewRequest {
  const context = resolveSignalPreviewSessionContext(input.market, input.venue, input.session);
  return {
    strategy_yaml: input.strategy_yaml,
    market: input.market,
    symbol: input.symbol,
    timeframe: input.timeframe,
    start_date: input.start_date,
    end_date: input.end_date,
    ...(input.max_bars !== undefined ? { max_bars: input.max_bars } : {}),
    venue: context.venue,
    session: context.session,
  };
}
