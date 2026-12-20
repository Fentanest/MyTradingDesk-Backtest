export type SignalPreviewMarket = "kr" | "us";

export interface SignalPreviewInitial {
  market?: SignalPreviewMarket;
  symbol?: string;
  timeframe?: string;
  startDate?: string;
  endDate?: string;
}

export interface SignalPreviewSyncedState {
  market: SignalPreviewMarket;
  symbol: string;
  timeframe: string;
  startDate: string;
  endDate: string;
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
  };
}

/** 상위 결과 식별에 쓰는 입력 값 서명(값이 바뀔 때만 상태·이전 결과를 동기화). */
export function signalPreviewSyncSignature(state: SignalPreviewSyncedState): string {
  return [state.market, state.symbol, state.timeframe, state.startDate, state.endDate].join("\u0001");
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
    prev.endDate !== next.endDate;
  return { state: changed ? next : prev, resetResult: changed };
}
