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
  selectionRequestKey: number;
  activeStrategyId: string | null;
  deletedStrategyEvent: {
    id: string;
    key: number;
    name?: string;
    phase?: "started" | "completed" | "failed";
  } | null;
  newStrategyRequestKey: number;
  strategiesRefreshKey: number;
  activeTab: WorkbenchTab;
  editorDirty: boolean;
  requestedTab: WorkbenchTab | null;
  tabRequestKey: number;
}

const initialState: WorkbenchSyncState = {
  selectedStrategyId: null,
  selectionRequestKey: 0,
  activeStrategyId: null,
  deletedStrategyEvent: null,
  newStrategyRequestKey: 0,
  strategiesRefreshKey: 0,
  activeTab: "design",
  editorDirty: false,
  requestedTab: null,
  tabRequestKey: 0,
};

let currentState: WorkbenchSyncState = initialState;
let nextNewSeq = 0;
let nextDeleteSeq = 0;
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
      selectionRequestKey: currentState.selectionRequestKey + 1,
      requestedTab: "design",
      tabRequestKey: currentState.tabRequestKey + 1,
    });
  },
  setActiveStrategyId(id: string | null) {
    if (currentState.activeStrategyId === id) return;
    emit({ activeStrategyId: id });
  },
  setActiveTab(tab: WorkbenchTab) {
    if (currentState.activeTab === tab) return;
    emit({ activeTab: tab });
  },
  setEditorDirty(dirty: boolean) {
    if (currentState.editorDirty === dirty) return;
    emit({ editorDirty: dirty });
  },
  notifyStrategyDeleteStarted(id: string, name?: string) {
    emit({
      deletedStrategyEvent: {
        id,
        name,
        phase: "started",
        key: ++nextDeleteSeq,
      },
    });
  },
  notifyStrategyDeleteFailed(id: string, name?: string) {
    emit({
      deletedStrategyEvent: {
        id,
        name,
        phase: "failed",
        key: ++nextDeleteSeq,
      },
    });
  },
  notifyStrategyDeleted(id: string, name?: string) {
    emit({
      ...(currentState.selectedStrategyId === id ? { selectedStrategyId: null } : {}),
      ...(currentState.activeStrategyId === id ? { activeStrategyId: null } : {}),
      deletedStrategyEvent: {
        id,
        name,
        phase: "completed",
        key: ++nextDeleteSeq,
      },
      strategiesRefreshKey: currentState.strategiesRefreshKey + 1,
    });
  },
  clearSelectedStrategyIfMatches(id: string) {
    const next: Partial<WorkbenchSyncState> = {};
    if (currentState.selectedStrategyId === id) next.selectedStrategyId = null;
    if (currentState.activeStrategyId === id) next.activeStrategyId = null;
    if (Object.keys(next).length > 0) emit(next);
  },
  requestNewStrategy() {
    emit({
      newStrategyRequestKey: ++nextNewSeq,
      requestedTab: "design",
      tabRequestKey: currentState.tabRequestKey + 1,
    });
  },
  consumeNewStrategyRequest(key: number) {
    if (currentState.newStrategyRequestKey !== key) return;
    emit({ newStrategyRequestKey: 0 });
  },
  consumeDeletedStrategyEvent(key: number) {
    if (
      !currentState.deletedStrategyEvent ||
      currentState.deletedStrategyEvent.key !== key ||
      currentState.deletedStrategyEvent.phase === "started"
    ) {
      return;
    }
    emit({ deletedStrategyEvent: null });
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
