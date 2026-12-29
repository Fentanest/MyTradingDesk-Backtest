"use client";

/**
 * Lightweight in-memory event bus connecting BacktesterShell's collapsible
 * strategy tree sidebar with the unified /backtest workbench without
 * persisting anything in browser storage.
 */
import { useEffect, useState } from "react";

export type WorkbenchTab = "design" | "results" | "trades";

export interface WorkbenchSyncState {
  selectedStrategyId: string | null;
  activeStrategyId: string | null;
  newStrategyRequestKey: number;
  strategiesRefreshKey: number;
  requestedTab: WorkbenchTab | null;
  tabRequestKey: number;
}

const initialState: WorkbenchSyncState = {
  selectedStrategyId: null,
  activeStrategyId: null,
  newStrategyRequestKey: 0,
  strategiesRefreshKey: 0,
  requestedTab: null,
  tabRequestKey: 0,
};

let currentState: WorkbenchSyncState = initialState;
const listeners = new Set<(state: WorkbenchSyncState) => void>();

function emit(next: Partial<WorkbenchSyncState>) {
  currentState = { ...currentState, ...next };
  listeners.forEach((listener) => listener(currentState));
}

export const workbenchStore = {
  getState: () => currentState,
  selectStrategy(id: string) {
    emit({
      selectedStrategyId: id,
      activeStrategyId: id,
      requestedTab: "design",
      tabRequestKey: currentState.tabRequestKey + 1,
    });
  },
  setActiveStrategyId(id: string | null) {
    if (currentState.activeStrategyId === id) return;
    emit({ activeStrategyId: id });
  },
  requestNewStrategy() {
    emit({
      newStrategyRequestKey: currentState.newStrategyRequestKey + 1,
      requestedTab: "design",
      tabRequestKey: currentState.tabRequestKey + 1,
    });
  },
  notifyStrategiesChanged() {
    emit({ strategiesRefreshKey: currentState.strategiesRefreshKey + 1 });
  },
  requestTab(tab: WorkbenchTab) {
    emit({
      requestedTab: tab,
      tabRequestKey: currentState.tabRequestKey + 1,
    });
  },
  subscribe(listener: (state: WorkbenchSyncState) => void) {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },
};

export function useWorkbenchSync(): WorkbenchSyncState {
  const [state, setState] = useState<WorkbenchSyncState>(currentState);
  useEffect(() => workbenchStore.subscribe(setState), []);
  return state;
}
