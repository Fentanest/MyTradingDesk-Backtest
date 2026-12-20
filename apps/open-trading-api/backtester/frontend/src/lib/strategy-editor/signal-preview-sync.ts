import type { SignalPreviewRequest } from "../api/signal-preview";
import type { BuilderAlgorithmState, BuilderConditionGroup } from "@/generated/frontend-shared/strategy/builder-types";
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
