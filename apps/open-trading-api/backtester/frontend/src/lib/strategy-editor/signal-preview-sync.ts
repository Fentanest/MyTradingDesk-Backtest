import type { SignalPreviewRequest } from "../api/signal-preview";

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
